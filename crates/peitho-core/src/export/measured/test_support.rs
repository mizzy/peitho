//! Mutation seams enabled only by the test feature. The public pipeline never
//! accepts independently supplied result maps, layouts or page overrides.

use super::{
    capture::{CapturePlan, PlannedCapture},
    layout::DerivedLayouts,
    measure::InvalidMeasurement,
    ImageBytes, InvalidImageBytes,
};

pub use super::capture::results::CaptureResults;

/// A minimal variable-font name fixture, using production parsing and fvar presence.
pub fn font_file(names: &[(u16, &str)]) -> Vec<u8> {
    super::font_names::fixtures::font(names)
}

/// A tiny browser font synthesized entirely in Rust at test time.
pub fn tiny_true_type_font() -> Vec<u8> {
    super::font_names::fixtures::tiny_true_type_font()
}

/// Fixtures that report mock custom faces also supply their name-table evidence.
pub fn capture_plan<'a>(
    measurement: super::measure::ValidatedMeasurement<'a>,
    scale: f64,
) -> Result<CapturePlan<'a>, InvalidMeasurement> {
    let mut families = vec![
        "Actual custom fallback".to_owned(),
        "Actual Japanese".into(),
        "Unchanged Family".into(),
        "Custom fallback".into(),
        ".Japanese".into(),
        ".Private Variant".into(),
        "Repeated family".into(),
        "Combined family".into(),
        "CJK minority".into(),
        "CJK majority".into(),
        ".Brand".into(),
        "Resolved first".into(),
        "Resolved East Asian".into(),
        "Resolved second".into(),
        "Resolved Root".into(),
    ];
    for family in measurement.used_font_families() {
        families.push(family.into());
        families.push(format!(".{family}"));
    }
    CapturePlan::new(measurement, scale, || {
        families
            .into_iter()
            .enumerate()
            .map(|(i, family)| {
                (
                    format!("fonts/fixture-{i}").into(),
                    font_file(&[(1, &family)]),
                )
            })
            .collect()
    })
}

/// Obtain diagnostic test data through the same decision, without a raw constructor.
pub fn resolved_font(family: &str, custom: bool) -> super::measure::ResolvedFont {
    super::font_names::FontNameFacts::from_files(vec![(
        "fonts/fixture".into(),
        font_file(&[(1, family)]),
    )])
    .resolve(&super::font_names::ReportedFont {
        family: family.into(),
        custom,
    })
    .unwrap()
    .0
}

pub trait CapturePlanTestExt<'a> {
    fn complete(self, results: CaptureResults) -> Result<PlannedCapture<'a>, InvalidMeasurement>;
}
impl<'a> CapturePlanTestExt<'a> for CapturePlan<'a> {
    fn complete(self, results: CaptureResults) -> Result<PlannedCapture<'a>, InvalidMeasurement> {
        self.complete(results)
    }
}

pub trait PlannedCaptureTestExt {
    fn probe_reports(&self) -> &[(super::capture::FontProbe, super::capture::FontProbeReport)];
    fn diagnostics(&self) -> &[super::capture::CaptureDiagnostic];
}
impl PlannedCaptureTestExt for PlannedCapture<'_> {
    fn probe_reports(&self) -> &[(super::capture::FontProbe, super::capture::FontProbeReport)] {
        self.probe_reports()
    }
    fn diagnostics(&self) -> &[super::capture::CaptureDiagnostic] {
        self.diagnostics()
    }
}

pub fn load_images(
    derived: &DerivedLayouts,
    read: impl FnMut(&crate::ResolvedImagePath) -> std::io::Result<Vec<u8>>,
) -> Result<ImageBytes, InvalidImageBytes> {
    ImageBytes::load_derived(derived.clone(), read)
}

pub fn derive(
    capture: &PlannedCapture<'_>,
) -> Result<
    (DerivedLayouts, Vec<super::capture::CaptureDiagnostic>),
    super::layout::LayoutDerivationError,
> {
    let derived = super::layout::derive(capture)?;
    let diagnostics = derived
        .diagnostics()
        .iter()
        .skip(capture.diagnostics().len())
        .cloned()
        .collect();
    Ok((derived, diagnostics))
}

pub fn deduplicate_diagnostics(diagnostics: &mut Vec<super::capture::CaptureDiagnostic>) {
    super::capture::deduplicate_diagnostics(diagnostics);
}
