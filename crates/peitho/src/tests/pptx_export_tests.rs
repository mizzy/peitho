use super::*;

use peitho_core::pptx::{
    capture::{CaptureDiagnostic, DiagnosticKind},
    measure::{InvalidMeasurement, MeasurementLocation},
    InvalidImageBytes, PackageBuildError, PptxOutput,
};

#[test]
fn pptx_background_capture_mode_only_accepts_one() {
    use cdp::BackgroundCaptureMode::{CaptureEvery, ProbeThenCapture};
    for (value, expected) in [
        (None, ProbeThenCapture),
        (Some("1"), CaptureEvery),
        (Some("0"), ProbeThenCapture),
        (Some(""), ProbeThenCapture),
        (Some("other"), ProbeThenCapture),
        (Some(" 1"), ProbeThenCapture),
    ] {
        assert_eq!(pptx_background_capture_mode(value), expected, "{value:?}");
    }
}

#[cfg(unix)]
fn export_error_report(error: miette::Report, kind: CdpExportKind) -> miette::Report {
    let mut process = CdpChromeProcess::spawn(
        Path::new("/bin/sh"),
        &[OsString::from("-c"), OsString::from("exit 0")],
        kind,
    )
    .unwrap();
    let tmp = tempfile::tempdir().unwrap();
    cdp_export_error(
        &mut process,
        error,
        kind,
        KeptWorkspace::for_test(tmp.path()),
    )
}

#[cfg(unix)]
#[test]
fn cdp_export_error_waits_for_delayed_reader_eof_for_every_export_kind() {
    for kind in [CdpExportKind::Pdf, CdpExportKind::Og, CdpExportKind::Pptx] {
        let tmp = tempfile::tempdir().unwrap();
        let mut child = std::process::Command::new("/bin/sh")
            .args(["-c", "exit 0"])
            .spawn()
            .unwrap();
        child.wait().unwrap();
        let (stderr_tx, stderr_rx) = mpsc::channel();
        let mut process = CdpChromeProcess {
            child,
            stderr_rx,
            stderr: Vec::new(),
            reaped: true,
        };
        // Model the reader being descheduled after Chrome has already exited
        // (#430): the former 500ms tail drain loses these bytes.
        let reader = thread::spawn(move || {
            thread::sleep(Duration::from_millis(750));
            let _ = stderr_tx.send(ProcessPipeEvent::Stderr(
                b"fake chrome never published DevToolsActivePort\n".to_vec(),
            ));
        });
        let started = Instant::now();
        let error = cdp_export_error(
            &mut process,
            miette::miette!("port timeout"),
            kind,
            KeptWorkspace::for_test(tmp.path()),
        );
        reader.join().unwrap();
        assert!(
            error.to_string().contains("caused by: port timeout"),
            "{error}"
        );
        assert!(!error.to_string().contains("stderr:"));
        assert_eq!(
            fs::read(tmp.path().join("chrome-stderr.log")).unwrap(),
            b"fake chrome never published DevToolsActivePort\n"
        );
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "EOF must return promptly"
        );
    }
}

