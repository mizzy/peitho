use super::*;

#[test]
fn webfont_workspace_scan_is_sorted_complete_and_does_not_follow_symlinks() {
    let temp = tempfile::tempdir().unwrap();
    for (name, bytes) in [
        ("fonts/nested/font.bin", b"OTTOname".as_slice()),
        ("theme-fonts/theme.woff2", b"wOF2theme".as_slice()),
        ("katex-fonts/math.woff", b"wOFFmath".as_slice()),
        ("assets/layout-font.ttf", b"\0\x01\0\0layout".as_slice()),
        ("fonts/not-a-font.woff2", b"body {color:red}".as_slice()),
        ("short", b"wOF".as_slice()),
    ] {
        let path = temp.path().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(
            temp.path().join("fonts/nested/font.bin"),
            temp.path().join("link.ttf"),
        )
        .unwrap();
        std::os::unix::fs::symlink(temp.path().join("fonts"), temp.path().join("linked-dir"))
            .unwrap();
    }
    let files = read_export_fonts(temp.path());
    let paths = files
        .iter()
        .map(|(path, _)| path.to_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(
        paths,
        [
            "assets/layout-font.ttf",
            "fonts/nested/font.bin",
            "katex-fonts/math.woff",
            "theme-fonts/theme.woff2"
        ]
    );
    assert_eq!(files[1].1, b"OTTOname");
    assert!(read_export_fonts(&temp.path().join("missing")).is_empty());
}

#[test]
fn webfont_workspace_sniffs_only_four_video_bytes_and_handles_read_errors() {
    struct Counted<R> {
        inner: R,
        bytes: usize,
    }
    impl<R: Read> Read for Counted<R> {
        fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
            let n = self.inner.read(bytes)?;
            self.bytes += n;
            Ok(n)
        }
    }
    let mut video = Counted {
        inner: io::Cursor::new(b"RIFF").chain(io::repeat(0).take(1_000_000_000)),
        bytes: 0,
    };
    assert!(read_font_candidate(&mut video).unwrap().is_none());
    assert_eq!(video.bytes, 4);
    let mut font = io::Cursor::new(b"wOF2font");
    assert_eq!(
        read_font_candidate(&mut font).unwrap().unwrap(),
        b"wOF2font"
    );
    struct Broken;
    impl Read for Broken {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            Err(io::ErrorKind::PermissionDenied.into())
        }
    }
    assert_eq!(
        read_font_candidate(&mut Broken).unwrap_err().kind(),
        io::ErrorKind::PermissionDenied
    );
}

#[test]
fn export_background_capture_mode_only_accepts_one() {
    use cdp::BackgroundCaptureMode::{CaptureEvery, ProbeThenCapture};
    for (value, expected) in [
        (None, ProbeThenCapture),
        (Some("1"), CaptureEvery),
        (Some("0"), ProbeThenCapture),
        (Some(""), ProbeThenCapture),
        (Some("other"), ProbeThenCapture),
        (Some(" 1"), ProbeThenCapture),
    ] {
        assert_eq!(export_background_capture_mode(value), expected, "{value:?}");
    }
}

#[cfg(unix)]
pub(super) fn export_error_report(error: miette::Report, kind: CdpExportKind) -> miette::Report {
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
    for kind in [
        CdpExportKind::Pdf,
        CdpExportKind::Og,
        CdpExportKind::Pptx,
        CdpExportKind::Keyx,
    ] {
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
        (CdpExportKind::Pptx, "inspect export-measure.html and assets in the kept workspace\nChrome's own output is in chrome-stderr.log in the kept workspace; it also contains routine messages unrelated to the failure"),
        (CdpExportKind::Keyx, "inspect export-measure.html and assets in the kept workspace for Keynote export\nChrome's own output is in chrome-stderr.log in the kept workspace; it also contains routine messages unrelated to the failure"),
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
        (CdpExportKind::Pptx, "export measurement readiness must appear in data-peitho-export-ready before the export deadline\ninspect export-measure.html and assets in the kept workspace\nChrome's own output is in chrome-stderr.log in the kept workspace; it also contains routine messages unrelated to the failure"),
        (CdpExportKind::Keyx, "export measurement readiness must appear in data-peitho-export-ready before the export deadline\ninspect export-measure.html and assets in the kept workspace for Keynote export\nChrome's own output is in chrome-stderr.log in the kept workspace; it also contains routine messages unrelated to the failure"),
    ] {
        let help = expected.split_once('\n').unwrap().0;
        let error = export_error_report(miette::miette!(help = help, "readiness timed out"), kind);
        assert_eq!(error.help().unwrap().to_string(), expected);
    }
}

