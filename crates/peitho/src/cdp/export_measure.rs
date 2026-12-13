//! Execute the pure plan against an already measured private document.

use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

use peitho_core::export::measured::{
    capture::{
        BackgroundCapture, BackgroundPng, CaptureExecutionError, CaptureExecutor, CaptureOperation,
        CapturePlan, ExportBackgroundPreparation, ExportCaptureClip, ExportRasterPreparation,
        FontProbe, FontProbeReport, FontUsage, PixelHash, PlannedCapture, PngImage, RasterCapture,
        RasterPng,
    },
    font_names::ReportedFont,
    measure::{ExportCanvas, InvalidMeasurement, MeasurementLocation},
};
use serde::de::DeserializeOwned;

use super::{
    CapturedPng, CdpClient, EvaluationMode, NodeId, PngCaptureRequest, ScreenshotClip,
    SettledExportPage,
};

/// Readiness budget passed to the page and the optional network wait.
pub const EXPORT_MEASUREMENT_PAGE_TIMEOUT: Duration = Duration::from_secs(20);

/// Shared by the network wait and the page's required measurement option.
pub const EXPORT_QUIET_PERIOD: Duration = Duration::from_millis(500);

/// Compare lossless probes, or reproduce default captures for verification.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackgroundCaptureMode {
    ProbeThenCapture,
    CaptureEvery,
}

/// Measurement requires the token returned by the network idle wait.
///
/// ```compile_fail
/// use peitho::cdp::{CdpClient, measure_export};
/// fn skip_settling(client: &mut CdpClient, deadline: std::time::Instant) {
///     measure_export(client, deadline);
/// }
/// ```
pub fn measure_export(settled: SettledExportPage<'_>, deadline: Instant) -> miette::Result<String> {
    let expression = format!(
        "document[Symbol.for('peitho.export.measure')]({{timeoutMs:{},quietPeriodMs:{}}})",
        EXPORT_MEASUREMENT_PAGE_TIMEOUT.as_millis(),
        EXPORT_QUIET_PERIOD.as_millis(),
    );
    let response = settled.into_tracking().runtime_evaluate(
        &expression,
        EvaluationMode::AwaitPromise,
        deadline,
    )?;
    decode_export_measurement(&response)
}

/// Decode only the export measurement call; other evaluators keep their own errors.
pub fn decode_export_measurement(response: &serde_json::Value) -> miette::Result<String> {
    super::decode_evaluation(response).map_err(|source| {
        if response
            .pointer("/exceptionDetails/exception/className")
            .and_then(serde_json::Value::as_str)
            == Some("ExportPageUnsettledError")
        {
            miette::Report::new(ExportPageUnsettledDiagnostic(source))
        } else {
            source
        }
    })
}

#[derive(Debug)]
struct ExportPageUnsettledDiagnostic(miette::Report);

impl std::fmt::Display for ExportPageUnsettledDiagnostic {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

impl std::error::Error for ExportPageUnsettledDiagnostic {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(self.0.as_ref())
    }
}

impl miette::Diagnostic for ExportPageUnsettledDiagnostic {
    fn help(&self) -> Option<Box<dyn std::fmt::Display + '_>> {
        Some(Box::new(
            "the page was still changing when the readiness budget ended; export needs a full quiet period after the last change",
        ))
    }
}

pub(super) const FONT_PROBE_SELECTOR: &str = "#peitho-export-font-probe";
pub(super) const REMOVE_FONT_PROBE: &str = r#"(() => {
    document.getElementById('peitho-export-font-probe')?.remove();
    return null;
})()"#;
pub(super) const ERROR_EXPRESSION: &str = "document.documentElement?.getAttribute('data-peitho-export-error') ?? document.documentElement?.getAttribute('data-peitho-export-measure-error') ?? null";

pub(super) fn font_probe_expression(probe: &FontProbe) -> String {
    let font = serde_json::to_string(&format!(
        "{} 32px {}",
        probe.id.variant, probe.id.css_family
    ))
    .expect("font string serializes");
    let characters =
        serde_json::to_string(&probe.characters).expect("probe text string serializes");
    let (key, step) = match &probe.id.location {
        MeasurementLocation::Page { key, step }
        | MeasurementLocation::PageNumber { key, step }
        | MeasurementLocation::NotesBody { key, step }
        | MeasurementLocation::Slot { key, step, .. }
        | MeasurementLocation::Fragment { key, step, .. } => (key.as_str(), *step),
        MeasurementLocation::Deck => ("", 0),
    };
    let key = serde_json::to_string(key).expect("slide key serializes");
    format!(
        r#"(async () => {{
        if (document.getElementById('peitho-export-font-probe')) throw new Error('export measurement font probe id already exists');
        const node = document.createElement('span');
        node.id = 'peitho-export-font-probe';
        node.style.cssText = 'display: block !important; visibility: visible !important; content-visibility: visible !important; opacity: 1 !important; position: fixed !important; left: 0 !important; top: 0 !important; width: max-content !important; height: auto !important; white-space: pre !important; pointer-events: none !important; contain: layout style paint !important';
        node.style.setProperty('font', {font}, 'important');
        if (!node.style.font) throw new Error('export measurement font probe rejected the font shorthand');
        const slide = Array.from(document.querySelectorAll('section.peitho-slide')).find(slide =>
            slide.getAttribute('data-slide-key') === {key} && slide.getAttribute('data-peitho-step') === '{step}');
        const languageOwner = slide?.closest('[lang]');
        if (languageOwner && languageOwner !== document.documentElement) node.setAttribute('lang', languageOwner.getAttribute('lang'));
        node.textContent = {characters};
        document.body.append(node);
        try {{
            await document.fonts.load({font}, {characters});
        }} catch {{
            // Measured in Chrome 158: an unloadable first @font-face rejects
            // fonts.load with NetworkError while the page draws its fallback.
            // Only CSS.getPlatformFontsForNode decides which font was drawn.
        }}
        await document.fonts.ready;
        node.getBoundingClientRect();
        return true;
    }})()"#
    )
}