#[cfg(unix)]
#[test]
fn cdp_export_error_does_not_wait_for_a_descendant_to_close_stderr() {
    use std::os::unix::net::UnixStream;
    let tmp = tempfile::tempdir().unwrap();
    let workspace = tmp.path().to_owned();

    // Model an inherited stderr pipe that stays open after Chrome is reaped.
    // Keep its writer here so the failure path can always be released and joined.
    let (mut writer, reader) = UnixStream::pair().unwrap();
    writer.write_all(b"Chrome stderr before failure\n").unwrap();
    let (stderr_tx, stderr_rx) = mpsc::channel();
    let stderr_reader = spawn_process_pipe_reader(reader, ProcessPipe::Stderr, stderr_tx);
    let child = std::process::Command::new("/bin/sh")
        .args(["-c", "exec sleep 30"])
        .spawn()
        .unwrap();
    let mut process = CdpChromeProcess {
        child,
        stderr_rx,
        stderr: Vec::new(),
        reaped: false,
    };
    let (result_tx, result_rx) = mpsc::channel();
    let started = Instant::now();
    let worker = thread::spawn(move || {
        let error = cdp_export_error(
            &mut process,
            miette::miette!(help = "keep the page still", "page did not settle"),
            CdpExportKind::Pptx,
            KeptWorkspace::for_test(&workspace),
        );
        assert!(process.reaped);
        drop(process);
        result_tx.send(error).unwrap();
    });
    let bound = cdp::CHROME_STDERR_EOF_TIMEOUT + Duration::from_millis(500);
    let result = result_rx.recv_timeout(bound);
    let elapsed = started.elapsed();
    drop(writer);
    worker.join().unwrap();
    stderr_reader.join().unwrap();

    let error = result.expect("export cleanup exceeded its bounded EOF wait");
    assert!(elapsed >= cdp::CHROME_STDERR_EOF_TIMEOUT, "{elapsed:?}");
    assert!(elapsed < bound, "{elapsed:?}");
    assert!(error.to_string().contains("page did not settle"));
    assert!(!error.to_string().contains("Chrome stderr before failure"));
    assert_eq!(
        fs::read(tmp.path().join("chrome-stderr.log")).unwrap(),
        b"Chrome stderr before failure\n"
    );
    assert!(error
        .help()
        .unwrap()
        .to_string()
        .contains("keep the page still"));
}

#[cfg(unix)]
#[test]
fn cdp_export_errors_without_inner_help_keep_exact_export_help() {
    for (kind, expected) in [
        (CdpExportKind::Pdf, "inspect pdf.html in the kept workspace\nChrome's own output is in chrome-stderr.log in the kept workspace; it also contains routine messages unrelated to the failure"),
        (CdpExportKind::Og, "check the selected slide for layout script errors and fonts or images that failed to load\nChrome's own output is in chrome-stderr.log in the kept workspace; it also contains routine messages unrelated to the failure"),
        (CdpExportKind::Pptx, "inspect pptx-measure.html and assets in the kept workspace\nChrome's own output is in chrome-stderr.log in the kept workspace; it also contains routine messages unrelated to the failure"),
    ] {
        let error = export_error_report(miette::miette!("capture failed"), kind);
        assert_eq!(error.help().unwrap().to_string(), expected);
    }
}

#[cfg(unix)]
#[test]
fn cdp_export_errors_prepend_inner_help_once_before_exact_export_help() {
    for (kind, expected) in [
        (CdpExportKind::Pdf, "PDF flattening readiness must appear in data-peitho-pdf-flattened before the export deadline\ninspect pdf.html in the kept workspace\nChrome's own output is in chrome-stderr.log in the kept workspace; it also contains routine messages unrelated to the failure"),
        (CdpExportKind::Og, "OG capture readiness must appear in data-peitho-og-ready before the export deadline\ncheck the selected slide for layout script errors and fonts or images that failed to load\nChrome's own output is in chrome-stderr.log in the kept workspace; it also contains routine messages unrelated to the failure"),
        (CdpExportKind::Pptx, "PPTX measurement readiness must appear in data-peitho-pptx-ready before the export deadline\ninspect pptx-measure.html and assets in the kept workspace\nChrome's own output is in chrome-stderr.log in the kept workspace; it also contains routine messages unrelated to the failure"),
    ] {
        let help = expected.split_once('\n').unwrap().0;
        let error = export_error_report(miette::miette!(help = help, "readiness timed out"), kind);
        assert_eq!(error.help().unwrap().to_string(), expected);
    }
}

