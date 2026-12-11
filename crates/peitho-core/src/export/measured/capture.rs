//! Pure, ordered capture planning and the total boundary for browser results.

use super::script::{self, east_asian};

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::{
    font_names::{FontNameFacts, FontNameReason, ReportedFont},
    links::PlainTextReason,
    measure::{
        fragment_location, ExportCanvas, FontResolution, FontResolvedMeasurement,
        InvalidMeasurement, MeasuredRunStyle, MeasurementLocation, Rect, ResolvedFont,
        ValidatedContent, ValidatedMeasurement, ValidatedPage,
    },
};

mod pixels;
use pixels::RasterPixels;
pub use pixels::{InvalidPng, PixelHash, PngImage};

#[cfg_attr(any(test, feature = "ts-bindings"), derive(ts_rs::TS))]
#[cfg_attr(
    any(test, feature = "ts-bindings"),
    ts(export, export_to = "../../bindings/")
)]
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExportPageIdentity {
    pub key: String,
    pub step: usize,
}

impl ExportPageIdentity {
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
pub struct ExportRasterIdentity {
    pub key: String,
    pub step: usize,
    pub fragment: String,
}

impl ExportRasterIdentity {
    pub fn page(&self) -> ExportPageIdentity {
        ExportPageIdentity {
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
pub struct ExportCaptureClip {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl ExportCaptureClip {
    fn validate(self, location: &MeasurementLocation) -> Result<(), InvalidMeasurement> {
        self.validate_bounds(location, false)
    }

    fn validate_bounds(
        self,
        location: &MeasurementLocation,
        allow_empty: bool,
    ) -> Result<(), InvalidMeasurement> {
        if ![self.x, self.y, self.width, self.height]
            .iter()
            .all(|value| value.is_finite())
            || self.x < 0.0
            || self.y < 0.0
            || self.width < 0.0
            || self.height < 0.0
            || (!allow_empty && (self.width == 0.0 || self.height == 0.0))
            || !(self.x + self.width).is_finite()
            || !(self.y + self.height).is_finite()
        {
            return Err(location.error(
                "capture clip requires finite, nonnegative origins and positive dimensions",
            ));
        }
        Ok(())
    }

    /// Check the measured section before Chrome rejects an empty screenshot.
    /// Completion repeats this guard for executors that supply their own PNGs.
    pub fn validate_background(
        self,
        canvas: ExportCanvas,
        location: &MeasurementLocation,
    ) -> Result<(), InvalidMeasurement> {
        self.validate_bounds(location, true)?;
        if self.width != canvas.w || self.height != canvas.h {
            return Err(location
                .error("background PNG clip differs from the logical canvas")
                .with_help("The theme must size .peitho-slide to the logical canvas with width: var(--peitho-canvas-width) and height: var(--peitho-canvas-height), as the base theme does."));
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
pub enum ExportDecorationKind {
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
pub struct ExportDecorationDiagnostic {
    pub key: String,
    pub step: usize,
    #[serde(deserialize_with = "super::measure::required_option")]
    pub slot: Option<String>,
    #[serde(deserialize_with = "super::measure::required_option")]
    pub fragment: Option<String>,
    pub kind: ExportDecorationKind,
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
pub struct ExportBackgroundPreparation {
    pub key: String,
    pub step: usize,
    pub clip: ExportCaptureClip,
    pub diagnostics: Vec<ExportDecorationDiagnostic>,
}

#[cfg_attr(any(test, feature = "ts-bindings"), derive(ts_rs::TS))]
#[cfg_attr(
    any(test, feature = "ts-bindings"),
    ts(export, export_to = "../../bindings/")
)]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExportRasterPreparation {
    pub key: String,
    pub step: usize,
    pub fragment: String,
    pub clip: ExportCaptureClip,
    pub rect: ExportCaptureClip,
    pub overflow: Vec<ExportRasterOverflow>,
    /// CSSOM cannot measure an outside marker. Capture conservatively and trim
    /// its transparent pixels before the image can acquire a placement.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[cfg_attr(any(test, feature = "ts-bindings"), ts(as = "Option<bool>", optional))]
    pub trim: bool,
}

#[cfg_attr(any(test, feature = "ts-bindings"), derive(ts_rs::TS))]
#[cfg_attr(
    any(test, feature = "ts-bindings"),
    ts(export, export_to = "../../bindings/")
)]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExportRasterOverflow {
    pub rect: ExportCaptureClip,
    pub scroll_width: f64,
    pub scroll_height: f64,
    pub client_width: f64,
    pub client_height: f64,
    #[serde(deserialize_with = "super::measure::required_option")]
    pub descendants_rect: Option<ExportCaptureClip>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum FontScript {
    Latin,
    EastAsian,
}

/// The measurement wire records bold/italic, rather than numeric CSS weights.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct FontVariant {
    pub bold: bool,
    pub italic: bool,
}

impl FontVariant {
    fn from_style(style: &MeasuredRunStyle) -> Self {
        Self {
            bold: style.bold,
            italic: style.italic,
        }
    }
}

impl std::fmt::Display for FontVariant {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} {}",
            if self.italic { "italic" } else { "normal" },
            if self.bold { 700 } else { 400 }
        )
    }
}

/// The first use supplies slide language and error context, including for unexpected result keys.
/// There is one planned key per computed family, probed script and used variant.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct FontProbeId {
    pub css_family: String,
    pub script: FontScript,
    pub variant: FontVariant,
    pub location: MeasurementLocation,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FontProbe {
    pub id: FontProbeId,
    pub characters: String,
    /// Deck occurrences, including repeated characters, rather than unique glyphs.
    pub character_count: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FontUsage {
    pub font: ReportedFont,
    pub glyph_count: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FontProbeReport {
    pub fonts: Vec<FontUsage>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RasterCapture {
    pub id: ExportRasterIdentity,
    pub location: MeasurementLocation,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackgroundCapture {
    pub id: ExportPageIdentity,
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

/// Facts observed before measurement, accepted by the production capture plan.
/// This boundary cannot inject capture, derivation or package diagnostics.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PreMeasurementDiagnostic {
    NetworkIdleTimeout {
        budget: std::time::Duration,
        in_flight_urls: Vec<String>,
    },
}

impl From<PreMeasurementDiagnostic> for CaptureDiagnostic {
    fn from(diagnostic: PreMeasurementDiagnostic) -> Self {
        match diagnostic {
            PreMeasurementDiagnostic::NetworkIdleTimeout {
                budget,
                in_flight_urls,
            } => Self {
                location: MeasurementLocation::Deck,
                kind: DiagnosticKind::NetworkIdleTimeout {
                    budget,
                    in_flight_urls,
                },
            },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum DiagnosticKind {
    UnconfirmedWebfontFamily {
        family: String,
        reason: FontNameReason,
    },
    NetworkIdleTimeout {
        budget: std::time::Duration,
        in_flight_urls: Vec<String>,
    },
    AdjacentOrderedLists,
    ListLevelClamped {
        list: usize,
    },
    ForbiddenXmlCharacters {
        characters: Vec<char>,
    },
    UnfilledSlot {
        layout: String,
        slot: String,
    },
    RasterizedFragment {
        reason: Option<super::measure::FragmentRasterReason>,
    },
    RasterizedSlot {
        reasons: Vec<super::measure::SlotRasterReason>,
    },
    HiddenFragment,
    RasterizedTable {
        reason: super::measure::TableRasterReason,
    },
    Decoration {
        kind: ExportDecorationKind,
        detail: Option<String>,
    },
    PlainTextLink {
        href: String,
        reason: PlainTextReason,
    },
    FontFallback {
        css_family: String,
        script: FontScript,
        variant: FontVariant,
        selected: ResolvedFont,
        others: Vec<ResolvedFont>,
    },
    FontVariant {
        css_family: String,
        script: FontScript,
        variant: FontVariant,
        actual: ResolvedFont,
        selected: ResolvedFont,
    },
    CustomFont {
        family: String,
    },
    PrivateSystemFont {
        family: String,
    },
    MissingPageNumber {
        pages: usize,
        first: MeasurementLocation,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CaptureDiagnostic {
    pub location: MeasurementLocation,
    pub kind: DiagnosticKind,
}

impl CaptureDiagnostic {
    pub fn severity(&self) -> DiagnosticSeverity {
        match self.kind {
            DiagnosticKind::UnconfirmedWebfontFamily { .. }
            | DiagnosticKind::NetworkIdleTimeout { .. }
            | DiagnosticKind::RasterizedFragment { .. }
            | DiagnosticKind::RasterizedSlot { .. }
            | DiagnosticKind::HiddenFragment
            | DiagnosticKind::RasterizedTable { .. }
            | DiagnosticKind::UnfilledSlot { .. }
            | DiagnosticKind::Decoration { .. }
            | DiagnosticKind::PlainTextLink { .. }
            | DiagnosticKind::FontFallback { .. }
            | DiagnosticKind::FontVariant { .. }
            | DiagnosticKind::ListLevelClamped { .. }
            | DiagnosticKind::ForbiddenXmlCharacters { .. } => DiagnosticSeverity::Note,
            DiagnosticKind::AdjacentOrderedLists
            | DiagnosticKind::CustomFont { .. }
            | DiagnosticKind::PrivateSystemFont { .. }
            | DiagnosticKind::MissingPageNumber { .. } => DiagnosticSeverity::Warning,
        }
    }
}

pub type FontProbeResults = BTreeMap<FontProbeId, FontProbeReport>;
pub type RasterPngs = BTreeMap<ExportRasterIdentity, RasterPng>;
pub type BackgroundPngs = BTreeMap<ExportPageIdentity, BackgroundPng>;

#[derive(Clone, Debug)]
pub struct RasterPng {
    clip: ExportCaptureClip,
    png: RasterPixels,
}

impl RasterPng {
    /// The preparation and its bytes cross the boundary together. Executors
    /// cannot bypass a requested trim by constructing an exact-pixel result.
    pub fn from_capture(
        preparation: &ExportRasterPreparation,
        bytes: Vec<u8>,
    ) -> Result<Self, InvalidPng> {
        Ok(Self {
            clip: preparation.clip,
            png: RasterPixels::decode(bytes, preparation.trim)?,
        })
    }

    pub fn clip(&self) -> ExportCaptureClip {
        self.clip
    }
}

#[derive(Clone, Debug)]
pub struct BackgroundPng {
    pub clip: ExportCaptureClip,
    pub png: PngImage,
    pub diagnostics: Vec<ExportDecorationDiagnostic>,
}

pub(super) mod results {
    use super::{BackgroundPngs, FontProbeResults, RasterPngs};

    #[derive(Clone, Debug, Default)]
    pub struct CaptureResults {
        pub fonts: FontProbeResults,
        pub rasters: RasterPngs,
        pub backgrounds: BackgroundPngs,
    }
}
use results::CaptureResults;

#[derive(Debug)]
pub struct RasterImage {
    capture: PlacedRasterPng,
    placement: Rect,
}

/// Only completion constructs this type, after consuming NeedsTrim pixels.
#[derive(Debug)]
struct PlacedRasterPng {
    clip: ExportCaptureClip,
    png: PngImage,
}

impl RasterImage {
    pub fn png(&self) -> &PngImage {
        &self.capture.png
    }
    pub fn clip(&self) -> ExportCaptureClip {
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
    rasters: BTreeMap<ExportRasterIdentity, RasterImage>,
    backgrounds: BackgroundPngs,
}

impl CapturedImages {
    pub fn rasters(&self) -> &BTreeMap<ExportRasterIdentity, RasterImage> {
        &self.rasters
    }
    pub fn backgrounds(&self) -> &BackgroundPngs {
        &self.backgrounds
    }
}

/// An index minted only by a capture plan for its raster operation order.
#[doc(hidden)]
#[derive(Clone, Copy, Debug)]
pub struct RasterKey(usize);

/// An index minted only by a capture plan for its page/background order.
#[doc(hidden)]
#[derive(Clone, Copy, Debug)]
pub struct BackgroundKey(usize);

/// A completed capture owns its measurement, images and diagnostics together.
/// None of the three can be replaced with another plan's results.
///
/// ```compile_fail
/// use peitho_core::export::measured::capture::PlannedCapture;
/// fn mix<'a>(a: &mut PlannedCapture<'a>, b: PlannedCapture<'a>) {
///     a.images = b.images;
/// }
/// ```
///
/// ```no_run
/// use peitho_core::export::measured::capture::PlannedCapture;
/// fn mix<'a>(a: &mut PlannedCapture<'a>, b: PlannedCapture<'a>) {
///     *a = b;
/// }
/// ```
///
/// Export diagnostics are exposed only through the emitter output:
///
/// ```compile_fail
/// use peitho_core::export::measured::capture::PlannedCapture;
/// fn print_early(capture: &PlannedCapture<'_>) {
///     let _ = capture.diagnostics();
/// }
/// ```
///
/// ```no_run
/// use peitho_core::export::measured::capture::PlannedCapture;
/// fn print_early(capture: &PlannedCapture<'_>) {
///     let _ = peitho_core::export::measured::test_support::PlannedCaptureTestExt::diagnostics(capture);
/// }
/// ```
#[derive(Debug)]
pub struct PlannedCapture<'a> {
    measurement: FontResolvedMeasurement<'a, RasterKey, BackgroundKey>,
    raster_order: Vec<ExportRasterIdentity>,
    background_order: Vec<ExportPageIdentity>,
    images: CapturedImages,
    diagnostics: Vec<CaptureDiagnostic>,
    #[cfg(feature = "export-test-support")]
    probe_reports: Vec<(FontProbe, FontProbeReport)>,
}

impl<'a> PlannedCapture<'a> {
    pub fn measurement(&self) -> &FontResolvedMeasurement<'a, RasterKey, BackgroundKey> {
        &self.measurement
    }
    // Keys travel inside this capture's sealed measurement; derivation cannot
    // manufacture an identity or ask for an unplanned capture.
    pub(crate) fn raster(&self, key: RasterKey) -> &RasterImage {
        &self.images.rasters[&self.raster_order[key.0]]
    }
    pub(crate) fn background(&self, key: BackgroundKey) -> &BackgroundPng {
        &self.images.backgrounds[&self.background_order[key.0]]
    }
    pub fn images(&self) -> &CapturedImages {
        &self.images
    }
    #[cfg(feature = "export-test-support")]
    pub(super) fn probe_reports(&self) -> &[(FontProbe, FontProbeReport)] {
        &self.probe_reports
    }
    pub(crate) fn diagnostics(&self) -> &[CaptureDiagnostic] {
        &self.diagnostics
    }
}

/// I/O for one planned operation. Core owns the order and result identities;
/// an executor supplies only the response to the request it receives.
pub trait CaptureExecutor {
    type Error;
    fn probe(&mut self, probe: &FontProbe) -> Result<FontProbeReport, Self::Error>;
    fn raster(&mut self, raster: &RasterCapture) -> Result<RasterPng, Self::Error>;
    fn background(&mut self, background: &BackgroundCapture) -> Result<BackgroundPng, Self::Error>;
}

#[derive(Debug)]
pub enum CaptureExecutionError<E> {
    Capture {
        location: MeasurementLocation,
        source: E,
    },
    Measurement(InvalidMeasurement),
}
impl<E: std::fmt::Display> std::fmt::Display for CaptureExecutionError<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Capture { location, source } => write!(f, "{location}: {source}"),
            Self::Measurement(error) => error.fmt(f),
        }
    }
}
impl<E: std::error::Error + 'static> std::error::Error for CaptureExecutionError<E> {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(match self {
            Self::Capture { source, .. } => source,
            Self::Measurement(error) => error,
        })
    }
}

/// Owns the validated pairing. The sole operation iterator chains all probes,
/// all rasters, then all backgrounds; no independently reorderable phase lists
/// are exposed. Completing consumes the plan and validates every returned key.
///
/// Raw result sets cannot be supplied by a production caller:
///
/// ```compile_fail
/// use peitho_core::export::measured::capture::{CapturePlan, CaptureDiagnostic};
/// fn arbitrary_diagnostic(plan: CapturePlan<'_>, diagnostic: CaptureDiagnostic) {
///     plan.with_pre_measurement_diagnostic(Some(diagnostic));
/// }
/// ```
///
/// ```compile_fail
/// use peitho_core::export::measured::capture::CapturePlan;
/// fn foreign_results(plan: CapturePlan<'_>) {
///     let _ = plan.complete(Default::default());
/// }
/// ```
///
/// ```no_run
/// use peitho_core::export::measured::capture::CapturePlan;
/// fn foreign_results(plan: CapturePlan<'_>) {
///     let _ = peitho_core::export::measured::test_support::CapturePlanTestExt::complete(plan, Default::default());
/// }
/// ```
#[derive(Debug)]
pub struct CapturePlan<'a> {
    font_names: FontNameFacts,
    measurement: ValidatedMeasurement<'a, RasterKey, BackgroundKey>,
    probes: Vec<FontProbe>,
    rasters: Vec<RasterCapture>,
    backgrounds: Vec<BackgroundCapture>,
    diagnostics: Vec<CaptureDiagnostic>,
    device_scale: f64,
}

impl<'a> CapturePlan<'a> {
    /// Carry readiness diagnostics through the same final stream and dedupe as
    /// planning, capture, derivation and emission diagnostics.
    pub fn with_pre_measurement_diagnostic(
        mut self,
        diagnostic: Option<PreMeasurementDiagnostic>,
    ) -> Self {
        self.diagnostics
            .splice(0..0, diagnostic.map(CaptureDiagnostic::from));
        self
    }

    pub fn new(
        measurement: ValidatedMeasurement<'a>,
        device_scale: f64,
        read_fonts: impl FnOnce() -> Vec<(std::path::PathBuf, Vec<u8>)>,
    ) -> Result<Self, InvalidMeasurement> {
        if !device_scale.is_finite() || device_scale <= 0.0 || device_scale.fract() != 0.0 {
            return Err(MeasurementLocation::Deck
                .error("capture device scale must be a finite, positive integer"));
        }
        let mut characters = ProbeCharacters::new();
        let mut rasters = Vec::new();
        let mut backgrounds = Vec::new();
        // Each binding registers the capture it indexes. No other walk assigns
        // keys or needs to reproduce the operation order.
        let measurement = measurement.bind_captures(
            |slide, step, fragment, location| {
                let key = RasterKey(rasters.len());
                rasters.push(RasterCapture {
                    id: ExportRasterIdentity {
                        key: slide.key().as_str().into(),
                        step,
                        fragment: fragment.into(),
                    },
                    location,
                });
                key
            },
            |slide, step| {
                let key = BackgroundKey(backgrounds.len());
                backgrounds.push(BackgroundCapture {
                    id: ExportPageIdentity {
                        key: slide.key().as_str().into(),
                        step,
                    },
                });
                key
            },
        );
        let mut diagnostics = Vec::new();
        let mut missing_page_numbers = None;
        for page in measurement.pages() {
            let key = page.slide().key().as_str();
            for slot in page.slots() {
                if let Some(raster) = slot.raster() {
                    diagnostics.push(CaptureDiagnostic {
                        location: MeasurementLocation::slot(key, page.step(), slot.name().as_str()),
                        kind: DiagnosticKind::RasterizedSlot {
                            reasons: raster.measured.reasons.clone(),
                        },
                    });
                    for fragment in &raster.fragments {
                        if fragment.hidden {
                            diagnostics.push(CaptureDiagnostic {
                                location: fragment_location(
                                    page.slide(),
                                    page.step(),
                                    slot.name().as_str(),
                                    fragment.id,
                                ),
                                kind: DiagnosticKind::HiddenFragment,
                            });
                        }
                    }
                }
                for fragment in slot.fragments() {
                    let location = fragment_location(
                        page.slide(),
                        page.step(),
                        slot.name().as_str(),
                        fragment.id(),
                    );
                    for run in fragment.runs() {
                        collect_characters(run.style(), run.text(), &location, &mut characters);
                        if let Some(diagnostic) = run.plain_text_link_diagnostic(&location) {
                            diagnostics.push(diagnostic);
                        }
                    }
                    match fragment.content() {
                        ValidatedContent::Text { .. }
                        | ValidatedContent::Table { .. }
                        | ValidatedContent::FramelessText
                        | ValidatedContent::Picture { .. } => (),
                        ValidatedContent::Hidden => diagnostics.push(CaptureDiagnostic {
                            location,
                            kind: DiagnosticKind::HiddenFragment,
                        }),
                        ValidatedContent::Raster { reason, .. } => {
                            diagnostics.push(CaptureDiagnostic {
                                location,
                                kind: match reason {
                                    Some(super::measure::RasterReason::Table(reason)) => {
                                        DiagnosticKind::RasterizedTable { reason: *reason }
                                    }
                                    Some(super::measure::RasterReason::Fragment(reason)) => {
                                        DiagnosticKind::RasterizedFragment {
                                            reason: Some(reason.clone()),
                                        }
                                    }
                                    None => DiagnosticKind::RasterizedFragment { reason: None },
                                },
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
                    &number.style,
                    &number.text.plain_text(),
                    &location,
                    &mut characters,
                );
            } else if page.page_number_enabled() {
                let (pages, _) = missing_page_numbers.get_or_insert((0, location));
                *pages += 1;
            }
            collect_characters(
                &page.root_style().style,
                "",
                &MeasurementLocation::page(key, page.step()),
                &mut characters,
            );
        }
        if let Some((pages, first)) = missing_page_numbers {
            diagnostics.push(CaptureDiagnostic {
                location: MeasurementLocation::Deck,
                kind: DiagnosticKind::MissingPageNumber { pages, first },
            });
        }
        let mut probes = Vec::new();
        for (family, _) in measurement.used_font_locations() {
            let keys = characters
                .keys()
                .filter(|(name, _, _)| *name == family)
                .copied()
                .collect::<Vec<_>>();
            for (_, script, variant) in keys {
                if let Some(mut text) = characters.remove(&(family, script, variant)) {
                    if text.characters.is_empty() {
                        // Every used variant needs a measured Latin family, even
                        // with only East Asian text or empty runs. A has weight 0.
                        text.characters.insert('A');
                    }
                    probes.push(FontProbe {
                        id: FontProbeId {
                            css_family: family.into(),
                            script,
                            variant,
                            location: text.location,
                        },
                        characters: text.characters.into_iter().collect(),
                        character_count: text.count,
                    });
                }
            }
        }
        Ok(Self {
            font_names: FontNameFacts::from_files(read_fonts()),
            measurement,
            probes,
            rasters,
            backgrounds,
            diagnostics,
            device_scale,
        })
    }

    pub fn device_scale(&self) -> f64 {
        self.device_scale
    }

    pub fn canvas(&self) -> ExportCanvas {
        self.measurement.canvas()
    }

    pub fn operations(&self) -> impl Iterator<Item = CaptureOperation<'_>> {
        self.probes
            .iter()
            .map(CaptureOperation::Probe)
            .chain(self.rasters.iter().map(CaptureOperation::Raster))
            .chain(self.backgrounds.iter().map(CaptureOperation::Background))
    }

    /// Execute the ordered plan and seal the responses before returning them.
    /// Raw result maps never cross this public boundary.
    pub fn execute<E: CaptureExecutor>(
        self,
        executor: &mut E,
    ) -> Result<PlannedCapture<'a>, CaptureExecutionError<E::Error>> {
        let mut results = CaptureResults::default();
        for operation in self.operations() {
            match operation {
                CaptureOperation::Probe(probe) => {
                    let report =
                        executor
                            .probe(probe)
                            .map_err(|source| CaptureExecutionError::Capture {
                                location: probe.id.location.clone(),
                                source,
                            })?;
                    results.fonts.insert(probe.id.clone(), report);
                }
                CaptureOperation::Raster(raster) => {
                    let png = executor.raster(raster).map_err(|source| {
                        CaptureExecutionError::Capture {
                            location: raster.location.clone(),
                            source,
                        }
                    })?;
                    results.rasters.insert(raster.id.clone(), png);
                }
                CaptureOperation::Background(background) => {
                    let png = executor.background(background).map_err(|source| {
                        CaptureExecutionError::Capture {
                            location: background.id.location(),
                            source,
                        }
                    })?;
                    results.backgrounds.insert(background.id.clone(), png);
                }
            }
        }
        self.complete(results)
            .map_err(CaptureExecutionError::Measurement)
    }

    pub(super) fn complete(
        self,
        mut results: CaptureResults,
    ) -> Result<PlannedCapture<'a>, InvalidMeasurement> {
        self.validate_coverage(&results)?;
        let mut diagnostics = self.diagnostics;
        let fonts = resolve_fonts(
            &self.measurement,
            &self.probes,
            &results.fonts,
            &self.font_names,
            &mut diagnostics,
        )?;
        let canvas = self.measurement.canvas();
        for background in &self.backgrounds {
            let captured = &results.backgrounds[&background.id];
            let location = background.id.location();
            captured.clip.validate_background(canvas, &location)?;
            if (f64::from(captured.png.width()) - captured.clip.width * self.device_scale).abs()
                > 1e-6
                || (f64::from(captured.png.height()) - captured.clip.height * self.device_scale)
                    .abs()
                    > 1e-6
            {
                return Err(location
                    .error("background PNG dimensions differ from the requested device scale"));
            }
            let page = self
                .measurement
                .pages()
                .find(|page| {
                    page.slide().key().as_str() == background.id.key
                        && page.step() == background.id.step
                })
                .expect("background plan comes from the validated pages");
            for decoration in &captured.diagnostics {
                let location = decoration_location(page, decoration)?;
                diagnostics.push(CaptureDiagnostic {
                    location,
                    kind: DiagnosticKind::Decoration {
                        kind: decoration.kind,
                        detail: decoration.detail.clone(),
                    },
                });
            }
        }
        let raster_order = self
            .rasters
            .iter()
            .map(|raster| raster.id.clone())
            .collect();
        let background_order = self
            .backgrounds
            .iter()
            .map(|background| background.id.clone())
            .collect();
        let mut rasters = BTreeMap::new();
        for raster in self.rasters {
            let captured = results
                .rasters
                .remove(&raster.id)
                .expect("raster result coverage was validated");
            captured.clip.validate(&raster.location)?;
            let background = &results.backgrounds[&raster.id.page()];
            let mut clip = captured.clip;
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
            let (width, height) = captured.png.dimensions();
            if (scale_x - scale_y).abs() > 1e-6
                || (f64::from(width) - clip.width * scale_x).abs() > 1e-6
                || (f64::from(height) - clip.height * scale_y).abs() > 1e-6
            {
                return Err(raster
                    .location
                    .error("raster PNG dimensions differ from ink clip times capture scale"));
            }
            let png = match captured.png {
                RasterPixels::Exact(png) => png,
                RasterPixels::NeedsTrim(pixels) => {
                    let (png, bounds) = pixels
                        .trim()
                        .map_err(|error| raster.location.error(error.to_string()))?;
                    clip.x += f64::from(bounds.x) / scale_x;
                    clip.y += f64::from(bounds.y) / scale_y;
                    clip.width = f64::from(bounds.width) / scale_x;
                    clip.height = f64::from(bounds.height) / scale_y;
                    png
                }
            };
            rasters.insert(
                raster.id,
                RasterImage {
                    placement: Rect {
                        x: clip.x - base.x,
                        y: clip.y - base.y,
                        w: clip.width,
                        h: clip.height,
                    },
                    capture: PlacedRasterPng { clip, png },
                },
            );
        }
        deduplicate_diagnostics(&mut diagnostics);
        Ok(PlannedCapture {
            #[cfg(feature = "export-test-support")]
            probe_reports: self
                .probes
                .into_iter()
                .map(|probe| {
                    let report = results.fonts[&probe.id].clone();
                    (probe, report)
                })
                .collect(),
            measurement: self.measurement.with_fonts(fonts)?,
            raster_order,
            background_order,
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
                    "extra font probe result for {:?} {:?} {}",
                    id.css_family, id.script, id.variant
                )));
            }
        }
        for probe in &self.probes {
            if !results.fonts.contains_key(&probe.id) {
                return Err(probe.id.location.error(format!(
                    "missing font probe result for {:?} {:?} {}",
                    probe.id.css_family, probe.id.script, probe.id.variant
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

struct ProbeText {
    characters: BTreeSet<char>,
    count: usize,
    location: MeasurementLocation,
}

impl ProbeText {
    fn new(location: &MeasurementLocation) -> Self {
        Self {
            characters: BTreeSet::new(),
            count: 0,
            location: location.clone(),
        }
    }
}

type ProbeCharacters<'a> = BTreeMap<(&'a str, FontScript, FontVariant), ProbeText>;

fn collect_characters<'a>(
    style: &'a MeasuredRunStyle,
    text: &str,
    location: &MeasurementLocation,
    characters: &mut ProbeCharacters<'a>,
) {
    let family = style.font_family.as_str();
    let variant = FontVariant::from_style(style);
    characters
        .entry((family, FontScript::Latin, variant))
        .or_insert_with(|| ProbeText::new(location));
    for character in text.chars().filter(|ch| !script::script_neutral(*ch)) {
        let script = if east_asian(character) {
            FontScript::EastAsian
        } else {
            FontScript::Latin
        };
        let entry = characters
            .entry((family, script, variant))
            .or_insert_with(|| ProbeText::new(location));
        entry.characters.insert(character);
        entry.count += 1;
    }
}

struct FontCoverage {
    character_count: usize,
    least_styled: (bool, bool),
    font: ResolvedFont,
}

fn resolve_fonts(
    measurement: &ValidatedMeasurement<'_, RasterKey, BackgroundKey>,
    probes: &[FontProbe],
    reports: &FontProbeResults,
    facts: &FontNameFacts,
    diagnostics: &mut Vec<CaptureDiagnostic>,
) -> Result<Vec<FontResolution>, InvalidMeasurement> {
    let mut coverage = BTreeMap::<(&str, FontScript), BTreeMap<String, FontCoverage>>::new();
    let mut resolved = Vec::new();
    for probe in probes {
        let location = &probe.id.location;
        let usage = reports[&probe.id]
            .fonts
            .iter()
            .filter(|usage| usage.glyph_count > 0)
            .map(|usage| {
                let (font, reason) = facts.resolve(&usage.font).map_err(|error| {
                    location.error(format!("invalid actual font family: {error}"))
                })?;
                if let Some(reason) = reason {
                    diagnostics.push(CaptureDiagnostic {
                        location: location.clone(),
                        kind: DiagnosticKind::UnconfirmedWebfontFamily {
                            family: font.family().as_str().into(),
                            reason,
                        },
                    });
                }
                Ok((font, usage.glyph_count))
            })
            .collect::<Result<Vec<_>, InvalidMeasurement>>()?;
        // Corrected custom aliases can collapse to one family. Installed and
        // custom reports retain their distinct platform-font identities.
        let mut families = BTreeMap::<(String, bool), (ResolvedFont, u64)>::new();
        for (font, count) in usage {
            match families.entry((font.family().as_str().to_owned(), font.is_custom())) {
                std::collections::btree_map::Entry::Vacant(entry) => {
                    entry.insert((font, count));
                }
                std::collections::btree_map::Entry::Occupied(mut entry) => {
                    let (_, glyphs) = entry.get_mut();
                    *glyphs = glyphs
                        .checked_add(count)
                        .ok_or_else(|| location.error("resolved font glyph count exceeds u64"))?;
                }
            }
        }
        let mut usage = families.into_values().collect::<Vec<_>>();
        // Within a probe, Chrome's glyph counts are all we have: it does not
        // map fonts to characters, so we cannot reweight this distinct probe
        // text by each character's occurrences in the deck.
        usage.sort_by(|a, b| {
            b.1.cmp(&a.1)
                .then_with(|| a.0.family().as_str().cmp(b.0.family().as_str()))
                .then_with(|| b.0.is_custom().cmp(&a.0.is_custom()))
        });
        let fonts = usage.into_iter().map(|(font, _)| font).collect::<Vec<_>>();
        let Some(font) = fonts.first() else {
            return Err(location.error(format!(
                "font probe {:?} {:?} {} reported no drawn glyphs",
                probe.id.css_family, probe.id.script, probe.id.variant
            )));
        };
        if probe.character_count > 0 && fonts.len() > 1 {
            diagnostics.push(CaptureDiagnostic {
                location: location.clone(),
                kind: DiagnosticKind::FontFallback {
                    css_family: probe.id.css_family.clone(),
                    script: probe.id.script,
                    variant: probe.id.variant,
                    selected: font.clone(),
                    others: fonts[1..].to_vec(),
                },
            });
        }
        // Compare italic before bold: regular, bold, italic, then bold italic.
        let style = (probe.id.variant.italic, probe.id.variant.bold);
        let family = coverage
            .entry((probe.id.css_family.as_str(), probe.id.script))
            .or_default()
            .entry(font.family().as_str().to_owned())
            .or_insert_with(|| FontCoverage {
                character_count: 0,
                least_styled: style,
                font: font.clone(),
            });
        // Variants resolving to the same actual family contribute together.
        // Count deck occurrences, rather than distinct probe characters.
        family.character_count += probe.character_count;
        family.least_styled = family.least_styled.min(style);
        family.font.merge_provenance(font);
        resolved.push((probe, font.clone()));
    }
    let selected = coverage
        .into_iter()
        .map(|(key, families)| {
            let family = families
                .into_values()
                .max_by(|a, b| {
                    a.character_count
                        .cmp(&b.character_count)
                        .then_with(|| {
                            // Synthetic-only coverage supplies a family for
                            // sizing without preferring a styled A probe.
                            if a.character_count == 0 {
                                b.least_styled.cmp(&a.least_styled)
                            } else {
                                std::cmp::Ordering::Equal
                            }
                        })
                        .then_with(|| b.font.family().as_str().cmp(a.font.family().as_str()))
                })
                .expect("each script has a resolved probe");
            (key, family.font)
        })
        .collect::<BTreeMap<_, _>>();
    for (probe, actual) in resolved {
        let chosen = &selected[&(probe.id.css_family.as_str(), probe.id.script)];
        if probe.character_count > 0 && actual.family() != chosen.family() {
            diagnostics.push(CaptureDiagnostic {
                location: probe.id.location.clone(),
                kind: DiagnosticKind::FontVariant {
                    css_family: probe.id.css_family.clone(),
                    script: probe.id.script,
                    variant: probe.id.variant,
                    actual,
                    selected: chosen.clone(),
                },
            });
        }
    }
    measurement
        .used_font_locations()
        .map(|(family, location)| {
            let latin = selected.get(&(family, FontScript::Latin)).ok_or_else(|| {
                location.error(format!(
                    "used CSS family {family:?} has no Latin font probe"
                ))
            })?;
            let east_asian = selected.get(&(family, FontScript::EastAsian));
            let resolution = FontResolution {
                css_family: family.into(),
                latin: latin.clone(),
                east_asian: east_asian.cloned(),
            };
            // Warnings describe the families named in DrawingML. Fonts used
            // only by fallback glyphs or losing variants are covered by notes.
            for font in std::iter::once(&resolution.latin).chain(&resolution.east_asian) {
                // Root-only families may lose the root-style mode. Derivation
                // warns for those only after it knows which families reach the exported design.
                if matches!(location, MeasurementLocation::Page { .. }) {
                    continue;
                }
                let family = font.family().as_str();
                if font.is_custom() {
                    diagnostics.push(CaptureDiagnostic {
                        location: location.clone(),
                        kind: DiagnosticKind::CustomFont {
                            family: family.into(),
                        },
                    });
                }
                if family.starts_with('.') {
                    diagnostics.push(CaptureDiagnostic {
                        location: location.clone(),
                        kind: DiagnosticKind::PrivateSystemFont {
                            family: family.into(),
                        },
                    });
                }
            }
            Ok(resolution)
        })
        .collect()
}

/// The single definition of "the same logical place across step copies",
/// shared with the Keynote exporter.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum LogicalLocation<'a> {
    Deck,
    Page(&'a str),
    PageNumber(&'a str),
    NotesBody(&'a str),
    Slot(&'a str, &'a str),
    Fragment(&'a str, &'a str, &'a str),
}
impl<'a> From<&'a MeasurementLocation> for LogicalLocation<'a> {
    fn from(location: &'a MeasurementLocation) -> Self {
        match location {
            MeasurementLocation::Deck => Self::Deck,
            MeasurementLocation::Page { key, .. } => Self::Page(key),
            MeasurementLocation::PageNumber { key, .. } => Self::PageNumber(key),
            MeasurementLocation::NotesBody { key, .. } => Self::NotesBody(key),
            MeasurementLocation::Slot { key, slot, .. } => Self::Slot(key, slot),
            MeasurementLocation::Fragment {
                key,
                slot,
                fragment,
                ..
            } => Self::Fragment(key, slot, fragment),
        }
    }
}

/// The only diagnostic identity rule. Preserve first occurrence/context, merge
/// character removals, and ignore reveal steps for logical slide identities.
/// Font warnings belong to actual families even when used by several CSS stacks.
pub(super) fn deduplicate_diagnostics(diagnostics: &mut Vec<CaptureDiagnostic>) {
    // Keys borrow the input stream. Reveal steps and source lines are not part
    // of a logical location; the retained diagnostic keeps its original context.
    #[derive(PartialEq, Eq, PartialOrd, Ord)]
    enum Key<'a> {
        UnconfirmedWebfontFamily(&'a str),
        CustomFont(&'a str),
        PrivateSystemFont(&'a str),
        UnfilledSlot(&'a str, &'a str),
        ForbiddenXmlCharacters(LogicalLocation<'a>),
        RasterizedSlot(LogicalLocation<'a>),
        Located(LogicalLocation<'a>, &'a DiagnosticKind),
    }
    let duplicates: Vec<_> = {
        let mut seen = BTreeMap::new();
        diagnostics
            .iter()
            .enumerate()
            .map(|(index, diagnostic)| {
                let location = || LogicalLocation::from(&diagnostic.location);
                let key = match &diagnostic.kind {
                    DiagnosticKind::UnconfirmedWebfontFamily { family, .. } => {
                        Key::UnconfirmedWebfontFamily(family)
                    }
                    DiagnosticKind::CustomFont { family } => Key::CustomFont(family),
                    DiagnosticKind::PrivateSystemFont { family } => Key::PrivateSystemFont(family),
                    DiagnosticKind::UnfilledSlot { layout, slot } => {
                        Key::UnfilledSlot(layout, slot)
                    }
                    DiagnosticKind::ForbiddenXmlCharacters { .. } => {
                        Key::ForbiddenXmlCharacters(location())
                    }
                    DiagnosticKind::RasterizedSlot { .. } => Key::RasterizedSlot(location()),
                    DiagnosticKind::NetworkIdleTimeout { .. }
                    | DiagnosticKind::AdjacentOrderedLists
                    | DiagnosticKind::ListLevelClamped { .. }
                    | DiagnosticKind::RasterizedFragment { .. }
                    | DiagnosticKind::HiddenFragment
                    | DiagnosticKind::RasterizedTable { .. }
                    | DiagnosticKind::Decoration { .. }
                    | DiagnosticKind::PlainTextLink { .. }
                    | DiagnosticKind::FontFallback { .. }
                    | DiagnosticKind::FontVariant { .. }
                    | DiagnosticKind::MissingPageNumber { .. } => {
                        Key::Located(location(), &diagnostic.kind)
                    }
                };
                match seen.entry(key) {
                    std::collections::btree_map::Entry::Vacant(entry) => {
                        entry.insert(index);
                        None
                    }
                    std::collections::btree_map::Entry::Occupied(entry) => Some(*entry.get()),
                }
            })
            .collect()
    };
    // The borrowed index is gone before merging payloads or retaining entries.
    for (index, previous) in duplicates.iter().enumerate() {
        if let Some(previous) = previous {
            let (earlier, later) = diagnostics.split_at_mut(index);
            if let (
                DiagnosticKind::ForbiddenXmlCharacters {
                    characters: existing,
                },
                DiagnosticKind::ForbiddenXmlCharacters { characters },
            ) = (&mut earlier[*previous].kind, &mut later[0].kind)
            {
                existing.append(characters);
                existing.sort_unstable();
                existing.dedup();
            }
            if let (
                DiagnosticKind::RasterizedSlot { reasons: existing },
                DiagnosticKind::RasterizedSlot { reasons },
            ) = (&mut earlier[*previous].kind, &mut later[0].kind)
            {
                for reason in reasons.drain(..) {
                    if !existing.contains(&reason) {
                        existing.push(reason);
                    }
                }
            }
        }
    }
    let mut duplicates = duplicates.into_iter();
    diagnostics.retain(|_| {
        duplicates
            .next()
            .expect("one identity per diagnostic")
            .is_none()
    });
}

fn decoration_location(
    page: &ValidatedPage<'_, RasterKey, BackgroundKey>,
    diagnostic: &ExportDecorationDiagnostic,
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
                    .any(|candidate| candidate.id() == fragment)
                {
                    return Err(location.error("decoration diagnostic names an unknown fragment"));
                }
            }
            Ok(location)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn font_and_missing_number_duplicates_keep_first_occurrence_and_stream_order() {
        let font = |name| crate::export::measured::test_support::resolved_font(name, false);
        let kinds = [
            DiagnosticKind::FontFallback {
                css_family: "Brand, sans-serif".into(),
                script: FontScript::Latin,
                variant: FontVariant::default(),
                selected: font("Brand"),
                others: vec![font("Fallback")],
            },
            DiagnosticKind::FontVariant {
                css_family: "Brand, sans-serif".into(),
                script: FontScript::Latin,
                variant: FontVariant::default(),
                actual: font("Variant"),
                selected: font("Brand"),
            },
            DiagnosticKind::MissingPageNumber {
                pages: 2,
                first: MeasurementLocation::page("first", 0),
            },
        ];
        let first: Vec<_> = kinds
            .iter()
            .enumerate()
            .map(|(index, kind)| CaptureDiagnostic {
                location: MeasurementLocation::Fragment {
                    key: "one".into(),
                    step: index + 1,
                    slot: "body".into(),
                    fragment: "body:0".into(),
                    line: Some(index + 4),
                },
                kind: kind.clone(),
            })
            .collect();
        let mut values = first.clone();
        for diagnostic in &first {
            let mut duplicate = diagnostic.clone();
            duplicate.location = MeasurementLocation::Fragment {
                key: "one".into(),
                step: 9,
                slot: "body".into(),
                fragment: "body:0".into(),
                line: Some(99),
            };
            values.push(duplicate);
        }
        // The kind's payload and the logical slide both remain part of identity.
        let mut different_payload = first[0].clone();
        let DiagnosticKind::FontFallback { others, .. } = &mut different_payload.kind else {
            unreachable!()
        };
        others.push(font("Another fallback"));
        values.push(different_payload.clone());
        let mut different_slide = first[1].clone();
        different_slide.location = MeasurementLocation::page("two", 0);
        values.push(different_slide.clone());
        let expected: Vec<_> = first
            .into_iter()
            .chain([different_payload, different_slide])
            .collect();
        deduplicate_diagnostics(&mut values);
        assert_eq!(values, expected);
        deduplicate_diagnostics(&mut values);
        assert_eq!(values, expected);
    }

    #[test]
    fn family_warnings_and_unfilled_slots_dedupe_across_the_whole_stream() {
        let first: Vec<_> = [
            DiagnosticKind::CustomFont {
                family: ".Brand".into(),
            },
            DiagnosticKind::UnfilledSlot {
                layout: "first".into(),
                slot: "body".into(),
            },
            DiagnosticKind::PrivateSystemFont {
                family: ".Brand".into(),
            },
            DiagnosticKind::CustomFont {
                family: "Other".into(),
            },
            DiagnosticKind::UnfilledSlot {
                layout: "second".into(),
                slot: "body".into(),
            },
            DiagnosticKind::UnfilledSlot {
                layout: "first".into(),
                slot: "code".into(),
            },
            DiagnosticKind::PrivateSystemFont {
                family: ".Other".into(),
            },
        ]
        .into_iter()
        .enumerate()
        .map(|(index, kind)| CaptureDiagnostic {
            location: MeasurementLocation::slot("first-context", index, "body"),
            kind,
        })
        .collect();
        let mut values = Vec::new();
        for (index, diagnostic) in first.iter().enumerate() {
            values.push(diagnostic.clone());
            // Interleaved duplicates from later stages/slides must retain the first context.
            values.extend(
                first
                    .iter()
                    .take(index + 1)
                    .map(|previous| CaptureDiagnostic {
                        location: MeasurementLocation::page("later-stage", 20),
                        kind: previous.kind.clone(),
                    }),
            );
        }
        deduplicate_diagnostics(&mut values);
        assert_eq!(values, first);
    }

    #[test]
    fn notes_diagnostics_deduplicate_steps_without_colliding_with_a_real_slot() {
        let notes = MeasurementLocation::notes_body("one", 1);
        let slot = MeasurementLocation::slot("one", 0, "Notes body");
        let mut diagnostics: Vec<_> = [
            notes.clone(),
            MeasurementLocation::notes_body("one", 2),
            slot.clone(),
        ]
        .into_iter()
        .map(|location| CaptureDiagnostic {
            location,
            kind: DiagnosticKind::ForbiddenXmlCharacters {
                characters: vec!['\u{b}'],
            },
        })
        .collect();
        deduplicate_diagnostics(&mut diagnostics);
        assert_eq!(diagnostics.len(), 2);
        assert_eq!(diagnostics[0].location, notes);
        assert_eq!(diagnostics[1].location, slot);
    }

    #[test]
    fn adjacent_list_warnings_keep_first_context_once_per_logical_slide_and_slot() {
        let mut values: Vec<_> = [
            ("one", 0, "body"),
            ("one", 1, "body"),
            ("one", 1, "code"),
            ("one", 2, "code"),
            ("two", 0, "body"),
        ]
        .into_iter()
        .map(|(key, step, slot)| CaptureDiagnostic {
            location: MeasurementLocation::slot(key, step, slot),
            kind: DiagnosticKind::AdjacentOrderedLists,
        })
        .collect();
        deduplicate_diagnostics(&mut values);
        assert_eq!(values.len(), 3);
        assert_eq!(
            values[0].location,
            MeasurementLocation::slot("one", 0, "body")
        );
        assert_eq!(
            values[1].location,
            MeasurementLocation::slot("one", 1, "code")
        );
        assert_eq!(
            values[2].location,
            MeasurementLocation::slot("two", 0, "body")
        );
        assert_eq!(values[0].severity(), DiagnosticSeverity::Warning);
    }

    #[test]
    fn unmerged_forbidden_characters_keep_heads_first_seen_order() {
        let mut values = vec![CaptureDiagnostic {
            location: MeasurementLocation::slot("single", 0, "body"),
            kind: DiagnosticKind::ForbiddenXmlCharacters {
                characters: vec!['\u{fffe}', '\u{b}', '\u{c}', '\u{b}'],
            },
        }];
        let head = values.clone();
        deduplicate_diagnostics(&mut values);
        assert_eq!(values, head);
        deduplicate_diagnostics(&mut values);
        assert_eq!(values, head);
    }

    #[test]
    fn emission_diagnostics_merge_characters_by_logical_fragment_and_preserve_first_context() {
        let diagnostic = |step, character| CaptureDiagnostic {
            location: MeasurementLocation::Fragment {
                key: "slide".into(),
                step,
                slot: "body".into(),
                fragment: "body:0".into(),
                line: Some(3),
            },
            kind: DiagnosticKind::ForbiddenXmlCharacters {
                characters: vec![character],
            },
        };
        let mut values = vec![
            diagnostic(1, '\u{b}'),
            diagnostic(2, '\u{c}'),
            diagnostic(3, '\u{b}'),
        ];
        deduplicate_diagnostics(&mut values);
        assert_eq!(values.len(), 1);
        assert_eq!(values[0].location, diagnostic(1, '\u{b}').location);
        assert_eq!(
            values[0].kind,
            DiagnosticKind::ForbiddenXmlCharacters {
                characters: vec!['\u{b}', '\u{c}']
            }
        );
        assert_eq!(values[0].severity(), DiagnosticSeverity::Note);
        let mut other = diagnostic(4, '\u{fffe}');
        other.location = MeasurementLocation::slot("other", 4, "body");
        values.push(other);
        deduplicate_diagnostics(&mut values);
        assert_eq!(values.len(), 2);
    }
    #[test]
    fn retained_container_ir_refusals_are_rasters_with_one_note() {
        use crate::export::measured::measure::*;
        use crate::{
            domain::SourceFragment, highlight::Highlighter, Deck, EditAnnotations, LayoutAssets,
            Layouts, ThemeCss,
        };
        for (source, reason) in [
            (
                SourceFragment::list(3, "- line one<br>line two"),
                FragmentRasterReason::RawHtmlInContainer,
            ),
            (
                SourceFragment::blockquote(3, "> Press <kbd>K</kbd>"),
                FragmentRasterReason::RawHtmlInContainer,
            ),
            (
                SourceFragment::blockquote(3, "> Before\n>\n> ---\n>\n> After"),
                FragmentRasterReason::ThematicBreakInContainer,
            ),
            (
                SourceFragment::list(3, "- Before\n\n  ---\n\n  After"),
                FragmentRasterReason::ThematicBreakInContainer,
            ),
        ] {
            // The public parser currently rejects raw HTML. Exercise retained
            // IR without changing ordinary syntax or rendering policy.
            let highlighter = Highlighter::defaults();
            let input = "# Container\n";
            let parsed = crate::parse_deck(
                input,
                crate::parse_frontmatter(input).unwrap(),
                &highlighter,
            )
            .unwrap();
            let settings = parsed.settings().clone();
            let mut slides = parsed.parsed_slides().to_vec();
            slides[0].fragments = vec![source];
            let parsed = Deck::parsed(settings, slides);
            let layouts = Layouts::new(vec![crate::parse_layout(
                "container",
                r#"<section><slot name="body" accepts="blocks" arity="1..*"></slot></section>"#,
            )
            .unwrap()])
            .unwrap();
            let checked =
                crate::check_deck(crate::dispatch_by_convention(parsed, &layouts).unwrap())
                    .unwrap();
            let (resolved, _) =
                crate::resolve_image_paths(checked, |_| unreachable!("no images")).unwrap();
            let deck = crate::render_deck(
                resolved,
                &highlighter,
                ThemeCss::new(String::new()),
                EditAnnotations::Off,
                &LayoutAssets::default(),
            )
            .unwrap();
            let source = &deck.slides()[0]
                .slots()
                .get_by_str("body")
                .unwrap()
                .fragments()[0];
            assert_eq!(
                measurement_content_kind(source),
                Ok(ContentKind::Raster {
                    reason: Some(reason.clone())
                })
            );
            let html = crate::render_export_measure_document(&deck).unwrap();
            let reason_json = serde_json::to_value(&reason).unwrap();
            assert!(html.contains(reason_json["kind"].as_str().unwrap()));
            assert!(!deck.slides()[0]
                .html()
                .contains("data-peitho-export-raster"));
            let measurement: ExportMeasurement = serde_json::from_value(serde_json::json!({
                "canvas":{"w":1280,"h":720}, "pages":[{"key":"container","step":0,"pageNumber":null,
                "rootStyle":{"align":"left","linePitchPx":30,"style":{"fontFamily":"Inter, sans-serif","sizePx":24,"color":{"r":0,"g":0,"b":0,"a":1},"bold":false,"italic":false,"underline":false,"strike":false,"letterSpacingPx":0,"baselineShift":"none","highlight":null}},
                "slots":[{"name":"body","frame":{"x":0,"y":0,"w":1000,"h":600},"fragments":[{
                    "id":"body:0","rect":{"x":20,"y":40,"w":600,"h":100},
                    "box":{"fill":null,"border":null,"radiusPx":0,"ownership":"shape"},"decorations":[],
                    "content":{"kind":"raster","reason":{"kind":"fragment","reason":reason_json}}}]}]}]
            })).unwrap();
            let validated = validate_measurement(&deck, &measurement).unwrap();
            let plan = crate::export::measured::test_support::capture_plan(validated, 2.0).unwrap();
            let notes = &plan.diagnostics;
            assert_eq!(notes.len(), 1, "{notes:?}");
            assert_eq!(
                notes[0].kind,
                DiagnosticKind::RasterizedFragment {
                    reason: Some(reason)
                }
            );
        }
    }

    #[test]
    fn slot_raster_notes_merge_real_reasons_across_reveal_steps() {
        use super::super::measure::{FragmentRasterReason, SlotRasterReason};
        let first = SlotRasterReason {
            fragment: "title:1".into(),
            reason: FragmentRasterReason::InlineMidLineWrap,
        };
        let second = SlotRasterReason {
            fragment: "title:0".into(),
            reason: FragmentRasterReason::EmbeddedElement { tag: "svg".into() },
        };
        let mut diagnostics = vec![
            CaptureDiagnostic {
                location: MeasurementLocation::slot("slide", 0, "title"),
                kind: DiagnosticKind::RasterizedSlot {
                    reasons: vec![first.clone()],
                },
            },
            CaptureDiagnostic {
                location: MeasurementLocation::slot("slide", 1, "title"),
                kind: DiagnosticKind::RasterizedSlot {
                    reasons: vec![second.clone(), first.clone()],
                },
            },
            CaptureDiagnostic {
                location: MeasurementLocation::Fragment {
                    key: "slide".into(),
                    step: 1,
                    slot: "title".into(),
                    fragment: "title:2".into(),
                    line: Some(3),
                },
                kind: DiagnosticKind::HiddenFragment,
            },
        ];
        deduplicate_diagnostics(&mut diagnostics);
        assert_eq!(diagnostics.len(), 2, "{diagnostics:?}");
        assert_eq!(
            diagnostics[0].kind,
            DiagnosticKind::RasterizedSlot {
                reasons: vec![first, second]
            }
        );
        assert_eq!(
            diagnostics[0].location,
            MeasurementLocation::slot("slide", 0, "title")
        );
        assert_eq!(diagnostics[1].kind, DiagnosticKind::HiddenFragment);
    }
}