fn probe_font(
    client: &mut CdpClient,
    root: NodeId,
    probe: &FontProbe,
    deadline: Instant,
) -> miette::Result<FontProbeReport> {
    let result = (|| {
        let created: bool = client.evaluate_json(&font_probe_expression(probe), deadline)?;
        if !created {
            return Err(miette::miette!(
                "Chrome did not create the export measurement font probe"
            ));
        }
        let node = client.dom_query_selector(root, FONT_PROBE_SELECTOR, deadline)?;
        let report = client.platform_fonts_for_node(node, deadline)?;
        let fonts = report
            .fonts()
            .iter()
            .map(|font| FontUsage {
                font: ReportedFont {
                    family: font.family_name.clone(),
                    custom: font.is_custom_font,
                },
                glyph_count: font.glyph_count,
            })
            .collect();
        Ok(FontProbeReport { fonts })
    })();
    cleanup_before_deadline(
        result,
        deadline,
        "removing the export measurement font probe",
        || {
            client
                .evaluate_json::<serde_json::Value>(REMOVE_FONT_PROBE, deadline)
                .map(|_| ())
        },
    )
}

/// Preserve the concrete error itself, including errors with no own source.
#[derive(Debug)]
struct ExportCaptureSource<E> {
    error: E,
    help: Option<String>,
}

impl<E: std::fmt::Display> std::fmt::Display for ExportCaptureSource<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.error.fmt(f)
    }
}

impl<E: std::error::Error + 'static> std::error::Error for ExportCaptureSource<E> {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.error)
    }
}

impl<E: std::error::Error + 'static> miette::Diagnostic for ExportCaptureSource<E> {
    fn help(&self) -> Option<Box<dyn std::fmt::Display + '_>> {
        self.help
            .as_ref()
            .map(|help| Box::new(help) as Box<dyn std::fmt::Display>)
    }
}

fn capture_error<E: std::error::Error + Send + Sync + 'static>(error: E) -> miette::Report {
    miette::Report::new(ExportCaptureSource { error, help: None })
}

/// Keep the core error and its location inspectable across the miette boundary.
#[derive(Debug)]
pub struct ExportMeasurementDiagnostic(pub InvalidMeasurement);

impl std::fmt::Display for ExportMeasurementDiagnostic {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

impl std::error::Error for ExportMeasurementDiagnostic {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.0)
    }
}

impl miette::Diagnostic for ExportMeasurementDiagnostic {
    fn help(&self) -> Option<Box<dyn std::fmt::Display + '_>> {
        self.0
            .help
            .as_ref()
            .map(|help| Box::new(help) as Box<dyn std::fmt::Display>)
    }
}

pub fn measurement_error(error: InvalidMeasurement) -> miette::Report {
    miette::Report::new(ExportMeasurementDiagnostic(error))
}

/// Reuse the shared readiness deadline and narrow navigation-context retries,
/// checking terminal document errors on every poll, even before readiness.
pub fn wait_for_export_measure_ready(
    client: &mut CdpClient,
    deadline: Instant,
) -> miette::Result<()> {
    super::wait_for_readiness_with(
        deadline,
        "export measurement",
        "data-peitho-export-ready",
        |deadline| {
            client.ensure_status_succeeded(
                ERROR_EXPRESSION,
                "export measurement initialization",
                deadline,
            )?;
            client.attribute_ready(
                "document.documentElement?.getAttribute('data-peitho-export-ready') ?? null",
                "export measurement",
                deadline,
            )
        },
    )
}

/// Start a fresh CDP budget for an export measurement, setup, capture or discard.
pub fn export_operation_deadline(timeout: Duration) -> Instant {
    Instant::now() + timeout
}

/// Runs probes, transparent raster captures/restores, then terminal backgrounds.
/// Setup and successful disposal each start a fresh budget. After a failure,
/// discard the document only while the failed phase's deadline permits.
/// The caller owns Chrome's usual shutdown lifecycle.
pub fn execute_export_capture<'a>(
    client: &mut CdpClient,
    plan: CapturePlan<'a>,
    operation_timeout: Duration,
    background_mode: BackgroundCaptureMode,
) -> miette::Result<PlannedCapture<'a>> {
    let mut deadline = export_operation_deadline(operation_timeout);
    let result = (|| {
        client.dom_enable(deadline)?;
        client.css_enable(deadline)?;
        let root = client.dom_document(deadline)?;
        let mut executor = CdpCapture {
            client,
            root,
            canvas: plan.canvas(),
            deadline,
            operation_timeout,
            background_mode,
            backgrounds: BTreeMap::new(),
        };
        let result = plan.execute(&mut executor).map_err(execution_error);
        deadline = executor.deadline;
        result
    })();
    // Successful disposal gets its own budget. A failed phase keeps its
    // deadline; if exhausted, the caller kills throwaway Chrome instead.
    if result.is_ok() {
        deadline = export_operation_deadline(operation_timeout);
    }
    cleanup_before_deadline(
        result,
        deadline,
        "discarding the export measurement document",
        || discard_document(client, deadline),
    )
}

fn execution_error(error: CaptureExecutionError<OperationError>) -> miette::Report {
    // A core preflight already owns its location and help. Promote it out of
    // the transport wrapper so capture execution does not prepend that location.
    let preflight = match &error {
        CaptureExecutionError::Capture { location, source } if source.context.is_none() => source
            .source
            .downcast_ref::<ExportMeasurementDiagnostic>()
            .filter(|diagnostic| diagnostic.0.location == *location)
            .map(|diagnostic| diagnostic.0.clone()),
        _ => None,
    };
    let error = preflight
        .map(CaptureExecutionError::Measurement)
        .unwrap_or(error);
    let help = match &error {
        CaptureExecutionError::Measurement(error) => error.help.clone(),
        CaptureExecutionError::Capture { source, .. } => {
            source.source.help().map(|help| help.to_string())
        }
    };
    miette::Report::new(ExportCaptureSource { error, help })
}

fn discard_document(client: &mut CdpClient, deadline: Instant) -> miette::Result<()> {
    client.navigate_to(
        "about:blank",
        "discarding the export measurement document",
        deadline,
    )?;
    // Navigation returns before the new context necessarily commits. This is
    // readiness polling, so reuse the existing narrow context-retry boundary.
    super::wait_for_readiness_with(
        deadline,
        "export measurement document disposal",
        "about:blank",
        |attempt_deadline| {
            client.attribute_ready(
                "location.href === 'about:blank' && document.readyState === 'complete' ? '' : null",
                "export measurement document disposal",
                attempt_deadline,
            )
        },
    )
}

struct CdpCapture<'a> {
    client: &'a mut CdpClient,
    root: NodeId,
    canvas: ExportCanvas,
    deadline: Instant,
    operation_timeout: Duration,
    background_mode: BackgroundCaptureMode,
    backgrounds: BTreeMap<PixelHash, PngImage>,
}