#[cfg(unix)]
#[test]
fn pptx_unsettled_page_error_keeps_location_and_explains_layout_mutations() {
    let detail =
        "PptxPageUnsettledError: page was still changing when the 20 second readiness budget plus 500ms quiet period ended; observed 41 DOM changes during the last 20500ms; last change 0ms ago at slide 'intro' <p>";
    let error = export_error_report(
        cdp::decode_pptx_measurement(&serde_json::json!({"exceptionDetails": {
            "text": "Uncaught (in promise)",
            "exception": {
                "type": "object", "subtype": "error", "className": "PptxPageUnsettledError",
                "description": detail
            }
        }}))
        .unwrap_err(),
        CdpExportKind::Pptx,
    );
    let tmp = tempfile::tempdir().unwrap();
    let workspace = tmp.path().to_path_buf();
    let error = with_kept_workspace(tmp, |_| Err::<(), _>(error)).unwrap_err();
    let message = error.to_string();
    assert!(
        message.starts_with("Chrome PPTX export failed\ncaused by:"),
        "{message}"
    );
    assert_eq!(message.matches(detail).count(), 1, "{message}");
    let help = error.help().unwrap().to_string();
    assert!(
        help.contains("the page was still changing when the readiness budget ended"),
        "{help}"
    );
    assert!(
        help.contains("export needs a full quiet period after the last change"),
        "{help}"
    );
    assert!(help.contains("pptx-measure.html"), "{help}");
    assert!(
        help.contains(&format!("workspace kept at {}", workspace.display())),
        "{help}"
    );
    fs::remove_dir_all(workspace).unwrap();
}

#[test]
fn pptx_network_idle_note_reports_the_budget_and_at_most_three_urls() {
    for style in [LabelStyle::PLAIN, LabelStyle::COLORED] {
        let urls = vec![
            "https://example.test/one".into(),
            "https://example.test/two".into(),
            "https://example.test/three\nmore".into(),
            "https://example.test/four".into(),
        ];
        let mut diagnostics = Vec::new();
        let diagnostic = pptx_network_diagnostic(cdp::NetworkIdleOutcome::TimedOut {
            budget: Duration::from_secs(20),
            in_flight_urls: urls,
        })
        .unwrap();
        write_pptx_output(
            PptxOutput {
                bytes: vec![1],
                diagnostics: vec![diagnostic.into()],
            },
            style,
            &mut diagnostics,
            |bytes| {
                assert_eq!(bytes, [1]);
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(String::from_utf8(diagnostics).unwrap(), format!(
            "{}deck: PPTX network activity did not stop within 20 seconds; in-flight URLs: \"https://example.test/one\", \"https://example.test/two\", \"https://example.test/three\\nmore\"; continuing with page measurement\n",
            style.note()
        ));
        let mut diagnostics = Vec::new();
        let diagnostic = pptx_network_diagnostic(cdp::NetworkIdleOutcome::TimedOut {
            budget: Duration::from_secs(20),
            in_flight_urls: vec![],
        })
        .unwrap();
        write_pptx_output(
            PptxOutput {
                bytes: vec![],
                diagnostics: vec![diagnostic.into()],
            },
            style,
            &mut diagnostics,
            |_| Ok(()),
        )
        .unwrap();
        assert_eq!(String::from_utf8(diagnostics).unwrap(), format!(
            "{}deck: PPTX network activity did not stop within 20 seconds; no requests currently in flight; continuing with page measurement\n",
            style.note()
        ));
    }
    assert!(pptx_network_diagnostic(cdp::NetworkIdleOutcome::Idle).is_none());
}

#[path = "../../../peitho-core/tests/support/pptx_measure.rs"]
mod measurement_fixture;

struct FakePptxClient {
    measurement: Option<miette::Result<String>>,
    capture_fails: bool,
    captured_mode: Option<cdp::BackgroundCaptureMode>,
}

struct FakeSettledPptx {
    outcome: cdp::NetworkIdleOutcome,
    measurement: miette::Result<String>,
}

impl PptxMeasurementReady for FakeSettledPptx {
    fn outcome(&self) -> &cdp::NetworkIdleOutcome {
        &self.outcome
    }
}

impl PptxCaptureClient for FakePptxClient {
    type Settled<'a> = FakeSettledPptx;

    fn prepare<'a>(
        &'a mut self,
        _: &str,
        _: &BuildArtifacts,
        _: Instant,
        timeout: Duration,
    ) -> miette::Result<Self::Settled<'a>> {
        assert_eq!(timeout, CHROME_ONE_SHOT_TIMEOUT);
        Ok(FakeSettledPptx {
            outcome: cdp::NetworkIdleOutcome::TimedOut {
                budget: cdp::PPTX_MEASUREMENT_PAGE_TIMEOUT,
                in_flight_urls: vec!["https://example.test/pending".into()],
            },
            measurement: self.measurement.take().unwrap(),
        })
    }

    fn measure(settled: Self::Settled<'_>, _: Instant) -> miette::Result<String> {
        settled.measurement
    }

    fn capture<'a>(
        &mut self,
        plan: peitho_core::pptx::capture::CapturePlan<'a>,
        _: Duration,
        background_mode: cdp::BackgroundCaptureMode,
    ) -> miette::Result<peitho_core::pptx::capture::PlannedCapture<'a>> {
        use peitho_core::pptx::{
            capture::{BackgroundPng, PptxCaptureClip},
            test_support::CapturePlanTestExt,
        };
        self.captured_mode = Some(background_mode);
        if self.capture_fails {
            return Err(miette::miette!(
                help = "capture help sentinel",
                "capture sentinel"
            ));
        }
        let results = measurement_fixture::capture_results_with(
            &plan,
            |_| panic!("fixture has no raster fragments"),
            |_| BackgroundPng {
                clip: PptxCaptureClip {
                    x: 0.0,
                    y: 0.0,
                    width: 1280.0,
                    height: 720.0,
                },
                png: measurement_fixture::capture_png(2560, 1440, false),
                diagnostics: vec![],
            },
        );
        plan.complete(results).map_err(cdp::measurement_error)
    }
}

