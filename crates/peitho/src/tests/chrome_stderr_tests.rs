use super::*;
use std::os::unix::fs::PermissionsExt;

const CHROME_STDERR: &[u8] = b"routine Chrome logging\n\xff\0\n";
const LOG_HELP: &str = "Chrome's own output is in chrome-stderr.log in the kept workspace; it also contains routine messages unrelated to the failure";

#[test]
fn embed_rejected_successful_results_keep_their_own_stderr_including_empty_output() {
    const MEASURE_STDERR: &[u8] = b"measure Chrome log\n\xff\0\n";
    const CAPTURE_STDERR: &[u8] = b"capture Chrome log\n\0\xff\n";
    for reject_height in [true, false] {
        let expected_stderr = if reject_height {
            MEASURE_STDERR
        } else {
            CAPTURE_STDERR
        };
        for stderr in [expected_stderr, b"".as_slice()] {
            let tmp = tempfile::tempdir().unwrap();
            let workspace_path = tmp.path().to_owned();
            let mut invocations = 0;
            let error = with_kept_workspace(tmp, |workspace| {
                render_embed_with_invoker(
                    workspace,
                    "https://x.com/a/status/1",
                    BUILTIN_EMBED_PARAMS,
                    |_, completion| {
                        invocations += 1;
                        match completion {
                            ChromeCompletion::EmbedMeasured => Ok(chrome_output(
                                if reject_height {
                                    b"<title>peitho-embed-height:invalid</title>".to_vec()
                                } else {
                                    b"<title>peitho-embed-height:200</title>".to_vec()
                                },
                                if reject_height {
                                    stderr
                                } else {
                                    MEASURE_STDERR
                                }
                                .to_vec(),
                            )),
                            ChromeCompletion::PngWritten => {
                                Ok(chrome_output(Vec::new(), stderr.to_vec()))
                            }
                            ChromeCompletion::LintResultLogged => panic!("unexpected lint run"),
                        }
                    },
                )
            })
            .unwrap_err();
            let message = error.to_string();
            let help = error.help().unwrap().to_string();
            let log = fs::read(workspace_path.join("chrome-stderr.log"));
            chrome_test_util::remove_retained_workspace(&help);
            assert_eq!(log.unwrap(), stderr);
            assert_eq!(invocations, if reject_height { 1 } else { 2 });
            assert!(!message.contains("measure Chrome log"), "{message}");
            assert!(!message.contains("capture Chrome log"), "{message}");
            if reject_height {
                assert!(
                    message.contains("did not publish a valid rendered height"),
                    "{message}"
                );
            }
            assert!(help.lines().any(|line| line == LOG_HELP), "{help}");
            assert!(
                help.contains(&format!("workspace kept at {}", workspace_path.display())),
                "{help}"
            );
        }
    }
}

#[test]
fn chrome_log_writer_adds_help_only_after_writing_and_preserves_the_source_chain() {
    for block_log in [false, true] {
        for original_help in [None, Some("inspect the page first")] {
            let tmp = tempfile::tempdir().unwrap();
            if block_log {
                fs::create_dir(tmp.path().join("chrome-stderr.log")).unwrap();
            }
            let original = miette::Report::new(ExportDiagnostic {
                source: miette::Report::new(miette::MietteDiagnostic::new("root cause")),
                message: "original failure".to_owned(),
                help: original_help.unwrap_or_default().to_owned(),
            });
            let error = write_chrome_stderr_log(
                KeptWorkspace::for_test(tmp.path()),
                CHROME_STDERR,
                original,
            );
            let help = diagnostics::report_help(&error);
            if block_log {
                assert_eq!(help, original_help.map(str::to_owned));
                assert!(!help.unwrap_or_default().contains("chrome-stderr.log"));
                assert!(
                    error
                        .to_string()
                        .starts_with("original failure\nnote: failed to write chrome-stderr.log:"),
                    "{error}"
                );
            } else {
                let expected = match original_help {
                    Some(help) => format!("{help}\n{LOG_HELP}"),
                    None => LOG_HELP.to_owned(),
                };
                assert_eq!(help, Some(expected));
                assert_eq!(error.to_string(), "original failure");
                assert_eq!(
                    fs::read(tmp.path().join("chrome-stderr.log")).unwrap(),
                    CHROME_STDERR
                );
            }
            let original_source = error.source().expect("preserved original diagnostic");
            assert_eq!(original_source.to_string(), "original failure");
            let mut source = Some(original_source);
            let mut diagnostic_cause_found = false;
            while let Some(cause) = source {
                if let Some(cause) = cause.downcast_ref::<miette::MietteDiagnostic>() {
                    assert_eq!(cause.to_string(), "root cause");
                    diagnostic_cause_found = true;
                }
                source = cause.source();
            }
            assert!(diagnostic_cause_found, "lost the original diagnostic cause");
        }
    }
}