#[cfg(unix)]
#[test]
fn export_unsettled_page_error_keeps_location_and_explains_layout_mutations() {
    let detail =
        "ExportPageUnsettledError: page was still changing when the 20 second readiness budget plus 500ms quiet period ended; observed 41 DOM changes during the last 20500ms; last change 0ms ago at slide 'intro' <p>";
    for kind in [CdpExportKind::Pptx, CdpExportKind::Keyx] {
        let error = export_error_report(
            cdp::decode_export_measurement(&serde_json::json!({"exceptionDetails": {
                "text": "Uncaught (in promise)",
                "exception": {
                    "type": "object", "subtype": "error", "className": "ExportPageUnsettledError",
                    "description": detail
                }
            }}))
            .unwrap_err(),
            kind,
        );
        let tmp = tempfile::tempdir().unwrap();
        let workspace = tmp.path().to_path_buf();
        let error = with_kept_workspace(tmp, |_| Err::<(), _>(error)).unwrap_err();
        let message = error.to_string();
        assert!(
            message.starts_with(&format!(
                "Chrome {} export failed\ncaused by:",
                kind.label()
            )),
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
        assert!(help.contains("export-measure.html"), "{help}");
        assert!(
            help.contains(&format!("workspace kept at {}", workspace.display())),
            "{help}"
        );
        fs::remove_dir_all(workspace).unwrap();
    }
}

#[path = "../../../peitho-core/tests/support/export_measure.rs"]
pub(super) mod measurement_fixture;

pub(crate) struct FakeExportClient {
    pub(super) measurement: Option<miette::Result<String>>,
    pub(super) capture_fails: bool,
    pub(super) captured_mode: Option<cdp::BackgroundCaptureMode>,
    pub(super) prepared_kind: Option<MeasuredExportKind>,
}

pub(crate) fn assert_profile_font_is_not_read(
    kind: MeasuredExportKind,
    run: impl FnOnce(
        &Path,
        ExportFontFiles,
        &BuildArtifacts,
        &OutputFile,
        &mut FakeExportClient,
    ) -> miette::Result<usize>,
) {
    use measurement_fixture as m;
    use peitho_core::export::measured::test_support::font_file;
    let root = std::cell::RefCell::new(PathBuf::new());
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
    let mut client = FakeExportClient {
        measurement: Some(Ok(serde_json::to_string(&m::measurement(vec![m::page(
            "intro",
            0,
            vec![],
            vec![],
        )]))
        .unwrap())),
        capture_fails: false,
        captured_mode: None,
        prepared_kind: None,
    };
    let pages = with_export_workspace(
        &artifacts,
        kind.into(),
        |workspace| {
            root.replace(workspace.join(""));
            fs::create_dir(workspace.join("fonts")).unwrap();
            fs::write(
                workspace.join("fonts/deck.bin"),
                font_file(&[(1, "Actual custom fallback"), (16, "Deck family")]),
            )
            .unwrap();
            Ok(())
        },
        || {
            // Simulate profile/cache creation at the first possible Chrome step.
            let profile = root.borrow().join("chrome-profile");
            assert!(!profile.exists());
            fs::create_dir_all(profile.join("Default/Cache")).unwrap();
            fs::write(
                profile.join("Default/Cache/network-font.bin"),
                font_file(&[(1, "Actual custom fallback"), (16, "Cache family")]),
            )
            .unwrap();
            Ok(PathBuf::from("unused-chrome"))
        },
        |_, workspace, font_files| {
            assert_eq!(
                font_files
                    .iter()
                    .map(|(path, _)| path.as_path())
                    .collect::<Vec<_>>(),
                [Path::new("fonts/deck.bin")]
            );
            let out = OutputFile::new(&workspace.path().join("output.zip"), &[]).unwrap();
            let pages = run(workspace.path(), font_files, &artifacts, &out, &mut client)?;
            let mut zip =
                zip::ZipArchive::new(io::Cursor::new(fs::read(out.path()).unwrap())).unwrap();
            let mut text = String::new();
            for index in 0..zip.len() {
                let mut part = zip.by_index(index).unwrap();
                if part.name().ends_with(".xml") || part.name().ends_with(".json") {
                    part.read_to_string(&mut text).unwrap();
                }
            }
            assert!(
                text.contains("Deck family"),
                "only the shared seam's emitted-font snapshot may determine output"
            );
            assert!(!text.contains("Cache family"));
            assert!(!text.contains("Actual custom fallback"));
            Ok(pages)
        },
    )
    .unwrap();
    assert_eq!(pages, 1);
}

pub(crate) struct FakeSettledExportPage {
    outcome: cdp::NetworkIdleOutcome,
    pub(super) measurement: miette::Result<String>,
}

impl ExportMeasurementReady for FakeSettledExportPage {
    fn outcome(&self) -> &cdp::NetworkIdleOutcome {
        &self.outcome
    }
}

impl ExportCaptureClient for FakeExportClient {
    type Settled<'a> = FakeSettledExportPage;

    fn prepare<'a>(
        &'a mut self,
        _: &str,
        _: &BuildArtifacts,
        _: Instant,
        timeout: Duration,
        kind: MeasuredExportKind,
    ) -> miette::Result<Self::Settled<'a>> {
        self.prepared_kind = Some(kind);
        assert_eq!(timeout, CHROME_ONE_SHOT_TIMEOUT);
        Ok(FakeSettledExportPage {
            outcome: cdp::NetworkIdleOutcome::TimedOut {
                budget: cdp::EXPORT_MEASUREMENT_PAGE_TIMEOUT,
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
        plan: peitho_core::export::measured::capture::CapturePlan<'a>,
        _: Duration,
        background_mode: cdp::BackgroundCaptureMode,
    ) -> miette::Result<peitho_core::export::measured::capture::PlannedCapture<'a>> {
        use peitho_core::export::measured::{
            capture::{BackgroundPng, ExportCaptureClip},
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
                clip: ExportCaptureClip {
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
fn with_export_capture_passes_background_mode_to_client() {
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
    for (mode, kind) in [CaptureEvery, ProbeThenCapture]
        .into_iter()
        .flat_map(|mode| {
            [MeasuredExportKind::PowerPoint, MeasuredExportKind::Keynote].map(|kind| (mode, kind))
        })
    {
        let mut client = FakeExportClient {
            measurement: Some(Ok(measurement.clone())),
            capture_fails: false,
            captured_mode: None,
            prepared_kind: None,
        };
        let (pages, _) = with_export_capture(
            &mut client,
            "file:///export-measure.html",
            &artifacts,
            ExportCaptureOptions {
                font_files: vec![],
                kind,
                readiness_deadline: Instant::now() + CHROME_ONE_SHOT_TIMEOUT,
                operation_timeout: CHROME_ONE_SHOT_TIMEOUT,
                background_mode: mode,
            },
            |_| Ok(()),
            |_, captured| Ok(captured.measurement().pages().count()),
        )
        .unwrap();
        assert_eq!(pages, 1);
        assert_eq!(client.captured_mode, Some(mode));
        assert_eq!(
            client
                .prepared_kind
                .map(|kind| CdpExportKind::from(kind).label()),
            Some(CdpExportKind::from(kind).label())
        );
    }
}

#[test]
fn export_native_images_are_read_only_from_emitted_resolved_assets() {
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
        read_export_asset(&workspace, &assets, &path).unwrap(),
        b"emitted bytes"
    );
    assert_eq!(
        read_export_asset(&workspace, &[], &path)
            .unwrap_err()
            .kind(),
        io::ErrorKind::PermissionDenied
    );
    #[cfg(unix)]
    {
        fs::remove_file(workspace.join(path.as_str())).unwrap();
        std::os::unix::fs::symlink(&source, workspace.join(path.as_str())).unwrap();
        assert_eq!(
            read_export_asset(&workspace, &assets, &path)
                .unwrap_err()
                .kind(),
            io::ErrorKind::PermissionDenied
        );
    }
}