#[test]
fn with_pptx_capture_passes_parsed_background_mode_to_client() {
    use cdp::BackgroundCaptureMode::{CaptureEvery, ProbeThenCapture};
    use measurement_fixture as m;

    let artifacts = BuildArtifacts {
        combined_source: String::new(),
        slide_count: 1,
        rendered: m::render("# intro\n"),
        manifest_json: String::new(),
        slide_sources_json: String::new(),
        image_assets: vec![],
        fonts_source: None,
        input_paths: vec![],
    };
    let measurement =
        serde_json::to_string(&m::measurement(vec![m::page("intro", 0, vec![], vec![])])).unwrap();
    for (value, expected) in [
        (None, ProbeThenCapture),
        (Some("1"), CaptureEvery),
        (Some("0"), ProbeThenCapture),
        (Some("other"), ProbeThenCapture),
    ] {
        let mut client = FakePptxClient {
            measurement: Some(Ok(measurement.clone())),
            capture_fails: false,
            captured_mode: None,
        };
        let (pages, _) = with_pptx_capture(
            &mut client,
            "file:///pptx-measure.html",
            &artifacts,
            PptxCaptureOptions {
                readiness_deadline: Instant::now() + CHROME_ONE_SHOT_TIMEOUT,
                operation_timeout: CHROME_ONE_SHOT_TIMEOUT,
                background_mode: pptx_background_capture_mode(value),
            },
            |_| Ok(()),
            |_, captured| Ok(captured.measurement().pages().count()),
        )
        .unwrap();
        assert_eq!(pages, 1);
        assert_eq!(client.captured_mode, Some(expected), "{value:?}");
    }
}

