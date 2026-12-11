//! Measurement 3 controls, assembled from the production picture emitter.

use std::collections::BTreeMap;

use super::*;
use crate::source_support as m;

pub const PICTURE_PROBES: [&str; 27] = [
    "p1-baseline",
    "p2-uniform-scale",
    "p3-no-mask",
    "p4-cover",
    "p5-crop-left",
    "p6-crop-top",
    "p7-crop-right-bottom",
    "p8-radius-20",
    "p9-crop-radius-40",
    "p10-opacity-half",
    "p11-alpha",
    "p12-jpeg",
    "p13-animated-gif",
    "p14-shared-png",
    "p15-placeholder",
    "p16-override",
    "p17-description",
    "p4b-mask-rectangle-path",
    "p4c-mask-path-only",
    "p4d-instant-alpha",
    "p8b-mask-path-only",
    "p8c-mask-path-space",
    "p9b-mask-path-only",
    "p13b-animated-gif-movie",
    "p13c-free-movie-empty-placeholder",
    "p13d-free-movie-static-placeholder",
    "p13e-tagged-movie",
];

pub struct FallbackFixture {
    pub output: ProbeOutput,
    pub shared: Vec<peitho_core::export::measured::capture::CaptureDiagnostic>,
    pub rasters: Vec<Vec<(Vec<u8>, Value)>>,
    pub picture_counts: Vec<usize>,
}

fn fallback_fixture(
    deck: &peitho_core::Deck<peitho_core::Rendered>,
    measurement: &peitho_core::export::measured::measure::ExportMeasurement,
    trim: bool,
) -> Result<FallbackFixture> {
    use peitho_core::export::measured::{
        capture::RasterPng, measure::validate_measurement, test_support::CapturePlanTestExt,
        ImageBytes,
    };
    let plan = peitho_core::export::measured::test_support::capture_plan(
        validate_measurement(deck, measurement)?,
        1.0,
    )?;
    let mut results = m::capture_results(&plan);
    for report in results.fonts.values_mut() {
        for font in &mut report.fonts {
            font.font.family = ("Helvetica").into();
            font.font.custom = false;
        }
    }
    for background in results.backgrounds.values_mut() {
        background.png = m::capture_png_color(1280, 720, false, [255; 4]);
        background.diagnostics.clear();
    }
    if trim {
        // RasterPng owns trimming. The emitter sees only the already prepared
        // PNG and adjusted placement; it must never trim it a second time.
        let mut pixels = vec![0; 620 * 120 * 4];
        for y in 26..28 {
            for x in 14..18 {
                pixels[(y * 620 + x) * 4..(y * 620 + x) * 4 + 4]
                    .copy_from_slice(&[17, 34, 51, 128]);
            }
        }
        let mut png = Vec::new();
        {
            let mut e = png::Encoder::new(&mut png, 620, 120);
            e.set_color(png::ColorType::Rgba);
            e.set_depth(png::BitDepth::Eight);
            e.write_header()?.write_image_data(&pixels)?;
        }
        for (id, raster) in &mut results.rasters {
            let mut preparation = m::raster_preparation(id, raster.clip());
            preparation.trim = true;
            *raster = RasterPng::from_capture(&preparation, png.clone())?;
        }
    }
    let captured = plan.complete(results)?;
    let rasters = measurement.pages.iter().map(|page| {
        captured.images().rasters().iter()
            .filter(|(id, _)| id.key == page.key && id.step == page.step)
            .map(|(_, raster)| {
                let p = raster.placement();
                let pt = |n: f64| (n * 9525.0).round() / 12700.0;
                (raster.png().bytes().to_vec(), json!({"position":{"x":pt(p.x),"y":pt(p.y)},"size":{"width":pt(p.w),"height":pt(p.h)}}))
            }).collect()
    }).collect();
    let (derived, _) = peitho_core::export::measured::test_support::derive(&captured)?;
    let picture_counts = derived
        .pages()
        .iter()
        .map(|page| {
            page.slots()
                .iter()
                .flat_map(|slot| slot.content_fragments())
                .filter(|fragment| {
                    matches!(
                        fragment.content(),
                        peitho_core::export::measured::layout::ContentOverrides::Picture { .. }
                            | peitho_core::export::measured::layout::ContentOverrides::Raster { .. }
                    )
                })
                .count()
        })
        .collect();
    // Every oriented/conversion case is a raster: reading its original bytes
    // here would fail. Native bytes in the shared mixed fixture use its reader.
    let images = ImageBytes::load(&captured, m::read_image_bytes)?;
    let shared = peitho_core::pptx::build(&images)?.diagnostics;
    let output = text_package_from(&images)?;
    Ok(FallbackFixture {
        output,
        shared,
        rasters,
        picture_counts,
    })
}