#[test]
fn successful_workspace_operation_removes_its_temporary_directory() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().to_owned();
    let result = with_kept_workspace(tmp, |workspace| {
        fs::write(workspace.path().join("result"), b"done").unwrap();
        Ok(42)
    })
    .unwrap();
    assert_eq!(result, 42);
    assert!(!path.exists());
}

fn failing_chrome(root: &Path, ending: &str, include_stderr: bool) -> PathBuf {
    let script = root.join("fake-chrome");
    let stderr_command = if include_stderr {
        "printf 'routine Chrome logging\\n\\377\\000\\n' >&2\n"
    } else {
        ""
    };
    write_script(&script, &format!("#!/bin/sh\n{stderr_command}{ending}\n"));
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    script
}

fn assert_logged_failure(error: &miette::Report, workspace: &Path, expected: &[u8]) {
    let message = error.to_string();
    assert!(!message.contains("stderr:"), "{message}");
    assert!(!message.contains("routine Chrome logging"), "{message}");
    let help = error.help().unwrap().to_string();
    assert_eq!(help.lines().last(), Some(LOG_HELP), "{help}");
    assert_eq!(help.matches(LOG_HELP).count(), 1, "{help}");
    assert_eq!(
        fs::read(workspace.join("chrome-stderr.log")).unwrap(),
        expected
    );
}

#[test]
fn cdp_failures_log_exact_stderr_for_every_export_kind_including_empty_output() {
    for kind in [CdpExportKind::Pdf, CdpExportKind::Og, CdpExportKind::Pptx] {
        for stderr in [CHROME_STDERR, b"".as_slice()] {
            let dir = tempfile::tempdir().unwrap();
            let workspace = dir.path().join("workspace");
            fs::create_dir(&workspace).unwrap();
            let chrome = failing_chrome(dir.path(), "exit 23", !stderr.is_empty());
            let error = run_chrome_cdp_with_timeout(
                &chrome,
                KeptWorkspace::for_test(&workspace),
                Duration::from_secs(5),
                kind,
                |_, _| -> miette::Result<()> { panic!("Chrome exited before CDP connected") },
            )
            .unwrap_err();
            assert!(error
                .to_string()
                .contains("before publishing DevToolsActivePort"));
            assert_logged_failure(&error, &workspace, stderr);
        }
    }
}

#[test]
fn one_shot_failure_arms_log_exact_stderr_including_empty_output() {
    for (ending, expected, timeout) in [
        (
            "exit 23",
            "failed during one-shot operation",
            Duration::from_secs(5),
        ),
        (
            "exit 0",
            "completed before one-shot output was ready",
            Duration::from_secs(5),
        ),
        ("exec sleep 30", "timed out", Duration::from_secs(5)),
    ] {
        for stderr in [CHROME_STDERR, b"".as_slice()] {
            let dir = tempfile::tempdir().unwrap();
            let chrome = failing_chrome(dir.path(), ending, !stderr.is_empty());
            let error = run_one_shot_chrome(
                Path::new("/bin/sh"),
                KeptWorkspace::for_test(dir.path()),
                &[chrome.into_os_string()],
                ChromeCompletion::LintResultLogged,
                timeout,
            )
            .unwrap_err();
            assert!(error.to_string().contains(expected), "{error}");
            assert_logged_failure(&error, dir.path(), stderr);
        }
    }
}

