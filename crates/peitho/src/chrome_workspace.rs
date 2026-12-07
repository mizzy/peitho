use std::{fs, path::Path};

use crate::{diagnostics, ExportDiagnostic};

const CHROME_STDERR_LOG_HELP: &str = "Chrome's own output is in chrome-stderr.log in the kept workspace; it also contains routine messages unrelated to the failure";

/// A workspace whose owner retains it if the operation returns an error.
#[derive(Clone, Copy)]
pub(crate) struct KeptWorkspace<'a>(&'a Path);

impl<'a> KeptWorkspace<'a> {
    pub(crate) fn path(self) -> &'a Path {
        self.0
    }

    #[cfg(test)]
    pub(crate) fn for_test(path: &'a Path) -> Self {
        Self(path)
    }
}

pub(crate) fn with_kept_workspace<T>(
    tmp: tempfile::TempDir,
    operation: impl FnOnce(KeptWorkspace<'_>) -> miette::Result<T>,
) -> miette::Result<T> {
    operation(KeptWorkspace(tmp.path())).map_err(|error| keep_workspace_for_error(tmp, error))
}

fn keep_workspace_for_error(tmp: tempfile::TempDir, err: miette::Report) -> miette::Report {
    let kept = tmp.keep();
    let kept_note = format!("workspace kept at {}", kept.display());
    let help = match diagnostics::report_help(&err) {
        Some(inner) => format!("{inner}\n{kept_note}"),
        None => kept_note,
    };
    let message = err.to_string();
    miette::Report::new(ExportDiagnostic {
        source: err,
        message,
        help,
    })
}

/// Save all captured bytes, preserving the original diagnostic if writing fails.
pub(crate) fn write_chrome_stderr_log(
    workspace: KeptWorkspace<'_>,
    stderr: &[u8],
    error: miette::Report,
) -> miette::Report {
    match fs::write(workspace.path().join("chrome-stderr.log"), stderr) {
        Ok(()) => {
            let message = error.to_string();
            let help = match diagnostics::report_help(&error) {
                Some(inner) => format!("{inner}\n{CHROME_STDERR_LOG_HELP}"),
                None => CHROME_STDERR_LOG_HELP.to_owned(),
            };
            miette::Report::new(ExportDiagnostic {
                source: error,
                message,
                help,
            })
        }
        Err(write_error) => {
            let message =
                format!("{error}\nnote: failed to write chrome-stderr.log: {write_error}");
            let help = diagnostics::report_help(&error).unwrap_or_default();
            miette::Report::new(ExportDiagnostic {
                source: error,
                message,
                help,
            })
        }
    }
}