pub fn picture_fallback_fixtures() -> Result<Vec<FallbackFixture>> {
    use peitho_core::export::measured::measure::{
        FragmentRasterReason, MeasuredContent, RasterReason,
    };
    let mut fixtures = Vec::new();
    let (deck, measured) = m::fragment_fallback_fixture();
    fixtures.push(fallback_fixture(&deck, &measured, true)?);
    let (deck, measured) = m::inline_slot_raster_fixture();
    fixtures.push(fallback_fixture(&deck, &measured, true)?);
    for (asset, bytes) in [
        (
            "rot.jpg",
            include_bytes!("../../../peitho-core/tests/fixtures/exif-jpeg/rot.jpg").as_slice(),
        ),
        (
            "rot.png",
            include_bytes!("../../../peitho-core/tests/fixtures/exif-jpeg/rot.png").as_slice(),
        ),
    ] {
        let source = format!("# Oriented\n\n![Oriented image]({asset})\n");
        let deck = m::render_with_images(&source, &[(asset, bytes)]);
        let mut page = m::page("oriented", 0, vec![], vec![]);
        page["slots"][3] = m::slot(
            "image",
            vec![m::fragment(
                "image:0",
                json!({"kind":"raster",
            "reason":{"kind":"fragment","reason":{"kind":"exifOrientation"}}}),
            )],
        );
        fixtures.push(fallback_fixture(&deck, &m::measurement(vec![page]), false)?);
    }
    // First image captured, later image free; hidden content creates no object.
    let deck = m::render(m::MIXED);
    let mut measurement = m::mixed();
    measurement.pages[0].slots[3].fragments[0].content = MeasuredContent::Raster {
        reason: Some(RasterReason::Fragment(
            FragmentRasterReason::UnsupportedPicturePainting,
        )),
    };
    measurement.pages[0].slots[3].fragments[1].content = MeasuredContent::Hidden;
    measurement.pages[0].slots[3].fragments[1].rect = None;
    fixtures.push(fallback_fixture(&deck, &measurement, false)?);

    struct Cards;
    impl peitho_core::code_images::OEmbedFetcher for Cards {
        fn fetch(&self, url: &str) -> peitho_core::Result<String> {
            let html = format!(
                r#"<blockquote class="twitter-tweet"><p>Example card</p><a href="{url}">December 9, 2026</a></blockquote>"#
            );
            Ok(json!({"html":html,"author_name":"Example","url":url}).to_string())
        }
        fn fetch_discovery_page(&self, _: &str) -> peitho_core::Result<Vec<u8>> {
            Ok(br#"<link rel="alternate" type="application/json+oembed" href="https://example.com/oembed">"#.to_vec())
        }
        fn fetch_discovered_oembed(&self, _: &str) -> peitho_core::Result<Vec<u8>> {
            Ok(
                br#"{"type":"rich","title":"Example generic card","provider_name":"Example"}"#
                    .to_vec(),
            )
        }
        fn fetch_thumbnail(&self, _: &str) -> peitho_core::Result<Vec<u8>> {
            panic!("text-only card fixture has no thumbnail")
        }
    }
    let source = include_str!("../fixtures/export-measure/cards.md");
    let deck = m::render_with_oembed(source, &[("measurement", LINKS_LAYOUT)], &Cards);
    let pages = ["x-card", "generic-card"]
        .iter()
        .map(|key| {
            m::page(
                key,
                0,
                vec![m::fragment("body:0", json!({"kind":"raster"}))],
                vec![],
            )
        })
        .collect();
    fixtures.push(fallback_fixture(&deck, &m::measurement(pages), false)?);
    Ok(fixtures)
}

/// No binary fixture: every 50 px cell has a distinct solid colour.
pub fn picture_grid_png(transparent: bool) -> Result<Vec<u8>> {
    let mut pixels = Vec::with_capacity(400 * 200 * 4);
    for y in 0..200 {
        for x in 0..400 {
            let cell = (y / 50) * 8 + x / 50;
            let color = if x < 4 || y < 4 || x >= 396 || y >= 196 {
                [0, 0, 0, 255]
            } else {
                [
                    ((cell * 73 + 40) % 256) as u8,
                    ((cell * 109 + 80) % 256) as u8,
                    ((cell * 151 + 120) % 256) as u8,
                    if transparent && (x / 50 + y / 50) % 2 == 0 {
                        0
                    } else {
                        255
                    },
                ]
            };
            pixels.extend_from_slice(&color);
        }
    }
    let mut bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut bytes, 400, 200);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.write_header()?.write_image_data(&pixels)?;
    }
    Ok(bytes)
}