#[test]
fn chrome_log_write_failure_preserves_original_error_and_help() {
    for cdp in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("chrome-stderr.log")).unwrap();
        let chrome = failing_chrome(dir.path(), "exit 23", true);
        let error = if cdp {
            run_chrome_cdp_with_timeout(
                &chrome,
                KeptWorkspace::for_test(dir.path()),
                Duration::from_secs(5),
                CdpExportKind::Pdf,
                |_, _| -> miette::Result<()> { unreachable!() },
            )
            .unwrap_err()
        } else {
            run_one_shot_chrome(
                Path::new("/bin/sh"),
                KeptWorkspace::for_test(dir.path()),
                &[chrome.into_os_string()],
                ChromeCompletion::LintResultLogged,
                Duration::from_secs(5),
            )
            .unwrap_err()
        };
        let message = error.to_string();
        let original = if cdp {
            "before publishing DevToolsActivePort"
        } else {
            "failed during one-shot operation"
        };
        assert!(message.contains(original), "{message}");
        assert!(
            message.contains("note: failed to write chrome-stderr.log:"),
            "{message}"
        );
        assert!(!message.contains("routine Chrome logging"), "{message}");
        let help = error.help().unwrap().to_string();
        assert!(!help.contains("chrome-stderr.log"), "{help}");
        assert!(
            help.contains(if cdp { "pdf.html" } else { "headless mode" }),
            "{help}"
        );
    }
}

#[test]
fn cdp_spawn_failures_preserve_original_diagnostics_without_logs() {
    let dir = tempfile::tempdir().unwrap();
    let missing_chrome = dir.path().join("missing-chrome");
    for kind in [CdpExportKind::Pdf, CdpExportKind::Og, CdpExportKind::Pptx] {
        let expected = CdpChromeProcess::spawn(&missing_chrome, &[], kind)
            .err()
            .unwrap();
        let error = run_chrome_cdp_with_timeout(
            &missing_chrome,
            KeptWorkspace::for_test(dir.path()),
            Duration::from_secs(5),
            kind,
            |_, _| -> miette::Result<()> { unreachable!() },
        )
        .unwrap_err();
        assert_eq!(error.to_string(), expected.to_string());
        assert_eq!(
            error.help().unwrap().to_string(),
            "install Google Chrome or set PEITHO_CHROME_PATH=<absolute-path>"
        );
        assert!(!dir.path().join("chrome-stderr.log").exists());
    }
}

#[test]
fn cdp_profile_creation_failure_preserves_original_diagnostic_without_a_log() {
    let dir = tempfile::tempdir().unwrap();
    let profile = dir.path().join("chrome-profile");
    fs::write(&profile, b"not a directory").unwrap();
    let expected = fs::create_dir_all(&profile).into_diagnostic().unwrap_err();
    let error = run_chrome_cdp_with_timeout(
        &dir.path().join("missing-chrome"),
        KeptWorkspace::for_test(dir.path()),
        Duration::from_secs(5),
        CdpExportKind::Pdf,
        |_, _| -> miette::Result<()> { unreachable!() },
    )
    .unwrap_err();
    assert_eq!(error.to_string(), expected.to_string());
    assert!(error.help().is_none());
    assert!(!dir.path().join("chrome-stderr.log").exists());
}

#[test]
fn chrome_process_errors_keep_origin_main_messages_and_help() {
    for (completion, retry_help) in [
        (
            ChromeCompletion::LintResultLogged,
            "retry lint; if a lint workspace was kept, inspect lint.html there",
        ),
        (
            ChromeCompletion::EmbedMeasured,
            "retry the build with Chrome and network access to X",
        ),
        (
            ChromeCompletion::PngWritten,
            "retry the build with Chrome and network access to X",
        ),
    ] {
        let setup_help = format!("{retry_help}; this is an internal process setup error");
        for (cause, message, help) in [
            (
                ProcessRunError::CaptureStdout,
                "failed to capture Chrome stdout",
                setup_help.as_str(),
            ),
            (
                ProcessRunError::CaptureStderr,
                "failed to capture Chrome stderr",
                setup_help.as_str(),
            ),
            (
                ProcessRunError::CaptureStdin,
                "failed to capture Chrome stdin",
                setup_help.as_str(),
            ),
            (
                ProcessRunError::Spawn(io::Error::other("spawn failed")),
                "failed to run Chrome at /test/chrome\ncaused by: spawn failed",
                "install Google Chrome or set PEITHO_CHROME_PATH=<absolute-path>",
            ),
            (
                ProcessRunError::Wait(io::Error::other("wait failed")),
                "failed to wait on Chrome: wait failed",
                retry_help,
            ),
            (
                ProcessRunError::Kill(io::Error::other("kill failed")),
                "failed to terminate Chrome: kill failed",
                "report the underlying io error",
            ),
        ] {
            let error = chrome_process_error(Path::new("/test/chrome"), cause, &completion);
            assert_eq!(error.to_string(), message);
            let actual_help = error.help().unwrap().to_string();
            assert_eq!(actual_help, help);
            assert!(!actual_help.contains("chrome-stderr.log"), "{actual_help}");
        }
    }
}