impl CaptureExecutor for CdpCapture<'_> {
    type Error = OperationError;

    fn probe(&mut self, probe: &FontProbe) -> Result<FontProbeReport, Self::Error> {
        let root = self.root;
        self.capture_operation(CaptureOperation::Probe(probe), |executor, deadline| {
            probe_font(executor.client, root, probe, deadline)
        })
    }

    fn raster(&mut self, raster: &RasterCapture) -> Result<RasterPng, Self::Error> {
        self.capture_operation(CaptureOperation::Raster(raster), |executor, deadline| {
            let client = &mut *executor.client;
            let identity = serde_json::to_string(&raster.id).map_err(capture_error)?;
            let preparation: ExportRasterPreparation = page_json(
                client,
                &format!("document[Symbol.for('peitho.export.measure')].isolateRaster({identity})"),
                deadline,
            )?;
            if preparation.key != raster.id.key
                || preparation.step != raster.id.step
                || preparation.fragment != raster.id.fragment
            {
                return Err(miette::miette!(
                    "isolateRaster returned a different page/fragment identity"
                ));
            }
            client.set_transparent_capture_background(true, deadline)?;
            let captured = (|| {
                let clip = preparation.clip;
                let clip = ScreenshotClip::new(clip.x, clip.y, clip.width, clip.height)?;
                let bytes = client.capture_in_viewport(PngCaptureRequest::new(clip), deadline)?;
                RasterPng::from_capture(&preparation, bytes.as_ref().to_vec())
                    .map_err(capture_error)
            })();
            let captured =
                cleanup_before_deadline(captured, deadline, "restoring raster isolation", || {
                    client
                        .evaluate_json::<serde_json::Value>(
                            "document[Symbol.for('peitho.export.measure')].restoreRaster()",
                            deadline,
                        )
                        .map(|_| ())
                });
            cleanup_before_deadline(
                captured,
                deadline,
                "resetting the capture background",
                || client.set_transparent_capture_background(false, deadline),
            )
        })
    }

    fn background(&mut self, background: &BackgroundCapture) -> Result<BackgroundPng, Self::Error> {
        let canvas = self.canvas;
        self.capture_operation(
            CaptureOperation::Background(background),
            |executor, deadline| {
                let identity = serde_json::to_string(&background.id).map_err(capture_error)?;
                let preparation: ExportBackgroundPreparation = page_json(
                    executor.client,
                    &format!(
                        "document[Symbol.for('peitho.export.measure')].prepareBackground({identity})"
                    ),
                    deadline,
                )?;
                if preparation.key != background.id.key || preparation.step != background.id.step {
                    return Err(miette::miette!(
                        "prepareBackground returned a different page identity"
                    ));
                }
                preparation
                    .clip
                    .validate_background(canvas, &background.id.location())
                    .map_err(measurement_error)?;
                let png = executor.background_png(preparation.clip, deadline)?;
                Ok(BackgroundPng {
                    clip: preparation.clip,
                    png,
                    diagnostics: preparation.diagnostics,
                })
            },
        )
    }
}

impl CdpCapture<'_> {
    fn background_png(
        &mut self,
        clip: ExportCaptureClip,
        deadline: Instant,
    ) -> miette::Result<PngImage> {
        let clip = ScreenshotClip::new(clip.x, clip.y, clip.width, clip.height)?;
        if self.background_mode == BackgroundCaptureMode::ProbeThenCapture {
            let probe = capture_png(self.client, PngCaptureRequest::fast(clip), deadline)?;
            if let Some(png) = self.backgrounds.get(&probe.pixel_hash()) {
                // Reuse returns the first default capture with exactly these pixels.
                return Ok(png.clone());
            }
        }
        let png = capture_png(self.client, PngCaptureRequest::new(clip), deadline)?;
        if self.background_mode == BackgroundCaptureMode::ProbeThenCapture {
            // Pixels may change between captures; key only by the returned image.
            return Ok(self
                .backgrounds
                .entry(png.pixel_hash())
                .or_insert(png)
                .clone());
        }
        Ok(png)
    }

    fn capture_operation<T>(
        &mut self,
        operation: CaptureOperation<'_>,
        run: impl FnOnce(&mut Self, Instant) -> miette::Result<T>,
    ) -> Result<T, OperationError> {
        // Each operation starts a fresh budget. Status checks, capture
        // commands and restore/cleanup all share this operation's deadline.
        self.deadline = export_operation_deadline(self.operation_timeout);
        let deadline = self.deadline;
        self.client
            .ensure_status_succeeded(ERROR_EXPRESSION, "export capture document", deadline)
            .map_err(|error| operation_error(operation, error))?;
        let result = run(self, deadline).map_err(|error| operation_error(operation, error))?;
        self.client
            .ensure_status_succeeded(ERROR_EXPRESSION, "export capture document", deadline)
            .map_err(|error| operation_error(operation, error))?;
        Ok(result)
    }
}

// Retain operation context separately until core adds the location. The final
// report then wraps the original source once for every operation kind.
#[derive(Debug)]
struct OperationError {
    context: Option<String>,
    source: miette::Report,
}

impl std::fmt::Display for OperationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if let Some(context) = &self.context {
            write!(f, "{context}: ")?;
        }
        self.source.fmt(f)
    }
}

impl std::error::Error for OperationError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(self.source.as_ref())
    }
}

fn operation_error(operation: CaptureOperation<'_>, source: miette::Report) -> OperationError {
    OperationError {
        context: match operation {
            CaptureOperation::Probe(probe) => Some(format!(
                "font probe {:?} {:?} {}",
                probe.id.css_family, probe.id.script, probe.id.variant,
            )),
            CaptureOperation::Raster(_) | CaptureOperation::Background(_) => None,
        },
        source,
    }
}

fn page_json<T: DeserializeOwned>(
    client: &mut CdpClient,
    expression: &str,
    deadline: Instant,
) -> miette::Result<T> {
    let json: String = client.evaluate_json(expression, deadline)?;
    serde_json::from_str(&json).map_err(|error| {
        let message = format!("invalid export capture JSON: {error}");
        capture_error(error).wrap_err(message)
    })
}

fn capture_png(
    client: &mut CdpClient,
    request: PngCaptureRequest,
    deadline: Instant,
) -> miette::Result<PngImage> {
    let png = client.capture_in_viewport(request, deadline)?;
    PngImage::decode(png.as_ref().to_vec()).map_err(capture_error)
}