pub fn animated_probe_gif() -> Vec<u8> {
    animated_probe_gif_with_loop(Some(0))
}

pub fn animated_probe_png() -> Result<Vec<u8>> {
    animated_probe_png_with_plays(0)
}

pub fn animated_probe_png_with_plays(plays: u32) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut bytes, 100, 50);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_animated(2, plays)?;
        encoder.set_frame_delay(1, 2)?;
        let mut writer = encoder.write_header()?;
        for color in [[255, 0, 0, 255], [0, 0, 255, 255]] {
            writer.write_image_data(&color.repeat(100 * 50))?;
        }
        writer.finish()?;
    }
    Ok(bytes)
}

pub fn animated_probe_gif_with_loop(loop_count: Option<u16>) -> Vec<u8> {
    // Two complete 100 x 50 solid-colour frames, red then blue. Clearing the
    // LZW dictionary before each pixel keeps every code exactly three bits.
    let mut bytes = b"GIF89a\x64\x00\x32\x00\x80\x00\x00\xff\x00\x00\x00\x00\xff".to_vec();
    if let Some(count) = loop_count {
        bytes.extend_from_slice(b"\x21\xff\x0bNETSCAPE2.0\x03\x01");
        bytes.extend_from_slice(&count.to_le_bytes());
        bytes.push(0);
    }
    for colour in [0u8, 1] {
        bytes.extend_from_slice(
            b"\x21\xf9\x04\x04\x0a\x00\x00\x00,\x00\x00\x00\x00\x64\x00\x32\x00\x00\x02",
        );
        let mut compressed = vec![0u8; ((100 * 50 * 2 + 1_usize) * 3).div_ceil(8)];
        let mut bit = 0;
        let codes = (0..100 * 50).flat_map(|_| [4, colour]).chain([5]);
        for code in codes {
            for shift in 0..3 {
                compressed[bit / 8] |= ((code >> shift) & 1) << (bit % 8);
                bit += 1;
            }
        }
        compressed.truncate(bit.div_ceil(8));
        for block in compressed.chunks(255) {
            bytes.push(u8::try_from(block.len()).unwrap());
            bytes.extend_from_slice(block);
        }
        bytes.push(0); // Image-data terminator.
    }
    bytes.push(0x3b);
    bytes
}

pub fn gif_emission_package(bytes: &[u8], first: bool) -> Result<ProbeOutput> {
    gif_emission_package_with_effects(bytes, first, Value::Null, 0.0)
}

pub fn gif_emission_package_with_effects(
    bytes: &[u8],
    first: bool,
    crop: Value,
    radius_px: f64,
) -> Result<ProbeOutput> {
    image_emission_package_with_effects("gif", "GIF", bytes, first, crop, radius_px)
}

pub fn png_emission_package(bytes: &[u8], first: bool) -> Result<ProbeOutput> {
    png_emission_package_with_effects(bytes, first, Value::Null, 0.0)
}

pub fn png_emission_package_with_effects(
    bytes: &[u8],
    first: bool,
    crop: Value,
    radius_px: f64,
) -> Result<ProbeOutput> {
    image_emission_package_with_effects("png", "PNG", bytes, first, crop, radius_px)
}

fn image_emission_package_with_effects(
    extension: &str,
    label: &str,
    bytes: &[u8],
    first: bool,
    crop: Value,
    radius_px: f64,
) -> Result<ProbeOutput> {
    use peitho_core::export::measured::{
        measure::validate_measurement, test_support::CapturePlanTestExt, ImageBytes,
    };
    let source = format!(
        "<!-- {{\"key\":\"{extension}-picture\"}} -->\n# {label}\n\n{}![{label}](probe.{extension})\n",
        if first { "" } else { "![PNG](native.png)\n\n" }
    );
    let asset = format!("probe.{extension}");
    let path = peitho_core::ResolvedImagePath::from_hashed_asset(&asset, bytes)?;
    let deck = m::render_with_images(&source, &[(asset.as_str(), bytes)]);
    let mut fragments = Vec::new();
    if !first {
        fragments.push(m::fragment(
            "image:0",
            json!({"kind":"picture",
            "src":m::image_src("native.png"),"crop":null,"cornerRadius":{"px":0},"opacity":1.0}),
        ));
    }
    let mut image = m::fragment(
        if first { "image:0" } else { "image:1" },
        json!({"kind":"picture",
        "src":path.as_str(),"crop":crop,"cornerRadius":{"px":radius_px},"opacity":0.5}),
    );
    image["rect"] = rect_pt(100.0, 120.0, 400.0, 200.0);
    fragments.push(image);
    let mut page = m::page(&format!("{extension}-picture"), 0, vec![], vec![]);
    page["slots"][3] = m::slot("image", fragments);
    let measurement = m::measurement(vec![page]);
    let plan = peitho_core::export::measured::test_support::capture_plan(
        validate_measurement(&deck, &measurement)?,
        1.0,
    )?;
    let mut results = m::capture_results(&plan);
    for report in results.fonts.values_mut() {
        for font in &mut report.fonts {
            font.font.family = ("Helvetica").into();
            font.font.custom = false;
        }
    }
    for background in results.backgrounds.values_mut() {
        background.png = m::capture_png_color(1280, 720, false, [255; 4]);
        background.diagnostics.clear();
    }
    let captured = plan.complete(results)?;
    let images = ImageBytes::load(&captured, |src| {
        if src == &path {
            Ok(bytes.to_vec())
        } else {
            m::read_image_bytes(src)
        }
    })?;
    text_package_from(&images)
}

