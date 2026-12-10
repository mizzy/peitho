use super::*;
use crate::{render_diagnostic, BuildInput, Cli, Command, ExportCommand, PptxMeasurementReady};
use clap::Parser;
use peitho_core::{
    keyx::{KeyxDiagnostic, KeyxOutput},
    pptx::{
        capture::{CaptureDiagnostic, DiagnosticKind, PreMeasurementDiagnostic},
        measure::MeasurementLocation,
    },
};
use std::{cell::Cell, cell::RefCell, fs, io};

#[path = "../../../peitho-core/tests/support/pptx_measure.rs"]
#[allow(
    clippy::duplicate_mod,
    reason = "reuse capture fixtures without changing the existing export tests' private modules"
)]
mod measurement_fixture;
use measurement_fixture as m;

fn assert_keynote(text: &str) {
    for forbidden in ["powerpoint", "pptx"] {
        assert!(!text.to_ascii_lowercase().contains(forbidden), "{text}");
    }
}

struct FakeClient {
    measurement: Option<miette::Result<String>>,
    capture_fails: bool,
    captured_mode: Option<cdp::BackgroundCaptureMode>,
}

struct FakeSettled {
    measurement: miette::Result<String>,
    outcome: cdp::NetworkIdleOutcome,
}

impl PptxMeasurementReady for FakeSettled {
    fn outcome(&self) -> &cdp::NetworkIdleOutcome {
        &self.outcome
    }
}

impl PptxCaptureClient for FakeClient {
    type Settled<'a> = FakeSettled;

    fn prepare<'a>(
        &'a mut self,
        url: &str,
        _: &BuildArtifacts,
        deadline: Instant,
        timeout: Duration,
    ) -> miette::Result<Self::Settled<'a>> {
        assert!(url.ends_with("pptx-measure.html"));
        assert!(deadline > Instant::now());
        assert_eq!(timeout, CHROME_ONE_SHOT_TIMEOUT);
        Ok(FakeSettled {
            measurement: self.measurement.take().unwrap(),
            outcome: cdp::NetworkIdleOutcome::TimedOut {
                budget: cdp::PPTX_MEASUREMENT_PAGE_TIMEOUT,
                in_flight_urls: vec!["https://example.test/pending".into()],
            },
        })
    }

    fn measure(settled: Self::Settled<'_>, deadline: Instant) -> miette::Result<String> {
        assert!(deadline > Instant::now());
        settled.measurement
    }

    fn capture<'a>(
        &mut self,
        plan: peitho_core::pptx::capture::CapturePlan<'a>,
        timeout: Duration,
        mode: cdp::BackgroundCaptureMode,
    ) -> miette::Result<peitho_core::pptx::capture::PlannedCapture<'a>> {
        use peitho_core::pptx::test_support::CapturePlanTestExt;
        assert_eq!(timeout, CHROME_ONE_SHOT_TIMEOUT);
        self.captured_mode = Some(mode);
        if self.capture_fails {
            return Err(miette::miette!(
                help = "PPTX capture help sentinel",
                "PPTX capture sentinel"
            ));
        }
        let results = m::capture_results_with(
            &plan,
            |_| panic!("fixture has no raster fragments"),
            |_| peitho_core::pptx::capture::BackgroundPng {
                clip: peitho_core::pptx::capture::PptxCaptureClip {
                    x: 0.0,
                    y: 0.0,
                    width: 1280.0,
                    height: 720.0,
                },
                png: m::capture_png(2560, 1440, false),
                diagnostics: vec![],
            },
        );
        plan.complete(results).map_err(cdp::measurement_error)
    }
}

#[test]
fn keyx_paths_are_selected_before_emission_or_chrome() {
    let dir = tempfile::tempdir().unwrap();
    let deck = dir.path().join("deck.md");
    fs::write(&deck, "# Source\n").unwrap();
    fs::create_dir(dir.path().join("nested")).unwrap();
    let nested = dir.path().join("nested/slides.md");
    fs::write(&nested, "# Source\n").unwrap();
    for input in [&deck, &nested] {
        for out in [
            None,
            Some(dir.path().join("short.keyx")),
            Some(dir.path().join("long.keyx")),
        ] {
            let expected = out.clone().unwrap_or_else(|| input.with_extension("keyx"));
            export_with(input.clone(), out, |artifacts, output| {
                assert_eq!(output.path(), expected);
                assert!(artifacts
                    .input_paths
                    .contains(&BuildInput::File(input.clone())));
                assert!(!expected.exists());
                output.write(b"package").into_diagnostic()?;
                Ok(1)
            })
            .unwrap();
            assert_eq!(fs::read(&expected).unwrap(), b"package");
            fs::remove_file(expected).unwrap();
        }
    }
    for flag in ["-o", "--out"] {
        let cli = Cli::try_parse_from([
            "peitho",
            "export",
            "keyx",
            "nested/slides.md",
            flag,
            "out.keyx",
        ])
        .unwrap();
        let Command::Export {
            command: ExportCommand::Keyx { input, out },
        } = cli.command
        else {
            panic!("wrong subcommand")
        };
        assert_eq!(input, PathBuf::from("nested/slides.md"));
        assert_eq!(out, Some(PathBuf::from("out.keyx")));
    }
    let cli = Cli::try_parse_from(["peitho", "export", "keyx"]).unwrap();
    assert!(
        matches!(cli.command, Command::Export { command: ExportCommand::Keyx { input, out: None }} if input == Path::new("deck.md"))
    );
}