pub(super) fn scroll_capture_expression(clip: ScreenshotClip) -> String {
    format!(
        r#"(() => {{
    const key = Symbol.for('peitho.export.capture.scroll');
    if (document[key]) throw new Error('export capture scroll is already saved');
    document[key] = {{x: window.scrollX, y: window.scrollY}};
    window.scrollTo({{left: {}, top: {}, behavior: 'instant'}});
    return {{x: window.scrollX, y: window.scrollY, width: document.documentElement.clientWidth, height: document.documentElement.clientHeight}};
}})()"#,
        clip.x.floor(),
        clip.y.floor(),
    )
}

pub(super) const RESTORE_CAPTURE_SCROLL: &str = r#"(() => {
    const key = Symbol.for('peitho.export.capture.scroll');
    const previous = document[key];
    if (previous) {
        window.scrollTo({left: previous.x, top: previous.y, behavior: 'instant'});
        delete document[key];
    }
    return null;
})()"#;

pub(super) const WAIT_CAPTURE_FRAME: &str = r#"new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(() => resolve(JSON.stringify(true)))))"#;

#[derive(Debug, serde::Deserialize)]
struct ScrolledViewport {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

impl ScrolledViewport {
    fn validate_clip(&self, clip: ScreenshotClip) -> miette::Result<()> {
        if !(self.width > 0.0
            && self.height > 0.0
            && clip.x >= self.x
            && clip.y >= self.y
            && clip.x + clip.width <= self.x + self.width
            && clip.y + clip.height <= self.y + self.height)
        {
            return Err(miette::miette!(
                help = "The theme must keep each .peitho-slide exactly on its canvas-sized page and leave the document scrollable. Do not offset .peitho-slide with margins or positioning, or set overflow on html or body that prevents scrolling or shows a scrollbar.",
                "export screenshot clip {clip:?} is outside the scrolled viewport {self:?}"
            ));
        }
        Ok(())
    }
}

impl CdpClient {
    /// Scroll the whole document-coordinate clip into the viewport, wait for a
    /// frame, capture it, and restore scroll before any page-side layout guard.
    /// Off-viewport captures can contain unpainted Chrome raster tiles (#917).
    pub fn capture_in_viewport(
        &mut self,
        request: PngCaptureRequest,
        deadline: Instant,
    ) -> miette::Result<CapturedPng> {
        let result = (|| {
            let clip = request.clip;
            // Save scroll in the document so cleanup can restore it even if
            // evaluation fails after scrolling but before returning offsets.
            let viewport: ScrolledViewport =
                self.evaluate_json(&scroll_capture_expression(clip), deadline)?;
            viewport.validate_clip(clip)?;
            let _: bool = page_json(self, WAIT_CAPTURE_FRAME, deadline)?;
            self.page_capture_screenshot(request, deadline)
        })();
        cleanup_before_deadline(result, deadline, "restoring export capture scroll", || {
            self.evaluate_json::<serde_json::Value>(RESTORE_CAPTURE_SCROLL, deadline)
                .map(|_| ())
        })
    }
}

fn cleanup_before_deadline<T>(
    result: miette::Result<T>,
    deadline: Instant,
    action: &str,
    cleanup: impl FnOnce() -> miette::Result<()>,
) -> miette::Result<T> {
    // Keep a deadline failure intact instead of adding errors from cleanup
    // commands that cannot run. Chrome and its profile are discarded anyway.
    if result.is_err() && Instant::now() >= deadline {
        return result;
    }
    finish_with_cleanup(result, cleanup(), action)
}

fn finish_with_cleanup<T>(
    result: miette::Result<T>,
    cleanup: miette::Result<()>,
    action: &str,
) -> miette::Result<T> {
    match (result, cleanup) {
        (Ok(value), Ok(())) => Ok(value),
        (Err(error), Ok(())) => Err(error),
        (Ok(_), Err(error)) => {
            let message = format!("{action}: {error}");
            Err(error.wrap_err(message))
        }
        (Err(error), Err(cleanup)) => {
            let message = format!("{error}; {action}: {cleanup}");
            Err(error.wrap_err(message))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{with_cdp_peer, CdpStep};
    use super::*;
    use base64::Engine as _;
    use peitho_core::export::measured::capture::{
        ExportDecorationDiagnostic, ExportDecorationKind, ExportPageIdentity,
    };
    use serde_json::json;

    fn expected_scroll_expression(clip: ScreenshotClip) -> String {
        format!(
            r#"(() => {{
    const key = Symbol.for('peitho.export.capture.scroll');
    if (document[key]) throw new Error('export capture scroll is already saved');
    document[key] = {{x: window.scrollX, y: window.scrollY}};
    window.scrollTo({{left: {}, top: {}, behavior: 'instant'}});
    return {{x: window.scrollX, y: window.scrollY, width: document.documentElement.clientWidth, height: document.documentElement.clientHeight}};
}})()"#,
            clip.x.floor(),
            clip.y.floor(),
        )
    }

    fn scroll_capture_step(clip: ScreenshotClip, viewport: serde_json::Value) -> CdpStep {
        CdpStep::evaluation(
            &expected_scroll_expression(clip),
            json!({"result": {"result": {"type": "object", "value": viewport}}}),
        )
    }

    const EXPECTED_WAIT_CAPTURE_FRAME: &str = r#"new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(() => resolve(JSON.stringify(true)))))"#;

    fn wait_capture_frame_step() -> CdpStep {
        CdpStep::evaluation(
            EXPECTED_WAIT_CAPTURE_FRAME,
            json!({"result": {"result": {"type": "string", "value": "true"}}}),
        )
    }

