//! Pure, ordered capture planning and the total boundary for browser results.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::{
    links::{classify_link, LinkTarget},
    measure::{
        fragment_location, FontResolution, FontResolvedMeasurement, InvalidMeasurement,
        MeasurementLocation, Rect, ResolvedFont, ValidatedContent, ValidatedMeasurement,
        ValidatedPage, ValidatedParagraph,
    },
};

mod pixels;
pub use pixels::{InvalidPng, PixelHash, PngImage};

#[cfg_attr(any(test, feature = "ts-bindings"), derive(ts_rs::TS))]
#[cfg_attr(
    any(test, feature = "ts-bindings"),
    ts(export, export_to = "../../bindings/")
)]
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PptxPageIdentity {
    pub key: String,
    pub step: usize,
}

impl PptxPageIdentity {
    pub fn location(&self) -> MeasurementLocation {
        MeasurementLocation::page(&self.key, self.step)
    }
}

#[cfg_attr(any(test, feature = "ts-bindings"), derive(ts_rs::TS))]
#[cfg_attr(
    any(test, feature = "ts-bindings"),
    ts(export, export_to = "../../bindings/")
)]
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PptxRasterIdentity {
    pub key: String,
    pub step: usize,
    pub fragment: String,
}

impl PptxRasterIdentity {
    pub fn page(&self) -> PptxPageIdentity {
        PptxPageIdentity {
            key: self.key.clone(),
            step: self.step,
        }
    }

    fn slot(&self) -> &str {
        self.fragment
            .rsplit_once(':')
            .map_or(self.fragment.as_str(), |(slot, _)| slot)
    }

    fn unknown_location(&self) -> MeasurementLocation {
        MeasurementLocation::Fragment {
            key: self.key.clone(),
            step: self.step,
            slot: self.slot().into(),
            fragment: self.fragment.clone(),
            line: None,
        }
    }
}

/// Document-coordinate CSS pixels returned by the page, including ink overflow.
#[cfg_attr(any(test, feature = "ts-bindings"), derive(ts_rs::TS))]
#[cfg_attr(
    any(test, feature = "ts-bindings"),
    ts(export, export_to = "../../bindings/")
)]
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PptxCaptureClip {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl PptxCaptureClip {
    fn validate(self, location: &MeasurementLocation) -> Result<(), InvalidMeasurement> {
        if ![self.x, self.y, self.width, self.height]
            .iter()
            .all(|value| value.is_finite())
            || self.x < 0.0
            || self.y < 0.0
            || self.width <= 0.0
            || self.height <= 0.0
            || !(self.x + self.width).is_finite()
            || !(self.y + self.height).is_finite()
        {
            return Err(location.error(
                "capture clip requires finite, nonnegative origins and positive dimensions",
            ));
        }
        Ok(())
    }
}

#[cfg_attr(any(test, feature = "ts-bindings"), derive(ts_rs::TS))]
#[cfg_attr(
    any(test, feature = "ts-bindings"),
    ts(export, export_to = "../../bindings/")
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PptxDecorationKind {
    Gradient,
    Shadow,
    Image,
    Border,
    Radius,
    Fill,
    Generated,
    Outline,
    Filter,
    BackdropFilter,
    MixBlendMode,
    ListImage,
    PageNumberDecoration,
    ClipText,
    GeneratedDecoration,
    JoiningDecoration,
    BorderImage,
}

#[cfg_attr(any(test, feature = "ts-bindings"), derive(ts_rs::TS))]
#[cfg_attr(
    any(test, feature = "ts-bindings"),
    ts(export, export_to = "../../bindings/")
)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PptxDecorationDiagnostic {
    pub key: String,
    pub step: usize,
    #[serde(deserialize_with = "super::measure::required_option")]
    pub slot: Option<String>,
    #[serde(deserialize_with = "super::measure::required_option")]
    pub fragment: Option<String>,
    pub kind: PptxDecorationKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(any(test, feature = "ts-bindings"), ts(optional))]
    pub detail: Option<String>,
}

#[cfg_attr(any(test, feature = "ts-bindings"), derive(ts_rs::TS))]
#[cfg_attr(
    any(test, feature = "ts-bindings"),
    ts(export, export_to = "../../bindings/")
)]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PptxBackgroundPreparation {
    pub key: String,
    pub step: usize,
    pub clip: PptxCaptureClip,
    pub diagnostics: Vec<PptxDecorationDiagnostic>,
}