fn rect_pt(x: f64, y: f64, w: f64, h: f64) -> Value {
    // Measurement fixtures use CSS pixels; the emitter still converts only
    // retained checked EMU to points, exactly once.
    json!({"x":x/0.75,"y":y/0.75,"w":w/0.75,"h":h/0.75})
}

fn production_probes() -> Result<Vec<u8>> {
    use peitho_core::export::measured::{
        measure::validate_measurement, test_support::CapturePlanTestExt, ImageBytes,
    };
    let png = picture_grid_png(false)?;
    let alpha = picture_grid_png(true)?;
    let jpeg = m::fixture_image_bytes("native.jpg");
    // Build the image skeleton through the single-frame production path.
    // append_picture_probes deliberately substitutes the animated bytes only
    // for the p13 removal control, outside the production image constructor.
    let gif = m::fixture_image_bytes("native.gif");
    let assets = [
        ("grid.png", png.as_slice()),
        ("alpha.png", alpha.as_slice()),
        ("native.jpg", jpeg.as_slice()),
        ("animated.gif", gif.as_slice()),
    ];
    let paths: Vec<_> = assets
        .iter()
        .map(|(name, bytes)| {
            peitho_core::ResolvedImagePath::from_hashed_asset(name, bytes)
                .map(|path| (path, *bytes))
        })
        .collect::<std::result::Result<_, _>>()?;
    let mut source = String::new();
    let mut pages = Vec::new();
    for (index, name) in PICTURE_PROBES[..17].iter().enumerate() {
        if index != 0 {
            source.push_str("\n---\n\n");
        }
        let asset = match index {
            10 => "alpha.png",
            11 => "native.jpg",
            12 => "animated.gif",
            _ => "grid.png",
        };
        let description = if index == 16 {
            "32 colored cells with a black outer border."
        } else {
            "Probe image"
        };
        source.push_str(&format!(
            "<!-- {{\"key\":\"{name}\"}} -->\n# {name}\n\n![{description}]({asset})\n"
        ));
        if index == 13 {
            source.push_str("\n![Second copy](grid.png)\n");
        }
        let (x, y, w, h) = match index {
            1 => (100.0, 120.0, 200.0, 100.0),
            2 => (100.0, 120.0, 300.0, 200.0),
            3 | 8 => (100.0, 120.0, 200.0, 200.0),
            15 => (160.0, 180.0, 300.0, 150.0),
            _ => (100.0, 120.0, 400.0, 200.0),
        };
        let crop = match index {
            3 | 8 => json!({"l":0.25,"t":0,"r":0.25,"b":0}),
            4 => json!({"l":0.25,"t":0,"r":0,"b":0}),
            5 => json!({"l":0,"t":0.25,"r":0,"b":0}),
            6 => json!({"l":0,"t":0,"r":0.1,"b":0.3}),
            _ => Value::Null,
        };
        let path = paths
            .iter()
            .find(|(p, _)| p.as_str().ends_with(asset))
            .ok_or("probe asset missing")?;
        let mut image = m::fragment(
            "image:0",
            json!({"kind":"picture","src":path.0.as_str(),
            "crop":crop,"cornerRadius":{"px":match index { 7 => 20.0/0.75, 8 => 40.0/0.75, _ => 0.0 }},
            "opacity":if index == 9 {0.5} else {1.0}}),
        );
        image["rect"] = rect_pt(x, y, w, h);
        if matches!(index, 9 | 10) {
            image["decorations"] = json!([{"radiusPx":0,"rect":image["rect"],"fill":m::color(255,128,0,1.0),"border":null}]);
        }
        let mut images = vec![image];
        if index == 13 {
            let mut second = images[0].clone();
            second["id"] = json!("image:1");
            second["rect"] = rect_pt(540.0, 120.0, 400.0, 200.0);
            images.push(second);
        }
        let mut page = m::page(name, 0, vec![], vec![]);
        let label = &mut page["slots"][0]["fragments"][0];
        label["rect"] = rect_pt(20.0, 20.0, 900.0, 24.0);
        label["content"]["paragraphs"][0]["runs"][0]["style"]["sizePx"] = json!(16);
        label["content"]["paragraphs"][0]["runs"][0]["style"]["color"] = m::color(0, 0, 0, 1.0);
        label["content"]["paragraphs"][0]["linePitchPx"] = json!(24);
        page["slots"][0]["frame"] = rect_pt(20.0, 20.0, 900.0, 24.0);
        page["slots"][3] = m::slot("image", images);
        pages.push(page);
    }
    let deck = m::render_with_images(&source, &assets);
    let measurement = m::measurement(pages);
    let plan = peitho_core::export::measured::test_support::capture_plan(
        validate_measurement(&deck, &measurement)?,
        1.0,
    )?;
    let mut results = m::capture_results(&plan);
    for report in results.fonts.values_mut() {
        for font in &mut report.fonts {
            font.font.family = ("Helvetica").into();
            font.font.custom = false;
        }
    }
    for background in results.backgrounds.values_mut() {
        background.png = m::capture_png_color(1280, 720, false, [255; 4]);
        background.diagnostics.clear();
    }
    let captured = plan.complete(results)?;
    let images = ImageBytes::load(&captured, |path| {
        paths
            .iter()
            .find(|(p, _)| p == path)
            .map(|(_, bytes)| bytes.to_vec())
            .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, "probe resource"))
    })?;
    Ok(text_package_from(&images)?.bytes)
}

