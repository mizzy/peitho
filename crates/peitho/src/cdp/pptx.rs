//! Execute the pure plan against an already measured private document.

use std::time::Instant;

use peitho_core::pptx::{
    capture::{
        BackgroundCapture, BackgroundPng, CaptureExecutionError, CaptureExecutor, CaptureOperation,
        CapturePlan, FontProbe, FontProbeReport, FontUsage, PlannedCapture, PngImage,
        PptxBackgroundPreparation, PptxCaptureClip, PptxRasterPreparation, RasterCapture,
        RasterPng,
    },
    design::Typeface,
    measure::{InvalidMeasurement, MeasurementLocation, ResolvedFont},
};
use serde::de::DeserializeOwned;

use super::{CdpClient, NodeId, PngCaptureRequest, ScreenshotClip};

pub(super) const FONT_PROBE_SELECTOR: &str = "#peitho-pptx-font-probe";
pub(super) const REMOVE_FONT_PROBE: &str = r#"(() => {
    document.getElementById('peitho-pptx-font-probe')?.remove();
    return null;
})()"#;
pub(super) const ERROR_EXPRESSION: &str = "document.documentElement?.getAttribute('data-peitho-pptx-error') ?? document.documentElement?.getAttribute('data-peitho-pptx-measure-error') ?? null";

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
        if (document.getElementById('peitho-pptx-font-probe')) throw new Error('PPTX font probe id already exists');
        const node = document.createElement('span');
        node.id = 'peitho-pptx-font-probe';
        node.style.cssText = 'display: block !important; visibility: visible !important; content-visibility: visible !important; opacity: 1 !important; position: fixed !important; left: 0 !important; top: 0 !important; width: max-content !important; height: auto !important; white-space: pre !important; pointer-events: none !important; contain: layout style paint !important';
        node.style.setProperty('font', {font}, 'important');
        if (!node.style.font) throw new Error('PPTX font probe rejected the font shorthand');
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
            return Err(miette::miette!("Chrome did not create the PPTX font probe"));
        }
        let node = client.dom_query_selector(root, FONT_PROBE_SELECTOR, deadline)?;
        let report = client.platform_fonts_for_node(node, deadline)?;
        let fonts = report
            .fonts()
            .iter()
            .map(|font| {
                Ok(FontUsage {
                    font: ResolvedFont {
                        family: Typeface::new(&font.family_name).map_err(|error| {
                            let message = format!("invalid actual font family: {error}");
                            capture_error(error).wrap_err(message)
                        })?,
                        custom: font.is_custom_font,
                    },
                    glyph_count: font.glyph_count,
                })
            })
            .collect::<miette::Result<Vec<_>>>()?;
        Ok(FontProbeReport { fonts })
    })();
    let cleanup = client
        .evaluate_json::<serde_json::Value>(REMOVE_FONT_PROBE, deadline)
        .map(|_| ());
    finish_with_cleanup(result, cleanup, "removing the PPTX font probe")
}

/// Preserve the concrete error itself, including errors with no own source.
#[derive(Debug)]
struct PptxCaptureSource<E>(E);

impl<E: std::fmt::Display> std::fmt::Display for PptxCaptureSource<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

impl<E: std::error::Error + 'static> std::error::Error for PptxCaptureSource<E> {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.0)
    }
}

impl<E: std::error::Error + 'static> miette::Diagnostic for PptxCaptureSource<E> {}

fn capture_error<E: std::error::Error + Send + Sync + 'static>(error: E) -> miette::Report {
    miette::Report::new(PptxCaptureSource(error))
}

/// Keep the core error and its location inspectable across the miette boundary.
#[derive(Debug)]
pub struct PptxMeasurementDiagnostic(pub InvalidMeasurement);

impl std::fmt::Display for PptxMeasurementDiagnostic {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

impl std::error::Error for PptxMeasurementDiagnostic {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.0)
    }
}

impl miette::Diagnostic for PptxMeasurementDiagnostic {
    fn help(&self) -> Option<Box<dyn std::fmt::Display + '_>> {
        self.0
            .help
            .as_ref()
            .map(|help| Box::new(help) as Box<dyn std::fmt::Display>)
    }
}

pub fn measurement_error(error: InvalidMeasurement) -> miette::Report {
    miette::Report::new(PptxMeasurementDiagnostic(error))
}

/// Runs probes, transparent raster captures/restores, then terminal backgrounds.
/// The measurement document is navigated away on success or failure; its capture
/// state is never reused. The caller owns Chrome's usual shutdown lifecycle.
pub fn execute_pptx_capture<'a>(
    client: &mut CdpClient,
    plan: CapturePlan<'a>,
    deadline: Instant,
) -> miette::Result<PlannedCapture<'a>> {
    let result = (|| {
        client.dom_enable(deadline)?;
        client.css_enable(deadline)?;
        let root = client.dom_document(deadline)?;
        plan.execute(&mut CdpCapture {
            client,
            root,
            deadline,
        })
        .map_err(execution_error)
    })();
    let discarded = discard_document(client, deadline);
    finish_with_cleanup(
        result,
        discarded,
        "discarding the PPTX measurement document",
    )
}

fn execution_error(error: CaptureExecutionError<OperationError>) -> miette::Report {
    let message = error.to_string();
    match error {
        CaptureExecutionError::Measurement(error) => measurement_error(error),
        CaptureExecutionError::Capture { source, .. } => source.source.wrap_err(message),
    }
}