    const EXPECTED_RESTORE_CAPTURE_SCROLL: &str = r#"(() => {
    const key = Symbol.for('peitho.export.capture.scroll');
    const previous = document[key];
    if (previous) {
        window.scrollTo({left: previous.x, top: previous.y, behavior: 'instant'});
        delete document[key];
    }
    return null;
})()"#;

    fn restore_capture_step() -> CdpStep {
        CdpStep::evaluation(
            EXPECTED_RESTORE_CAPTURE_SCROLL,
            json!({"result": {"result": {"type": "object", "subtype": "null", "value": null}}}),
        )
    }

    #[test]
    fn capture_scroll_expressions_are_instant() {
        let clip = ScreenshotClip::new(1600.25, 2000.5, 256.5, 128.25).unwrap();
        assert_eq!(
            scroll_capture_expression(clip),
            expected_scroll_expression(clip)
        );
        assert_eq!(RESTORE_CAPTURE_SCROLL, EXPECTED_RESTORE_CAPTURE_SCROLL);
    }

    #[test]
    fn capture_in_viewport_scrolls_captures_document_clip_and_restores() {
        let clip = ScreenshotClip::new(1600.25, 2000.5, 256.5, 128.25).unwrap();
        let png = background_test_png(10, png::Compression::High);
        for fast in [false, true] {
            let mut parameters = json!({"format": "png", "clip": {
                "x": 1600.25, "y": 2000.5, "width": 256.5, "height": 128.25, "scale": 1
            }});
            if fast {
                parameters["optimizeForSpeed"] = json!(true);
            }
            with_cdp_peer(
                vec![
                    scroll_capture_step(
                        clip,
                        json!({"x": 1600, "y": 2000, "width": 800, "height": 600}),
                    ),
                    wait_capture_frame_step(),
                    CdpStep::result(
                        "Page.captureScreenshot",
                        parameters,
                        json!({"data": base64::engine::general_purpose::STANDARD.encode(&png)}),
                    ),
                    restore_capture_step(),
                ],
                |client, deadline| {
                    let request = if fast {
                        PngCaptureRequest::fast(clip)
                    } else {
                        PngCaptureRequest::new(clip)
                    };
                    assert_eq!(capture_png(client, request, deadline).unwrap().bytes(), png);
                },
            );
        }
    }

    #[test]
    fn capture_in_viewport_accepts_clamped_scroll_when_clip_fits() {
        let clip = ScreenshotClip::new(1600.25, 2000.5, 256.5, 128.25).unwrap();
        let png = background_test_png(10, png::Compression::High);
        with_cdp_peer(
            vec![
                scroll_capture_step(
                    clip,
                    json!({"x": 1600, "y": 1900, "width": 800, "height": 600}),
                ),
                wait_capture_frame_step(),
                CdpStep::result(
                    "Page.captureScreenshot",
                    json!({"format": "png", "clip": {
                        "x": 1600.25, "y": 2000.5, "width": 256.5, "height": 128.25, "scale": 1
                    }}),
                    json!({"data": base64::engine::general_purpose::STANDARD.encode(&png)}),
                ),
                restore_capture_step(),
            ],
            |client, deadline| {
                assert_eq!(
                    capture_png(client, PngCaptureRequest::new(clip), deadline)
                        .unwrap()
                        .bytes(),
                    png,
                );
            },
        );
    }

    #[test]
    fn capture_in_viewport_restores_after_screenshot_failure() {
        let clip = ScreenshotClip::new(1600.25, 2000.5, 256.5, 128.25).unwrap();
        with_cdp_peer(
            vec![
                scroll_capture_step(
                    clip,
                    json!({"x": 1600, "y": 2000, "width": 800, "height": 600}),
                ),
                wait_capture_frame_step(),
                CdpStep::error(
                    "Page.captureScreenshot",
                    json!({"format": "png", "clip": {
                        "x": 1600.25, "y": 2000.5, "width": 256.5, "height": 128.25, "scale": 1
                    }}),
                    "capture failed",
                ),
                restore_capture_step(),
            ],
            |client, deadline| {
                let error =
                    capture_png(client, PngCaptureRequest::new(clip), deadline).unwrap_err();
                assert!(error.to_string().contains("capture failed"), "{error}");
            },
        );
    }

    #[test]
    fn capture_in_viewport_restores_after_frame_wait_failure() {
        let clip = ScreenshotClip::new(0.0, 1440.0, 1280.0, 720.0).unwrap();
        with_cdp_peer(
            vec![
                scroll_capture_step(
                    clip,
                    json!({"x": 0, "y": 1440, "width": 1280, "height": 720}),
                ),
                CdpStep::evaluation(
                    EXPECTED_WAIT_CAPTURE_FRAME,
                    json!({"result": {"exceptionDetails": {"text": "frame wait failed"}}}),
                ),
                restore_capture_step(),
            ],
            |client, deadline| {
                let error =
                    capture_png(client, PngCaptureRequest::new(clip), deadline).unwrap_err();
                assert!(error.to_string().contains("frame wait failed"), "{error}");
            },
        );
    }

    #[test]
    fn capture_in_viewport_rejects_clip_outside_actual_viewport_without_screenshot() {
        let clip = ScreenshotClip::new(1600.25, 2000.5, 256.5, 128.25).unwrap();
        for viewport in [
            json!({"x": 1601, "y": 2000, "width": 800, "height": 600}),
            json!({"x": 1600, "y": 2001, "width": 800, "height": 600}),
            json!({"x": 1000, "y": 2000, "width": 800, "height": 600}),
            json!({"x": 1600, "y": 1500, "width": 800, "height": 600}),
        ] {
            with_cdp_peer(
                vec![scroll_capture_step(clip, viewport), restore_capture_step()],
                |client, deadline| {
                    let error =
                        capture_png(client, PngCaptureRequest::new(clip), deadline).unwrap_err();
                    let message = error.to_string();
                    assert!(message.contains("outside the scrolled viewport"), "{error}");
                    for coordinate in ["1600.25", "2000.5", "256.5", "128.25"] {
                        assert!(message.contains(coordinate), "{error}");
                    }
                },
            );
        }
    }

    #[test]
    fn capture_in_viewport_restores_even_when_scroll_readback_fails() {
        let clip = ScreenshotClip::new(0.0, 720.0, 1280.0, 720.0).unwrap();
        let scroll = CdpStep::evaluation(
            &expected_scroll_expression(clip),
            json!({"result": {"exceptionDetails": {"text": "scroll readback failed"}}}),
        );
        with_cdp_peer(vec![scroll, restore_capture_step()], |client, deadline| {
            let error = capture_png(client, PngCaptureRequest::new(clip), deadline).unwrap_err();
            assert!(
                error.to_string().contains("scroll readback failed"),
                "{error}"
            );
        });
    }

    fn background_test_png(value: u8, compression: png::Compression) -> Vec<u8> {
        let mut bytes = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut bytes, 8, 4);
            encoder.set_compression(compression);
            encoder
                .write_header()
                .unwrap()
                .write_image_data(&[value; 32])
                .unwrap();
        }
        bytes
    }

    fn background_test_encodings(value: u8) -> (Vec<u8>, Vec<u8>) {
        let fast = background_test_png(value, png::Compression::NoCompression);
        let default = background_test_png(value, png::Compression::High);
        assert_ne!(fast, default, "the probe encoding must be distinguishable");
        assert_eq!(
            PngImage::decode(fast.clone()).unwrap().pixel_hash(),
            PngImage::decode(default.clone()).unwrap().pixel_hash(),
        );
        (fast, default)
    }

    fn background_test_preparation(index: usize) -> ExportBackgroundPreparation {
        let key = format!("page-{index}");
        ExportBackgroundPreparation {
            key: key.clone(),
            step: index,
            clip: ExportCaptureClip {
                x: 0.25,
                y: index as f64 * 8.5,
                width: 8.0,
                height: 4.0,
            },
            diagnostics: vec![ExportDecorationDiagnostic {
                key,
                step: index,
                slot: None,
                fragment: None,
                kind: ExportDecorationKind::Gradient,
                detail: None,
            }],
        }
    }

    fn background_test_steps(
        preparation: &ExportBackgroundPreparation,
        probe: Option<&[u8]>,
        default_capture: Option<&[u8]>,
    ) -> Vec<CdpStep> {
        let status = || {
            CdpStep::result(
                "Runtime.evaluate",
                json!({"expression": ERROR_EXPRESSION, "returnByValue": true}),
                json!({"result": {"type": "object", "subtype": "null", "value": null}}),
            )
        };
        let identity = serde_json::to_string(&ExportPageIdentity {
            key: preparation.key.clone(),
            step: preparation.step,
        })
        .unwrap();
        let mut steps = vec![
            status(),
            CdpStep::evaluation(
                &format!(
                    "document[Symbol.for('peitho.export.measure')].prepareBackground({identity})"
                ),
                json!({"result": {"result": {"type": "string", "value": serde_json::to_string(preparation).unwrap()}}}),
            ),
        ];
        let clip = preparation.clip;
        let clip = ScreenshotClip::new(clip.x, clip.y, clip.width, clip.height).unwrap();
        if let Some(bytes) = probe {
            steps.extend(CdpStep::viewport_capture(
                PngCaptureRequest::fast(clip),
                json!({"data": base64::engine::general_purpose::STANDARD.encode(bytes)}),
            ));
        }
        if let Some(bytes) = default_capture {
            steps.extend(CdpStep::viewport_capture(
                PngCaptureRequest::new(clip),
                json!({"data": base64::engine::general_purpose::STANDARD.encode(bytes)}),
            ));
        }
        steps.push(status());
        steps
    }

    fn run_background_test(
        mode: BackgroundCaptureMode,
        preparations: &[ExportBackgroundPreparation],
        steps: Vec<CdpStep>,
    ) -> Vec<BackgroundPng> {
        let mut returned = Vec::new();
        with_cdp_peer(steps, |client, deadline| {
            let mut executor = CdpCapture {
                client,
                root: NodeId(std::num::NonZeroU32::new(1).unwrap()),
                canvas: ExportCanvas { w: 8.0, h: 4.0 },
                deadline,
                operation_timeout: Duration::from_secs(5),
                background_mode: mode,
                backgrounds: std::collections::BTreeMap::new(),
            };
            for preparation in preparations {
                returned.push(
                    executor
                        .background(&BackgroundCapture {
                            id: ExportPageIdentity {
                                key: preparation.key.clone(),
                                step: preparation.step,
                            },
                        })
                        .unwrap(),
                );
            }
        });
        for (returned, preparation) in returned.iter().zip(preparations) {
            assert_eq!(returned.clip, preparation.clip);
            assert_eq!(returned.diagnostics, preparation.diagnostics);
        }
        returned
    }

    #[test]
    fn background_probe_reuses_default_bytes_with_each_pages_metadata() {
        let (fast, default) = background_test_encodings(10);
        let preparations = [
            background_test_preparation(0),
            background_test_preparation(1),
        ];
        let mut steps = background_test_steps(&preparations[0], Some(&fast), Some(&default));
        steps.extend(background_test_steps(&preparations[1], Some(&fast), None));
        let returned = run_background_test(
            BackgroundCaptureMode::ProbeThenCapture,
            &preparations,
            steps,
        );
        for background in returned {
            assert_eq!(background.png.bytes(), default);
            assert_ne!(background.png.bytes(), fast);
        }
    }

    #[test]
    fn background_probe_captures_new_pixels_with_default_encoding() {
        let (fast_a, default_a) = background_test_encodings(10);
        let (fast_b, default_b) = background_test_encodings(20);
        assert_ne!(
            PngImage::decode(fast_a.clone()).unwrap().pixel_hash(),
            PngImage::decode(fast_b.clone()).unwrap().pixel_hash(),
        );
        let preparations = [
            background_test_preparation(0),
            background_test_preparation(1),
        ];
        let mut steps = background_test_steps(&preparations[0], Some(&fast_a), Some(&default_a));
        steps.extend(background_test_steps(
            &preparations[1],
            Some(&fast_b),
            Some(&default_b),
        ));
        let returned = run_background_test(
            BackgroundCaptureMode::ProbeThenCapture,
            &preparations,
            steps,
        );
        assert_eq!(returned[0].png.bytes(), default_a);
        assert_eq!(returned[1].png.bytes(), default_b);
        assert_ne!(returned[1].png.bytes(), fast_b);
    }

    #[test]
    fn background_probe_keys_stored_image_by_its_own_pixels() {
        let (fast_a, _) = background_test_encodings(10);
        let (fast_b, default_b) = background_test_encodings(20);
        let (_, default_c) = background_test_encodings(30);
        let preparations = [
            background_test_preparation(0),
            background_test_preparation(1),
            background_test_preparation(2),
        ];
        let mut steps = background_test_steps(&preparations[0], Some(&fast_a), Some(&default_b));
        steps.extend(background_test_steps(
            &preparations[1],
            Some(&fast_a),
            Some(&default_c),
        ));
        steps.extend(background_test_steps(&preparations[2], Some(&fast_b), None));
        let returned = run_background_test(
            BackgroundCaptureMode::ProbeThenCapture,
            &preparations,
            steps,
        );
        assert_eq!(returned[0].png.bytes(), default_b);
        assert_eq!(returned[1].png.bytes(), default_c);
        assert_eq!(returned[2].png.bytes(), default_b);
    }

    #[test]
    fn background_probe_keeps_first_default_bytes_when_page_changes_to_known_pixels() {
        let (fast_a, default_a1) = background_test_encodings(10);
        let (fast_b, _) = background_test_encodings(20);
        // A later default capture can encode A's pixels differently from A1.
        let default_a2 = fast_a.clone();
        assert_ne!(default_a1, default_a2);
        let preparations = [
            background_test_preparation(0),
            background_test_preparation(1),
            background_test_preparation(2),
        ];
        let mut steps = background_test_steps(&preparations[0], Some(&fast_a), Some(&default_a1));
        steps.extend(background_test_steps(
            &preparations[1],
            Some(&fast_b),
            Some(&default_a2),
        ));
        steps.extend(background_test_steps(&preparations[2], Some(&fast_a), None));
        let returned = run_background_test(
            BackgroundCaptureMode::ProbeThenCapture,
            &preparations,
            steps,
        );
        // Page 2 returns the stored A1 image immediately; page 3 also reuses A1.
        for background in returned {
            assert_eq!(background.png.bytes(), default_a1);
            assert_ne!(background.png.bytes(), default_a2);
        }
    }

    #[test]
    fn background_capture_every_uses_one_default_screenshot_per_page() {
        let (_, default) = background_test_encodings(10);
        let preparations = [
            background_test_preparation(0),
            background_test_preparation(1),
        ];
        let mut steps = background_test_steps(&preparations[0], None, Some(&default));
        steps.extend(background_test_steps(
            &preparations[1],
            None,
            Some(&default),
        ));
        let returned =
            run_background_test(BackgroundCaptureMode::CaptureEvery, &preparations, steps);
        for background in returned {
            assert_eq!(background.png.bytes(), default);
        }
    }

    #[test]
    fn measurement_help_uses_the_exception_class_only() {
        for (class, description, expected) in [
            (
                Some("ExportPageUnsettledError"),
                "changed: colon: in message",
                true,
            ),
            (
                Some("Error"),
                "PPTX PptxPageUnsettledError: author text must not select a type",
                false,
            ),
            (
                None,
                "Uncaught Error: ExportPageUnsettledError: old description",
                false,
            ),
            (
                Some("ExportUnsupportedContentError"),
                "ExportPageUnsettledError: in a different error",
                false,
            ),
        ] {
            let response = serde_json::json!({"exceptionDetails": {
                "exception": {"className": class, "description": description}
            }});
            let error = decode_export_measurement(&response).unwrap_err();
            assert_eq!(error.help().is_some(), expected, "{response}");
            assert!(error.to_string().contains(description), "{error}");
            assert!(error
                .chain()
                .any(|error| error.is::<super::super::CdpEvaluationError>()));
        }
        assert_eq!(
            decode_export_measurement(
                &serde_json::json!({"result": {"type":"string", "value":"{}"}})
            )
            .unwrap(),
            "{}"
        );
    }

    #[test]
    fn executor_operation_errors_leave_location_to_core() {
        let probe = FontProbe {
            id: peitho_core::export::measured::capture::FontProbeId {
                css_family: "Brand, sans-serif".into(),
                script: peitho_core::export::measured::capture::FontScript::Latin,
                variant: Default::default(),
                location: MeasurementLocation::Page {
                    key: "title".into(),
                    step: 0,
                },
            },
            characters: "Title".into(),
            character_count: 5,
        };
        let source = operation_error(
            CaptureOperation::Probe(&probe),
            capture_error(serde_json::from_str::<bool>("invalid").unwrap_err()),
        );
        let error = execution_error(CaptureExecutionError::Capture {
            location: probe.id.location.clone(),
            source,
        });
        assert!(error
            .chain()
            .any(|source| source.is::<CaptureExecutionError<OperationError>>()));
        let message = error.to_string();
        assert_eq!(
            message.matches("slide 'title' step 0").count(),
            1,
            "{message}"
        );
        for context in ["Brand, sans-serif", "Latin", "normal 400"] {
            assert!(message.contains(context), "{message}");
        }
        assert!(error.chain().any(|error| error.is::<serde_json::Error>()));

        let error = execution_error(CaptureExecutionError::Capture {
            location: probe.id.location.clone(),
            source: operation_error(CaptureOperation::Probe(&probe), miette::miette!("inner")),
        });
        assert_eq!(
            error.to_string(),
            "slide 'title' step 0: font probe \"Brand, sans-serif\" Latin normal 400: inner",
        );
        // The terminal renders only the report. Retain the concrete core and
        // operation errors as sources rather than erasing those layers.
        assert!(error
            .chain()
            .any(|source| source.is::<CaptureExecutionError<OperationError>>()));
        assert!(error.chain().any(|source| source.is::<OperationError>()));
        assert_eq!(error.chain().last().unwrap().to_string(), "inner");
    }

    #[test]
    fn execution_errors_keep_png_and_page_measurement_sources() {
        let background = BackgroundCapture {
            id: peitho_core::export::measured::capture::ExportPageIdentity {
                key: "title".into(),
                step: 0,
            },
        };
        let source = operation_error(
            CaptureOperation::Background(&background),
            capture_error(PngImage::decode(vec![]).unwrap_err()),
        );
        let error = execution_error(CaptureExecutionError::Capture {
            location: background.id.location(),
            source,
        });
        assert_eq!(error.to_string().matches("slide 'title' step 0").count(), 1);
        assert!(error
            .chain()
            .any(|source| source.is::<peitho_core::export::measured::capture::InvalidPng>()));

        let invalid = InvalidMeasurement {
            location: background.id.location(),
            message: "background PNG dimensions differ from the requested device scale".into(),
            help: None,
        };
        let error = execution_error(CaptureExecutionError::Measurement(invalid.clone()));
        assert!(error
            .chain()
            .any(|source| source.is::<CaptureExecutionError<OperationError>>()));
        assert_eq!(error.to_string().matches("slide 'title' step 0").count(), 1);
        assert!(error
            .chain()
            .any(|source| source.downcast_ref::<InvalidMeasurement>() == Some(&invalid)));
    }

    #[test]
    fn measurement_error_exposes_the_core_help_text() {
        let invalid = InvalidMeasurement {
            location: MeasurementLocation::Page {
                key: "intro".into(),
                step: 0,
            },
            message: "background PNG clip differs from the logical canvas".into(),
            help: Some("size .peitho-slide to the logical canvas".into()),
        };
        let error = measurement_error(invalid);
        assert_eq!(
            error.help().unwrap().to_string(),
            "size .peitho-slide to the logical canvas"
        );
    }

    #[test]
    fn background_preflight_keeps_the_core_error_help_and_location_once() {
        let background = BackgroundCapture {
            id: peitho_core::export::measured::capture::ExportPageIdentity {
                key: "title".into(),
                step: 0,
            },
        };
        let location = background.id.location();
        let invalid = ExportCaptureClip {
            x: 0.0,
            y: 0.0,
            width: 1280.0,
            height: 0.0,
        }
        .validate_background(
            ExportCanvas {
                w: 1280.0,
                h: 720.0,
            },
            &location,
        )
        .unwrap_err();
        let error = execution_error(CaptureExecutionError::Capture {
            location: location.clone(),
            source: operation_error(
                CaptureOperation::Background(&background),
                measurement_error(invalid),
            ),
        });
        assert_eq!(
            error.to_string(),
            "slide 'title' step 0: background PNG clip differs from the logical canvas"
        );
        assert!(error
            .help()
            .unwrap()
            .to_string()
            .contains("height: var(--peitho-canvas-height)"));
        assert!(error
            .chain()
            .any(|source| source.is::<InvalidMeasurement>()));
    }

    #[test]
    fn operation_error_keeps_inner_help_once_with_location_once() {
        let location = MeasurementLocation::Page {
            key: "title".into(),
            step: 0,
        };
        for context in [None, Some("font probe sentinel".into())] {
            let source = miette::miette!(help = "operation help sentinel", "operation failed")
                .wrap_err("inner context");
            let error = execution_error(CaptureExecutionError::Capture {
                location: location.clone(),
                source: OperationError { context, source },
            });
            let help = error.help().unwrap().to_string();
            assert_eq!(help, "operation help sentinel");
            let rendered = format!("{error}\n  = help: {help}");
            assert_eq!(rendered.matches("operation help sentinel").count(), 1);
            assert_eq!(rendered.matches(&location.to_string()).count(), 1);
            assert!(error.chain().any(|source| source.is::<OperationError>()));
        }
    }

    #[test]
    fn viewport_containment_error_keeps_theme_help_once_with_location() {
        let background = BackgroundCapture {
            id: ExportPageIdentity {
                key: "title".into(),
                step: 0,
            },
        };
        // A displaced slide, a document that cannot scroll, and a root scrollbar.
        for (clip, viewport) in [
            (
                ScreenshotClip::new(10.0, 10.0, 1280.0, 720.0).unwrap(),
                ScrolledViewport {
                    x: 0.0,
                    y: 0.0,
                    width: 1280.0,
                    height: 720.0,
                },
            ),
            (
                ScreenshotClip::new(0.0, 720.0, 1280.0, 720.0).unwrap(),
                ScrolledViewport {
                    x: 0.0,
                    y: 0.0,
                    width: 1280.0,
                    height: 720.0,
                },
            ),
            (
                ScreenshotClip::new(0.0, 0.0, 1280.0, 720.0).unwrap(),
                ScrolledViewport {
                    x: 0.0,
                    y: 0.0,
                    width: 1265.0,
                    height: 720.0,
                },
            ),
        ] {
            let error = execution_error(CaptureExecutionError::Capture {
                location: background.id.location(),
                source: operation_error(
                    CaptureOperation::Background(&background),
                    viewport.validate_clip(clip).unwrap_err(),
                ),
            });
            let help = error
                .help()
                .expect("containment errors must expose theme help")
                .to_string();
            assert_eq!(help, "The theme must keep each .peitho-slide exactly on its canvas-sized page and leave the document scrollable. Do not offset .peitho-slide with margins or positioning, or set overflow on html or body that prevents scrolling or shows a scrollbar.");
            let rendered = format!("{error}\n  = help: {help}");
            assert_eq!(rendered.matches(&help).count(), 1);
            assert_eq!(rendered.matches("slide 'title' step 0").count(), 1);
            assert!(error.to_string().contains("outside the scrolled viewport"));
        }
    }

    #[test]
    fn plan_error_keeps_the_structured_core_source_even_when_cleanup_fails() {
        let invalid = InvalidMeasurement {
            location: MeasurementLocation::Fragment {
                key: "intro".into(),
                step: 1,
                slot: "body".into(),
                fragment: "body:2".into(),
                line: Some(12),
            },
            message: "missing raster PNG".into(),
            help: None,
        };
        for cleanup_fails in [false, true] {
            let result: miette::Result<()> = Err(measurement_error(invalid.clone()));
            let cleanup = if cleanup_fails {
                Err(miette::miette!("navigation failed"))
            } else {
                Ok(())
            };
            let error = cleanup_before_deadline(
                result,
                export_operation_deadline(Duration::from_secs(5)),
                "discarding document",
                || cleanup,
            )
            .unwrap_err();
            assert_eq!(
                error.to_string(),
                if cleanup_fails {
                    format!("{invalid}; discarding document: navigation failed")
                } else {
                    invalid.to_string()
                },
            );
            assert_eq!(
                error
                    .downcast_ref::<ExportMeasurementDiagnostic>()
                    .unwrap()
                    .0,
                invalid
            );
            assert!(error
                .chain()
                .any(|source| source.downcast_ref::<InvalidMeasurement>() == Some(&invalid)));
            assert_eq!(error.to_string().matches("slide 'intro' step 1").count(), 1);
        }
    }

    #[test]
    fn expired_failure_skips_cleanup_and_keeps_the_original_error() {
        let error = cleanup_before_deadline::<()>(
            Err(miette::miette!("operation timeout sentinel")),
            Instant::now(),
            "cleanup must not run",
            || panic!("must not attempt cleanup after the failed operation's deadline"),
        )
        .unwrap_err();
        assert_eq!(error.to_string(), "operation timeout sentinel");
    }

    #[test]
    fn successful_capture_keeps_a_cleanup_errors_structured_source() {
        let invalid = InvalidMeasurement {
            location: MeasurementLocation::Deck,
            message: "cleanup failed".into(),
            help: None,
        };
        let error = finish_with_cleanup(
            Ok(()),
            Err(measurement_error(invalid.clone())),
            "discarding document",
        )
        .unwrap_err();
        assert!(error.to_string().contains("discarding document"));
        assert!(error
            .chain()
            .any(|source| source.downcast_ref::<InvalidMeasurement>() == Some(&invalid)));
    }
}