#[cfg(unix)]
#[test]
fn keyx_refuses_input_overlap_and_symlink_aliases_before_emission_or_chrome() {
    use std::os::unix::fs::symlink;
    let dir = tempfile::tempdir().unwrap();
    let deck = dir.path().join("deck.md");
    fs::write(
        &deck,
        "# Source\n\n---\n<!-- {\"include\":\"part.md\"} -->\n",
    )
    .unwrap();
    fs::write(dir.path().join("part.md"), "# Included\n").unwrap();
    fs::create_dir(dir.path().join("css")).unwrap();
    fs::write(
        dir.path().join("css/theme.css"),
        ".peitho-slide { color: black; }",
    )
    .unwrap();
    symlink(&deck, dir.path().join("alias.keyx")).unwrap();
    symlink(dir.path().join("css"), dir.path().join("linked-css")).unwrap();
    let source = fs::read(&deck).unwrap();
    for output in [
        "deck.md",
        "part.md",
        "css/theme.css",
        "alias.keyx",
        "linked-css/theme.css",
    ] {
        let error = export_with(deck.clone(), Some(dir.path().join(output)), |_, _| {
            panic!("output validation must precede workspace emission and Chrome")
        })
        .unwrap_err();
        let report = render_diagnostic(&error);
        assert!(report.contains("overlaps build input"), "{report}");
        assert!(!report.contains("workspace kept"), "{report}");
        assert_keynote(&report);
    }
    assert_eq!(fs::read(deck).unwrap(), source);
}

fn image_fixture(workspace: &Path) -> (BuildArtifacts, String, peitho_core::ResolvedImagePath) {
    let image = peitho_core::ResolvedImagePath::from_hashed_asset(
        "native.png",
        &m::fixture_image_bytes("native.png"),
    )
    .unwrap();
    let artifacts = BuildArtifacts {
        combined_source: String::new(),
        slide_count: 1,
        rendered: m::render("# intro\n\n![PNG](native.png)\n"),
        manifest_json: String::new(),
        slide_sources_json: String::new(),
        image_assets: vec![peitho_core::ResolvedImageAsset {
            source_abs: workspace.join("native.png"),
            dist_rel: image.clone(),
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
                "kind":"picture", "crop":null, "cornerRadius":{"px":0}, "opacity":1.0, "src":m::image_src("native.png")
            }),
        )],
    );
    (
        artifacts,
        serde_json::to_string(&m::measurement(vec![page])).unwrap(),
        image,
    )
}