fn discard_document(client: &mut CdpClient, deadline: Instant) -> miette::Result<()> {
    client.navigate_to(
        "about:blank",
        "discarding the PPTX measurement document",
        deadline,
    )?;
    // Navigation returns before the new context necessarily commits. This is
    // readiness polling, so reuse the existing narrow context-retry boundary.
    super::wait_for_readiness_with(
        deadline,
        "PPTX document disposal",
        "about:blank",
        |attempt_deadline| {
            client.attribute_ready(
                "location.href === 'about:blank' && document.readyState === 'complete' ? '' : null",
                "PPTX document disposal",
                attempt_deadline,
            )
        },
    )
}

struct CdpCapture<'a> {
    client: &'a mut CdpClient,
    root: NodeId,
    deadline: Instant,
}

impl CaptureExecutor for CdpCapture<'_> {
    type Error = OperationError;

    fn probe(&mut self, probe: &FontProbe) -> Result<FontProbeReport, Self::Error> {
        capture_operation(
            self.client,
            CaptureOperation::Probe(probe),
            self.deadline,
            |client| probe_font(client, self.root, probe, self.deadline),
        )
    }

    fn raster(&mut self, raster: &RasterCapture) -> Result<RasterPng, Self::Error> {
        let deadline = self.deadline;
        capture_operation(
            self.client,
            CaptureOperation::Raster(raster),
            deadline,
            |client| {
                let identity = serde_json::to_string(&raster.id).map_err(capture_error)?;
                let preparation: PptxRasterPreparation = page_json(
                    client,
                    &format!(
                        "document[Symbol.for('peitho.pptx.measure')].isolateRaster({identity})"
                    ),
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
                let captured = capture_png(client, preparation.clip, deadline);
                let restored = client
                    .evaluate_json::<serde_json::Value>(
                        "document[Symbol.for('peitho.pptx.measure')].restoreRaster()",
                        deadline,
                    )
                    .map(|_| ());
                let captured =
                    finish_with_cleanup(captured, restored, "restoring raster isolation");
                let reset = client.set_transparent_capture_background(false, deadline);
                let png = finish_with_cleanup(captured, reset, "resetting the capture background")?;
                Ok(RasterPng {
                    clip: preparation.clip,
                    png,
                })
            },
        )
    }

    fn background(&mut self, background: &BackgroundCapture) -> Result<BackgroundPng, Self::Error> {
        let deadline = self.deadline;
        capture_operation(
            self.client,
            CaptureOperation::Background(background),
            deadline,
            |client| {
                let identity = serde_json::to_string(&background.id).map_err(capture_error)?;
                let preparation: PptxBackgroundPreparation = page_json(
                    client,
                    &format!(
                        "document[Symbol.for('peitho.pptx.measure')].prepareBackground({identity})"
                    ),
                    deadline,
                )?;
                if preparation.key != background.id.key || preparation.step != background.id.step {
                    return Err(miette::miette!(
                        "prepareBackground returned a different page identity"
                    ));
                }
                let png = capture_png(client, preparation.clip, deadline)?;
                Ok(BackgroundPng {
                    clip: preparation.clip,
                    png,
                    diagnostics: preparation.diagnostics,
                })
            },
        )
    }
}

fn capture_operation<T>(
    client: &mut CdpClient,
    operation: CaptureOperation<'_>,
    deadline: Instant,
    run: impl FnOnce(&mut CdpClient) -> miette::Result<T>,
) -> Result<T, OperationError> {
    client
        .ensure_status_succeeded(ERROR_EXPRESSION, "PPTX capture document", deadline)
        .map_err(|error| operation_error(operation, error))?;
    let result = run(client).map_err(|error| operation_error(operation, error))?;
    client
        .ensure_status_succeeded(ERROR_EXPRESSION, "PPTX capture document", deadline)
        .map_err(|error| operation_error(operation, error))?;
    Ok(result)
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
        let message = format!("invalid PPTX capture JSON: {error}");
        capture_error(error).wrap_err(message)
    })
}

fn capture_png(
    client: &mut CdpClient,
    clip: PptxCaptureClip,
    deadline: Instant,
) -> miette::Result<PngImage> {
    let clip = ScreenshotClip::new(clip.x, clip.y, clip.width, clip.height)?;
    let png = client.page_capture_screenshot(PngCaptureRequest::new(clip), deadline)?;
    PngImage::decode(png.as_ref().to_vec()).map_err(capture_error)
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
    use super::*;

    #[test]
    fn executor_operation_errors_leave_location_to_core() {
        let probe = FontProbe {
            id: peitho_core::pptx::capture::FontProbeId {
                css_family: "Brand, sans-serif".into(),
                script: peitho_core::pptx::capture::FontScript::Latin,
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
            error.chain().map(ToString::to_string).collect::<Vec<_>>(),
            [
                "slide 'title' step 0: font probe \"Brand, sans-serif\" Latin normal 400: inner",
                "inner",
            ],
        );
    }

    #[test]
    fn execution_errors_keep_png_and_page_measurement_sources() {
        let background = BackgroundCapture {
            id: peitho_core::pptx::capture::PptxPageIdentity {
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
            .any(|source| source.is::<peitho_core::pptx::capture::InvalidPng>()));

        let invalid = InvalidMeasurement {
            location: background.id.location(),
            message: "background PNG dimensions differ from the requested device scale".into(),
            help: None,
        };
        let error = execution_error(CaptureExecutionError::Measurement(invalid.clone()));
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
            let error = finish_with_cleanup(result, cleanup, "discarding document").unwrap_err();
            assert_eq!(
                error.downcast_ref::<PptxMeasurementDiagnostic>().unwrap().0,
                invalid
            );
            assert!(error
                .chain()
                .any(|source| source.downcast_ref::<InvalidMeasurement>() == Some(&invalid)));
            assert_eq!(error.to_string().matches("slide 'intro' step 1").count(), 1);
        }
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
