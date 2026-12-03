//! Execute the pure plan against an already measured private document.

use std::time::Instant;

use peitho_core::pptx::{
    capture::{
        BackgroundPng, CaptureOperation, CapturePlan, CaptureResults, FontProbe, FontProbeReport,
        FontUsage, PlannedCapture, PngImage, PptxBackgroundPreparation, PptxCaptureClip,
        PptxRasterPreparation, RasterPng,
    },
    design::Typeface,
    measure::{MeasurementLocation, ResolvedFont},
};
use serde::de::DeserializeOwned;

use super::{CdpClient, NodeId, PngCaptureRequest, ScreenshotClip};

pub(super) const FONT_PROBE_SELECTOR: &str = "#peitho-pptx-font-probe";
pub(super) const REMOVE_FONT_PROBE: &str = r#"(() => {
    const node = document.getElementById('peitho-pptx-font-probe');
    if (!node) throw new Error('PPTX font probe disappeared before removal');
    node.remove();
    return null;
})()"#;
const ERROR_EXPRESSION: &str = "document.documentElement?.getAttribute('data-peitho-pptx-error') ?? document.documentElement?.getAttribute('data-peitho-pptx-measure-error') ?? null";

pub(super) fn font_probe_expression(probe: &FontProbe) -> String {
    let family =
        serde_json::to_string(&probe.id.css_family).expect("font family string serializes");
    let characters =
        serde_json::to_string(&probe.characters).expect("probe text string serializes");
    format!(
        r#"(async () => {{
        if (document.getElementById('peitho-pptx-font-probe')) throw new Error('PPTX font probe id already exists');
        const node = document.createElement('span');
        node.id = 'peitho-pptx-font-probe';
        node.style.cssText = 'all: initial !important; position: fixed !important; left: 0 !important; top: 0 !important; width: max-content !important; height: auto !important; white-space: pre !important; font-size: 32px !important; line-height: normal !important; pointer-events: none !important; contain: layout style paint !important';
        node.style.setProperty('font-family', {family}, 'important');
        node.textContent = {characters};
        document.body.append(node);
        try {{
            await document.fonts.load('32px ' + {family}, {characters});
            await document.fonts.ready;
            node.getBoundingClientRect();
            return true;
        }} catch (error) {{ node.remove(); throw error; }}
    }})()"#
    )
}

pub(super) fn probe_font(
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
                            miette::miette!("invalid actual font family: {error}")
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
        .map_err(|error| miette::miette!("{}: {error}", probe.id.location))
}

/// Runs probes, transparent raster captures/restores, then terminal backgrounds.
/// The measurement document is navigated away on success or failure; its capture
/// state is never reused. The caller owns Chrome's usual shutdown lifecycle.
pub fn execute_pptx_capture<'a>(
    client: &mut CdpClient,
    plan: CapturePlan<'a>,
    deadline: Instant,
) -> miette::Result<PlannedCapture<'a>> {
    let result = execute_operations(client, &plan, deadline).and_then(|results| {
        plan.complete(results)
            .map_err(|error| miette::miette!("{error}"))
    });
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
        let location = match operation {
            CaptureOperation::Probe(probe) => probe.id.location.clone(),
            CaptureOperation::Raster(raster) => raster.location.clone(),
            CaptureOperation::Background(background) => background.id.location(),
        };
        let result = (|| {
            client.ensure_status_succeeded(ERROR_EXPRESSION, "PPTX capture document", deadline)?;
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
                        &location,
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
                        &format!("document[Symbol.for('peitho.pptx.measure')].prepareBackground({identity})"), &location, deadline)?;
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
            client.ensure_status_succeeded(ERROR_EXPRESSION, "PPTX capture document", deadline)
        })();
        result.map_err(|error| miette::miette!("{location}: {error}"))?;
    }
    Ok(results)
}

fn page_json<T: DeserializeOwned>(
    client: &mut CdpClient,
    expression: &str,
    location: &MeasurementLocation,
    deadline: Instant,
) -> miette::Result<T> {
    let json: String = client.evaluate_json(expression, deadline)?;
    serde_json::from_str(&json)
        .map_err(|error| miette::miette!("{location}: invalid PPTX capture JSON: {error}"))
}

fn capture_png(
    client: &mut CdpClient,
    clip: PptxCaptureClip,
    deadline: Instant,
) -> miette::Result<PngImage> {
    let clip = ScreenshotClip::new(clip.x, clip.y, clip.width, clip.height)?;
    let png = client.page_capture_screenshot(PngCaptureRequest::new(clip), deadline)?;
    PngImage::decode(png.as_ref().to_vec()).map_err(|error| miette::miette!("{error}"))
}

fn finish_with_cleanup<T>(
    result: miette::Result<T>,
    cleanup: miette::Result<()>,
    action: &str,
) -> miette::Result<T> {
    match (result, cleanup) {
        (Ok(value), Ok(())) => Ok(value),
        (Err(error), Ok(())) => Err(error),
        (Ok(_), Err(error)) => Err(miette::miette!("{action}: {error}")),
        (Err(error), Err(cleanup)) => Err(miette::miette!("{error}; {action}: {cleanup}")),
    }
}