pub(super) fn rebase_resources(value: &mut Value, names: &BTreeMap<String, String>) -> Result<()> {
    match value {
        Value::Object(fields) => {
            if let Some(resource) = fields.get_mut("indirect") {
                let filename = resource["filename"]
                    .as_str()
                    .ok_or("missing indirect filename")?;
                resource["filename"] =
                    json!(names.get(filename).ok_or("missing imported resource")?);
            }
            for child in fields.values_mut() {
                rebase_resources(child, names)?;
            }
        }
        Value::Array(items) => {
            for child in items {
                rebase_resources(child, names)?;
            }
        }
        _ => (),
    }
    Ok(())
}

pub fn append_picture_probes(bytes: &[u8]) -> Result<Vec<u8>> {
    let production_bytes = production_probes()?;
    let production = KeyxPackage::read(&production_bytes)?;
    let mut production_zip = ZipArchive::new(Cursor::new(&production_bytes))?;
    let mut archive = ZipArchive::new(Cursor::new(bytes))?;
    let mut main: Value = serde_json::from_reader(archive.by_name("main.json")?)?;
    let mut presets: Value = serde_json::from_reader(archive.by_name("presets.json")?)?;
    let mut data = BTreeMap::new();
    let mut names = BTreeMap::new();
    for i in 0..production_zip.len() {
        let mut entry = production_zip.by_index(i)?;
        if let Some(name) = entry.name().strip_prefix("Data/").map(str::to_owned) {
            let imported = format!("picture-probe-{name}");
            names.insert(name.to_owned(), imported.clone());
            let mut bytes = Vec::new();
            entry.read_to_end(&mut bytes)?;
            if name.ends_with(".gif") {
                bytes = animated_probe_gif();
            }
            data.insert(format!("Data/{imported}"), bytes);
        }
    }
    let mut slides = production.main["slides"].as_array().unwrap().clone();
    for (i, slide) in slides.iter_mut().enumerate() {
        rebase_resources(slide, &names)?;
        import_presets(slide, &production, &mut presets, "picture-probe-")?;
        for object in slide["contents"].as_array_mut().unwrap() {
            let is_image = object["object"].get("image").is_some();
            if !is_image || !matches!(i, 14 | 15) {
                object["source_kind"] = json!("user");
                object.as_object_mut().unwrap().remove("placeholder_info");
                if is_image {
                    object["object"]["image"]["is_placeholder"] = json!(false);
                }
            }
        }
    }
    // Variants intentionally change only the schema representation under
    // measurement. Production always writes the geometry + path form.
    for (variant, base) in [(17, 3), (18, 3), (19, 3), (20, 7), (21, 7), (22, 8)] {
        let mut slide = slides[base].clone();
        let name = PICTURE_PROBES[variant];
        for object in slide["contents"].as_array_mut().unwrap() {
            if let Some(textbox) = object["object"].get_mut("textbox") {
                textbox["text"]["paragraphs"][0]["contents"][0]["run"]["string"] = json!(name);
            }
            if let Some(image) = object["object"].get_mut("image") {
                let (x, y, w, h, r) = if base == 3 {
                    (100.0, 120.0, 200.0, 200.0, 0.0)
                } else if base == 8 {
                    (100.0, 120.0, 200.0, 200.0, 40.0)
                } else {
                    (100.0, 120.0, 400.0, 200.0, 20.0)
                };
                match variant {
                    17 => {
                        image["mask"]["path"] = json!({"bezier":{"path":outline(0.0,0.0,w,h,0.0)}})
                    }
                    18 | 20 | 22 => {
                        image["mask"] = json!({"path":{"bezier":{"path":outline(x,y,w,h,r)}}})
                    }
                    21 => {
                        image["mask"]["path"] = json!({"bezier":{
                            "path":outline(0.0,0.0,w/4.0,h/4.0,r/4.0),
                            "space":{"position":{"x":0.0,"y":0.0},"size":{"width":w/4.0,"height":h/4.0}}
                        }})
                    }
                    19 => {
                        image.as_object_mut().unwrap().remove("mask");
                        let source_x = if base == 7 { 0.0 } else { 100.0 };
                        image["instant_alpha_path"] = json!({"size":{"width":400.0,"height":200.0},
                            "path":outline(source_x,0.0,w,h,r)});
                    }
                    _ => unreachable!("enumerated mask variants"),
                }
            }
        }
        slides.push(slide);
    }
    // Measurement 3: retain p13 as an intentionally invalid image control.
    // Its movie counterpart is appended after all 151 existing slides.
    let mut movie = slides[12].clone();
    for object in movie["contents"].as_array_mut().unwrap() {
        if let Some(textbox) = object["object"].get_mut("textbox") {
            textbox["text"]["paragraphs"][0]["contents"][0]["run"]["string"] =
                json!(PICTURE_PROBES[23]);
        }
        if let Some(image) = object["object"].as_object_mut().unwrap().remove("image") {
            object["object"]["movie"] = json!({
                "geometry":image["geometry"], "resource":image["resource"],
                "playback_options":{"loop_option":"repeating", "volume":0},
                "poster_time":{"seconds":0}, "opacity":1.0,
                "stroke":"empty", "aspect_ratio_locked":true
            });
        }
    }
    slides.push(movie);
    // Preserve p13b byte-for-byte. These appended controls compare an unfilled
    // tagged image placeholder, an explicit still fill beneath the free movie,
    // and the schema-supported production choice: a tagged movie with that tag.
    let animated = KeyxPackage::read(&gif_emission_package(&animated_probe_gif(), true)?.bytes)?;
    let mut movie = animated.main["slides"][0]["contents"]
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o["object"].get("movie").is_some())
        .ok_or("production movie missing")?
        .clone();
    movie["object"]["movie"]["resource"] = slides[12]["contents"]
        .as_array()
        .unwrap()
        .iter()
        .find_map(|o| o["object"].get("image"))
        .ok_or("p13 resource missing")?["resource"]
        .clone();
    movie["source_kind"] = json!("user");
    movie.as_object_mut().unwrap().remove("placeholder_info");
    let still = slides[14]["contents"]
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o["object"].get("image").is_some())
        .ok_or("static placeholder missing")?
        .clone();
    for (variant, name) in PICTURE_PROBES.iter().enumerate().skip(24) {
        let mut slide = slides[23].clone();
        slide["contents"].as_array_mut().unwrap().truncate(1);
        slide["contents"][0]["object"]["textbox"]["text"]["paragraphs"][0]["contents"][0]["run"]
            ["string"] = json!(name);
        if variant == 25 {
            slide["contents"]
                .as_array_mut()
                .unwrap()
                .push(still.clone());
        }
        let mut object = movie.clone();
        if variant == 26 {
            object["source_kind"] = json!("placeholder");
            object["placeholder_info"] = json!({"tagged":"image"});
        }
        slide["contents"].as_array_mut().unwrap().push(object);
        slides.push(slide);
    }
    let mut placeholder_layout = production.main["theme"]["slide_layouts"][0].clone();
    rebase_resources(&mut placeholder_layout, &names)?;
    placeholder_layout["contents"]
        .as_array_mut()
        .unwrap()
        .retain(|o| o["object"].get("image").is_some());
    for (i, mut slide) in slides.into_iter().enumerate() {
        let number = 129 + i;
        let layout = format!("text-probe-layout-{}", if i == 15 { 143 } else { number });
        if i != 15 {
            let mut definition = if i == 14 || i >= 24 {
                placeholder_layout.clone()
            } else {
                json!({"contents":[]})
            };
            definition["identifier"] = json!(layout);
            definition["name"] = json!(PICTURE_PROBES[i]);
            // A white slide is explicit and uses the same registered production background.
            definition["background"] = placeholder_layout["background"].clone();
            main["theme"]["slide_layouts"]
                .as_array_mut()
                .unwrap()
                .push(definition);
        }
        slide["identifier"] = json!(format!("text-probe-slide-{number}"));
        slide["layout"] = json!(layout);
        main["slides"].as_array_mut().unwrap().push(slide);
    }
    append_review_picture_probes(&mut main, &mut presets, &mut data)?;
    let mut output = ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        let options = SimpleFileOptions::default()
            .compression_method(entry.compression())
            .last_modified_time(entry.last_modified().unwrap_or_default())
            .unix_permissions(entry.unix_mode().unwrap_or(0o644));
        output.start_file(entry.name(), options)?;
        match entry.name() {
            "main.json" => serde_json::to_writer(&mut output, &main)?,
            "presets.json" => serde_json::to_writer(&mut output, &presets)?,
            _ => {
                std::io::copy(&mut entry, &mut output)?;
            }
        }
    }
    for (name, bytes) in data {
        output.start_file(
            name,
            SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated)
                .compression_level(Some(6))
                .last_modified_time(zip::DateTime::default())
                .unix_permissions(0o644),
        )?;
        output.write_all(&bytes)?;
    }
    Ok(output.finish()?.into_inner())
}

