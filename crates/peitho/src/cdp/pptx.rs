//! Execute the pure plan against an already measured private document.

use std::time::Instant;

use peitho_core::pptx::{
    capture::{
        BackgroundPng, CaptureOperation, CapturePlan, CaptureResults, FontProbe, FontProbeReport,
        FontUsage, PlannedCapture, PngImage, PptxBackgroundPreparation, PptxCaptureClip,
        PptxRasterPreparation, RasterPng,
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

pub fn probe_font(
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
        .map_err(|error| operation_error(CaptureOperation::Probe(probe), error))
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
    let result = execute_operations(client, &plan, deadline)
        .and_then(|results| plan.complete(results).map_err(measurement_error));
    let discarded = discard_document(client, deadline);
    finish_with_cleanup(
        result,
        discarded,
        "discarding the PPTX measurement document",
    )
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

fn execute_operations(
    client: &mut CdpClient,
    plan: &CapturePlan<'_>,
    deadline: Instant,
) -> miette::Result<CaptureResults> {
    let mut results = CaptureResults::default();
    client.dom_enable(deadline)?;
    client.css_enable(deadline)?;
    let root = client.dom_document(deadline)?;
    for operation in plan.operations() {
        client
            .ensure_status_succeeded(ERROR_EXPRESSION, "PPTX capture document", deadline)
            .map_err(|error| operation_error(operation, error))?;
        let result = (|| {
            match operation {
                CaptureOperation::Probe(probe) => {
                    let report = probe_font(client, root, probe, deadline)?;
                    results.fonts.insert(probe.id.clone(), report);
                }
                CaptureOperation::Raster(raster) => {
                    let identity =
                        serde_json::to_string(&raster.id).expect("raster identity serializes");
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
                    let png =
                        finish_with_cleanup(captured, reset, "resetting the capture background")?;
                    results.rasters.insert(
                        raster.id.clone(),
                        RasterPng {
                            clip: preparation.clip,
                            png,
                        },
                    );
                }
                CaptureOperation::Background(background) => {
                    let identity =
                        serde_json::to_string(&background.id).expect("page identity serializes");
                    let preparation: PptxBackgroundPreparation = page_json(client,
                        &format!("document[Symbol.for('peitho.pptx.measure')].prepareBackground({identity})"), deadline)?;
                    if preparation.key != background.id.key
                        || preparation.step != background.id.step
                    {
                        return Err(miette::miette!(
                            "prepareBackground returned a different page identity"
                        ));
                    }
                    let png = capture_png(client, preparation.clip, deadline)?;
                    results.backgrounds.insert(
                        background.id.clone(),
                        BackgroundPng {
                            clip: preparation.clip,
                            png,
                            diagnostics: preparation.diagnostics,
                        },
                    );
                }
            }
            Ok(())
        })();
        result.map_err(|error| match operation {
            // probe_font already supplies its identity and first location.
            CaptureOperation::Probe(_) => error,
            _ => operation_error(operation, error),
        })?;
        client
            .ensure_status_succeeded(ERROR_EXPRESSION, "PPTX capture document", deadline)
            .map_err(|error| operation_error(operation, error))?;
    }
    Ok(results)
}

fn operation_error(operation: CaptureOperation<'_>, error: miette::Report) -> miette::Report {
    let message = match operation {
        CaptureOperation::Probe(probe) => format!(
            "{}: font probe {:?} {:?} {}: {error}",
            probe.id.location, probe.id.css_family, probe.id.script, probe.id.variant,
        ),
        CaptureOperation::Raster(raster) => format!("{}: {error}", raster.location),
        CaptureOperation::Background(background) => {
            format!("{}: {error}", background.id.location())
        }
    };
    error.wrap_err(message)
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
