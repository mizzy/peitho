//! Mutation seams enabled only by the test feature. The public pipeline never
//! accepts independently supplied result maps, layouts or page overrides.

use super::{
    capture::{CapturePlan, PlannedCapture},
    layout::DerivedLayouts,
    measure::InvalidMeasurement,
    ImageBytes, InvalidImageBytes,
};

pub use super::capture::results::CaptureResults;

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