fn append_review_picture_probes(
    main: &mut Value,
    presets: &mut Value,
    data: &mut BTreeMap<String, Vec<u8>>,
) -> Result<()> {
    const NAMES: [&str; 3] = [
        "p13f-movie-sample-movie-fill",
        "p13g-movie-sample-still-fill",
        "p18-apng-as-image",
    ];
    let gif = animated_probe_gif();
    let png = picture_grid_png(false)?;
    let apng = animated_probe_png()?;
    let assets = [
        ("review.gif", gif.as_slice()),
        ("grid.png", png.as_slice()),
        ("review.png", apng.as_slice()),
    ];
    let mut source = String::new();
    let mut pages = Vec::new();
    for (index, name) in NAMES.into_iter().enumerate() {
        if index != 0 {
            source.push_str("\n---\n\n");
        }
        let asset = if index == 0 { "review.gif" } else { "grid.png" };
        source.push_str(&format!(
            "<!-- {{\"key\":\"{name}\"}} -->\n# {name}\n\n![Probe image]({asset})\n"
        ));
        let mut images = Vec::new();
        let names = if index == 2 {
            vec![asset, "review.png"]
        } else {
            vec![asset]
        };
        if index == 2 {
            // The second picture is free in production. Only that object is
            // retained on the APNG control, without changing its representation.
            source.push_str("\n![Animated PNG](review.png)\n");
        }
        for (picture_index, name) in names.into_iter().enumerate() {
            let bytes = assets.iter().find(|(asset, _)| *asset == name).unwrap().1;
            let path = peitho_core::ResolvedImagePath::from_hashed_asset(name, bytes)?;
            let mut image = m::fragment(
                &format!("image:{picture_index}"),
                json!({"kind":"picture","src":path.as_str(),"crop":null,
                    "cornerRadius":{"px":0},"opacity":1.0}),
            );
            image["rect"] = rect_pt(100.0, 120.0, 400.0, 200.0);
            images.push(image);
        }
        let mut page = m::page(name, 0, vec![], vec![]);
        page["slots"][3] = m::slot("image", images);
        let label = &mut page["slots"][0]["fragments"][0];
        label["rect"] = rect_pt(20.0, 20.0, 900.0, 24.0);
        label["content"]["paragraphs"][0]["runs"][0]["style"]["sizePx"] = json!(16);
        label["content"]["paragraphs"][0]["runs"][0]["style"]["color"] = m::color(0, 0, 0, 1.0);
        label["content"]["paragraphs"][0]["linePitchPx"] = json!(24);
        page["slots"][0]["frame"] = rect_pt(20.0, 20.0, 900.0, 24.0);
        pages.push(page);
    }
    // The first image-slot picture is animated. Both first-picture fills use
    // this same movie-sample layout and its inherited placement, as production
    // does today. Crop, geometry and object kinds are left to the emitter.
    let (output, derived) = text_package_with_derivation_assets(
        &source,
        &[("measurement", LINKS_LAYOUT)],
        pages,
        None,
        &assets,
    )?;
    for page in &derived.pages()[..2] {
        let picture = page
            .slots()
            .iter()
            .flat_map(|slot| slot.content_fragments())
            .find(|fragment| {
                matches!(
                    fragment.content(),
                    peitho_core::export::measured::layout::ContentOverrides::Picture { .. }
                )
            })
            .unwrap();
        assert!(
            matches!(
                picture.content(),
                peitho_core::export::measured::layout::ContentOverrides::Picture {
                    picture: peitho_core::export::measured::layout::PicturePlacement::Placeholder {
                        transform: None,
                        ..
                    },
                    ..
                }
            ),
            "review fills must inherit the movie-sample layout frame"
        );
    }
    let production = KeyxPackage::read(&output.bytes)?;
    let mut archive = ZipArchive::new(Cursor::new(&output.bytes))?;
    let mut names = BTreeMap::new();
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index)?;
        let Some(name) = entry.name().strip_prefix("Data/").map(str::to_owned) else {
            continue;
        };
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes)?;
        let imported =
            if let Some((existing, _)) = data.iter().find(|(_, content)| **content == bytes) {
                existing.strip_prefix("Data/").unwrap().to_owned()
            } else {
                let imported = format!("picture-review-{name}");
                data.insert(format!("Data/{imported}"), bytes);
                imported
            };
        names.insert(name, imported);
    }
    let movie_layout = "text-probe-layout-156";
    let mut layout = production.main["theme"]["slide_layouts"][0].clone();
    rebase_resources(&mut layout, &names)?;
    layout["contents"]
        .as_array_mut()
        .unwrap()
        .retain(|o| o["object"].get("movie").is_some());
    layout["identifier"] = json!(movie_layout);
    layout["name"] = json!(NAMES[0]);
    main["theme"]["slide_layouts"]
        .as_array_mut()
        .unwrap()
        .push(layout);
    for (index, name) in NAMES.into_iter().enumerate() {
        let number = 156 + index;
        let mut slide = production.main["slides"][index].clone();
        rebase_resources(&mut slide, &names)?;
        import_presets(&mut slide, &production, presets, "picture-review-")?;
        slide["layout"] = json!(if index == 2 {
            "text-probe-layout-129"
        } else {
            movie_layout
        });
        slide["identifier"] = json!(format!("text-probe-slide-{number}"));
        slide["contents"]
            .as_array_mut()
            .unwrap()
            .retain_mut(|object| {
                if let Some(textbox) = object["object"].get_mut("textbox") {
                    textbox["text"]["paragraphs"][0]["contents"][0]["run"]["string"] = json!(name);
                    object["source_kind"] = json!("user");
                    object.as_object_mut().unwrap().remove("placeholder_info");
                    return true;
                }
                index != 2 || object["source_kind"] == "user"
            });
        if index == 2 {
            // Freeze the measured slide 158 negative control: APNG-as-image
            // was dropped by Keynote. Production now emits a movie instead.
            for object in slide["contents"].as_array_mut().unwrap() {
                if let Some(movie) = object["object"].as_object_mut().unwrap().remove("movie") {
                    object["object"]["image"] = json!({
                        "geometry":movie["geometry"],"resource":movie["resource"],
                        "is_placeholder":false,"opacity":movie["opacity"],
                        "description":movie["description"]
                    });
                }
            }
        }
        main["slides"].as_array_mut().unwrap().push(slide);
    }
    // Probe only: reuse the APNG image resource with p13b's free-movie fields.
    let mut slide = main["slides"][157].clone();
    slide["identifier"] = json!("text-probe-slide-159");
    for object in slide["contents"].as_array_mut().unwrap() {
        if let Some(textbox) = object["object"].get_mut("textbox") {
            textbox["text"]["paragraphs"][0]["contents"][0]["run"]["string"] =
                json!("p18b-apng-as-movie");
        }
        if let Some(image) = object["object"].as_object_mut().unwrap().remove("image") {
            let mut movie = main["slides"][151]["contents"][1]["object"]["movie"].clone();
            movie["resource"] = image["resource"].clone();
            object["object"]["movie"] = movie;
        }
    }
    main["slides"].as_array_mut().unwrap().push(slide);
    Ok(())
}

fn outline(x: f64, y: f64, w: f64, h: f64, r: f64) -> String {
    let right = x + w;
    let bottom = y + h;
    if r == 0.0 {
        return format!("M {x} {y} L {right} {y} L {right} {bottom} L {x} {bottom} Z");
    }
    let xr = x + r;
    let yr = y + r;
    let rr = right - r;
    let br = bottom - r;
    format!("M {xr} {y} L {rr} {y} A {r} {r} 0 0 1 {right} {yr} L {right} {br} A {r} {r} 0 0 1 {rr} {bottom} L {xr} {bottom} A {r} {r} 0 0 1 {x} {br} L {x} {yr} A {r} {r} 0 0 1 {xr} {y} Z")
}