#[test]
fn keyx_network_note_survives_each_failure_once_and_output_is_preserved() {
    for phase in [
        "measurement",
        "validation",
        "capture",
        "build",
        "emission",
        "write",
    ] {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().to_path_buf();
        fs::create_dir(path.join("assets")).unwrap();
        let (artifacts, mut json, image) = image_fixture(&path);
        if phase != "build" {
            fs::write(
                path.join(image.as_str()),
                m::fixture_image_bytes("native.png"),
            )
            .unwrap();
        }
        if phase == "validation" {
            let mut value: serde_json::Value = serde_json::from_str(&json).unwrap();
            value["pages"][0]["key"] = "wrong".into();
            json = value.to_string();
        }
        if phase == "emission" {
            let mut value: serde_json::Value = serde_json::from_str(&json).unwrap();
            value["pages"][0]["slots"][0]["fragments"][0]["box"]["border"] = serde_json::json!({
                "widthPx": 0.2, "color": m::color(0, 0, 0, 1.0)
            });
            json = value.to_string();
        }
        let measurement = if phase == "measurement" {
            cdp::decode_pptx_measurement(&serde_json::json!({"exceptionDetails":{"exception":{
                "className":"PptxPageUnsettledError", "description":"PptxPageUnsettledError: measurement sentinel"
            }}}))
        } else {
            Ok(json)
        };
        let mut client = FakeClient {
            measurement: Some(measurement),
            capture_fails: phase == "capture",
            captured_mode: None,
        };
        let out_path = path.join("out.keyx");
        let out = OutputFile::new(&out_path, &[]).unwrap();
        if phase == "write" {
            fs::create_dir(&out_path).unwrap();
        } else {
            fs::write(&out_path, b"previous package\0\xff").unwrap();
        }
        let shutdown = Cell::new(false);
        let error = crate::with_kept_workspace(tmp, |_| {
            run_export_with(
                &path,
                &artifacts,
                &out,
                CHROME_ONE_SHOT_TIMEOUT,
                |capture| {
                    let result = capture(&mut client, Instant::now() + CHROME_ONE_SHOT_TIMEOUT);
                    // Rust build errors are values until the runner has shut down.
                    if phase == "build" || phase == "emission" {
                        assert!(result.as_ref().unwrap().0 .1.is_err());
                    }
                    shutdown.set(true);
                    result
                },
            )
        })
        .unwrap_err();
        assert!(shutdown.get());
        let report = render_diagnostic(&error);
        assert_keynote(&report);
        let note = peitho::labels::render_keyx_diagnostic(
            &KeyxDiagnostic::Shared(
                PreMeasurementDiagnostic::NetworkIdleTimeout {
                    budget: cdp::PPTX_MEASUREMENT_PAGE_TIMEOUT,
                    in_flight_urls: vec!["https://example.test/pending".into()],
                }
                .into(),
            ),
            LabelStyle::PLAIN,
        );
        assert_eq!(report.matches(&note).count(), 1, "{phase}: {report}");
        assert_eq!(report.matches("workspace kept at").count(), 1, "{report}");
        if phase == "write" {
            assert!(
                report.contains("failed to write Keynote output"),
                "{report}"
            );
        } else {
            assert_eq!(fs::read(&out_path).unwrap(), b"previous package\0\xff");
        }
        if phase == "measurement" {
            assert_eq!(
                report.matches("export needs a full quiet period").count(),
                1,
                "{report}"
            );
        }
        if phase == "emission" {
            assert!(
                error
                    .chain()
                    .any(|cause| cause.is::<keyx::KeyxBuildError>()),
                "{report}"
            );
            assert!(
                report.contains("border widths from 0.25 pt to 100 pt"),
                "{report}"
            );
            assert!(report.contains("fragment 'title:0'"), "{report}");
        }
        if phase == "build" || phase == "emission" {
            assert!(!report.contains("Chrome"), "{report}");
        }
        fs::remove_dir_all(path).unwrap();
    }
}

#[test]
fn keyx_build_reads_only_emitted_resolved_assets_and_merges_the_network_note() {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir(dir.path().join("assets")).unwrap();
    let (mut artifacts, json, image) = image_fixture(dir.path());
    fs::write(
        dir.path().join(image.as_str()),
        m::fixture_image_bytes("native.png"),
    )
    .unwrap();
    // The original is absent: loading the source rather than the emitted asset fails.
    assert!(!artifacts.image_assets[0].source_abs.exists());
    let mut client = FakeClient {
        measurement: Some(Ok(json.clone())),
        capture_fails: false,
        captured_mode: None,
    };
    let out = OutputFile::new(&dir.path().join("out.keyx"), &[]).unwrap();
    assert_eq!(
        run_export_with(
            dir.path(),
            &artifacts,
            &out,
            CHROME_ONE_SHOT_TIMEOUT,
            |capture| {
                let captured = capture(&mut client, Instant::now() + CHROME_ONE_SHOT_TIMEOUT)?;
                let stream = &captured.0 .1.as_ref().unwrap().diagnostics;
                assert_eq!(
                    stream
                        .iter()
                        .filter(|fact| matches!(
                            fact,
                            KeyxDiagnostic::Shared(CaptureDiagnostic {
                                kind: DiagnosticKind::NetworkIdleTimeout { .. },
                                ..
                            })
                        ))
                        .count(),
                    1
                );
                assert_eq!(
                    stream.first(),
                    captured
                        .1
                        .as_ref()
                        .map(|fact| KeyxDiagnostic::Shared(fact.clone().into()))
                        .as_ref()
                );
                Ok(captured)
            }
        )
        .unwrap(),
        1
    );
    assert!(fs::read(out.path()).unwrap().starts_with(b"PK"));
    assert_eq!(
        client.captured_mode,
        Some(pptx_background_capture_mode_from_env())
    );

    for escaped in [false, true]
        .into_iter()
        .take(if cfg!(unix) { 2 } else { 1 })
    {
        #[cfg(unix)]
        if escaped {
            fs::remove_file(dir.path().join(image.as_str())).unwrap();
            fs::write(
                dir.path().join("native.png"),
                m::fixture_image_bytes("native.png"),
            )
            .unwrap();
            std::os::unix::fs::symlink(
                dir.path().join("native.png"),
                dir.path().join(image.as_str()),
            )
            .unwrap();
        }
        if !escaped {
            artifacts.image_assets.clear();
        } else {
            artifacts.image_assets = image_fixture(dir.path()).0.image_assets;
        }
        let mut client = FakeClient {
            measurement: Some(Ok(json.clone())),
            capture_fails: false,
            captured_mode: None,
        };
        let before = fs::read(out.path()).unwrap();
        let error = run_export_with(
            dir.path(),
            &artifacts,
            &out,
            CHROME_ONE_SHOT_TIMEOUT,
            |capture| capture(&mut client, Instant::now() + CHROME_ONE_SHOT_TIMEOUT),
        )
        .unwrap_err();
        assert_eq!(fs::read(out.path()).unwrap(), before);
        assert_keynote(&render_diagnostic(&error));
        assert!(error.chain().any(|cause| cause.is::<io::Error>()));
    }
}

