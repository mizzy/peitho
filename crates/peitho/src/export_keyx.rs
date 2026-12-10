//! Wire the sealed editable-export pipeline to the Keynote command.

use std::{
    io::{self, Write},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use miette::IntoDiagnostic;
use peitho_core::{
    keyx::{self, KeyxDiagnostic, KeyxOutput},
    pptx::{capture::PreMeasurementDiagnostic, ImageBytes},
};

use crate::{
    absolute_path_for_output, build_artifacts, cdp, core, diagnostics, file_url,
    pptx_background_capture_mode_from_env, pptx_package_error, read_pptx_asset,
    run_chrome_cdp_with_timeout, with_export_workspace, with_pptx_capture,
    write_shared_assets_for_export, BuildArtifacts, CdpExportKind, ExportDiagnostic, LabelStyle,
    OutputFile, PptxCaptureClient, PptxCaptureOptions, PptxMeasurementReady,
    CHROME_ONE_SHOT_TIMEOUT,
};

pub(super) fn export(input: PathBuf, out: Option<PathBuf>) -> miette::Result<()> {
    export_with(input, out, |artifacts, out| {
        with_export_workspace(
            artifacts,
            |workspace| {
                let imports = write_shared_assets_for_export(workspace, artifacts, "Keynote")?;
                let html = core(peitho_core::render_pptx_measure_document(&imports))?;
                std::fs::write(workspace.join("pptx-measure.html"), html).into_diagnostic()
            },
            |chrome, workspace| {
                run_export_with(
                    workspace.path(),
                    artifacts,
                    out,
                    CHROME_ONE_SHOT_TIMEOUT,
                    |capture| {
                        run_chrome_cdp_with_timeout(
                            chrome,
                            workspace,
                            CHROME_ONE_SHOT_TIMEOUT,
                            CdpExportKind::Pptx,
                            capture,
                        )
                    },
                )
            },
        )
    })
    .map_err(keynote_error)
}

fn export_with(
    input: PathBuf,
    out: Option<PathBuf>,
    run: impl FnOnce(&BuildArtifacts, &OutputFile) -> miette::Result<usize>,
) -> miette::Result<()> {
    let artifacts = build_artifacts(&input)?;
    let path = out.unwrap_or_else(|| input.with_extension("keyx"));
    let out = OutputFile::new(&path, &artifacts.input_paths)?;
    let pages = run(&artifacts, &out)?;
    println!("exported {pages} slide(s) to {}", out.path().display());
    Ok(())
}

type CapturedOutput = (
    (usize, miette::Result<KeyxOutput>),
    Option<PreMeasurementDiagnostic>,
);

// Observe the shared settling outcome without changing its token, deadlines or
// capture behavior. On failure, this lets the Keynote formatter replace the
// shared runner's note using the original typed fact rather than parsing text.
struct KeynoteCapture<'a, C> {
    client: &'a mut C,
    network_diagnostic: Option<PreMeasurementDiagnostic>,
}

impl<C: PptxCaptureClient> PptxCaptureClient for KeynoteCapture<'_, C> {
    type Settled<'a>
        = C::Settled<'a>
    where
        Self: 'a;

    fn prepare<'a>(
        &'a mut self,
        url: &str,
        artifacts: &BuildArtifacts,
        deadline: Instant,
        timeout: Duration,
    ) -> miette::Result<Self::Settled<'a>> {
        let settled = self.client.prepare(url, artifacts, deadline, timeout)?;
        self.network_diagnostic = crate::pptx_network_diagnostic(settled.outcome().clone());
        Ok(settled)
    }

    fn measure(settled: C::Settled<'_>, deadline: Instant) -> miette::Result<String> {
        C::measure(settled, deadline)
    }

    fn capture<'a>(
        &mut self,
        plan: peitho_core::pptx::capture::CapturePlan<'a>,
        timeout: Duration,
        mode: cdp::BackgroundCaptureMode,
    ) -> miette::Result<peitho_core::pptx::capture::PlannedCapture<'a>> {
        self.client.capture(plan, timeout, mode)
    }
}

