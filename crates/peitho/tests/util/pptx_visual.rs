//! Pinned-renderer E2E. Frames come from the package, including placeholder
//! inheritance. No measurement API or exporter internals are needed here.
//!
//! Region ink uses one committed contrast policy, symmetric background
//! subtraction, fixed padding and windows that exclude neighbouring shapes.
//! Text line bands use the package's text colours (including run opacity), so
//! borders, code emphasis fills and raster pictures cannot become text lines.
//! Band counts are exact; signed bbox edges and ink-count differences stay
//! within fixed absolute tolerances of their committed Chrome/LO relation.
//! Absolute update caps and hand-maintained signed ceilings for each waived edge or
//! metric prevent an update from silently learning a defect. Unneeded waivers
//! also fail. Per-page ink outside all windows catches text leaving its frame.
//!
//! A region is excluded from ink/bbox checks if either unpadded frame dimension
//! is below min_region_size_px at render resolution (initially 4x4). Excluded
//! counts are measured per fixture, stored alongside its baselines, and checked
//! exactly; page fidelity and exact-pixel golden regression cover those pixels.
//!
//! UPDATE_GOLDEN measures Chrome vs two independent LO conversions, retaining
//! signed measurements. The conversions must have identical decoded pixels. No golden
//! or threshold is published unless every comparison and control passes.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Cursor,
    path::{Component, Path, PathBuf},
    process::Command,
    time::Duration,
};

use roxmltree::{Document, Node};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::{
    build_matrix_manifest, export_matrix, matrix_deck, matrix_pages, package_differences,
    package_xml, pptx_package_support as package, util, with_frontmatter_setting, MATRIX_ROWS,
};

#[allow(dead_code, clippy::result_large_err)]
#[path = "../../../peitho-core/tests/support/pptx_fixtures.rs"]
mod package_fixtures;