#[cfg(unix)]
#[test]
fn pptx_network_note_survives_measurement_capture_build_and_write_errors_as_one_help_line() {
    use measurement_fixture as m;
    use peitho_core::pptx::measure::PptxMeasurement;
    for phase in ["measurement", "capture", "build", "write"] {
        let workspace = tempfile::tempdir().unwrap();
        fs::create_dir(workspace.path().join("assets")).unwrap();
        let image = peitho_core::ResolvedImagePath::from_hashed_asset(
            "native.png",
            &measurement_fixture::fixture_image_bytes("native.png"),
        )
        .unwrap();
        if phase != "build" {
            fs::write(
                workspace.path().join(image.as_str()),
                m::capture_png(2, 2, true).bytes(),
            )
            .unwrap();
        }
        let artifacts = BuildArtifacts {
            combined_source: String::new(),
            slide_count: 1,
            rendered: m::render("# intro\n\n![PNG](native.png)\n"),
            manifest_json: String::new(),
            slide_sources_json: String::new(),
            image_assets: vec![peitho_core::ResolvedImageAsset {
                source_abs: workspace.path().join("native.png"),
                dist_rel: image,
            }],
            fonts_source: None,
            input_paths: vec![],
        };
        let mut page = m::page("intro", 0, vec![], vec![]);
        page["slots"][3] = m::slot(
            "image",
            vec![m::fragment(
                "image:0",
                serde_json::json!({
                    "kind": "picture", "crop": null, "cornerRadius": {"px":0}, "opacity": 1.0,
                    "src": m::image_src("native.png")
                }),
            )],
        );
        let measured: PptxMeasurement = m::measurement(vec![page]);
        let measurement = if phase == "measurement" {
            cdp::decode_pptx_measurement(&serde_json::json!({"exceptionDetails": {"exception": {
                "className": "PptxPageUnsettledError", "description": "PptxPageUnsettledError: measurement sentinel"
            }}}))
        } else {
            Ok(serde_json::to_string(&measured).unwrap())
        };
        let mut client = FakePptxClient {
            measurement: Some(measurement),
            capture_fails: phase == "capture",
            captured_mode: None,
        };
        let output_path = workspace.path().join("out.pptx");
        let output = OutputFile::new(&output_path, &[]).unwrap();
        if phase == "write" {
            fs::create_dir(&output_path).unwrap();
        }
        // This is the production workflow. The runner replaces Chrome startup
        // only; with_pptx_capture and the post-capture error mapping both run.
        let error = run_pptx_export_with(
            workspace.path(),
            &artifacts,
            &output,
            CHROME_ONE_SHOT_TIMEOUT,
            |capture| {
                capture(&mut client, Instant::now() + CHROME_ONE_SHOT_TIMEOUT)
                    .map_err(|error| export_error_report(error, CdpExportKind::Pptx))
            },
        )
        .unwrap_err();
        let retained = tempfile::tempdir().unwrap();
        let retained_path = retained.path().to_owned();
        let error = with_kept_workspace(retained, |_| Err::<(), _>(error)).unwrap_err();
        let report = render_diagnostic(&error);
        fs::remove_dir_all(retained_path).unwrap();
        let note = "note: deck: PPTX network activity did not stop within 20 seconds; in-flight URLs: \"https://example.test/pending\"; continuing with page measurement";
        assert_eq!(report.matches(note).count(), 1, "{phase}: {report}");
        assert_eq!(report.matches("workspace kept at").count(), 1, "{report}");
        let expected = match phase {
            "measurement" => "measurement sentinel",
            "capture" => "capture sentinel",
            "build" => "native.png",
            "write" => "failed to write PPTX output",
            _ => unreachable!(),
        };
        assert_eq!(report.matches(expected).count(), 1, "{phase}: {report}");
        if phase == "measurement" {
            assert_eq!(
                report
                    .matches("the page was still changing when the readiness budget ended")
                    .count(),
                1,
                "{report}"
            );
        } else if phase == "capture" {
            assert_eq!(
                report.matches("capture help sentinel").count(),
                1,
                "{report}"
            );
        } else {
            assert!(!report.contains("Chrome"), "{report}");
        }
    }
}

#[test]
fn pptx_post_capture_failures_keep_location_and_workspace_without_blaming_chrome() {
    let location = MeasurementLocation::Fragment {
        key: "intro".into(),
        step: 2,
        slot: "body".into(),
        line: Some(7),
        fragment: "body:0".into(),
    };
    let errors = [
        pptx_package_error(PackageBuildError::Image(InvalidImageBytes::Read {
            location: location.clone(),
            source: peitho_core::ResolvedImagePath::from_hashed_asset(
                "picture.png",
                &measurement_fixture::fixture_image_bytes("picture.png"),
            )
            .unwrap(),
            error: io::Error::other("image read sentinel"),
        })),
        pptx_package_error(PackageBuildError::Design(peitho_core::BuildError::new(
            peitho_core::error::ErrorKind::Layout,
            Some(7),
            "invalid presentation design",
            "check the layout",
        ))),
        Err::<(), _>(io::Error::other("output write sentinel"))
            .into_diagnostic()
            .unwrap_err(),
    ];
    for (index, error) in errors.into_iter().enumerate() {
        let tmp = tempfile::tempdir().unwrap();
        let workspace = tmp.path().to_path_buf();
        let error =
            with_kept_workspace(tmp, |_| Err::<(), _>(pptx_export_error(error))).unwrap_err();
        let message = error.to_string();
        assert!(
            message.starts_with("PPTX export failed\ncaused by:"),
            "{message}"
        );
        assert!(!message.contains("Chrome"), "{message}");
        if index == 0 {
            assert_eq!(
                message.matches(&location.to_string()).count(),
                1,
                "{message}"
            );
            assert!(error.chain().any(|source| source.is::<InvalidImageBytes>()));
            assert!(error.chain().any(|source| source.is::<io::Error>()));
        }
        let help = error.help().unwrap().to_string();
        if index == 1 {
            assert_eq!(message.matches("line 7:").count(), 1, "{message}");
            assert_eq!(
                help,
                format!(
                    "check the layout\nworkspace kept at {}",
                    workspace.display()
                )
            );
        } else {
            assert_eq!(help, format!("workspace kept at {}", workspace.display()));
            if index == 2 {
                assert!(message.contains("output write sentinel"), "{message}");
            }
        }
        fs::remove_dir_all(workspace).unwrap();
    }
}