fn run_export_with<C: PptxCaptureClient>(
    workspace: &Path,
    artifacts: &BuildArtifacts,
    out: &OutputFile,
    timeout: Duration,
    run_capture: impl FnOnce(
        &mut dyn FnMut(&mut C, Instant) -> miette::Result<CapturedOutput>,
    ) -> miette::Result<CapturedOutput>,
) -> miette::Result<usize> {
    let url = file_url(&workspace.join("pptx-measure.html"))?;
    let ((pages, output), network_diagnostic) = run_capture(&mut |client, deadline| {
        let mut client = KeynoteCapture {
            client,
            network_diagnostic: None,
        };
        with_pptx_capture(
            &mut client,
            &url,
            artifacts,
            PptxCaptureOptions {
                readiness_deadline: deadline,
                operation_timeout: timeout,
                background_mode: pptx_background_capture_mode_from_env(),
            },
            |_| Ok(()),
            |_, captured| {
                // Build under the capture's borrow; return Rust errors as values
                // so the shared runner shuts Chrome down before propagating them.
                let pages = captured.measurement().pages().count();
                let output = ImageBytes::load(captured, |src| {
                    read_pptx_asset(workspace, &artifacts.image_assets, src)
                })
                .map_err(pptx_package_error)
                .and_then(|images| {
                    keyx::build(&images)
                        .map_err(|error| miette::Report::new(KeyxBuildDiagnostic(error)))
                });
                Ok((pages, output))
            },
        )
        .map_err(|error| {
            let Some(diagnostic) = client.network_diagnostic else {
                return error;
            };
            let shared_note = peitho::labels::render_pptx_diagnostic(
                &diagnostic.clone().into(),
                LabelStyle::PLAIN,
            );
            let keynote_note = peitho::labels::render_keyx_diagnostic(
                &KeyxDiagnostic::Shared(diagnostic.into()),
                LabelStyle::PLAIN,
            );
            let help = diagnostics::report_help(&error)
                .unwrap_or_default()
                .replace(&shared_note, &keynote_note);
            miette::Report::new(ExportDiagnostic {
                message: error.to_string(),
                source: error,
                help,
            })
        })
    })
    .map_err(keynote_error)?;
    output
        .and_then(|output| {
            write_output(
                output,
                LabelStyle::for_stderr(),
                &mut io::stderr().lock(),
                |bytes| {
                    let path = absolute_path_for_output(out.path())?;
                    out.write(bytes).into_diagnostic().map_err(|error| {
                        let message = format!(
                            "failed to write Keynote output at {}: {error}",
                            path.display()
                        );
                        error.wrap_err(message)
                    })
                },
            )
        })
        .map_err(|error| {
            let error = error_with_network_diagnostic(error, network_diagnostic.as_ref());
            miette::Report::new(ExportDiagnostic {
                message: format!("Keynote export failed\ncaused by: {error}"),
                help: diagnostics::report_help(&error).unwrap_or_default(),
                source: error,
            })
        })
        .map_err(keynote_error)?;
    Ok(pages)
}

fn write_output(
    output: KeyxOutput,
    style: LabelStyle,
    diagnostics: &mut dyn Write,
    write: impl FnOnce(&[u8]) -> miette::Result<()>,
) -> miette::Result<()> {
    for diagnostic in &output.diagnostics {
        writeln!(
            diagnostics,
            "{}",
            peitho::labels::render_keyx_diagnostic(diagnostic, style)
        )
        .into_diagnostic()?;
    }
    diagnostics.flush().into_diagnostic()?;
    write(&output.bytes)
}

#[derive(Debug)]
struct KeyxBuildDiagnostic(keyx::KeyxBuildError);

impl std::fmt::Display for KeyxBuildDiagnostic {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(formatter)
    }
}

impl std::error::Error for KeyxBuildDiagnostic {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.0)
    }
}

impl miette::Diagnostic for KeyxBuildDiagnostic {}

fn error_with_network_diagnostic(
    error: miette::Report,
    diagnostic: Option<&PreMeasurementDiagnostic>,
) -> miette::Report {
    let Some(diagnostic) = diagnostic else {
        return error;
    };
    let diagnostic = KeyxDiagnostic::Shared(diagnostic.clone().into());
    let note = peitho::labels::render_keyx_diagnostic(&diagnostic, LabelStyle::PLAIN);
    let help = match diagnostics::report_help(&error) {
        Some(inner) => format!("{inner}\n{note}"),
        None => note,
    };
    miette::Report::new(ExportDiagnostic {
        message: error.to_string(),
        source: error,
        help,
    })
}

/// Shared capture errors retain their typed sources. Adapt only their terminal
/// headline and help here, including names from the private measurement page.
fn keynote_error(error: miette::Report) -> miette::Report {
    miette::Report::new(ExportDiagnostic {
        message: keynote_wording(&error.to_string()),
        help: diagnostics::report_help(&error)
            .map(|help| keynote_wording(&help))
            .unwrap_or_default(),
        source: error,
    })
}

fn keynote_wording(text: &str) -> String {
    let mut text = text.to_owned();
    for (needle, replacement) in [
        ("pptx-measure.html", "the measurement document"),
        ("data-peitho-pptx-ready", "the measurement readiness marker"),
        ("pptxpageunsettlederror", "Unsettled page"),
        (".pptx", ".keyx"),
        ("powerpoint", "Keynote"),
        ("pptx", "Keynote"),
    ] {
        let lower = text.to_ascii_lowercase();
        let mut translated = String::new();
        let mut end = 0;
        for (start, _) in lower.match_indices(needle) {
            translated.push_str(&text[end..start]);
            translated.push_str(replacement);
            end = start + needle.len();
        }
        translated.push_str(&text[end..]);
        text = translated;
    }
    text
}

#[cfg(test)]
#[path = "tests/keyx_export_tests.rs"]
mod keyx_export_tests;