const REL_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
// Fidelity holds the committed Chrome/LO relation in both directions. These
// absolute tolerances never grow with a baseline or a waiver's ceiling.
const BBOX_TOLERANCE_PX: u64 = 1;
const INK_COUNT_TOLERANCE: f64 = 0.02;
const PAGE_SCORE_TOLERANCE: f64 = 0.0001;
const OUTSIDE_INK_TOLERANCE_PX: u64 = 1;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Thresholds {
    schema: u32,
    renderer: Option<String>,
    width_px: u32,
    min_region_size_px: [u32; 2],
    rows: BTreeMap<String, RowLimits>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct InkPolicy {
    contrast_cutoff: u8,
    background_radius_px: u32,
    padding_px: u32,
    min_band_height_px: usize,
    min_band_gap_px: usize,
    text_coverage_min: f64,
    text_coverage_max: f64,
    text_colour_error: f64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct UpdateCaps {
    bbox_px: u32,
    ink_count_fraction: f64,
    outside_ink_px: u32,
    fidelity_score: f64,
}

impl UpdateCaps {
    fn validate(&self) {
        assert!(
            self.ink_count_fraction.is_finite()
                && self.ink_count_fraction >= 0.0
                && self.fidelity_score.is_finite()
                && (0.0..=1.0).contains(&self.fidelity_score),
            "invalid update caps: {self:?}"
        );
    }
}

impl InkPolicy {
    fn validate(&self) {
        assert!(
            self.min_band_height_px > 0 && self.min_band_gap_px > 0,
            "invalid band policy: {self:?}"
        );
        assert!(
            self.text_coverage_min.is_finite()
                && self.text_coverage_max.is_finite()
                && self.text_colour_error.is_finite()
                && self.text_coverage_min > 0.0
                && self.text_coverage_max >= self.text_coverage_min
                && self.text_colour_error >= 0.0,
            "invalid text ink policy: {self:?}"
        );
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
enum Metric {
    Bbox,
    InkCount,
    LineBands,
    OutsideInk,
    PageScore,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
enum Edge {
    Left,
    Top,
    Right,
    Bottom,
}

const EDGES: [Edge; 4] = [Edge::Left, Edge::Top, Edge::Right, Edge::Bottom];

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct BboxDelta {
    left: i64,
    top: i64,
    right: i64,
    bottom: i64,
}

impl BboxDelta {
    fn values(self) -> [i64; 4] {
        [self.left, self.top, self.right, self.bottom]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum WaivedMetric {
    Bbox(Edge),
    InkCount,
    LineBands,
    OutsideInk,
    PageScore,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Waivers {
    ink_policy: InkPolicy,
    update_caps: UpdateCaps,
    reasons: BTreeMap<String, String>,
    waivers: Vec<Waiver>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Waiver {
    row: String,
    target: WaiverTarget,
    ceilings: WaiverCeilings,
    reason: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
enum WaiverTarget {
    Region(String),
    Page(usize),
}

// Every metric uses this signed bound, including counts and line-band deltas.
// A negative bound permits [bound, 0]; a positive bound permits [0, bound].
// The opposite direction must stay within the ordinary cap.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(transparent)]
struct SignedCeiling(f64);

impl SignedCeiling {
    fn permits(self, delta: f64) -> bool {
        self.0.is_finite()
            && delta.is_finite()
            && if self.0 < 0.0 {
                (self.0..=0.0).contains(&delta)
            } else {
                (0.0..=self.0).contains(&delta)
            }
    }
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct WaiverCeilings {
    #[serde(default)]
    bbox_px: BTreeMap<Edge, SignedCeiling>,
    ink_count_fraction: Option<SignedCeiling>,
    line_bands: Option<SignedCeiling>,
    outside_ink_px: Option<SignedCeiling>,
    fidelity_score: Option<SignedCeiling>,
}

impl WaiverCeilings {
    fn metrics(&self) -> BTreeSet<WaivedMetric> {
        let mut metrics = self
            .bbox_px
            .keys()
            .copied()
            .map(WaivedMetric::Bbox)
            .collect::<BTreeSet<_>>();
        if self.ink_count_fraction.is_some() {
            metrics.insert(WaivedMetric::InkCount);
        }
        if self.line_bands.is_some() {
            metrics.insert(WaivedMetric::LineBands);
        }
        if self.outside_ink_px.is_some() {
            metrics.insert(WaivedMetric::OutsideInk);
        }
        if self.fidelity_score.is_some() {
            metrics.insert(WaivedMetric::PageScore);
        }
        metrics
    }

    fn get(&self, metric: WaivedMetric) -> Option<SignedCeiling> {
        match metric {
            WaivedMetric::Bbox(edge) => self.bbox_px.get(&edge).copied(),
            WaivedMetric::InkCount => self.ink_count_fraction,
            WaivedMetric::LineBands => self.line_bands,
            WaivedMetric::OutsideInk => self.outside_ink_px,
            WaivedMetric::PageScore => self.fidelity_score,
        }
    }
}

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct RowLimits {
    pages: usize,
    excluded_regions: usize,
    page_baselines: Vec<PageBaseline>,
    regions: BTreeMap<String, RegionLimits>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct PageBaseline {
    fidelity_score: f64,
    outside_ink_delta: i64,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct RegionLimits {
    ink_cutoff: u8,
    bbox_delta_px: BboxDelta,
    count_delta_fraction: f64,
    line_bands: usize,
    chrome_line_bands: usize,
}

#[derive(Clone, Debug)]
struct Region {
    key: String,
    part: String,
    shape_id: String,
    page: usize,
    frame: [i64; 4],
    text_colours: Vec<[f64; 4]>,
    highlight_colours: Vec<[f64; 4]>,
    table: bool,
}

struct Geometry {
    size: [i64; 2],
    pages: Vec<String>,
    regions: Vec<Region>,
    raster_backdrops: Vec<Option<Image>>,
}

#[derive(Clone)]
struct Image {
    width: u32,
    height: u32,
    pixels: Vec<[u8; 4]>,
}

impl Image {
    fn read(path: &Path) -> Self {
        let bytes = fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        Self::decode(&bytes, path)
    }

    fn decode(bytes: &[u8], path: &Path) -> Self {
        let mut decoder = png::Decoder::new(Cursor::new(bytes));
        decoder.set_transformations(png::Transformations::EXPAND);
        let mut reader = decoder
            .read_info()
            .unwrap_or_else(|e| panic!("{}: PNG header: {e}", path.display()));
        let mut bytes = vec![
            0;
            reader.output_buffer_size().unwrap_or_else(|| {
                panic!("{}: PNG output buffer size overflow", path.display())
            })
        ];
        let info = reader
            .next_frame(&mut bytes)
            .unwrap_or_else(|e| panic!("{}: PNG pixels: {e}", path.display()));
        assert_eq!(
            info.bit_depth,
            png::BitDepth::Eight,
            "{}: renderer PNG must use 8-bit samples; never truncate pixels for regression",
            path.display()
        );
        let channels = info.color_type.samples();
        let pixels = bytes[..info.buffer_size()]
            .chunks_exact(channels)
            .map(|p| match info.color_type {
                png::ColorType::Rgb => [p[0], p[1], p[2], 255],
                png::ColorType::Rgba => [p[0], p[1], p[2], p[3]],
                png::ColorType::Grayscale => [p[0], p[0], p[0], 255],
                png::ColorType::GrayscaleAlpha => [p[0], p[0], p[0], p[1]],
                other => panic!("{}: unsupported PNG color type {other:?}", path.display()),
            })
            .collect();
        Self {
            width: info.width,
            height: info.height,
            pixels,
        }
    }

    fn write(&self, path: &Path) {
        let file = fs::File::create(path)
            .unwrap_or_else(|e| panic!("{}: create PNG: {e}", path.display()));
        let mut encoder = png::Encoder::new(file, self.width, self.height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder
            .write_header()
            .unwrap_or_else(|e| panic!("{}: write PNG header: {e}", path.display()))
            .write_image_data(self.pixels.as_flattened())
            .unwrap_or_else(|e| panic!("{}: write PNG pixels: {e}", path.display()));
    }

    fn at(&self, x: u32, y: u32) -> [u8; 3] {
        let p = self.pixels[(y * self.width + x) as usize];
        [0, 1, 2].map(|i| {
            ((u32::from(p[i]) * u32::from(p[3]) + 255 * (255 - u32::from(p[3])) + 127) / 255) as u8
        })
    }

    fn same_size(&self, other: &Self) {
        assert_eq!(
            (self.width, self.height),
            (other.width, other.height),
            "image dimensions differ"
        );
    }
}

fn contrast(a: [u8; 3], b: [u8; 3]) -> u8 {
    (0..3).map(|i| a[i].abs_diff(b[i])).max().unwrap()
}

fn page_fidelity_distance(actual: &Image, reference: &Image) -> f64 {
    actual.same_size(reference);
    let average = |image: &Image, gx: u32, gy: u32| {
        let x0 = gx * image.width / 32;
        let x1 = (gx + 1) * image.width / 32;
        let y0 = gy * image.height / 18;
        let y1 = (gy + 1) * image.height / 18;
        let mut sum = 0_u64;
        for y in y0..y1 {
            for x in x0..x1 {
                let p = image.at(x, y).map(u64::from);
                sum += 299 * p[0] + 587 * p[1] + 114 * p[2];
            }
        }
        sum as f64 / (1000 * (x1 - x0) * (y1 - y0)) as f64
    };
    let mut distance = 0.0;
    for y in 0..18 {
        for x in 0..32 {
            distance += (average(actual, x, y) - average(reference, x, y)).abs();
        }
    }
    distance / (32.0 * 18.0 * 255.0)
}

fn write_diff(actual: &Image, reference: &Image, path: &Path) {
    let width = actual.width.max(reference.width);
    let height = actual.height.max(reference.height);
    Image {
        width,
        height,
        pixels: (0..height)
            .flat_map(|y| {
                (0..width).map(move |x| {
                    if x >= actual.width
                        || x >= reference.width
                        || y >= actual.height
                        || y >= reference.height
                    {
                        return [255, 0, 255, 255];
                    }
                    let a = actual.pixels[(y * actual.width + x) as usize];
                    let b = reference.pixels[(y * reference.width + x) as usize];
                    [
                        a[0].abs_diff(b[0]).max(a[3].abs_diff(b[3])),
                        a[1].abs_diff(b[1]),
                        a[2].abs_diff(b[2]),
                        255,
                    ]
                })
            })
            .collect(),
    }
    .write(path);
}

fn parse_number(node: Node<'_, '_>, attribute: &str) -> i64 {
    node.attribute(attribute)
        .unwrap_or_else(|| panic!("missing {attribute}: {node:?}"))
        .parse()
        .unwrap_or_else(|e| panic!("invalid {attribute} on {node:?}: {e}"))
}

fn transform(shape: Node<'_, '_>) -> Option<[i64; 4]> {
    let frame = shape.descendants().find(|n| n.has_tag_name("xfrm"))?;
    let off = frame.children().find(|n| n.has_tag_name("off")).unwrap();
    let ext = frame.children().find(|n| n.has_tag_name("ext")).unwrap();
    Some([
        parse_number(off, "x"),
        parse_number(off, "y"),
        parse_number(ext, "cx"),
        parse_number(ext, "cy"),
    ])
}

fn related_part(
    parts: &BTreeMap<String, String>,
    owner: &str,
    relation: &str,
    id: Option<&str>,
) -> String {
    let (directory, file) = owner.rsplit_once('/').unwrap();
    let rels_name = format!("{directory}/_rels/{file}.rels");
    let rels = Document::parse(&parts[&rels_name]).unwrap();
    let matches: Vec<_> = rels
        .descendants()
        .filter(|n| {
            n.has_tag_name("Relationship")
                && n.attribute("Type")
                    .is_some_and(|t| t.ends_with(&format!("/{relation}")))
                && id.is_none_or(|id| n.attribute("Id") == Some(id))
        })
        .collect();
    assert_eq!(
        matches.len(),
        1,
        "{rels_name}: relation={relation} id={id:?}; matches={matches:?}"
    );
    let joined = Path::new(directory).join(matches[0].attribute("Target").unwrap());
    let mut normalized = PathBuf::new();
    for component in joined.components() {
        match component {
            Component::ParentDir => {
                assert!(normalized.pop(), "invalid relationship {joined:?}");
            }
            Component::Normal(part) => normalized.push(part),
            Component::CurDir => {}
            other => panic!("unexpected relationship component {other:?}: {joined:?}"),
        }
    }
    normalized.to_str().unwrap().to_owned()
}

fn placeholder(shape: Node<'_, '_>) -> Option<(String, String)> {
    let ph = shape.descendants().find(|n| n.has_tag_name("ph"))?;
    Some((
        ph.attribute("idx").unwrap_or("0").into(),
        ph.attribute("type").unwrap_or("obj").into(),
    ))
}

fn inherited_frame(parts: &BTreeMap<String, String>, part: &str, shape: Node<'_, '_>) -> [i64; 4] {
    if let Some(frame) = transform(shape) {
        return frame;
    }
    let (idx, kind) =
        placeholder(shape).unwrap_or_else(|| panic!("{part}: no frame/placeholder on {shape:?}"));
    let layout_name = related_part(parts, part, "slideLayout", None);
    let layout = Document::parse(&parts[&layout_name]).unwrap();
    let layout_shape = layout
        .descendants()
        .find(|n| {
            matches!(n.tag_name().name(), "sp" | "pic")
                && placeholder(*n).is_some_and(|(i, _)| i == idx)
        })
        .unwrap_or_else(|| panic!("{part}: no layout placeholder idx={idx} type={kind}"));
    if let Some(frame) = transform(layout_shape) {
        return frame;
    }
    let (_, kind) = placeholder(layout_shape).unwrap();
    let master_name = related_part(parts, &layout_name, "slideMaster", None);
    let master = Document::parse(&parts[&master_name]).unwrap();
    master
        .descendants()
        .filter(|n| matches!(n.tag_name().name(), "sp" | "pic"))
        .find(|n| placeholder(*n).is_some_and(|(_, t)| t == kind))
        .and_then(transform)
        .unwrap_or_else(|| {
            panic!("{part}: unresolved frame idx={idx} type={kind} via {layout_name}/{master_name}")
        })
}

fn text_colours(
    parts: &BTreeMap<String, String>,
    part: &str,
    shape: Node<'_, '_>,
) -> Vec<[f64; 4]> {
    if !shape.descendants().any(|n| n.has_tag_name("txBody")) {
        return vec![];
    }
    let mut colours = Vec::new();
    let mut collect = |node: Node<'_, '_>| {
        for properties in node
            .descendants()
            .filter(|n| matches!(n.tag_name().name(), "rPr" | "defRPr" | "endParaRPr"))
        {
            let Some(fill) = properties.children().find(|n| n.has_tag_name("solidFill")) else {
                continue;
            };
            let colour = fill
                .children()
                .find(|n| n.has_tag_name("srgbClr"))
                .expect("visual text requires explicit sRGB colours");
            let hex = colour.attribute("val").unwrap();
            let alpha = colour
                .children()
                .find(|n| n.has_tag_name("alpha"))
                .map_or(100_000, |n| parse_number(n, "val"));
            colours.push([
                u8::from_str_radix(&hex[0..2], 16).unwrap() as f64,
                u8::from_str_radix(&hex[2..4], 16).unwrap() as f64,
                u8::from_str_radix(&hex[4..6], 16).unwrap() as f64,
                alpha as f64 / 100_000.0,
            ]);
        }
    };
    let presentation = Document::parse(&parts["ppt/presentation.xml"]).unwrap();
    if let Some(default) = presentation
        .descendants()
        .find(|n| n.has_tag_name("defaultTextStyle"))
    {
        collect(default);
    }
    let layout_name = related_part(parts, part, "slideLayout", None);
    let master_name = related_part(parts, &layout_name, "slideMaster", None);
    let master = Document::parse(&parts[&master_name]).unwrap();
    let style = match placeholder(shape).as_ref().map(|(_, kind)| kind.as_str()) {
        Some("title" | "ctrTitle") => "titleStyle",
        Some("body") => "bodyStyle",
        _ => "otherStyle",
    };
    if let Some(style) = master.descendants().find(|n| n.has_tag_name(style)) {
        collect(style);
    }
    collect(shape);
    if let Some((idx, _)) = placeholder(shape) {
        let layout = Document::parse(&parts[&layout_name]).unwrap();
        let inherited = layout
            .descendants()
            .find(|n| n.has_tag_name("sp") && placeholder(*n).is_some_and(|(i, _)| i == idx))
            .unwrap();
        collect(inherited);
    }
    colours.sort_by(|a, b| a.partial_cmp(b).unwrap());
    colours.dedup();
    // Pictures have no native text. Their line-band count is zero; their full
    // ink/bbox and exact golden pixels remain checked.
    colours
}

fn geometry(bytes: &[u8]) -> Geometry {
    let parts = package_xml(bytes);
    let parts = &parts;
    let presentation = Document::parse(&parts["ppt/presentation.xml"]).unwrap();
    let size = presentation
        .descendants()
        .find(|n| n.has_tag_name("sldSz"))
        .unwrap();
    let size = [parse_number(size, "cx"), parse_number(size, "cy")];
    assert!(size.iter().all(|n| *n > 0), "invalid slide size {size:?}");
    let pages: Vec<_> = presentation
        .descendants()
        .filter(|n| n.has_tag_name("sldId"))
        .map(|n| {
            related_part(
                parts,
                "ppt/presentation.xml",
                "slide",
                n.attribute((REL_NS, "id")),
            )
        })
        .collect();
    let mut regions = Vec::new();
    for (index, part) in pages.iter().enumerate() {
        let doc = Document::parse(&parts[part]).unwrap();
        let tree = doc
            .descendants()
            .find(|n| n.has_tag_name("spTree"))
            .unwrap();
        for shape in tree.children().filter(Node::is_element) {
            let native = match shape.tag_name().name() {
                "sp" => shape.children().any(|n| n.has_tag_name("txBody")),
                "graphicFrame" => {
                    assert!(
                        shape.descendants().any(|n| n.has_tag_name("tbl")),
                        "{part}: non-table graphic frame {shape:?}"
                    );
                    true
                }
                "pic" => true,
                "nvGrpSpPr" | "grpSpPr" => false,
                other => panic!("{part}: unsupported slide shape {other}: {shape:?}"),
            };
            if !native {
                continue;
            }
            let identity = shape
                .descendants()
                .find(|n| n.has_tag_name("cNvPr"))
                .unwrap();
            let id = identity.attribute("id").unwrap();
            let name = identity.attribute("name").unwrap();
            let frame = inherited_frame(parts, part, shape);
            assert!(
                frame[2] > 0 && frame[3] > 0,
                "{part}: id={id} name={name} frame={frame:?}"
            );
            regions.push(Region {
                key: format!("page-{}/shape-{id}({name})", index + 1),
                part: part.clone(),
                shape_id: id.into(),
                page: index + 1,
                frame,
                text_colours: text_colours(parts, part, shape),
                table: shape.has_tag_name("graphicFrame"),
                // Raw highlight colours are foreground only when opaque
                // enough. This catches LO painting a faint highlight solid.
                highlight_colours: shape
                    .descendants()
                    .filter(|n| n.has_tag_name("highlight"))
                    .map(|highlight| {
                        let hex = highlight
                            .children()
                            .find(|n| n.has_tag_name("srgbClr"))
                            .unwrap()
                            .attribute("val")
                            .unwrap();
                        [
                            u8::from_str_radix(&hex[0..2], 16).unwrap() as f64,
                            u8::from_str_radix(&hex[2..4], 16).unwrap() as f64,
                            u8::from_str_radix(&hex[4..6], 16).unwrap() as f64,
                            1.0,
                        ]
                    })
                    .collect(),
            });
        }
    }
    assert!(!regions.is_empty(), "package has no native regions");
    let entries = package::entries(bytes)
        .into_iter()
        .collect::<BTreeMap<_, _>>();
    let raster_backdrops = pages
        .iter()
        .map(|part| {
            let layout = related_part(parts, part, "slideLayout", None);
            let master = related_part(parts, &layout, "slideMaster", None);
            for owner in [part.as_str(), &layout, &master] {
                let doc = Document::parse(&parts[owner]).unwrap();
                let Some(bg) = doc.descendants().find(|n| n.has_tag_name("bg")) else {
                    continue;
                };
                // A slide/layout background overrides the inherited one,
                // including a solid fill with no raster backdrop.
                let blip = bg.descendants().find(|n| n.has_tag_name("blip"))?;
                let image = related_part(parts, owner, "image", blip.attribute((REL_NS, "embed")));
                return Some(Image::decode(&entries[&image], Path::new(&image)));
            }
            None
        })
        .collect();
    Geometry {
        size,
        pages,
        regions,
        raster_backdrops,
    }
}

fn background_only(bytes: &[u8], pages: &[String]) -> Vec<u8> {
    let mut entries = package::entries(bytes);
    for (name, body) in &mut entries {
        if !pages.contains(name) {
            continue;
        }
        let xml = std::str::from_utf8(body).unwrap();
        let doc = Document::parse(xml).unwrap();
        let tree = doc
            .descendants()
            .find(|n| n.has_tag_name("spTree"))
            .unwrap();
        let mut stripped = xml.to_owned();
        let ranges: Vec<_> = tree
            .children()
            .filter(Node::is_element)
            .filter(|n| !matches!(n.tag_name().name(), "nvGrpSpPr" | "grpSpPr"))
            .map(|n| n.range())
            .collect();
        for range in ranges.into_iter().rev() {
            stripped.replace_range(range, "");
        }
        *body = stripped.into_bytes();
    }
    package::zip_entries(entries)
}

fn rasterize(pdf: &Path, destination: &Path, size: [u32; 2], expected_pages: usize) -> Vec<Image> {
    fs::create_dir_all(destination)
        .unwrap_or_else(|e| panic!("{}: create raster directory: {e}", destination.display()));
    let log = destination.join("pdftoppm.log");
    // A failed rerun must never consume an earlier run's page images.
    for entry in fs::read_dir(destination).unwrap() {
        let path = entry.unwrap().path();
        if path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with("page-") && n.ends_with(".png"))
        {
            fs::remove_file(path).unwrap();
        }
    }
    util::run_logged(
        Command::new("pdftoppm")
            .args([
                "-png",
                "-scale-to-x",
                &size[0].to_string(),
                "-scale-to-y",
                &size[1].to_string(),
            ])
            .arg(pdf)
            .arg(destination.join("page")),
        &log,
        Duration::from_secs(90),
    );
    let mut pages: Vec<_> = fs::read_dir(destination)
        .unwrap()
        .filter_map(|entry| {
            let path = entry.unwrap().path();
            let name = path.file_name()?.to_str()?;
            let number = name
                .strip_prefix("page-")?
                .strip_suffix(".png")?
                .parse::<usize>()
                .ok()?;
            Some((number, path))
        })
        .collect();
    pages.sort_by_key(|(number, _)| *number);
    assert_eq!(
        pages.len(),
        expected_pages,
        "{}: rasterized page count; files={pages:?}; log={}\n{}",
        pdf.display(),
        log.display(),
        fs::read_to_string(&log).unwrap_or_else(|e| format!("cannot read log: {e}"))
    );
    pages
        .into_iter()
        .enumerate()
        .map(|(index, (number, path))| {
            assert_eq!(
                number,
                index + 1,
                "{}: missing PDF page; image={}; log={}\n{}",
                pdf.display(),
                path.display(),
                log.display(),
                fs::read_to_string(&log).unwrap_or_else(|e| format!("cannot read log: {e}"))
            );
            let image = Image::read(&path);
            assert_eq!(
                [image.width, image.height],
                size,
                "{}: raster dimensions; PDF={}; log={}\n{}",
                path.display(),
                pdf.display(),
                log.display(),
                fs::read_to_string(&log).unwrap_or_else(|e| format!("cannot read log: {e}"))
            );
            image
        })
        .collect()
}

fn libreoffice(bytes: &[u8], destination: &Path, size: [u32; 2], pages: usize) -> Vec<Image> {
    if destination.exists() {
        fs::remove_dir_all(destination)
            .unwrap_or_else(|e| panic!("{}: remove stale LO output: {e}", destination.display()));
    }
    fs::create_dir_all(destination)
        .unwrap_or_else(|e| panic!("{}: create LO directory: {e}", destination.display()));
    let input = destination.join("package.pptx");
    fs::write(&input, bytes).unwrap_or_else(|e| panic!("{}: write LO input: {e}", input.display()));
    let profile = tempfile::Builder::new()
        .prefix("peitho-pptx-lo-")
        .tempdir()
        .unwrap();
    let profile_url = url::Url::from_directory_path(profile.path()).unwrap();
    let log = destination.join("soffice.log");
    util::run_logged(
        Command::new("soffice")
            .arg(format!("-env:UserInstallation={profile_url}"))
            .args(["--headless", "--convert-to", "pdf", "--outdir"])
            .arg(destination)
            .arg(&input),
        &log,
        Duration::from_secs(90),
    );
    let pdf = destination.join("package.pdf");
    let metadata = fs::metadata(&pdf);
    assert!(
        metadata.as_ref().is_ok_and(|m| m.len() > 0),
        "LibreOffice returned success but produced no nonempty PDF: {}; metadata={metadata:?}; input={}; profile={profile_url}; log={}\n{}",
        pdf.display(),
        input.display(),
        log.display(),
        fs::read_to_string(&log).unwrap_or_else(|e| format!("cannot read log: {e}"))
    );
    rasterize(&pdf, destination, size, pages)
}

fn rendered_region_size(region: &Region, size: [i64; 2], render_size: [u32; 2]) -> [f64; 2] {
    [0, 1].map(|axis| {
        region.frame[axis + 2] as f64 * f64::from(render_size[axis]) / size[axis] as f64
    })
}

fn region_is_tiny(
    region: &Region,
    size: [i64; 2],
    render_size: [u32; 2],
    minimum: [u32; 2],
) -> bool {
    rendered_region_size(region, size, render_size)
        .into_iter()
        .zip(minimum)
        .any(|(extent, minimum)| extent < f64::from(minimum))
}

fn excluded_region_failure(expected: usize, actual: usize) -> Option<String> {
    (actual != expected).then(|| {
        format!("excluded tiny region count changed: actual={actual}, committed={expected}; regenerate intentionally")
    })
}

fn frame_window(region: &Region, image: &Image, size: [i64; 2], padding: u32) -> [u32; 4] {
    let scale = [
        f64::from(image.width) / size[0] as f64,
        f64::from(image.height) / size[1] as f64,
    ];
    let [x, y, w, h] = region.frame;
    let clamp = |value: f64, axis: usize| {
        value.clamp(
            0.0,
            f64::from(if axis == 0 { image.width } else { image.height }),
        ) as u32
    };
    let p = f64::from(padding);
    let result = [
        clamp((x as f64 * scale[0]).floor() - p, 0),
        clamp((y as f64 * scale[1]).floor() - p, 1),
        clamp(((x + w) as f64 * scale[0]).ceil() + p, 0),
        clamp(((y + h) as f64 * scale[1]).ceil() + p, 1),
    ];
    assert!(
        result[2] > result[0] && result[3] > result[1],
        "{}: frame={:?} outside page; window={result:?} canvas={size:?}",
        region.key,
        region.frame
    );
    result
}

fn window(region: &Region, image: &Image, geometry: &Geometry, policy: &InkPolicy) -> [u32; 4] {
    let frame = frame_window(region, image, geometry.size, 0);
    let mut bounds = frame_window(region, image, geometry.size, policy.padding_px);
    for other in geometry
        .regions
        .iter()
        .filter(|r| r.page == region.page && r.key != region.key)
    {
        let neighbour = frame_window(other, image, geometry.size, 0);
        // A shared placeholder can be taller than this slide's content. The
        // next shape owns its own pixels, even inside that inherited frame.
        if frame[0].max(neighbour[0]) < frame[2].min(neighbour[2]) {
            if neighbour[1] > frame[1] {
                bounds[3] = bounds[3].min(neighbour[1].saturating_sub(policy.padding_px));
            } else if neighbour[3] <= frame[1] {
                bounds[1] = bounds[1].max(neighbour[3]);
            }
        }
        if frame[1].max(neighbour[1]) < frame[3].min(neighbour[3]) {
            if neighbour[0] > frame[0] {
                bounds[2] = bounds[2].min(neighbour[0].saturating_sub(policy.padding_px));
            } else if neighbour[2] <= frame[0] {
                bounds[0] = bounds[0].max(neighbour[2]);
            }
        }
    }
    assert!(
        bounds[2] > bounds[0] && bounds[3] > bounds[1],
        "{}: overlapping region windows: {bounds:?}",
        region.key
    );
    bounds
}

// Fixed package windows, including tiny regions, claim the same pixels in both
// renderers. Both use the same rendered and original raster backgrounds, the
// same contrast policy, and the same neighbourhood without expanding windows.
fn outside_ink_count(
    image: &Image,
    background: &Image,
    raster_backdrop: Option<&Image>,
    windows: &[[u32; 4]],
    policy: &InkPolicy,
) -> i64 {
    image.same_size(background);
    let mut claimed = vec![false; image.pixels.len()];
    for &[left, top, right, bottom] in windows {
        for y in top..bottom {
            claimed[(y * image.width + left) as usize..(y * image.width + right) as usize]
                .fill(true);
        }
    }
    let mut count = 0;
    for y in 0..image.height {
        for x in 0..image.width {
            if !claimed[(y * image.width + x) as usize]
                && foreground_contrast(image, background, x, y, policy.background_radius_px)
                    > policy.contrast_cutoff
                && raster_backdrop.is_none_or(|raster| {
                    raster_backdrop_contrast(image, raster, x, y, policy.background_radius_px)
                        > policy.contrast_cutoff
                })
            {
                count += 1;
            }
        }
    }
    count
}

// The original package PNG retains colours that LO can soften away when it
// downsamples a backdrop. Compare both renderers with that same source too:
// baked-in labels are background, even if their two rasterizations differ.
// Inspect only the source footprint of the existing pixel neighbourhood.
fn raster_backdrop_contrast(image: &Image, raster: &Image, x: u32, y: u32, radius: u32) -> u8 {
    let left =
        u64::from(x.saturating_sub(radius)) * u64::from(raster.width) / u64::from(image.width);
    let right = (u64::from((x + radius + 1).min(image.width)) * u64::from(raster.width))
        .div_ceil(u64::from(image.width));
    let top =
        u64::from(y.saturating_sub(radius)) * u64::from(raster.height) / u64::from(image.height);
    let bottom = (u64::from((y + radius + 1).min(image.height)) * u64::from(raster.height))
        .div_ceil(u64::from(image.height));
    let mut result = 255;
    for by in top..bottom {
        for bx in left..right {
            result = result.min(contrast(image.at(x, y), raster.at(bx as u32, by as u32)));
        }
    }
    result
}

fn page_measurement(
    actual: &Image,
    reference: &Image,
    background: &Image,
    geometry: &Geometry,
    page: usize,
    policy: &InkPolicy,
) -> PageBaseline {
    actual.same_size(reference);
    let windows = geometry
        .regions
        .iter()
        .filter(|r| r.page == page)
        .map(|r| window(r, reference, geometry, policy))
        .collect::<Vec<_>>();
    let raster = geometry
        .raster_backdrops
        .get(page - 1)
        .and_then(Option::as_ref);
    PageBaseline {
        fidelity_score: page_fidelity_distance(actual, reference),
        outside_ink_delta: outside_ink_count(actual, background, raster, &windows, policy)
            - outside_ink_count(reference, background, raster, &windows, policy),
    }
}

fn failed_page_metrics(measured: &PageBaseline, baseline: &PageBaseline) -> BTreeSet<Metric> {
    let mut failures = BTreeSet::new();
    if !measured.fidelity_score.is_finite()
        || !baseline.fidelity_score.is_finite()
        || (measured.fidelity_score - baseline.fidelity_score).abs() > PAGE_SCORE_TOLERANCE
    {
        failures.insert(Metric::PageScore);
    }
    if measured
        .outside_ink_delta
        .abs_diff(baseline.outside_ink_delta)
        > OUTSIDE_INK_TOLERANCE_PX
    {
        failures.insert(Metric::OutsideInk);
    }
    failures
}

// The same neighbourhood comparison is applied to both renderers. It tolerates
// subpixel resampling of the raster backdrop, without counting its coloured
// edges (e.g. the two-column title underline) as Chrome-only text.
fn foreground_contrast(image: &Image, background: &Image, x: u32, y: u32, radius: u32) -> u8 {
    let mut result = 255;
    for by in y.saturating_sub(radius)..=(y + radius).min(background.height - 1) {
        for bx in x.saturating_sub(radius)..=(x + radius).min(background.width - 1) {
            result = result.min(contrast(image.at(x, y), background.at(bx, by)));
        }
    }
    result
}

// Otsu chooses a contrast split from Chrome, never from the package being
// judged. Table hairlines need the shared contrast floor instead: vector-rule
// coverage changes with raster phase, and must not split between the masks.
fn ink_cutoff(
    reference: &Image,
    background: &Image,
    bounds: [u32; 4],
    policy: &InkPolicy,
    table: bool,
) -> u8 {
    if table {
        return policy.contrast_cutoff;
    }
    let mut histogram = [0_u64; 256];
    for y in bounds[1]..bounds[3] {
        for x in bounds[0]..bounds[2] {
            histogram[usize::from(foreground_contrast(
                reference,
                background,
                x,
                y,
                policy.background_radius_px,
            ))] += 1;
        }
    }
    let total: u64 = histogram.iter().sum();
    let sum: u64 = histogram
        .iter()
        .enumerate()
        .map(|(i, n)| i as u64 * n)
        .sum();
    let (mut weight, mut partial, mut best, mut cutoff) = (0_u64, 0_u64, 0.0, 0);
    for (i, count) in histogram.into_iter().enumerate() {
        weight += count;
        partial += i as u64 * count;
        if weight == 0 || weight == total {
            continue;
        }
        let difference =
            partial as f64 / weight as f64 - (sum - partial) as f64 / (total - weight) as f64;
        let variance = weight as f64 * (total - weight) as f64 * difference * difference;
        if variance > best {
            best = variance;
            cutoff = i as u8;
        }
    }
    cutoff
}

fn text_pixel(
    pixel: [u8; 3],
    background: [u8; 3],
    colours: &[[f64; 4]],
    policy: &InkPolicy,
) -> bool {
    colours.iter().any(|colour| {
        let vector = [0, 1, 2].map(|i| (colour[i] - f64::from(background[i])) * colour[3]);
        let delta = [0, 1, 2].map(|i| f64::from(pixel[i]) - f64::from(background[i]));
        let norm: f64 = vector.iter().map(|v| v * v).sum();
        if norm == 0.0 {
            return false;
        }
        let coverage = (0..3).map(|i| delta[i] * vector[i]).sum::<f64>() / norm;
        coverage >= policy.text_coverage_min
            && coverage <= policy.text_coverage_max
            && (0..3).all(|i| (delta[i] - coverage * vector[i]).abs() <= policy.text_colour_error)
    })
}

// A band is a maximal run of occupied rows, bridging gaps shorter than the
// committed minimum gap. Ignore runs shorter than the committed minimum height.
fn line_bands(rows: &[bool], policy: &InkPolicy) -> usize {
    let mut count = 0;
    let mut start = None;
    let mut last = 0;
    for (y, occupied) in rows.iter().enumerate() {
        if !occupied {
            continue;
        }
        if let Some(first) = start {
            if y - last > policy.min_band_gap_px {
                count += usize::from(last - first + 1 >= policy.min_band_height_px);
                start = Some(y);
            }
        } else {
            start = Some(y);
        }
        last = y;
    }
    if let Some(first) = start {
        count += usize::from(last - first + 1 >= policy.min_band_height_px);
    }
    count
}

#[derive(Debug)]
struct Ink {
    bbox: Option<[u32; 4]>,
    count: u64,
    line_bands: usize,
}

fn ink(
    image: &Image,
    background: &Image,
    bounds: [u32; 4],
    colours: &[[f64; 4]],
    highlights: &[[f64; 4]],
    policy: &InkPolicy,
    cutoff: u8,
) -> Ink {
    image.same_size(background);
    let [left, top, right, bottom] = bounds;
    let mut result = Ink {
        bbox: None,
        count: 0,
        line_bands: 0,
    };
    let mut rows = vec![false; (bottom - top) as usize];
    for y in top..bottom {
        for x in left..right {
            if foreground_contrast(image, background, x, y, policy.background_radius_px) <= cutoff {
                continue;
            }
            let text = text_pixel(image.at(x, y), background.at(x, y), colours, policy);
            result.count += 1;
            let text_or_highlight =
                text || text_pixel(image.at(x, y), background.at(x, y), highlights, policy);
            rows[(y - top) as usize] |= !colours.is_empty() && text_or_highlight;
            if !colours.is_empty() && !text_or_highlight {
                continue;
            }
            let bbox = result.bbox.get_or_insert([x, y, x + 1, y + 1]);
            bbox[0] = bbox[0].min(x);
            bbox[1] = bbox[1].min(y);
            bbox[2] = bbox[2].max(x + 1);
            bbox[3] = bbox[3].max(y + 1);
        }
    }
    result.line_bands = line_bands(&rows, policy);
    result
}

#[derive(Debug)]
struct Scores {
    bbox_px: BboxDelta,
    count_fraction: f64,
}

fn scores(actual: &Ink, reference: &Ink) -> Option<Scores> {
    let (a, r) = (actual.bbox?, reference.bbox?);
    Some(Scores {
        bbox_px: BboxDelta {
            left: i64::from(a[0]) - i64::from(r[0]),
            top: i64::from(a[1]) - i64::from(r[1]),
            right: i64::from(a[2]) - i64::from(r[2]),
            bottom: i64::from(a[3]) - i64::from(r[3]),
        },
        count_fraction: (actual.count as f64 - reference.count as f64) / reference.count as f64,
    })
}

fn measured_baseline(actual: &Ink, reference: &Ink, cutoff: u8) -> Option<RegionLimits> {
    let measured = scores(actual, reference)?;
    Some(RegionLimits {
        ink_cutoff: cutoff,
        bbox_delta_px: measured.bbox_px,
        count_delta_fraction: measured.count_fraction,
        line_bands: actual.line_bands,
        chrome_line_bands: reference.line_bands,
    })
}

fn failed_metrics(actual: &Ink, reference: &Ink, limits: &RegionLimits) -> BTreeSet<Metric> {
    let measured = scores(actual, reference);
    let mut failures = BTreeSet::new();
    if measured.as_ref().is_none_or(|m| {
        m.bbox_px
            .values()
            .into_iter()
            .zip(limits.bbox_delta_px.values())
            .any(|(value, baseline)| value.abs_diff(baseline) > BBOX_TOLERANCE_PX)
    }) {
        failures.insert(Metric::Bbox);
    }
    if measured.as_ref().is_none_or(|m| {
        !m.count_fraction.is_finite()
            || !limits.count_delta_fraction.is_finite()
            || (m.count_fraction - limits.count_delta_fraction).abs() > INK_COUNT_TOLERANCE
    }) {
        failures.insert(Metric::InkCount);
    }
    if actual.line_bands != limits.line_bands || reference.line_bands != limits.chrome_line_bands {
        failures.insert(Metric::LineBands);
    }
    failures
}

fn region_failure(
    region: &Region,
    actual: &Ink,
    reference: &Ink,
    limits: &RegionLimits,
) -> Option<String> {
    let failed = failed_metrics(actual, reference, limits);
    (!failed.is_empty()).then(|| format!("region {}: failed metrics={failed:?}; frame={:?}; actual={actual:?}; Chrome={reference:?}; scores={:?}; limits={limits:?}", region.key, region.frame, scores(actual, reference)))
}

fn policy_failures(thresholds: &Thresholds, waivers: &Waivers) -> Vec<String> {
    waivers.ink_policy.validate();
    waivers.update_caps.validate();
    let mut failures = Vec::new();
    let mut seen = BTreeSet::new();
    for waiver in &waivers.waivers {
        if waivers
            .reasons
            .get(&waiver.reason)
            .is_none_or(|description| description.trim().is_empty())
        {
            failures.push(format!(
                "unknown waiver reason {:?}: {}/{:?}",
                waiver.reason, waiver.row, waiver.target
            ));
        }
        let metrics = waiver.ceilings.metrics();
        if metrics.is_empty() {
            failures.push(format!("empty waiver: {}/{:?}", waiver.row, waiver.target));
        }
        for metric in metrics {
            if !seen.insert((&waiver.row, &waiver.target, metric)) {
                failures.push(format!(
                    "duplicate waiver metric {metric:?}: {}/{:?}",
                    waiver.row, waiver.target
                ));
            }
        }
        if !thresholds
            .rows
            .get(&waiver.row)
            .is_some_and(|r| match &waiver.target {
                WaiverTarget::Region(region) => r.regions.contains_key(region),
                WaiverTarget::Page(page) => *page > 0 && *page <= r.page_baselines.len(),
            })
        {
            failures.push(format!(
                "waiver names a missing region/page: {}/{:?}",
                waiver.row, waiver.target
            ));
        }
    }
    for (row, limits) in &thresholds.rows {
        for (region, baseline) in &limits.regions {
            if let Some(error) = region_policy_failure(row, region, baseline, waivers) {
                failures.push(error);
            }
        }
        for (page, baseline) in limits.page_baselines.iter().enumerate() {
            if let Some(error) = page_policy_failure(row, page + 1, baseline, waivers) {
                failures.push(error);
            }
        }
    }
    failures
}

fn region_policy_failure(
    row: &str,
    region: &str,
    baseline: &RegionLimits,
    waivers: &Waivers,
) -> Option<String> {
    let caps = &waivers.update_caps;
    let mut measurements = EDGES
        .into_iter()
        .zip(baseline.bbox_delta_px.values())
        .map(|(edge, delta)| {
            (
                WaivedMetric::Bbox(edge),
                delta as f64,
                f64::from(caps.bbox_px),
            )
        })
        .collect::<Vec<_>>();
    measurements.extend([
        (
            WaivedMetric::InkCount,
            baseline.count_delta_fraction,
            caps.ink_count_fraction,
        ),
        (
            WaivedMetric::LineBands,
            baseline.line_bands as f64 - baseline.chrome_line_bands as f64,
            0.0,
        ),
    ]);
    measurement_policy_failure(
        row,
        &WaiverTarget::Region(region.into()),
        &measurements,
        waivers,
    )
}

fn page_policy_failure(
    row: &str,
    page: usize,
    baseline: &PageBaseline,
    waivers: &Waivers,
) -> Option<String> {
    if !(0.0..=1.0).contains(&baseline.fidelity_score) {
        return Some(format!(
            "{row}: page {page}: invalid fidelity score {}",
            baseline.fidelity_score
        ));
    }
    let caps = &waivers.update_caps;
    measurement_policy_failure(
        row,
        &WaiverTarget::Page(page),
        &[
            (
                WaivedMetric::OutsideInk,
                baseline.outside_ink_delta as f64,
                f64::from(caps.outside_ink_px),
            ),
            (
                WaivedMetric::PageScore,
                baseline.fidelity_score,
                caps.fidelity_score,
            ),
        ],
        waivers,
    )
}

fn measurement_policy_failure(
    row: &str,
    target: &WaiverTarget,
    measurements: &[(WaivedMetric, f64, f64)],
    waivers: &Waivers,
) -> Option<String> {
    let needed = measurements
        .iter()
        .filter(|(_, delta, cap)| !delta.is_finite() || delta.abs() > *cap)
        .map(|(metric, _, _)| *metric)
        .collect::<BTreeSet<_>>();
    let matching = waivers
        .waivers
        .iter()
        .filter(|w| w.row == row && &w.target == target)
        .collect::<Vec<_>>();
    let waived = matching
        .iter()
        .flat_map(|w| w.ceilings.metrics())
        .collect::<BTreeSet<_>>();
    let mut errors = Vec::new();
    if needed != waived {
        errors.push(format!(
            "caps/waiver mismatch: needed={needed:?}, waived={waived:?}"
        ));
    }
    for waiver in matching {
        for &(metric, delta, _) in measurements {
            if let Some(ceiling) = waiver.ceilings.get(metric).filter(|c| !c.permits(delta)) {
                errors.push(format!(
                    "{metric:?} baseline {delta} exceeds waiver ceiling {} (signed bound)",
                    ceiling.0
                ));
            }
        }
    }
    (!errors.is_empty()).then(|| {
        format!(
            "{row}: {target:?}: {}; measurements={measurements:?}",
            errors.join("; ")
        )
    })
}

fn pixel_difference(actual: &Image, reference: &Image) -> usize {
    if (actual.width, actual.height) != (reference.width, reference.height) {
        return actual.pixels.len().max(reference.pixels.len());
    }
    actual
        .pixels
        .iter()
        .zip(&reference.pixels)
        .filter(|(a, b)| a != b)
        .count()
}

fn expected_goldens(thresholds: &Thresholds) -> BTreeSet<String> {
    thresholds
        .rows
        .iter()
        .flat_map(|(row, limits)| (1..=limits.pages).map(move |page| format!("{row}-{page}.png")))
        .collect()
}

fn golden_set_failures(goldens: &Path, thresholds: &Thresholds, update: bool) -> Vec<String> {
    let expected = expected_goldens(thresholds);
    let mut actual = BTreeSet::new();
    let mut failures = Vec::new();
    if goldens.exists() {
        for entry in fs::read_dir(goldens).unwrap() {
            let entry = entry.unwrap();
            let name = entry
                .file_name()
                .into_string()
                .expect("non-UTF8 golden filename");
            // Only stale PNGs can be removed by an update. Other stray files
            // and directories always fail, including dotfiles.
            if !entry.file_type().unwrap().is_file() || (update && !name.ends_with(".png")) {
                failures.push(format!(
                    "unexpected golden entry: {}",
                    entry.path().display()
                ));
            }
            actual.insert(name);
        }
    }
    if !update && actual != expected {
        failures.push(format!(
            "golden directory must contain exactly the expected set: missing={:?}, stray={:?}",
            expected.difference(&actual).collect::<Vec<_>>(),
            actual.difference(&expected).collect::<Vec<_>>()
        ));
    }
    failures
}

fn remove_stale_goldens(goldens: &Path, thresholds: &Thresholds) {
    let expected = expected_goldens(thresholds);
    for entry in fs::read_dir(goldens).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name().into_string().unwrap();
        if entry.file_type().unwrap().is_file()
            && name.ends_with(".png")
            && !expected.contains(&name)
        {
            fs::remove_file(entry.path()).unwrap();
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn compare_row(
    context: &str,
    canonical: &str,
    geometry: &Geometry,
    actual: &[Image],
    reference: &[Image],
    repeat: &[Image],
    background: &[Image],
    limits: &mut RowLimits,
    waivers: &Waivers,
    minimum: [u32; 2],
    update: bool,
    goldens: &Path,
    artifacts: &Path,
    pending: &mut BTreeMap<String, Image>,
    failures: &mut Vec<String>,
    log: &mut String,
) {
    let policy = &waivers.ink_policy;
    let pages = geometry.pages.len();
    assert_eq!(actual.len(), pages);
    assert_eq!(reference.len(), pages);
    assert_eq!(background.len(), pages);
    if update {
        assert_eq!(repeat.len(), pages);
        limits.pages = pages;
    }
    assert_eq!(limits.pages, pages, "{context}: page count changed");
    let size = [reference[0].width, reference[0].height];
    let (excluded, regions): (Vec<_>, Vec<_>) = geometry
        .regions
        .iter()
        .partition(|r| region_is_tiny(r, geometry.size, size, minimum));
    if update {
        limits.excluded_regions = excluded.len();
    }
    if let Some(error) = excluded_region_failure(limits.excluded_regions, excluded.len()) {
        failures.push(format!("{context}: {error}"));
    }
    let mut keys = BTreeSet::new();
    for region in regions {
        keys.insert(region.key.clone());
        let page = region.page - 1;
        let bounds = window(region, &reference[page], geometry, policy);
        let cutoff = limits
            .regions
            .get(&region.key)
            .map(|r| r.ink_cutoff)
            .unwrap_or_else(|| {
                ink_cutoff(
                    &reference[page],
                    &background[page],
                    bounds,
                    policy,
                    region.table,
                )
            });
        let r = ink(
            &reference[page],
            &background[page],
            bounds,
            &region.text_colours,
            &region.highlight_colours,
            policy,
            cutoff,
        );
        let a = ink(
            &actual[page],
            &background[page],
            bounds,
            &region.text_colours,
            &region.highlight_colours,
            policy,
            cutoff,
        );
        if update {
            let Some(observed) = measured_baseline(&a, &r, cutoff) else {
                failures.push(format!(
                    "{context}: {}: missing region ink: {a:?}; Chrome={r:?}",
                    region.key
                ));
                continue;
            };
            if let Some(error) = region_policy_failure(canonical, &region.key, &observed, waivers) {
                failures.push(error);
            }
            limits.regions.entry(region.key.clone()).or_insert(observed);
        }
        let baseline = limits
            .regions
            .get(&region.key)
            .unwrap_or_else(|| panic!("{context}: missing baseline for {}", region.key));
        if update {
            let b = ink(
                &repeat[page],
                &background[page],
                bounds,
                &region.text_colours,
                &region.highlight_colours,
                policy,
                cutoff,
            );
            if let Some(error) = region_failure(region, &b, &r, baseline) {
                failures.push(format!("{context} repeat: {error}"));
            }
        }
        log.push_str(&format!("{context}: {} window={bounds:?}; actual={a:?}; Chrome={r:?}; scores={:?}; baseline={baseline:?}\n", region.key, scores(&a, &r)));
        if let Some(error) = region_failure(region, &a, &r, baseline) {
            failures.push(format!("{context}: {error}"));
        }
    }
    assert_eq!(
        limits.regions.keys().cloned().collect::<BTreeSet<_>>(),
        keys,
        "{context}: region coverage changed"
    );
    for page in 0..pages {
        let name = format!("{canonical}-{}.png", page + 1);
        let measured = page_measurement(
            &actual[page],
            &reference[page],
            &background[page],
            geometry,
            page + 1,
            policy,
        );
        if update {
            if let Some(error) = page_policy_failure(canonical, page + 1, &measured, waivers) {
                failures.push(error);
            }
        }
        if update && limits.page_baselines.len() == page {
            limits.page_baselines.push(PageBaseline {
                fidelity_score: measured.fidelity_score,
                outside_ink_delta: measured.outside_ink_delta,
            });
        }
        let baseline = &limits.page_baselines[page];
        write_diff(
            &actual[page],
            &reference[page],
            &artifacts.join(format!("{context}-{}-fidelity-diff.png", page + 1)),
        );
        let golden = if update {
            let repeated = page_measurement(
                &repeat[page],
                &reference[page],
                &background[page],
                geometry,
                page + 1,
                policy,
            );
            let failed = failed_page_metrics(&repeated, baseline);
            if !failed.is_empty() {
                failures.push(format!("{context} repeat page {}: failed metrics={failed:?}; measured={repeated:?}; baseline={baseline:?}", page + 1));
            }
            pending
                .entry(name.clone())
                .or_insert_with(|| actual[page].clone());
            repeat[page].clone()
        } else {
            Image::read(&goldens.join(&name))
        };
        let different = pixel_difference(&actual[page], &golden);
        if different != 0 {
            write_diff(
                &actual[page],
                &golden,
                &artifacts.join(format!("{context}-{}-regression-diff.png", page + 1)),
            );
            failures.push(format!(
                "{context} page {}: exact-pixel {} failed: {different} differing pixels",
                page + 1,
                if update {
                    "repeatability"
                } else {
                    "regression"
                }
            ));
        }
        log.push_str(&format!(
            "{context} page {}: differing_pixels={different}; measured={measured:?}; baseline={baseline:?}\n",
            page + 1,
        ));
        let failed = failed_page_metrics(&measured, baseline);
        if !failed.is_empty() {
            failures.push(format!("{context} page {}: failed metrics={failed:?}; measured={measured:?}; baseline={baseline:?}", page + 1));
        }
    }
    assert_eq!(
        limits.page_baselines.len(),
        pages,
        "{context}: page baseline coverage changed"
    );
}

fn renderer_identity(root: &Path) -> String {
    let fixture = root.join("crates/peitho/tests/fixtures/pptx");
    let config = fs::read_to_string(fixture.join("render-image.txt")).unwrap();
    let setting = |name: &str| {
        config
            .lines()
            .find_map(|line| line.strip_prefix(&format!("{name}=")))
            .unwrap()
    };
    let base = setting("RENDER_BASE");
    let snapshot = setting("DEBIAN_SNAPSHOT");
    assert!(
        !base.contains("REPLACE_ME") && !snapshot.contains("REPLACE_ME"),
        "unfilled pinned-renderer placeholders: {base}, {snapshot}; fill render-image.txt first"
    );
    let mut digest = Sha256::new();
    for name in ["render-image.txt", "Dockerfile", "entrypoint.sh"] {
        digest.update(fs::read(fixture.join(name)).unwrap());
    }
    let mut fonts: Vec<_> = fs::read_dir(root.join("crates/peitho-core/assets/fonts"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "woff2"))
        .collect();
    fonts.sort();
    assert!(!fonts.is_empty(), "renderer identity must include fonts");
    for font in fonts {
        digest.update(fs::read(font).unwrap());
    }
    let recipe: String = digest
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    format!("{base};debian-snapshot={snapshot};recipe-sha256={recipe};platform=linux/amd64")
}

fn require_baseline(thresholds: &Thresholds, renderer: &str) {
    assert!(thresholds.renderer.is_some() && !thresholds.rows.is_empty(),
        "no golden; run UPDATE_GOLDEN=1 scripts/pptx-e2e.sh cargo test -p peitho --test export_pptx pptx_visual_fidelity_and_regression -- --ignored --exact --test-threads=1");
    assert_eq!(thresholds.renderer.as_deref(), Some(renderer), "golden renderer differs from the committed renderer recipe; regenerate intentionally with UPDATE_GOLDEN=1");
}

pub(super) fn run() {
    let renderer = std::env::var_os("PEITHO_PPTX_RENDER_IMAGE").expect(
        "pptx_visual_fidelity_and_regression requires scripts/pptx-e2e.sh; for host runs use --skip pptx_visual_fidelity_and_regression"
    );
    let ci = std::env::var_os("CI").is_some();
    let update = std::env::var_os("UPDATE_GOLDEN");
    assert!(
        !(ci && update.is_some()),
        "UPDATE_GOLDEN is forbidden when CI is set"
    );
    let update = update
        .map(|value| {
            assert_eq!(value, "1", "expected UPDATE_GOLDEN=1");
            true
        })
        .unwrap_or(false);
    let root = util::workspace_root();
    let expected_renderer = renderer_identity(&root);
    assert_eq!(
        renderer.to_str(),
        Some(expected_renderer.as_str()),
        "not running the committed pinned renderer"
    );
    let fixture = root.join("crates/peitho/tests/fixtures/pptx");
    let thresholds_path = fixture.join("visual-thresholds.json");
    let mut thresholds: Thresholds = serde_json::from_slice(
        &fs::read(&thresholds_path)
            .unwrap_or_else(|e| panic!("{}: read thresholds: {e}", thresholds_path.display())),
    )
    .unwrap_or_else(|e| panic!("{}: parse thresholds: {e}", thresholds_path.display()));
    assert_eq!(thresholds.schema, 4, "unknown threshold schema");
    assert!(
        thresholds.width_px >= 32,
        "render width must cover the perceptual grid: {}",
        thresholds.width_px
    );
    assert!(
        thresholds.min_region_size_px.iter().all(|n| *n > 0),
        "minimum region dimensions must be positive: {:?}",
        thresholds.min_region_size_px
    );
    let waivers: Waivers =
        serde_json::from_slice(&fs::read(fixture.join("visual-waivers.json")).unwrap()).unwrap();
    waivers.ink_policy.validate();
    waivers.update_caps.validate();
    let artifacts = std::env::var_os("PPTX_ARTIFACT_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join(".screenshots/pptx"));
    fs::create_dir_all(&artifacts).unwrap();
    let artifacts = artifacts.canonicalize().unwrap();
    std::env::set_var("PPTX_ARTIFACT_DIR", &artifacts);
    let chrome = util::test_chrome_path().expect("Chromium is required inside the pinned renderer");
    for (name, program, argument) in [
        ("soffice", Path::new("soffice"), "--version"),
        ("pdftoppm", Path::new("pdftoppm"), "-v"),
        ("chromium", chrome.as_path(), "--version"),
    ] {
        util::run_logged(
            Command::new(program).arg(argument),
            &artifacts.join(format!("{name}-version.log")),
            Duration::from_secs(20),
        );
    }
    if !update {
        require_baseline(&thresholds, &expected_renderer);
    } else {
        thresholds.renderer = Some(expected_renderer);
        thresholds.rows.clear();
    }
    let goldens = root.join("crates/peitho/tests/goldens/pptx");
    let mut pending_goldens = BTreeMap::new();
    let mut failures = Vec::new();
    let mut log = String::new();
    let mut canonical_rows = BTreeSet::new();
    let mut emitted_pages = 0;
    let mut controls = None;
    for &(name, source) in MATRIX_ROWS {
        let deck = matrix_deck(source);
        let manifest = build_matrix_manifest(deck.path());
        let has_steps = manifest.slides().iter().any(|s| s.reveal_steps() != 0);
        let mut final_bytes = Vec::new();
        let mut shared_renders: Option<(Vec<Image>, Vec<Image>, Vec<Image>)> = None;
        for mode in ["final", "steps"] {
            let context = format!("{name}-{mode}");
            let canonical = format!("{name}-{}", if has_steps { mode } else { "final" });
            canonical_rows.insert(canonical.clone());
            eprintln!("PPTX visual: {context}; goldens={canonical}");
            let markdown = fs::read_to_string(deck.path().join("deck.md")).unwrap();
            fs::write(
                deck.path().join("deck.md"),
                with_frontmatter_setting(&markdown, "public_reveal", mode),
            )
            .unwrap();
            let (bytes, _) = export_matrix(deck.path(), &chrome, &context, "pptx");
            package::assert_package_valid_with(&bytes, &package::schema_root())
                .unwrap_or_else(|e| panic!("{context}: {e}"));
            if mode == "final" {
                final_bytes = bytes.clone();
            }
            if mode == "steps" && !has_steps {
                assert!(
                    final_bytes == bytes,
                    "{context}: no-reveal modes differ\n{}",
                    package_differences(&final_bytes, &bytes)
                );
            }
            export_matrix(deck.path(), &chrome, &context, "pdf");
            let geometry = geometry(&bytes);
            let pages = matrix_pages(&manifest, mode).len();
            assert_eq!(
                geometry.pages.len(),
                pages,
                "{context}: package/manifest page count"
            );
            let height = (thresholds.width_px as f64 * geometry.size[1] as f64
                / geometry.size[0] as f64)
                .round() as u32;
            assert!(
                height >= 18,
                "{context}: height={height} too small for the perceptual grid"
            );
            let size = [thresholds.width_px, height];
            let reference = rasterize(
                &deck.path().join("matrix.pdf"),
                &artifacts.join(format!("{context}-reference")),
                size,
                pages,
            );
            let (actual, repeat, background) = if mode == "steps" && !has_steps {
                shared_renders.clone().unwrap()
            } else {
                let actual = libreoffice(
                    &bytes,
                    &artifacts.join(format!("{context}-actual")),
                    size,
                    pages,
                );
                let repeat = if update {
                    libreoffice(
                        &bytes,
                        &artifacts.join(format!("{context}-repeat")),
                        size,
                        pages,
                    )
                } else {
                    vec![]
                };
                let background = libreoffice(
                    &background_only(&bytes, &geometry.pages),
                    &artifacts.join(format!("{context}-background")),
                    size,
                    pages,
                );
                if !has_steps {
                    shared_renders = Some((actual.clone(), repeat.clone(), background.clone()));
                }
                (actual, repeat, background)
            };
            emitted_pages += pages;
            if update {
                thresholds.rows.entry(canonical.clone()).or_default();
            }
            let limits = thresholds.rows.get_mut(&canonical).unwrap_or_else(|| {
                panic!("{context}: missing row {canonical}; run UPDATE_GOLDEN=1")
            });
            compare_row(
                &context,
                &canonical,
                &geometry,
                &actual,
                &reference,
                &repeat,
                &background,
                limits,
                &waivers,
                thresholds.min_region_size_px,
                update,
                &goldens,
                &artifacts,
                &mut pending_goldens,
                &mut failures,
                &mut log,
            );
            fs::write(artifacts.join("measurements.log"), &log).unwrap();
            if name == "mixed" && mode == "final" {
                controls = Some((bytes, geometry, reference, background));
            }
        }
    }
    assert_eq!(
        thresholds.rows.keys().cloned().collect::<BTreeSet<_>>(),
        canonical_rows,
        "unexpected committed threshold rows"
    );
    // Controls use the same signed baselines and fixed tolerances as fidelity.
    let (bytes, geometry, reference, background) =
        controls.expect("missing mixed fixture controls");
    negative_controls(
        &bytes,
        &geometry,
        &reference,
        &background,
        &thresholds.rows["mixed-final"],
        &waivers.ink_policy,
        &artifacts,
        &mut failures,
        &mut log,
    );
    fs::write(artifacts.join("measurements.log"), &log).unwrap();
    failures.extend(policy_failures(&thresholds, &waivers));
    failures.extend(golden_set_failures(&goldens, &thresholds, update));
    failures.sort();
    failures.dedup();
    fs::write(artifacts.join("failures.log"), failures.join("\n")).unwrap();
    assert!(
        failures.is_empty(),
        "PPTX visual: {} failures; artifacts={}\n{}\nNo goldens/thresholds were updated.",
        failures.len(),
        artifacts.display(),
        failures.join("\n")
    );
    let golden_count: usize = thresholds.rows.values().map(|r| r.pages).sum();
    if update {
        fs::create_dir_all(&goldens).unwrap();
        remove_stale_goldens(&goldens, &thresholds);
        for (name, image) in pending_goldens {
            image.write(&goldens.join(name));
        }
        let mut json = serde_json::to_string_pretty(&thresholds).unwrap();
        json.push('\n');
        fs::write(thresholds_path, json).unwrap();
    }
    eprintln!("PPTX visual: {emitted_pages} emitted pages across both modes, {golden_count} unique goldens; four negative controls rejected their named regions; update={update}");
}

fn shape_with_id<'a, 'input>(doc: &'a Document<'input>, id: &str) -> Node<'a, 'input> {
    doc.descendants()
        .find(|n| {
            n.has_tag_name("sp")
                && n.descendants()
                    .any(|c| c.has_tag_name("cNvPr") && c.attribute("id") == Some(id))
        })
        .unwrap()
}

fn replace_frame(xml: &str, shape: Node<'_, '_>, frame: [i64; 4]) -> String {
    let properties = shape.children().find(|n| n.has_tag_name("spPr")).unwrap();
    let [x, y, w, h] = frame;
    let mut replacement = format!(
        "<p:spPr><a:xfrm><a:off x=\"{x}\" y=\"{y}\"/><a:ext cx=\"{w}\" cy=\"{h}\"/></a:xfrm>"
    );
    for child in properties
        .children()
        .filter(Node::is_element)
        .filter(|n| !n.has_tag_name("xfrm"))
    {
        replacement.push_str(&xml[child.range()]);
    }
    replacement.push_str("</p:spPr>");
    let mut result = xml.to_owned();
    result.replace_range(properties.range(), &replacement);
    result
}

#[allow(clippy::too_many_arguments)]
fn negative_controls(
    bytes: &[u8],
    geometry: &Geometry,
    reference: &[Image],
    background: &[Image],
    limits: &RowLimits,
    policy: &InkPolicy,
    artifacts: &Path,
    failures: &mut Vec<String>,
    log: &mut String,
) {
    let parts = package_xml(bytes);
    let title = geometry
        .regions
        .iter()
        .find(|r| {
            r.page == 1 && {
                let doc = Document::parse(&parts[&r.part]).unwrap();
                doc.descendants()
                    .find(|n| n.has_tag_name("cNvPr") && n.attribute("id") == Some(&r.shape_id))
                    .is_some_and(|n| n.attribute("name") == Some("title"))
            }
        })
        .expect("mixed fixture must have a native first-page title");
    let multirun = geometry
        .regions
        .iter()
        .find(|r| {
            if r.page != 1 || limits.regions.get(&r.key).is_none_or(|b| b.line_bands != 1) {
                return false;
            }
            let doc = Document::parse(&parts[&r.part]).unwrap();
            let shape = shape_with_id(&doc, &r.shape_id);
            multi_run_paragraph(shape).is_some()
                && shape
                    .descendants()
                    .filter(|n| {
                        n.has_tag_name("p")
                            && n.descendants().any(|t| {
                                t.has_tag_name("t") && t.text().is_some_and(|s| !s.is_empty())
                            })
                    })
                    .count()
                    == 1
        })
        .expect("mixed fixture must have a tight single-line, multi-run text frame");
    // The code frame is one line tall with unclaimed space below it. This avoids
    // the table window immediately below the multi-run paragraph.
    let tight = geometry
        .regions
        .iter()
        .find(|r| {
            r.page == 1
                && r.key.ends_with("(code)")
                && limits
                    .regions
                    .get(&r.key)
                    .is_some_and(|b| b.line_bands == 1)
        })
        .expect("mixed fixture must have a tight single-line code frame");
    let multiline = geometry
        .regions
        .iter()
        .find(|r| {
            r.page == 1 && {
                let doc = Document::parse(&parts[&r.part]).unwrap();
                doc.descendants()
                    .filter(|n| n.has_tag_name("sp"))
                    .find(|n| {
                        n.descendants().any(|c| {
                            c.has_tag_name("cNvPr") && c.attribute("id") == Some(&r.shape_id)
                        })
                    })
                    .is_some_and(|shape| {
                        shape
                            .descendants()
                            .filter(|n| {
                                n.has_tag_name("p")
                                    && n.descendants().any(|t| {
                                        t.has_tag_name("t")
                                            && t.text().is_some_and(|s| !s.is_empty())
                                    })
                            })
                            .count()
                            >= 3
                    })
            }
        })
        .expect("mixed fixture must have a native body with at least three paragraphs");
    for mutation in ["blank-run", "drop-line", "shift-shape", "rewrap"] {
        let target = match mutation {
            "drop-line" => multiline,
            "shift-shape" => title,
            "blank-run" => multirun,
            "rewrap" => tight,
            _ => unreachable!(),
        };
        let baseline = limits.regions.get(&target.key).unwrap_or_else(|| {
            panic!("negative {mutation}: target region {} has no baseline (excluded or missing); artifacts={}", target.key, artifacts.display())
        });
        let page = target.page - 1;
        let bounds = window(target, &reference[page], geometry, policy);
        let r = ink(
            &reference[page],
            &background[page],
            bounds,
            &target.text_colours,
            &target.highlight_colours,
            policy,
            baseline.ink_cutoff,
        );
        if mutation == "drop-line" {
            assert!(
                baseline.line_bands >= 3 && r.line_bands >= 3,
                "drop-line target must have at least three text line bands"
            );
        }
        let mutated = package::change_xml(bytes, &target.part, |xml| {
            let doc = Document::parse(xml).unwrap();
            let shape = shape_with_id(&doc, &target.shape_id);
            let mut result = xml.to_owned();
            match mutation {
                "blank-run" => {
                    result = blank_one_run(xml, shape);
                }
                "drop-line" => {
                    let paragraph = interior_paragraph(shape);
                    result.replace_range(paragraph.range(), "");
                }
                "shift-shape" => {
                    let mut frame = target.frame;
                    let width = i64::from(reference[page].width);
                    frame[0] += (3 * geometry.size[0] + width / 2) / width;
                    result = replace_frame(xml, shape, frame);
                }
                "rewrap" => {
                    let bbox = r.bbox.expect("control reference frame must contain ink");
                    let frame_bounds = frame_window(target, &reference[page], geometry.size, 0);
                    assert!(
                        frame_bounds[3] - frame_bounds[1] <= 2 * (bbox[3] - bbox[1]),
                        "rewrap requires a tight-height text frame"
                    );
                    let mut frame = target.frame;
                    frame[2] = ((i64::from(bbox[2] - bbox[0]) * geometry.size[0])
                        / (2 * i64::from(reference[page].width)))
                    .max(1);
                    result = replace_frame(xml, shape, frame);
                }
                _ => unreachable!(),
            }
            assert_ne!(result, xml, "{mutation}: package mutation did nothing");
            result
        });
        package::assert_package_valid_with(&mutated, &package::schema_root())
            .unwrap_or_else(|error| panic!("negative {mutation}: invalid mutation: {error}"));
        // The original windows are intentional: shifted/narrowed geometry must
        // not move the assertion away from where Chrome put the original text.
        let label = artifacts.join(format!("negative-{mutation}"));
        let rendered = libreoffice(
            &mutated,
            &label,
            [reference[page].width, reference[page].height],
            geometry.pages.len(),
        );
        let a = ink(
            &rendered[page],
            &background[page],
            bounds,
            &target.text_colours,
            &target.highlight_colours,
            policy,
            baseline.ink_cutoff,
        );
        let measured = scores(&a, &r);
        let failure = region_failure(target, &a, &r, baseline);
        let measured_page = page_measurement(
            &rendered[page],
            &reference[page],
            &background[page],
            geometry,
            target.page,
            policy,
        );
        let mut failed = failed_metrics(&a, &r, baseline);
        failed.extend(failed_page_metrics(
            &measured_page,
            &limits.page_baselines[page],
        ));
        write_diff(
            &rendered[page],
            &reference[page],
            &label.join("fidelity-diff.png"),
        );
        reference[page].write(&label.join("reference.png"));
        log.push_str(&format!("negative {mutation}, target={}: scores={measured:?}; actual bbox={:?} ink={}; Chrome bbox={:?} ink={}; baseline={baseline:?}; page={measured_page:?}; failed={failed:?}; result={failure:?}; artifacts={}\n", target.key, a.bbox, a.count, r.bbox, r.count, label.display()));
        if !control_rejected(mutation, measured.as_ref(), &failed) {
            failures.push(format!("negative {mutation} did NOT fail its required metric with nonempty ink: scores={measured:?}; failed={failed:?}; target={}; baseline={baseline:?}; artifacts={}", target.key, label.display()));
        }
        fs::write(artifacts.join("measurements.log"), &*log).unwrap();
    }
}

fn multi_run_paragraph<'a, 'input>(shape: Node<'a, 'input>) -> Option<Node<'a, 'input>> {
    shape.descendants().find(|n| {
        n.has_tag_name("p")
            && n.children()
                .filter(|r| {
                    r.has_tag_name("r")
                        && r.descendants().any(|t| {
                            t.has_tag_name("t") && t.text().is_some_and(|s| !s.trim().is_empty())
                        })
                })
                .count()
                >= 2
    })
}

fn blank_one_run(xml: &str, shape: Node<'_, '_>) -> String {
    let paragraph = multi_run_paragraph(shape).expect("blank-run requires a multi-run paragraph");
    let text = paragraph
        .children()
        .filter(|n| n.has_tag_name("r"))
        .filter_map(|r| {
            r.descendants()
                .find(|n| n.has_tag_name("t") && n.text().is_some_and(|s| !s.trim().is_empty()))
        })
        .max_by_key(|n| n.text().unwrap().chars().count())
        .unwrap();
    let mut result = xml.to_owned();
    result.replace_range(text.first_child().unwrap().range(), "");
    result
}

fn interior_paragraph<'a, 'input>(shape: Node<'a, 'input>) -> Node<'a, 'input> {
    let paragraphs: Vec<_> = shape
        .descendants()
        .filter(|n| {
            n.has_tag_name("p")
                && n.descendants()
                    .any(|t| t.has_tag_name("t") && t.text().is_some_and(|s| !s.is_empty()))
        })
        .collect();
    assert!(
        paragraphs.len() >= 3,
        "drop-line requires at least three nonempty paragraphs"
    );
    let index = paragraphs.len() / 2;
    assert!(
        index > 0 && index < paragraphs.len() - 1,
        "drop-line must remove an interior paragraph"
    );
    paragraphs[index]
}

fn control_rejected(mutation: &str, measured: Option<&Scores>, failed: &BTreeSet<Metric>) -> bool {
    if measured.is_none() {
        return false;
    }
    match mutation {
        "drop-line" => failed.contains(&Metric::LineBands),
        "shift-shape" => failed.contains(&Metric::Bbox),
        "blank-run" => failed.contains(&Metric::InkCount),
        "rewrap" => failed.contains(&Metric::OutsideInk),
        other => panic!("unknown control {other}"),
    }
}

#[test]
#[should_panic(expected = "no golden; run UPDATE_GOLDEN=1")]
fn unmeasured_thresholds_fail_loudly() {
    let mut thresholds = fixture_thresholds();
    thresholds.renderer = None;
    thresholds.rows.clear();
    require_baseline(&thresholds, "renderer");
}

fn fixture_waivers() -> Waivers {
    serde_json::from_str(include_str!("../fixtures/pptx/visual-waivers.json")).unwrap()
}

fn fixture_thresholds() -> Thresholds {
    serde_json::from_str(include_str!("../fixtures/pptx/visual-thresholds.json")).unwrap()
}

#[test]
fn committed_baselines_obey_waiver_edges_and_ceilings() {
    let thresholds = fixture_thresholds();
    let waivers = fixture_waivers();
    let failures = policy_failures(&thresholds, &waivers);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    for (row, limits) in &thresholds.rows {
        assert_eq!(
            limits.pages,
            limits.page_baselines.len(),
            "{row}: page baseline coverage"
        );
        assert!(
            limits
                .page_baselines
                .iter()
                .all(|p| p.fidelity_score.is_finite()),
            "{row}: nonfinite page baseline"
        );
    }
}

#[test]
fn committed_waivers_reject_reversed_bbox_and_ink_count_differences() {
    let mut thresholds = fixture_thresholds();
    let waivers = fixture_waivers();
    thresholds
        .rows
        .get_mut("code-emphasis-final")
        .unwrap()
        .regions
        .get_mut("page-1/shape-5(body)")
        .unwrap()
        .bbox_delta_px
        .right = 52;
    thresholds
        .rows
        .get_mut("code-emphasis-steps")
        .unwrap()
        .regions
        .get_mut("page-18/shape-4(code)")
        .unwrap()
        .count_delta_fraction = -1.0;
    let failures = policy_failures(&thresholds, &waivers);
    for expected in [
        "Bbox(Right) baseline 52 exceeds waiver ceiling -52",
        "InkCount baseline -1 exceeds waiver ceiling 1.7",
    ] {
        assert!(
            failures.iter().any(|f| f.contains(expected)),
            "{failures:?}"
        );
    }
}

#[test]
fn page_update_caps_require_directional_waivers_for_the_named_row_and_page() {
    let mut waivers = Waivers {
        waivers: vec![],
        ..fixture_waivers()
    };
    let mut baseline = PageBaseline {
        fidelity_score: 0.005,
        outside_ink_delta: 3,
    };
    for delta in [-3, 0, 3] {
        baseline.outside_ink_delta = delta;
        assert!(page_policy_failure("row", 1, &baseline, &waivers).is_none());
    }
    for delta in [-4, 4] {
        baseline.outside_ink_delta = delta;
        let error = page_policy_failure("row", 1, &baseline, &waivers).unwrap();
        assert!(error.contains("needed={OutsideInk}"), "{error}");
    }
    waivers.waivers.push(Waiver {
        row: "row".into(),
        target: WaiverTarget::Page(1),
        reason: "libreoffice-opaque-highlight".into(),
        ceilings: WaiverCeilings {
            outside_ink_px: Some(SignedCeiling(-5.0)),
            ..Default::default()
        },
    });
    baseline.outside_ink_delta = -4;
    assert!(page_policy_failure("row", 1, &baseline, &waivers).is_none());
    assert!(page_policy_failure("row", 2, &baseline, &waivers).is_some());
    assert!(page_policy_failure("other-row", 1, &baseline, &waivers).is_some());
    for delta in [-6, 4] {
        baseline.outside_ink_delta = delta;
        let error = page_policy_failure("row", 1, &baseline, &waivers).unwrap();
        assert!(error.contains("exceeds waiver ceiling -5"), "{error}");
    }
    baseline.outside_ink_delta = 3;
    assert!(page_policy_failure("row", 1, &baseline, &waivers)
        .unwrap()
        .contains("caps/waiver mismatch"));
    waivers.waivers.clear();
    baseline.outside_ink_delta = 0;
    baseline.fidelity_score = waivers.update_caps.fidelity_score;
    assert!(page_policy_failure("row", 1, &baseline, &waivers).is_none());
    baseline.fidelity_score += 0.001;
    assert!(page_policy_failure("row", 1, &baseline, &waivers)
        .unwrap()
        .contains("needed={PageScore}"));
    waivers.waivers.push(Waiver {
        row: "row".into(),
        target: WaiverTarget::Page(1),
        reason: "libreoffice-opaque-highlight".into(),
        ceilings: WaiverCeilings {
            fidelity_score: Some(SignedCeiling(0.022)),
            ..Default::default()
        },
    });
    assert!(page_policy_failure("row", 1, &baseline, &waivers).is_none());
    waivers.waivers[0].ceilings.fidelity_score = Some(SignedCeiling(-0.022));
    assert!(page_policy_failure("row", 1, &baseline, &waivers)
        .unwrap()
        .contains("waiver ceiling"));
    waivers.waivers[0].ceilings.fidelity_score = Some(SignedCeiling(0.022));
    for score in [0.023, -0.021, f64::NAN, f64::INFINITY] {
        baseline.fidelity_score = score;
        assert!(page_policy_failure("row", 1, &baseline, &waivers).is_some());
    }
    let mut thresholds = fixture_thresholds();
    thresholds.rows.clear();
    thresholds.rows.insert(
        "row".into(),
        RowLimits {
            pages: 1,
            page_baselines: vec![PageBaseline {
                fidelity_score: 0.021,
                outside_ink_delta: 0,
            }],
            ..Default::default()
        },
    );
    assert!(policy_failures(&thresholds, &waivers).is_empty());
    waivers.waivers.push(Waiver {
        row: "row".into(),
        target: WaiverTarget::Page(1),
        reason: "libreoffice-opaque-highlight".into(),
        ceilings: WaiverCeilings {
            fidelity_score: Some(SignedCeiling(0.022)),
            ..Default::default()
        },
    });
    assert!(policy_failures(&thresholds, &waivers)
        .iter()
        .any(|f| f.contains("duplicate waiver metric PageScore")));
    waivers.waivers.pop();
    for page in [0, 2] {
        waivers.waivers[0].target = WaiverTarget::Page(page);
        assert!(policy_failures(&thresholds, &waivers)
            .iter()
            .any(|f| f.contains("missing region/page")));
    }
}

#[test]
fn update_rejects_outside_ink_without_a_waiver_before_publishing() {
    let waivers = Waivers {
        waivers: vec![],
        ..fixture_waivers()
    };
    let background = synthetic_canvas();
    let mut spilled = background.clone();
    paint(&mut spilled, [4, 4, 8, 5], [0, 0, 0, 255]);
    let geometry = Geometry {
        size: [64, 36],
        pages: vec!["slide".into()],
        regions: vec![],
        raster_backdrops: vec![],
    };
    for (actual, reference) in [(&spilled, &background), (&background, &spilled)] {
        let dir = tempfile::tempdir().unwrap();
        let goldens = dir.path().join("goldens");
        let mut failures = Vec::new();
        compare_row(
            "row",
            "row",
            &geometry,
            std::slice::from_ref(actual),
            std::slice::from_ref(reference),
            std::slice::from_ref(actual),
            std::slice::from_ref(&background),
            &mut RowLimits::default(),
            &waivers,
            [4, 4],
            true,
            &goldens,
            dir.path(),
            &mut BTreeMap::new(),
            &mut failures,
            &mut String::new(),
        );
        assert!(
            failures.iter().any(|f| f.contains("needed={OutsideInk}")),
            "{failures:?}"
        );
        assert!(!goldens.exists());
    }
}

#[test]
fn tiny_region_exclusion_uses_unrounded_render_size_and_checks_exact_count() {
    let thresholds = fixture_thresholds();
    let mut region = Region {
        key: "page-1/shape-3(Picture 3)".into(),
        part: "ppt/slides/slide1.xml".into(),
        shape_id: "3".into(),
        page: 1,
        frame: [6110288, 3947815, 9525, 9525],
        text_colours: vec![],
        highlight_colours: vec![],
        table: false,
    };
    let size = [12192000, 6858000];
    let render_size = [thresholds.width_px, thresholds.width_px * 9 / 16];
    let minimum = thresholds.min_region_size_px;
    assert_eq!(rendered_region_size(&region, size, render_size), [0.5, 0.5]);
    assert!(region_is_tiny(&region, size, render_size, minimum));

    // The boundary is inclusive; padding/floor/ceil must not promote a tiny
    // frame into a measurable region. Either dimension may be too small.
    region.frame[2] = size[0] * i64::from(minimum[0]) / i64::from(render_size[0]);
    region.frame[3] = size[1] * i64::from(minimum[1]) / i64::from(render_size[1]);
    assert!(!region_is_tiny(&region, size, render_size, minimum));
    region.frame[2] -= 1;
    assert!(region_is_tiny(&region, size, render_size, minimum));
    region.frame[2] += 1;
    region.frame[3] -= 1;
    assert!(region_is_tiny(&region, size, render_size, minimum));
    assert!(excluded_region_failure(1, 1).is_none());
    let failure = excluded_region_failure(1, 6).unwrap();
    assert!(failure.contains("actual=6"), "{failure}");
    assert!(failure.contains("committed=1"), "{failure}");
    assert!(excluded_region_failure(1, 0).is_some());
}

#[cfg(unix)]
#[test]
fn tool_failure_reports_status_stderr_and_log_path() {
    let dir = tempfile::tempdir().unwrap();
    let log = dir.path().join("renderer.log");
    let failure = std::panic::catch_unwind(|| {
        util::run_logged(
            Command::new("/bin/sh").args(["-c", "printf 'renderer error detail\\n' >&2; exit 23"]),
            &log,
            Duration::from_secs(5),
        );
    })
    .expect_err("nonzero tool exit must fail");
    let message = failure.downcast_ref::<String>().unwrap();
    for expected in ["23", "renderer error detail", log.to_str().unwrap()] {
        assert!(message.contains(expected), "{message}");
    }
}

#[test]
fn interior_line_loss_fails_line_bands_with_unchanged_outer_bbox() {
    let policy = fixture_waivers().ink_policy;
    let background = Image {
        width: 64,
        height: 36,
        pixels: vec![[255; 4]; 64 * 36],
    };
    let mut reference = background.clone();
    for top in [4, 12, 20] {
        for y in top..top + 3 {
            for x in 4..44 {
                reference.pixels[y * 64 + x] = [0, 0, 0, 255];
            }
        }
    }
    let mut actual = reference.clone();
    for y in 12..15 {
        for x in 4..44 {
            actual.pixels[y * 64 + x] = [255; 4];
        }
    }
    let colours = [[0.0, 0.0, 0.0, 1.0]];
    let r = ink(
        &reference,
        &background,
        [0, 0, 64, 36],
        &colours,
        &[],
        &policy,
        0,
    );
    let a = ink(
        &actual,
        &background,
        [0, 0, 64, 36],
        &colours,
        &[],
        &policy,
        0,
    );
    assert_eq!(a.bbox, r.bbox);
    assert_eq!(r.line_bands, 3);
    assert_eq!(a.line_bands, 2);
    let baseline = RegionLimits {
        line_bands: 3,
        ..measured_baseline(&a, &r, 0).unwrap()
    };
    let failed = failed_metrics(&a, &r, &baseline);
    assert_eq!(failed, BTreeSet::from([Metric::LineBands]));
    assert!(control_rejected(
        "drop-line",
        scores(&a, &r).as_ref(),
        &failed
    ));
}

#[test]
fn signed_bbox_baselines_check_every_edge_with_one_pixel_tolerance() {
    let policy = fixture_waivers().ink_policy;
    let background = synthetic_canvas();
    let colours = [[0.0, 0.0, 0.0, 1.0]];
    let measure = |bounds| {
        let mut image = background.clone();
        paint(&mut image, bounds, [0, 0, 0, 255]);
        ink(
            &image,
            &background,
            [0, 0, 64, 36],
            &colours,
            &[],
            &policy,
            0,
        )
    };
    let r = measure([12, 8, 32, 18]);
    let a = measure([14, 8, 34, 18]);
    let baseline = measured_baseline(&a, &r, 0).unwrap();
    assert_eq!(baseline.bbox_delta_px.values(), [2, 0, 2, 0]);
    assert!(failed_metrics(&a, &r, &baseline).is_empty());
    let opposite = measure([10, 8, 30, 18]);
    assert!(
        failed_metrics(&opposite, &r, &baseline).contains(&Metric::Bbox),
        "+2 must fail at -2"
    );
    for edge in 0..4 {
        for delta in [-2, -1, 1, 2] {
            let mut bounds = [14, 8, 34, 18];
            bounds[edge] = (i64::from(bounds[edge]) + delta) as u32;
            let actual = measure(bounds);
            assert_eq!(
                failed_metrics(&actual, &r, &baseline).contains(&Metric::Bbox),
                delta.abs() > 1,
                "edge={edge}; delta={delta}"
            );
        }
    }
}

#[test]
fn ink_count_and_page_scores_hold_signed_baselines_with_absolute_tolerances() {
    let policy = fixture_waivers().ink_policy;
    let background = synthetic_canvas();
    let mut reference = background.clone();
    paint(&mut reference, [4, 4, 24, 14], [0, 0, 0, 255]);
    let positive = reference.clone();
    paint(&mut reference, [8, 6, 18, 8], [255; 4]);
    let mut negative = reference.clone();
    paint(&mut negative, [8, 9, 18, 11], [255; 4]);
    let measure = |image: &Image| {
        ink(
            image,
            &background,
            [0, 0, 64, 36],
            &[[0.0, 0.0, 0.0, 1.0]],
            &[],
            &policy,
            0,
        )
    };
    let (r, a, b) = (measure(&reference), measure(&positive), measure(&negative));
    let baseline = measured_baseline(&a, &r, 0).unwrap();
    assert!((baseline.count_delta_fraction - 20.0 / 180.0).abs() < 1e-12);
    assert!((scores(&b, &r).unwrap().count_fraction + 20.0 / 180.0).abs() < 1e-12);
    assert_eq!(
        failed_metrics(&b, &r, &baseline),
        BTreeSet::from([Metric::InkCount])
    );
    for pixels in [3, 4] {
        let mut changed = positive.clone();
        paint(&mut changed, [8, 6, 8 + pixels, 7], [255; 4]);
        assert_eq!(
            failed_metrics(&measure(&changed), &r, &baseline).contains(&Metric::InkCount),
            pixels == 4
        );
    }
    let baseline = PageBaseline {
        fidelity_score: 0.005,
        outside_ink_delta: -10,
    };
    for sign in [-1.0, 1.0] {
        let close = PageBaseline {
            fidelity_score: baseline.fidelity_score + sign * 0.00009,
            outside_ink_delta: -9,
        };
        assert!(failed_page_metrics(&close, &baseline).is_empty());
        let far = PageBaseline {
            fidelity_score: baseline.fidelity_score + sign * 0.00011,
            outside_ink_delta: -12,
        };
        assert_eq!(
            failed_page_metrics(&far, &baseline),
            BTreeSet::from([Metric::PageScore, Metric::OutsideInk])
        );
    }
}

fn synthetic_canvas() -> Image {
    Image {
        width: 64,
        height: 36,
        pixels: vec![[255; 4]; 64 * 36],
    }
}

fn paint(image: &mut Image, bounds: [u32; 4], colour: [u8; 4]) {
    for y in bounds[1]..bounds[3] {
        for x in bounds[0]..bounds[2] {
            image.pixels[(y * image.width + x) as usize] = colour;
        }
    }
}

#[test]
fn blank_run_and_three_pixel_shift_fail_their_named_metrics_with_real_scores() {
    let policy = fixture_waivers().ink_policy;
    let background = synthetic_canvas();
    let mut reference = background.clone();
    for bounds in [[6, 5, 14, 9], [18, 5, 26, 9]] {
        paint(&mut reference, bounds, [0, 0, 0, 255]);
    }
    let measure = |image: &Image| {
        ink(
            image,
            &background,
            [0, 0, 64, 36],
            &[[0.0, 0.0, 0.0, 1.0]],
            &[],
            &policy,
            0,
        )
    };
    let r = measure(&reference);
    let baseline = measured_baseline(&r, &r, 0).unwrap();
    let mut blanked = reference.clone();
    paint(&mut blanked, [6, 5, 14, 9], [255; 4]);
    let a = measure(&blanked);
    let measured = scores(&a, &r).expect("one run remains measurable");
    assert_eq!(measured.count_fraction, -0.5);
    let failed = failed_metrics(&a, &r, &baseline);
    assert_eq!(a.line_bands, r.line_bands);
    assert!(failed.contains(&Metric::InkCount));
    assert!(control_rejected("blank-run", Some(&measured), &failed));
    assert!(!control_rejected("blank-run", None, &failed));
    for shift in [1, 3] {
        let mut shifted = background.clone();
        for bounds in [
            [6 + shift, 5, 14 + shift, 9],
            [18 + shift, 5, 26 + shift, 9],
        ] {
            paint(&mut shifted, bounds, [0, 0, 0, 255]);
        }
        let a = measure(&shifted);
        let failed = failed_metrics(&a, &r, &baseline);
        assert_eq!(
            scores(&a, &r).unwrap().bbox_px.values(),
            [i64::from(shift), 0, i64::from(shift), 0]
        );
        if shift == 3 {
            assert_eq!(failed, BTreeSet::from([Metric::Bbox]));
            assert!(control_rejected(
                "shift-shape",
                scores(&a, &r).as_ref(),
                &failed
            ));
            assert!(!control_rejected(
                "blank-run",
                scores(&a, &r).as_ref(),
                &failed
            ));
        } else {
            assert!(failed.is_empty());
        }
    }
}

#[test]
fn extra_line_below_a_tight_frame_fails_outside_ink_even_when_region_metrics_match() {
    let policy = fixture_waivers().ink_policy;
    let background = synthetic_canvas();
    let geometry = Geometry {
        size: [64, 36],
        pages: vec!["slide".into()],
        raster_backdrops: vec![],
        regions: vec![
            Region {
                key: "tight text".into(),
                part: "slide".into(),
                shape_id: "1".into(),
                page: 1,
                frame: [4, 4, 30, 6],
                text_colours: vec![[0.0, 0.0, 0.0, 1.0]],
                highlight_colours: vec![],
                table: false,
            },
            Region {
                key: "neighbour".into(),
                part: "slide".into(),
                shape_id: "2".into(),
                page: 1,
                frame: [4, 24, 30, 4],
                text_colours: vec![],
                highlight_colours: vec![],
                table: false,
            },
        ],
    };
    let mut reference = background.clone();
    paint(&mut reference, [6, 5, 26, 9], [0, 0, 0, 255]);
    paint(&mut reference, [6, 24, 26, 28], [0, 0, 0, 255]);
    let mut wrapped = reference.clone();
    paint(&mut wrapped, [6, 14, 26, 18], [0, 0, 0, 255]);
    let region = &geometry.regions[0];
    let bounds = window(region, &reference, &geometry, &policy);
    assert!(bounds[3] <= 14, "extra line leaves the original window");
    let measure = |image: &Image| {
        ink(
            image,
            &background,
            bounds,
            &region.text_colours,
            &[],
            &policy,
            0,
        )
    };
    let (r, a) = (measure(&reference), measure(&wrapped));
    let baseline = measured_baseline(&r, &r, 0).unwrap();
    assert!(
        failed_metrics(&a, &r, &baseline).is_empty(),
        "original region is blind to the extra line"
    );
    let baseline_page =
        page_measurement(&reference, &reference, &background, &geometry, 1, &policy);
    let measured_page = page_measurement(&wrapped, &reference, &background, &geometry, 1, &policy);
    assert_eq!(baseline_page.outside_ink_delta, 0);
    assert_eq!(measured_page.outside_ink_delta, 80);
    let reversed = page_measurement(&reference, &wrapped, &background, &geometry, 1, &policy);
    assert_eq!(
        reversed.outside_ink_delta, -80,
        "mask and contrast policy are symmetric"
    );
    let failed = failed_page_metrics(&measured_page, &baseline_page);
    assert!(failed.contains(&Metric::OutsideInk));
    assert!(control_rejected("rewrap", scores(&a, &r).as_ref(), &failed));
    assert!(!control_rejected(
        "drop-line",
        scores(&a, &r).as_ref(),
        &failed
    ));
}

#[test]
fn band_policy_counts_runs_and_filters_short_bands_and_small_gaps() {
    let policy = fixture_waivers().ink_policy;
    assert_eq!(line_bands(&[], &policy), 0);
    assert_eq!(line_bands(&[false; 5], &policy), 0);
    assert_eq!(line_bands(&[true], &policy), 0);
    assert_eq!(line_bands(&[true, true], &policy), 1);
    assert_eq!(line_bands(&[true, true, false, true, true], &policy), 1);
    assert_eq!(
        line_bands(&[true, true, false, false, true, true], &policy),
        2
    );
}

#[test]
fn text_bands_exclude_emphasis_fills_borders_and_accept_dimmed_text() {
    let policy = fixture_waivers().ink_policy;
    let white = [255; 3];
    let colours = [[23.0, 32.0, 51.0, 1.0]];
    assert!(text_pixel([23, 32, 51], white, &colours, &policy));
    assert!(!text_pixel([119, 136, 153], white, &colours, &policy));
    assert!(!text_pixel([217, 163, 0], white, &colours, &policy));
    assert!(text_pixel(
        [151, 155, 163],
        white,
        &[[23.0, 32.0, 51.0, 0.45]],
        &policy
    ));
    assert!(!text_pixel([23, 32, 51], white, &[], &policy));
}

#[test]
fn control_mutations_preserve_other_runs_and_remove_only_an_interior_paragraph() {
    let xml = r#"<sp><p><r><t>first run</t></r><r><t>second</t></r></p><p><r><t>middle</t></r></p><p><r><t>last</t></r></p></sp>"#;
    let doc = Document::parse(xml).unwrap();
    assert_eq!(
        &xml[interior_paragraph(doc.root_element()).range()],
        "<p><r><t>middle</t></r></p>"
    );
    let blanked = blank_one_run(xml, doc.root_element());
    assert_eq!(blanked, xml.replace("<t>first run</t>", "<t></t>"));
    let doc = Document::parse(&blanked).unwrap();
    assert_eq!(
        doc.descendants()
            .filter(|n| n.has_tag_name("t") && n.text().is_some())
            .count(),
        3
    );
}

#[test]
fn update_caps_require_each_edge_and_ceiling_and_reject_unneeded_waivers() {
    let mut thresholds = fixture_thresholds();
    thresholds.rows.clear();
    let mut row = RowLimits::default();
    row.regions.insert(
        "region".into(),
        RegionLimits {
            ink_cutoff: 0,
            bbox_delta_px: BboxDelta {
                left: -4,
                top: 4,
                right: 4,
                bottom: -4,
            },
            count_delta_fraction: -0.25,
            line_bands: 3,
            chrome_line_bands: 3,
        },
    );
    thresholds.rows.insert("row".into(), row);
    let mut waivers = Waivers {
        reasons: BTreeMap::from([("known".into(), "A documented renderer limitation".into())]),
        waivers: vec![],
        ..fixture_waivers()
    };
    assert!(policy_failures(&thresholds, &waivers).is_empty());
    let baseline = thresholds
        .rows
        .get_mut("row")
        .unwrap()
        .regions
        .get_mut("region")
        .unwrap();
    baseline.bbox_delta_px.left = -5;
    assert!(policy_failures(&thresholds, &waivers)
        .iter()
        .any(|f| f.contains("Bbox(Left)")));
    waivers.waivers.push(Waiver {
        row: "row".into(),
        target: WaiverTarget::Region("region".into()),
        reason: "known".into(),
        ceilings: WaiverCeilings {
            bbox_px: BTreeMap::from([(Edge::Left, SignedCeiling(-6.0))]),
            ..Default::default()
        },
    });
    assert!(policy_failures(&thresholds, &waivers).is_empty());
    thresholds
        .rows
        .get_mut("row")
        .unwrap()
        .regions
        .get_mut("region")
        .unwrap()
        .bbox_delta_px
        .top = 5;
    assert!(policy_failures(&thresholds, &waivers)
        .iter()
        .any(|f| f.contains("Bbox(Top)")));
    waivers.waivers[0]
        .ceilings
        .bbox_px
        .insert(Edge::Top, SignedCeiling(6.0));
    assert!(policy_failures(&thresholds, &waivers).is_empty());
    waivers.waivers[0]
        .ceilings
        .bbox_px
        .insert(Edge::Right, SignedCeiling(6.0));
    assert!(
        policy_failures(&thresholds, &waivers)
            .iter()
            .any(|f| f.contains("caps/waiver mismatch")),
        "unneeded edges fail"
    );
    waivers.waivers[0].ceilings.bbox_px.remove(&Edge::Right);
    thresholds
        .rows
        .get_mut("row")
        .unwrap()
        .regions
        .get_mut("region")
        .unwrap()
        .bbox_delta_px
        .left = -7;
    assert!(policy_failures(&thresholds, &waivers)
        .iter()
        .any(|f| f.contains("exceeds waiver ceiling -6")));
    thresholds
        .rows
        .get_mut("row")
        .unwrap()
        .regions
        .get_mut("region")
        .unwrap()
        .bbox_delta_px
        .left = -6;
    assert!(policy_failures(&thresholds, &waivers).is_empty());
    let baseline = thresholds
        .rows
        .get_mut("row")
        .unwrap()
        .regions
        .get_mut("region")
        .unwrap();
    baseline.count_delta_fraction = -0.30;
    baseline.line_bands = 2;
    assert!(!policy_failures(&thresholds, &waivers).is_empty());
    waivers.waivers[0].ceilings.ink_count_fraction = Some(SignedCeiling(-0.32));
    waivers.waivers[0].ceilings.line_bands = Some(SignedCeiling(-1.0));
    assert!(policy_failures(&thresholds, &waivers).is_empty());
    for invalid in [-0.29, 0.32, f64::NAN, f64::INFINITY] {
        waivers.waivers[0].ceilings.ink_count_fraction = Some(SignedCeiling(invalid));
        assert!(policy_failures(&thresholds, &waivers)
            .iter()
            .any(|f| f.contains("waiver ceiling")));
    }
    waivers.waivers[0].ceilings.ink_count_fraction = Some(SignedCeiling(-0.32));
    thresholds
        .rows
        .get_mut("row")
        .unwrap()
        .regions
        .get_mut("region")
        .unwrap()
        .line_bands = 4;
    assert!(policy_failures(&thresholds, &waivers)
        .iter()
        .any(|f| f.contains("LineBands baseline 1 exceeds waiver ceiling -1")));
    thresholds
        .rows
        .get_mut("row")
        .unwrap()
        .regions
        .get_mut("region")
        .unwrap()
        .line_bands = 0;
    assert!(policy_failures(&thresholds, &waivers)
        .iter()
        .any(|f| f.contains("LineBands baseline -3 exceeds")));
    thresholds
        .rows
        .get_mut("row")
        .unwrap()
        .regions
        .get_mut("region")
        .unwrap()
        .line_bands = 2;
    waivers.waivers.push(Waiver {
        row: "row".into(),
        target: WaiverTarget::Region("region".into()),
        reason: "known".into(),
        ceilings: WaiverCeilings {
            bbox_px: BTreeMap::from([(Edge::Left, SignedCeiling(-6.0))]),
            ..Default::default()
        },
    });
    assert!(policy_failures(&thresholds, &waivers)
        .iter()
        .any(|f| f.contains("duplicate waiver metric Bbox(Left)")));
    waivers.waivers.pop();
    waivers.waivers[0].reason = "invented".into();
    assert!(policy_failures(&thresholds, &waivers)
        .iter()
        .any(|f| f.contains("unknown waiver reason")));
    waivers.waivers[0].reason = "known".into();
    let baseline = thresholds
        .rows
        .get_mut("row")
        .unwrap()
        .regions
        .get_mut("region")
        .unwrap();
    baseline.bbox_delta_px = BboxDelta::default();
    baseline.count_delta_fraction = 0.0;
    baseline.line_bands = 3;
    assert!(
        policy_failures(&thresholds, &waivers)
            .iter()
            .any(|f| f.contains("caps/waiver mismatch")),
        "unneeded waivers fail"
    );
    waivers.waivers[0].target = WaiverTarget::Region("stale".into());
    assert!(policy_failures(&thresholds, &waivers)
        .iter()
        .any(|f| f.contains("missing region")));
}

#[test]
fn exact_pixel_regression_detects_a_single_changed_channel_and_keeps_diff() {
    let original = Image {
        width: 64,
        height: 36,
        pixels: vec![[255; 4]; 64 * 36],
    };
    let mut changed = original.clone();
    changed.pixels[0][0] -= 1;
    assert_eq!(pixel_difference(&original, &original), 0);
    assert_eq!(pixel_difference(&changed, &original), 1);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("diff.png");
    write_diff(&changed, &original, &path);
    assert_eq!(Image::read(&path).pixels[0], [1, 0, 0, 255]);
    original.write(&dir.path().join("golden.png"));
    assert_eq!(
        pixel_difference(&original, &Image::read(&dir.path().join("golden.png"))),
        0
    );
    let mut pattern = original.clone();
    pattern.pixels[0] = [0, 0, 0, 255];
    let mut moved = original.clone();
    moved.pixels[1] = [0, 0, 0, 255];
    assert_eq!(page_fidelity_distance(&pattern, &moved), 0.0);
    assert_eq!(pixel_difference(&pattern, &moved), 2);
    let mut transparent = original.clone();
    transparent.pixels[0][3] = 0;
    assert_eq!(original.at(0, 0), transparent.at(0, 0));
    assert_eq!(pixel_difference(&original, &transparent), 1);
}

#[test]
fn update_rejects_one_repeat_pixel_and_retains_a_diff_without_publishing() {
    let waivers = fixture_waivers();
    let background = Image {
        width: 32,
        height: 18,
        pixels: vec![[255; 4]; 32 * 18],
    };
    let mut image = background.clone();
    for y in 2..6 {
        for x in 2..12 {
            image.pixels[y * 32 + x] = [0, 0, 0, 255];
        }
    }
    let mut repeat = image.clone();
    repeat.pixels[31 + 17 * 32][0] -= 1;
    let geometry = Geometry {
        size: [32, 18],
        pages: vec!["slide".into()],
        raster_backdrops: vec![],
        regions: vec![Region {
            key: "region".into(),
            part: "slide".into(),
            shape_id: "1".into(),
            page: 1,
            frame: [0, 0, 32, 18],
            text_colours: vec![[0.0, 0.0, 0.0, 1.0]],
            highlight_colours: vec![],
            table: false,
        }],
    };
    let dir = tempfile::tempdir().unwrap();
    let goldens = dir.path().join("goldens");
    let mut pending = BTreeMap::new();
    let mut failures = Vec::new();
    compare_row(
        "row",
        "row",
        &geometry,
        std::slice::from_ref(&image),
        std::slice::from_ref(&image),
        &[repeat],
        &[background],
        &mut RowLimits::default(),
        &waivers,
        [4, 4],
        true,
        &goldens,
        dir.path(),
        &mut pending,
        &mut failures,
        &mut String::new(),
    );
    assert!(
        failures
            .iter()
            .any(|f| f.contains("repeatability failed: 1 differing pixels")),
        "{failures:?}"
    );
    assert!(dir.path().join("row-1-regression-diff.png").is_file());
    assert!(!goldens.exists());
}

#[test]
fn table_hairlines_and_opaque_highlights_are_measured_without_colour_bias() {
    let waivers = fixture_waivers();
    let policy = &waivers.ink_policy;
    let background = Image {
        width: 32,
        height: 18,
        pixels: vec![[255; 4]; 32 * 18],
    };
    let mut reference = background.clone();
    for y in 2..6 {
        for x in 4..20 {
            reference.pixels[y * 32 + x] = [119, 136, 153, 255];
        }
    }
    let mut actual = reference.clone();
    // The same rule at half raster coverage must be present in both masks.
    for x in 4..20 {
        reference.pixels[2 * 32 + x] = [187, 196, 204, 255];
    }
    let bounds = [0, 0, 32, 18];
    let cutoff = ink_cutoff(&reference, &background, bounds, policy, true);
    let a = ink(&actual, &background, bounds, &[], &[], policy, cutoff);
    let r = ink(&reference, &background, bounds, &[], &[], policy, cutoff);
    assert_eq!(a.count, r.count);
    for y in 8..12 {
        for x in 4..20 {
            actual.pixels[y * 32 + x] = [0, 0, 0, 255];
        }
    }
    let a = ink(&actual, &background, bounds, &[], &[], policy, cutoff);
    assert!(scores(&a, &r).unwrap().count_fraction > waivers.update_caps.ink_count_fraction);
}

#[test]
fn backdrop_resampling_does_not_become_chrome_only_ink() {
    let policy = fixture_waivers().ink_policy;
    let mut background = Image {
        width: 64,
        height: 36,
        pixels: vec![[255; 4]; 64 * 36],
    };
    for x in 2..30 {
        background.pixels[20 * 64 + x] = [30, 50, 220, 255];
    }
    let mut actual = background.clone();
    let mut reference = background.clone();
    for x in 2..30 {
        reference.pixels[20 * 64 + x] = [255; 4];
        reference.pixels[21 * 64 + x] = [30, 50, 220, 255];
    }
    for y in 4..7 {
        for x in 4..24 {
            reference.pixels[y * 64 + x] = [0, 0, 0, 255];
            actual.pixels[(y + 1) * 64 + x] = [0, 0, 0, 255];
        }
    }
    let palette = [[0.0, 0.0, 0.0, 1.0]];
    let a = ink(
        &actual,
        &background,
        [0, 0, 64, 36],
        &palette,
        &[],
        &policy,
        0,
    );
    let r = ink(
        &reference,
        &background,
        [0, 0, 64, 36],
        &palette,
        &[],
        &policy,
        0,
    );
    assert_eq!(a.count, 60);
    assert_eq!(r.count, 60);
    assert_eq!(a.line_bands, 1);
    assert_eq!(r.line_bands, 1);
    assert_eq!(scores(&a, &r).unwrap().bbox_px.values(), [0, 1, 0, 1]);
}

#[test]
fn outside_ink_uses_original_backdrop_colours_without_hiding_spilled_text() {
    let policy = fixture_waivers().ink_policy;
    let mut background = synthetic_canvas();
    // Downsampling can soften a small coloured label by more than the ink
    // cutoff everywhere in the rendered background's local neighbourhood.
    paint(&mut background, [20, 20, 24, 21], [180, 190, 230, 255]);
    let mut reference = background.clone();
    paint(&mut reference, [20, 20, 24, 21], [90, 110, 200, 255]);
    let mut original = Image {
        width: 256,
        height: 144,
        pixels: vec![[255; 4]; 256 * 144],
    };
    paint(&mut original, [80, 80, 96, 84], [90, 110, 200, 255]);
    assert_eq!(
        outside_ink_count(&reference, &background, None, &[], &policy),
        4
    );
    for image in [&background, &reference] {
        assert_eq!(
            outside_ink_count(image, &background, Some(&original), &[], &policy),
            0
        );
        let mut spilled = image.clone();
        paint(&mut spilled, [26, 20, 30, 21], [0, 0, 0, 255]);
        assert_eq!(
            outside_ink_count(&spilled, &background, Some(&original), &[], &policy),
            4
        );
        // Real dark text over the coloured backdrop is still foreground.
        paint(&mut spilled, [20, 20, 24, 21], [0, 0, 0, 255]);
        assert_eq!(
            outside_ink_count(&spilled, &background, Some(&original), &[], &policy),
            8
        );
    }
}

#[test]
fn golden_directory_rejects_strays_and_update_removes_only_stale_pngs() {
    let dir = tempfile::tempdir().unwrap();
    let mut thresholds = fixture_thresholds();
    thresholds.rows.clear();
    thresholds.rows.insert(
        "row".into(),
        RowLimits {
            pages: 1,
            ..RowLimits::default()
        },
    );
    fs::write(dir.path().join("row-1.png"), []).unwrap();
    assert!(golden_set_failures(dir.path(), &thresholds, false).is_empty());
    fs::write(dir.path().join("stale.png"), []).unwrap();
    assert!(!golden_set_failures(dir.path(), &thresholds, false).is_empty());
    assert!(golden_set_failures(dir.path(), &thresholds, true).is_empty());
    remove_stale_goldens(dir.path(), &thresholds);
    assert!(golden_set_failures(dir.path(), &thresholds, false).is_empty());
    fs::write(dir.path().join(".gitkeep"), []).unwrap();
    assert!(!golden_set_failures(dir.path(), &thresholds, true).is_empty());
}

#[test]
fn shell_and_rust_hash_the_same_renderer_and_font_bytes() {
    let root = util::workspace_root();
    let output = Command::new("/bin/bash")
        .arg(root.join("scripts/pptx-e2e.sh"))
        .arg("--renderer-identity")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8(output.stdout).unwrap().trim(),
        renderer_identity(&root)
    );
}

#[test]
fn host_visual_test_fails_with_actionable_message_with_and_without_ci() {
    for ci in [false, true] {
        let mut command = Command::new(std::env::current_exe().unwrap());
        command
            .args([
                "--ignored",
                "--exact",
                "pptx_visual_fidelity_and_regression",
            ])
            .env_remove("PEITHO_PPTX_RENDER_IMAGE")
            .env_remove("UPDATE_GOLDEN");
        if ci {
            command.env("CI", "1");
        } else {
            command.env_remove("CI");
        }
        let output = command.output().unwrap();
        assert!(!output.status.success());
        let message = String::from_utf8_lossy(&output.stdout);
        assert!(message.contains("scripts/pptx-e2e.sh"), "{message}");
        assert!(
            message.contains("--skip pptx_visual_fidelity_and_regression"),
            "{message}"
        );
    }
}

#[test]
fn package_regions_resolve_layout_frames_and_keep_slide_order() {
    let bytes = package_fixtures::minimal_package(true);
    let parts = package_xml(&bytes);
    let parsed = geometry(&bytes);
    assert_eq!(
        parsed.pages,
        ["ppt/slides/slide1.xml", "ppt/slides/slide2.xml"]
    );
    assert_eq!(parsed.regions.len(), 4);
    for region in parsed.regions.iter().filter(|r| r.key.ends_with("(title)")) {
        assert_eq!(region.frame, [457200, 457200, 11277600, 914400]);
    }
    let region = &parsed.regions[0];
    let overridden = package::change_xml(&bytes, &region.part, |xml| {
        let doc = Document::parse(xml).unwrap();
        replace_frame(xml, shape_with_id(&doc, &region.shape_id), [10, 20, 30, 40])
    });
    let overridden = geometry(&overridden);
    assert_eq!(overridden.regions[0].frame, [10, 20, 30, 40]);

    let stripped = background_only(&bytes, &parsed.pages);
    package::assert_package_structure(&stripped).unwrap();
    let stripped = package_xml(&stripped);
    for page in &parsed.pages {
        let doc = Document::parse(&stripped[page]).unwrap();
        assert!(!doc.descendants().any(|n| n.has_tag_name("txBody")));
    }
    assert_eq!(
        stripped["ppt/slideLayouts/slideLayout1.xml"],
        parts["ppt/slideLayouts/slideLayout1.xml"]
    );
}