#[test]
fn pptx_command_parses_default_and_explicit_paths() {
    for (args, expected_input, expected_out) in [
        (vec!["peitho", "export", "pptx"], "deck.md", None),
        (
            vec![
                "peitho",
                "export",
                "pptx",
                "slides/talk.md",
                "-o",
                "handout.pptx",
            ],
            "slides/talk.md",
            Some("handout.pptx"),
        ),
    ] {
        let cli = Cli::try_parse_from(args).unwrap();
        let Command::Export {
            command: ExportCommand::Pptx { input, out },
        } = cli.command
        else {
            panic!("expected export pptx");
        };
        assert_eq!(input, PathBuf::from(expected_input));
        assert_eq!(out, expected_out.map(PathBuf::from));
    }
}

#[test]
fn pptx_output_renders_diagnostics_once_in_order_before_writing() {
    struct Sink<'a>(&'a RefCell<Vec<u8>>);
    impl Write for Sink<'_> {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0.borrow_mut().extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    for style in [LabelStyle::PLAIN, LabelStyle::COLORED] {
        let diagnostics = vec![
            CaptureDiagnostic {
                location: MeasurementLocation::Slot {
                    key: "intro".into(),
                    step: 0,
                    slot: "body".into(),
                },
                kind: DiagnosticKind::RasterizedFragment { reason: None },
            },
            CaptureDiagnostic {
                location: MeasurementLocation::Deck,
                kind: DiagnosticKind::CustomFont {
                    family: "Example Font".into(),
                },
            },
            CaptureDiagnostic {
                location: MeasurementLocation::NotesBody {
                    key: "intro".into(),
                    step: 0,
                },
                kind: DiagnosticKind::ForbiddenXmlCharacters {
                    characters: vec!['\u{b}'],
                },
            },
        ];
        let expected = diagnostics
            .iter()
            .map(|diagnostic| {
                format!(
                    "{}\n",
                    peitho::labels::render_pptx_diagnostic(diagnostic, style)
                )
            })
            .collect::<String>();
        let rendered = RefCell::new(Vec::new());
        let writes = Cell::new(0);
        write_pptx_output(
            PptxOutput {
                bytes: b"complete package".to_vec(),
                diagnostics,
            },
            style,
            &mut Sink(&rendered),
            |bytes| {
                assert_eq!(&*rendered.borrow(), expected.as_bytes());
                assert_eq!(bytes, b"complete package");
                writes.set(writes.get() + 1);
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(writes.get(), 1);
        assert_eq!(&*rendered.borrow(), expected.as_bytes());
    }
}