#[cfg_attr(any(test, feature = "ts-bindings"), derive(ts_rs::TS))]
#[cfg_attr(
    any(test, feature = "ts-bindings"),
    ts(export, export_to = "../../bindings/")
)]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PptxRasterPreparation {
    pub key: String,
    pub step: usize,
    pub fragment: String,
    pub clip: PptxCaptureClip,
    pub rect: PptxCaptureClip,
    pub overflow: Vec<PptxRasterOverflow>,
}

#[cfg_attr(any(test, feature = "ts-bindings"), derive(ts_rs::TS))]
#[cfg_attr(
    any(test, feature = "ts-bindings"),
    ts(export, export_to = "../../bindings/")
)]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PptxRasterOverflow {
    pub rect: PptxCaptureClip,
    pub scroll_width: f64,
    pub scroll_height: f64,
    pub client_width: f64,
    pub client_height: f64,
    #[serde(deserialize_with = "super::measure::required_option")]
    pub descendants_rect: Option<PptxCaptureClip>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum FontScript {
    Latin,
    EastAsian,
}

/// The first use supplies error context, including for unexpected result keys.
/// There is exactly one planned key per computed family and present script.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct FontProbeId {
    pub css_family: String,
    pub script: FontScript,
    pub location: MeasurementLocation,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FontProbe {
    pub id: FontProbeId,
    pub characters: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FontUsage {
    pub font: ResolvedFont,
    pub glyph_count: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FontProbeReport {
    pub fonts: Vec<FontUsage>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RasterCapture {
    pub id: PptxRasterIdentity,
    pub location: MeasurementLocation,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackgroundCapture {
    pub id: PptxPageIdentity,
}

#[derive(Clone, Copy, Debug)]
pub enum CaptureOperation<'a> {
    Probe(&'a FontProbe),
    Raster(&'a RasterCapture),
    Background(&'a BackgroundCapture),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiagnosticSeverity {
    Note,
    Warning,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DiagnosticKind {
    RasterizedFragment,
    Decoration {
        kind: PptxDecorationKind,
        detail: Option<String>,
    },
    PlainTextLink {
        href: String,
    },
    FontFallback {
        css_family: String,
        script: FontScript,
        selected: ResolvedFont,
        others: Vec<ResolvedFont>,
    },
    CustomFont {
        family: String,
    },
    PrivateSystemFont {
        family: String,
    },
    MissingPageNumber,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CaptureDiagnostic {
    pub location: MeasurementLocation,
    pub kind: DiagnosticKind,
}

impl CaptureDiagnostic {
    pub fn severity(&self) -> DiagnosticSeverity {
        match self.kind {
            DiagnosticKind::RasterizedFragment
            | DiagnosticKind::Decoration { .. }
            | DiagnosticKind::PlainTextLink { .. }
            | DiagnosticKind::FontFallback { .. } => DiagnosticSeverity::Note,
            DiagnosticKind::CustomFont { .. }
            | DiagnosticKind::PrivateSystemFont { .. }
            | DiagnosticKind::MissingPageNumber => DiagnosticSeverity::Warning,
        }
    }
}

pub type FontProbeResults = BTreeMap<FontProbeId, FontProbeReport>;
pub type RasterPngs = BTreeMap<PptxRasterIdentity, RasterPng>;
pub type BackgroundPngs = BTreeMap<PptxPageIdentity, BackgroundPng>;

#[derive(Clone, Debug)]
pub struct RasterPng {
    pub clip: PptxCaptureClip,
    pub png: PngImage,
}

#[derive(Clone, Debug)]
pub struct BackgroundPng {
    pub clip: PptxCaptureClip,
    pub png: PngImage,
    pub diagnostics: Vec<PptxDecorationDiagnostic>,
}

#[derive(Clone, Debug, Default)]
pub struct CaptureResults {
    pub fonts: FontProbeResults,
    pub rasters: RasterPngs,
    pub backgrounds: BackgroundPngs,
}

#[derive(Debug)]
pub struct RasterImage {
    capture: RasterPng,
    placement: Rect,
}

impl RasterImage {
    pub fn png(&self) -> &PngImage {
        &self.capture.png
    }
    pub fn clip(&self) -> PptxCaptureClip {
        self.capture.clip
    }
    /// Slide-relative ink geometry, translated from the returned document clip.
    pub fn placement(&self) -> Rect {
        self.placement
    }
}

/// Constructible only after exact coverage and geometry validation. Downstream
/// layout derivation consumes this value instead of untrusted result maps.
#[derive(Debug)]
pub struct CapturedImages {
    rasters: BTreeMap<PptxRasterIdentity, RasterImage>,
    backgrounds: BackgroundPngs,
}

impl CapturedImages {
    pub fn rasters(&self) -> &BTreeMap<PptxRasterIdentity, RasterImage> {
        &self.rasters
    }
    pub fn backgrounds(&self) -> &BackgroundPngs {
        &self.backgrounds
    }
}

#[derive(Debug)]
pub struct PlannedCapture<'a> {
    pub measurement: FontResolvedMeasurement<'a>,
    pub images: CapturedImages,
    pub diagnostics: Vec<CaptureDiagnostic>,
}

/// Owns the validated pairing. The sole operation iterator chains all probes,
/// all rasters, then all backgrounds; no independently reorderable phase lists
/// are exposed. Completing consumes the plan and validates every returned key.
#[derive(Debug)]
pub struct CapturePlan<'a> {
    measurement: ValidatedMeasurement<'a>,
    probes: Vec<FontProbe>,
    rasters: Vec<RasterCapture>,
    backgrounds: Vec<BackgroundCapture>,
    diagnostics: Vec<CaptureDiagnostic>,
}

impl<'a> CapturePlan<'a> {
    pub fn new(measurement: ValidatedMeasurement<'a>) -> Result<Self, InvalidMeasurement> {
        let mut characters =
            BTreeMap::<(&str, FontScript), (BTreeSet<char>, MeasurementLocation)>::new();
        let mut rasters = Vec::new();
        let mut backgrounds = Vec::new();
        let mut diagnostics = Vec::new();
        for page in measurement.pages() {
            let key = page.slide().key().as_str();
            backgrounds.push(BackgroundCapture {
                id: PptxPageIdentity {
                    key: key.into(),
                    step: page.step(),
                },
            });
            for slot in page.slots() {
                for fragment in slot.fragments() {
                    let location = fragment_location(
                        page.slide(),
                        page.step(),
                        slot.name().as_str(),
                        &fragment.measured().id,
                    );
                    match fragment.content() {
                        ValidatedContent::Text { paragraphs } => {
                            collect_paragraphs(
                                paragraphs,
                                &location,
                                &mut characters,
                                &mut diagnostics,
                            )?;
                        }
                        ValidatedContent::Table { rows, .. } => {
                            for row in rows {
                                for cell in row.cells() {
                                    for paragraph in cell.paragraphs() {
                                        collect_paragraphs(
                                            std::slice::from_ref(paragraph),
                                            &location,
                                            &mut characters,
                                            &mut diagnostics,
                                        )?;
                                    }
                                }
                            }
                        }
                        ValidatedContent::Picture { .. } => (),
                        ValidatedContent::Raster => {
                            rasters.push(RasterCapture {
                                id: PptxRasterIdentity {
                                    key: key.into(),
                                    step: page.step(),
                                    fragment: fragment.measured().id.clone(),
                                },
                                location: location.clone(),
                            });
                            diagnostics.push(CaptureDiagnostic {
                                location,
                                kind: DiagnosticKind::RasterizedFragment,
                            });
                        }
                    }
                }
            }
            let location = MeasurementLocation::PageNumber {
                key: key.into(),
                step: page.step(),
            };
            if let Some(number) = page.page_number() {
                collect_characters(
                    &number.style.font_family,
                    &number.text,
                    &location,
                    &mut characters,
                );
            } else if page.page_number_enabled() {
                diagnostics.push(CaptureDiagnostic {
                    location,
                    kind: DiagnosticKind::MissingPageNumber,
                });
            }
        }
        let mut probes = Vec::new();
        for (family, location) in measurement.used_font_locations() {
            if !characters.contains_key(&(family, FontScript::Latin))
                && !characters.contains_key(&(family, FontScript::EastAsian))
            {
                return Err(location.error(format!(
                    "used CSS family {family:?} has no deck characters to probe"
                )));
            }
            for script in [FontScript::Latin, FontScript::EastAsian] {
                if let Some((text, location)) = characters.remove(&(family, script)) {
                    probes.push(FontProbe {
                        id: FontProbeId {
                            css_family: family.into(),
                            script,
                            location,
                        },
                        characters: text.into_iter().collect(),
                    });
                }
            }
        }
        Ok(Self {
            measurement,
            probes,
            rasters,
            backgrounds,
            diagnostics,
        })
    }

    pub fn operations(&self) -> impl Iterator<Item = CaptureOperation<'_>> {
        self.probes
            .iter()
            .map(CaptureOperation::Probe)
            .chain(self.rasters.iter().map(CaptureOperation::Raster))
            .chain(self.backgrounds.iter().map(CaptureOperation::Background))
    }

    pub fn complete(
        self,
        mut results: CaptureResults,
    ) -> Result<PlannedCapture<'a>, InvalidMeasurement> {
        self.validate_coverage(&results)?;
        let mut diagnostics = self.diagnostics;
        let fonts = resolve_fonts(
            &self.measurement,
            &self.probes,
            &results.fonts,
            &mut diagnostics,
        )?;
        let canvas = self.measurement.canvas();
        for background in &self.backgrounds {
            let captured = &results.backgrounds[&background.id];
            let location = background.id.location();
            captured.clip.validate(&location)?;
            if captured.clip.width != canvas.w || captured.clip.height != canvas.h {
                return Err(location.error("background PNG clip differs from the logical canvas"));
            }
            let scale_x = f64::from(captured.png.width()) / captured.clip.width;
            let scale_y = f64::from(captured.png.height()) / captured.clip.height;
            if (scale_x - scale_y).abs() > 1e-6 {
                return Err(
                    location.error("background PNG dimensions have inconsistent capture scales")
                );
            }
            let page = self
                .measurement
                .pages()
                .find(|page| {
                    page.slide().key().as_str() == background.id.key
                        && page.step() == background.id.step
                })
                .expect("background plan comes from the validated pages");
            let mut seen = BTreeSet::new();
            for decoration in &captured.diagnostics {
                let location = decoration_location(page, decoration)?;
                if seen.insert((location.clone(), decoration.kind)) {
                    diagnostics.push(CaptureDiagnostic {
                        location,
                        kind: DiagnosticKind::Decoration {
                            kind: decoration.kind,
                            detail: decoration.detail.clone(),
                        },
                    });
                }
            }
        }
        let mut rasters = BTreeMap::new();
        for raster in self.rasters {
            let captured = results
                .rasters
                .remove(&raster.id)
                .expect("raster result coverage was validated");
            captured.clip.validate(&raster.location)?;
            let background = &results.backgrounds[&raster.id.page()];
            let clip = captured.clip;
            let base = background.clip;
            if clip.x < base.x
                || clip.y < base.y
                || clip.x + clip.width > base.x + base.width
                || clip.y + clip.height > base.y + base.height
            {
                return Err(raster
                    .location
                    .error("raster PNG ink clip is outside its page"));
            }
            // All captures share the same document's device scale. Compare both
            // axes so a distorted or incorrectly clipped result cannot enter layout.
            let scale_x = f64::from(background.png.width()) / base.width;
            let scale_y = f64::from(background.png.height()) / base.height;
            if (scale_x - scale_y).abs() > 1e-6
                || (f64::from(captured.png.width()) - clip.width * scale_x).abs() > 1e-6
                || (f64::from(captured.png.height()) - clip.height * scale_y).abs() > 1e-6
            {
                return Err(raster
                    .location
                    .error("raster PNG dimensions differ from ink clip times capture scale"));
            }
            rasters.insert(
                raster.id,
                RasterImage {
                    placement: Rect {
                        x: clip.x - base.x,
                        y: clip.y - base.y,
                        w: clip.width,
                        h: clip.height,
                    },
                    capture: captured,
                },
            );
        }
        Ok(PlannedCapture {
            measurement: self.measurement.with_fonts(fonts)?,
            images: CapturedImages {
                rasters,
                backgrounds: results.backgrounds,
            },
            diagnostics,
        })
    }

    fn validate_coverage(&self, results: &CaptureResults) -> Result<(), InvalidMeasurement> {
        for id in results.fonts.keys() {
            if !self.probes.iter().any(|probe| probe.id == *id) {
                return Err(id.location.error(format!(
                    "extra font probe result for {:?} {:?}",
                    id.css_family, id.script
                )));
            }
        }
        for probe in &self.probes {
            if !results.fonts.contains_key(&probe.id) {
                return Err(probe.id.location.error(format!(
                    "missing font probe result for {:?} {:?}",
                    probe.id.css_family, probe.id.script
                )));
            }
        }
        for id in results.rasters.keys() {
            if !self.rasters.iter().any(|raster| raster.id == *id) {
                let location = self
                    .measurement
                    .pages()
                    .find(|page| page.slide().key().as_str() == id.key && page.step() == id.step)
                    .map_or_else(
                        || id.unknown_location(),
                        |page| {
                            fragment_location(page.slide(), page.step(), id.slot(), &id.fragment)
                        },
                    );
                return Err(location.error("extra raster PNG"));
            }
        }
        for raster in &self.rasters {
            if !results.rasters.contains_key(&raster.id) {
                return Err(raster.location.error("missing raster PNG"));
            }
        }
        for id in results.backgrounds.keys() {
            if !self
                .backgrounds
                .iter()
                .any(|background| background.id == *id)
            {
                return Err(id.location().error("extra background PNG"));
            }
        }
        for background in &self.backgrounds {
            if !results.backgrounds.contains_key(&background.id) {
                return Err(background.id.location().error("missing background PNG"));
            }
        }
        Ok(())
    }
}

fn collect_characters<'a>(
    family: &'a str,
    text: &str,
    location: &MeasurementLocation,
    characters: &mut BTreeMap<(&'a str, FontScript), (BTreeSet<char>, MeasurementLocation)>,
) {
    for character in text.chars() {
        let script = if east_asian(character) {
            FontScript::EastAsian
        } else {
            FontScript::Latin
        };
        characters
            .entry((family, script))
            .or_insert_with(|| (BTreeSet::new(), location.clone()))
            .0
            .insert(character);
    }
}

fn east_asian(character: char) -> bool {
    matches!(character, '\u{1100}'..='\u{11ff}' | '\u{2e80}'..='\u{a4cf}' | '\u{a960}'..='\u{a97f}'
        | '\u{ac00}'..='\u{d7ff}' | '\u{f900}'..='\u{faff}' | '\u{fe30}'..='\u{fe4f}'
        | '\u{ff01}'..='\u{ff60}' | '\u{ff65}'..='\u{ffef}' | '\u{16fe0}'..='\u{18dff}'
        | '\u{1aff0}'..='\u{1b2ff}' | '\u{1f200}'..='\u{1f2ff}' | '\u{20000}'..='\u{323af}')
}

fn collect_paragraphs<'a>(
    paragraphs: &[ValidatedParagraph<'a>],
    location: &MeasurementLocation,
    characters: &mut BTreeMap<(&'a str, FontScript), (BTreeSet<char>, MeasurementLocation)>,
    diagnostics: &mut Vec<CaptureDiagnostic>,
) -> Result<(), InvalidMeasurement> {
    for paragraph in paragraphs {
        for run in paragraph.runs() {
            collect_characters(&run.style.font_family, &run.text, location, characters);
            if let Some(href) = &run.href {
                match classify_link(href)
                    .map_err(|error| location.error(format!("invalid link {href:?}: {error}")))?
                {
                    LinkTarget::External(_) => (),
                    LinkTarget::PlainText => {
                        let diagnostic = CaptureDiagnostic {
                            location: location.clone(),
                            kind: DiagnosticKind::PlainTextLink { href: href.clone() },
                        };
                        if !diagnostics.contains(&diagnostic) {
                            diagnostics.push(diagnostic);
                        }
                    }
                }
            }
        }
    }
    Ok(())
}

fn resolve_fonts(
    measurement: &ValidatedMeasurement<'_>,
    probes: &[FontProbe],
    reports: &FontProbeResults,
    diagnostics: &mut Vec<CaptureDiagnostic>,
) -> Result<Vec<FontResolution>, InvalidMeasurement> {
    let mut selected = BTreeMap::new();
    let mut custom_warned = BTreeSet::new();
    let mut private_warned = BTreeSet::new();
    for probe in probes {
        let location = &probe.id.location;
        let mut usage = reports[&probe.id]
            .fonts
            .iter()
            .filter(|usage| usage.glyph_count > 0)
            .collect::<Vec<_>>();
        // Counts describe platform fonts, not combined families. Keep every
        // reported font (and its custom flag) when listing fallback glyphs.
        usage.sort_by(|a, b| {
            b.glyph_count
                .cmp(&a.glyph_count)
                .then_with(|| a.font.family.as_str().cmp(b.font.family.as_str()))
                .then_with(|| b.font.custom.cmp(&a.font.custom))
        });
        let fonts = usage
            .into_iter()
            .map(|usage| usage.font.clone())
            .collect::<Vec<_>>();
        let Some(font) = fonts.first() else {
            return Err(location.error(format!(
                "font probe {:?} {:?} reported no drawn glyphs",
                probe.id.css_family, probe.id.script
            )));
        };
        if fonts.len() > 1 {
            diagnostics.push(CaptureDiagnostic {
                location: location.clone(),
                kind: DiagnosticKind::FontFallback {
                    css_family: probe.id.css_family.clone(),
                    script: probe.id.script,
                    selected: font.clone(),
                    others: fonts[1..].to_vec(),
                },
            });
        }
        for font in &fonts {
            let family = font.family.as_str();
            if font.custom && custom_warned.insert(family.to_owned()) {
                diagnostics.push(CaptureDiagnostic {
                    location: location.clone(),
                    kind: DiagnosticKind::CustomFont {
                        family: family.into(),
                    },
                });
            }
            if family.starts_with('.') && private_warned.insert(family.to_owned()) {
                diagnostics.push(CaptureDiagnostic {
                    location: location.clone(),
                    kind: DiagnosticKind::PrivateSystemFont {
                        family: family.into(),
                    },
                });
            }
        }
        selected.insert(
            (probe.id.css_family.as_str(), probe.id.script),
            font.clone(),
        );
    }
    measurement
        .used_font_locations()
        .map(|(family, location)| {
            let latin = selected.get(&(family, FontScript::Latin));
            let east_asian = selected.get(&(family, FontScript::EastAsian));
            // A family containing only CJK still needs DrawingML's required Latin
            // entry. Reuse its actual CJK resolution without inventing probe text.
            let latin = latin.or(east_asian).ok_or_else(|| {
                location.error(format!(
                    "used CSS family {family:?} has no deck characters to probe"
                ))
            })?;
            Ok(FontResolution {
                css_family: family.into(),
                latin: latin.clone(),
                east_asian: east_asian.cloned(),
            })
        })
        .collect()
}

fn decoration_location(
    page: &ValidatedPage<'_>,
    diagnostic: &PptxDecorationDiagnostic,
) -> Result<MeasurementLocation, InvalidMeasurement> {
    let key = page.slide().key().as_str();
    let page_location = MeasurementLocation::page(&diagnostic.key, diagnostic.step);
    if diagnostic.key != key || diagnostic.step != page.step() {
        return Err(
            page_location.error("decoration diagnostic belongs to a different background page")
        );
    }
    match (&diagnostic.slot, &diagnostic.fragment) {
        (None, None) => Ok(page_location),
        (None, Some(_)) => {
            Err(page_location.error("decoration diagnostic has a fragment without a slot"))
        }
        (Some(slot), fragment) => {
            let location = match fragment {
                Some(fragment) => fragment_location(page.slide(), page.step(), slot, fragment),
                None => MeasurementLocation::slot(key, page.step(), slot),
            };
            let measured_slot = page
                .slots()
                .find(|candidate| candidate.name().as_str() == slot)
                .ok_or_else(|| location.error("decoration diagnostic names an unknown slot"))?;
            if let Some(fragment) = fragment {
                if !measured_slot
                    .fragments()
                    .any(|candidate| candidate.measured().id == *fragment)
                {
                    return Err(location.error("decoration diagnostic names an unknown fragment"));
                }
            }
            Ok(location)
        }
    }
}