fn diagnostic_output() -> KeyxOutput {
    KeyxOutput {
        bytes: b"complete package".to_vec(),
        diagnostics: vec![
            KeyxDiagnostic::Shared(
                PreMeasurementDiagnostic::NetworkIdleTimeout {
                    budget: Duration::from_secs(20),
                    in_flight_urls: vec![],
                }
                .into(),
            ),
            KeyxDiagnostic::Shared(CaptureDiagnostic {
                location: MeasurementLocation::Deck,
                kind: DiagnosticKind::CustomFont {
                    family: "Example".into(),
                },
            }),
        ],
    }
}

#[test]
fn keyx_diagnostics_are_printed_once_and_flushed_before_write() {
    struct Sink<'a> {
        bytes: &'a RefCell<Vec<u8>>,
        flushed: &'a Cell<bool>,
    }
    impl Write for Sink<'_> {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.bytes.borrow_mut().extend(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            self.flushed.set(true);
            Ok(())
        }
    }
    for style in [LabelStyle::PLAIN, LabelStyle::COLORED] {
        let output = diagnostic_output();
        let expected = output
            .diagnostics
            .iter()
            .map(|fact| format!("{}\n", peitho::labels::render_keyx_diagnostic(fact, style)))
            .collect::<String>();
        let bytes = RefCell::new(Vec::new());
        let flushed = Cell::new(false);
        let writes = Cell::new(0);
        write_output(
            output,
            style,
            &mut Sink {
                bytes: &bytes,
                flushed: &flushed,
            },
            |package| {
                assert!(flushed.get());
                assert_eq!(bytes.borrow().as_slice(), expected.as_bytes());
                assert_eq!(package, b"complete package");
                writes.set(writes.get() + 1);
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(writes.get(), 1);
        assert_keynote(&expected);
        assert_eq!(expected.matches("network activity did not stop").count(), 1);
    }
}

#[test]
fn keyx_sink_and_flush_failures_prevent_writing_and_write_errors_propagate() {
    struct BrokenSink {
        flush_only: bool,
    }
    impl Write for BrokenSink {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            if self.flush_only {
                Ok(bytes.len())
            } else {
                Err(io::Error::other("diagnostic sink sentinel"))
            }
        }
        fn flush(&mut self) -> io::Result<()> {
            Err(io::Error::other("flush sentinel"))
        }
    }
    for flush_only in [false, true] {
        let error = write_output(
            diagnostic_output(),
            LabelStyle::PLAIN,
            &mut BrokenSink { flush_only },
            |_| panic!("must not write after a sink failure"),
        )
        .unwrap_err();
        assert!(error.to_string().contains(if flush_only {
            "flush sentinel"
        } else {
            "diagnostic sink sentinel"
        }));
    }
    let error = write_output(
        diagnostic_output(),
        LabelStyle::PLAIN,
        &mut Vec::new(),
        |_| Err(miette::miette!("write sentinel")),
    )
    .unwrap_err();
    assert_eq!(error.to_string(), "write sentinel");
}

#[cfg(unix)]
#[test]
fn keyx_shared_runner_retains_stderr_and_uses_keynote_failure_help() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().to_path_buf();
    let error = crate::with_kept_workspace(tmp, |workspace| {
        crate::run_chrome_cdp_with_timeout(
            Path::new("/bin/sh"),
            workspace,
            Duration::from_secs(2),
            crate::CdpExportKind::Pptx,
            |_, _| -> miette::Result<()> { panic!("shell is not Chrome") },
        )
        .map_err(keynote_error)
    })
    .unwrap_err();
    let report = render_diagnostic(&error);
    assert_keynote(&report);
    assert!(report.contains("Chrome Keynote export failed"), "{report}");
    assert!(report.contains("the measurement document"), "{report}");
    assert!(report.contains("chrome-stderr.log"), "{report}");
    assert!(path.join("chrome-stderr.log").is_file());
    assert!(!fs::read(path.join("chrome-stderr.log")).unwrap().is_empty());
    fs::remove_dir_all(path).unwrap();
}
