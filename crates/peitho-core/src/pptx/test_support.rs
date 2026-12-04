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

pub fn build_design<T>(
    input: &super::design::DesignInput,
    build: impl for<'package> FnOnce(
        super::package::Package<'package>,
        super::design::DesignParts<'package>,
    ) -> crate::Result<T>,
) -> crate::Result<T> {
    super::design::build(input, build)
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

/// Drive the real first-page emitter with a near-limit shape counter.
pub fn emit_first_page_with_shape_id(
    images: &ImageBytes,
    initial: u32,
) -> crate::Result<Result<(), super::slide::SlideEmissionError>> {
    super::design::build(images.derived.design(), |mut package, parts| {
        let page = &images.pages[0];
        Ok(super::slide::SlideEmitter::default()
            .emit_with_ids(
                &mut package,
                parts.layout(page.layout_id()),
                page,
                &parts.notes_body_reference_xml(),
                super::slide::ShapeIds(initial),
            )
            .map(|_| ()))
    })
}

pub fn deduplicate_diagnostics(diagnostics: &mut Vec<super::capture::CaptureDiagnostic>) {
    super::capture::deduplicate_diagnostics(diagnostics);
}
