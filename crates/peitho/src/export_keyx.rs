//! Wire the sealed editable-export pipeline to the Keynote command.

use std::{
    error::Error,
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
    absolute_path_for_output, build_artifacts, core, diagnostics, file_url,
    pptx_background_capture_mode_from_env, pptx_package_error, read_pptx_asset,
    run_chrome_cdp_with_timeout, with_export_workspace, with_pptx_capture_error_handler,
    write_shared_assets_for_export, BuildArtifacts, CdpExportKind, ExportDiagnostic, KeptWorkspace,
    LabelStyle, OutputFile, PptxCaptureClient, PptxCaptureOptions, CHROME_ONE_SHOT_TIMEOUT,
};

pub(super) fn export(input: PathBuf, out: Option<PathBuf>) -> miette::Result<()> {
    export_with(input, out, |artifacts, out| {
        with_export_workspace(
            artifacts,
            |workspace| {
                let imports =
                    write_shared_assets_for_export(workspace, artifacts, CdpExportKind::Keyx)?;
                let html = core(peitho_core::render_pptx_measure_document(&imports))?;
                std::fs::write(workspace.join("pptx-measure.html"), html).into_diagnostic()
            },
            |chrome, workspace| {
                run_chrome_export_with_timeout(
                    chrome,
                    workspace,
                    artifacts,
                    out,
                    CHROME_ONE_SHOT_TIMEOUT,
                )
            },
        )
    })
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

fn run_chrome_export_with_timeout(
    chrome: &Path,
    workspace: KeptWorkspace<'_>,
    artifacts: &BuildArtifacts,
    out: &OutputFile,
    timeout: Duration,
) -> miette::Result<usize> {
    run_export_with(workspace.path(), artifacts, out, timeout, |capture| {
        run_chrome_cdp_with_timeout(chrome, workspace, timeout, CdpExportKind::Keyx, capture)
    })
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
        with_pptx_capture_error_handler(
            client,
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
            error_with_network_diagnostic,
        )
    })?;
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
        })?;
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

impl Error for KeyxBuildDiagnostic {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        self.0.source()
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

#[cfg(test)]
#[path = "tests/keyx_export_tests.rs"]
mod keyx_export_tests;