#[test]
fn pptx_diagnostic_sink_failure_prevents_writing() {
    struct BrokenSink;
    impl Write for BrokenSink {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            Err(io::Error::other("diagnostic sink failed"))
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let output = PptxOutput {
        bytes: vec![1],
        diagnostics: vec![CaptureDiagnostic {
            location: MeasurementLocation::Deck,
            kind: DiagnosticKind::RasterizedFragment { reason: None },
        }],
    };
    let error = write_pptx_output(output, LabelStyle::PLAIN, &mut BrokenSink, |_| {
        panic!("must not write after failing to render diagnostics")
    })
    .unwrap_err();
    assert!(error.to_string().contains("diagnostic sink failed"));
}

#[test]
fn pptx_package_design_errors_keep_help_separate_for_label_styling() {
    let error = peitho_core::BuildError::new(
        peitho_core::error::ErrorKind::Layout,
        Some(7),
        "invalid presentation design",
        "check the layout",
    );
    let report = pptx_package_error(PackageBuildError::Design(error));
    assert_eq!(report.to_string(), "line 7: invalid presentation design");
    assert_eq!(report.help().unwrap().to_string(), "check the layout");
    assert!(report
        .chain()
        .any(|source| source.is::<PackageBuildError>()));
    assert!(report
        .chain()
        .any(|source| source.is::<peitho_core::BuildError>()));
}

#[cfg(unix)]
#[test]
fn pptx_located_errors_survive_export_and_retained_workspace_wrappers() {
    let location = MeasurementLocation::Fragment {
        key: "intro".into(),
        step: 2,
        slot: "body".into(),
        line: Some(7),
        fragment: "body:0".into(),
    };
    let invalid = InvalidMeasurement {
        location: location.clone(),
        message: "missing box".into(),
        help: Some("check the layout".into()),
    };
    let image = InvalidImageBytes::Read {
        location: location.clone(),
        source: peitho_core::ResolvedImagePath::from_hashed_asset(
            "picture.png",
            &measurement_fixture::fixture_image_bytes("picture.png"),
        )
        .unwrap(),
        error: io::Error::other("image read sentinel"),
    };
    let errors = [
        cdp::measurement_error(invalid),
        pptx_package_error(PackageBuildError::Image(image)),
    ];
    for (index, error) in errors.into_iter().enumerate() {
        let tmp = tempfile::tempdir().unwrap();
        let workspace = tmp.path().to_path_buf();
        let (error, headline) = if index == 0 {
            (
                export_error_report(error, CdpExportKind::Pptx),
                "Chrome PPTX export failed\ncaused by:",
            )
        } else {
            (pptx_export_error(error), "PPTX export failed\ncaused by:")
        };
        let error = with_kept_workspace(tmp, |_| Err::<(), _>(error)).unwrap_err();
        assert_eq!(error.to_string().matches(&location.to_string()).count(), 1);
        assert!(error.to_string().starts_with(headline));
        if index == 0 {
            assert!(error
                .chain()
                .any(|source| source.is::<InvalidMeasurement>()));
            assert!(error
                .help()
                .unwrap()
                .to_string()
                .contains("check the layout"));
        } else {
            assert!(error.chain().any(|source| source.is::<PackageBuildError>()));
            assert!(error.chain().any(|source| source.is::<InvalidImageBytes>()));
            assert!(error.chain().any(|source| source.is::<io::Error>()));
        }
        fs::remove_dir_all(workspace).unwrap();
    }
}

#[test]
fn pptx_native_images_are_read_only_from_emitted_resolved_assets() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("source.png");
    fs::write(&source, b"source bytes").unwrap();
    let workspace = dir.path().join("workspace");
    fs::create_dir_all(workspace.join("assets")).unwrap();
    let path = peitho_core::ResolvedImagePath::from_hashed_asset(
        "picture.png",
        &measurement_fixture::fixture_image_bytes("picture.png"),
    )
    .unwrap();
    fs::write(workspace.join(path.as_str()), b"emitted bytes").unwrap();
    let assets = [peitho_core::ResolvedImageAsset {
        source_abs: source.clone(),
        dist_rel: path.clone(),
    }];
    assert_eq!(
        read_pptx_asset(&workspace, &assets, &path).unwrap(),
        b"emitted bytes"
    );
    assert_eq!(
        read_pptx_asset(&workspace, &[], &path).unwrap_err().kind(),
        io::ErrorKind::PermissionDenied
    );
    #[cfg(unix)]
    {
        fs::remove_file(workspace.join(path.as_str())).unwrap();
        std::os::unix::fs::symlink(&source, workspace.join(path.as_str())).unwrap();
        assert_eq!(
            read_pptx_asset(&workspace, &assets, &path)
                .unwrap_err()
                .kind(),
            io::ErrorKind::PermissionDenied
        );
    }
}
