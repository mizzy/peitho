use super::*;
use crate::{
    cdp, render_diagnostic, BuildInput, Cli, Command, ExportCommand, ExportMeasurementReady,
};
use clap::Parser;
use peitho_core::{
    export::measured::{
        capture::{CaptureDiagnostic, DiagnosticKind, PreMeasurementDiagnostic},
        measure::MeasurementLocation,
    },
    keyx::{KeyxDiagnostic, KeyxOutput},
};
use std::{cell::Cell, cell::RefCell, fs, io};

#[path = "../../../peitho-core/tests/support/export_measure.rs"]
#[allow(
    clippy::duplicate_mod,
    reason = "reuse capture fixtures without changing the existing export tests' private modules"
)]
mod measurement_fixture;
use measurement_fixture as m;

const IN_FLIGHT_URL: &str = "https://example.test/pptx/PowerPoint-deck.pptx?next=export-to-pptx";
const CAPTURE_MESSAGE: &str =
    "PPTX PptxPageUnsettledError capture sentinel: layout script rejected export-to-pptx.pptx (PowerPoint)";
const CAPTURE_HELP: &str =
    "PPTX capture help sentinel: inspect export-measure.html; PowerPoint script help";

#[test]
fn keyx_font_snapshot_precedes_chrome_profile_and_cache() {
    crate::tests::assert_profile_font_is_not_read(
        MeasuredExportKind::Keynote,
        |workspace, font_files, artifacts, out, client| {
            run_export_with(
                workspace,
                artifacts,
                out,
                CHROME_ONE_SHOT_TIMEOUT,
                font_files,
                |capture| capture(client, Instant::now() + CHROME_ONE_SHOT_TIMEOUT),
            )
        },
    );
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

impl ExportMeasurementReady for FakeSettled {
    fn outcome(&self) -> &cdp::NetworkIdleOutcome {
        &self.outcome
    }
}

impl ExportCaptureClient for FakeClient {
    type Settled<'a> = FakeSettled;

    fn prepare<'a>(
        &'a mut self,
        url: &str,
        _: &BuildArtifacts,
        deadline: Instant,
        timeout: Duration,
        kind: MeasuredExportKind,
    ) -> miette::Result<Self::Settled<'a>> {
        assert!(matches!(kind, MeasuredExportKind::Keynote));
        assert!(url.ends_with("export-measure.html"));
        assert!(deadline > Instant::now());
        assert_eq!(timeout, CHROME_ONE_SHOT_TIMEOUT);
        Ok(FakeSettled {
            measurement: self.measurement.take().unwrap(),
            outcome: cdp::NetworkIdleOutcome::TimedOut {
                budget: cdp::EXPORT_MEASUREMENT_PAGE_TIMEOUT,
                in_flight_urls: vec![IN_FLIGHT_URL.into()],
            },
        })
    }

    fn measure(settled: Self::Settled<'_>, deadline: Instant) -> miette::Result<String> {
        assert!(deadline > Instant::now());
        settled.measurement
    }

    fn capture<'a>(
        &mut self,
        plan: peitho_core::export::measured::capture::CapturePlan<'a>,
        timeout: Duration,
        mode: cdp::BackgroundCaptureMode,
    ) -> miette::Result<peitho_core::export::measured::capture::PlannedCapture<'a>> {
        use peitho_core::export::measured::test_support::CapturePlanTestExt;
        assert_eq!(timeout, CHROME_ONE_SHOT_TIMEOUT);
        self.captured_mode = Some(mode);
        if self.capture_fails {
            return Err(miette::miette!(help = CAPTURE_HELP, "{CAPTURE_MESSAGE}"));
        }
        let results = m::capture_results_with(
            &plan,
            |_| panic!("fixture has no raster fragments"),
            |_| peitho_core::export::measured::capture::BackgroundPng {
                clip: peitho_core::export::measured::capture::ExportCaptureClip {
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
    }
    assert_eq!(fs::read(deck).unwrap(), source);
}

fn image_fixture(workspace: &Path) -> (BuildArtifacts, String, peitho_core::ResolvedImagePath) {
    image_fixture_with_bytes(workspace, &m::fixture_image_bytes("native.png"))
}

fn image_fixture_with_bytes(
    workspace: &Path,
    bytes: &[u8],
) -> (BuildArtifacts, String, peitho_core::ResolvedImagePath) {
    let image = peitho_core::ResolvedImagePath::from_hashed_asset("native.png", bytes).unwrap();
    let artifacts = BuildArtifacts {
        combined_source: String::new(),
        slide_count: 1,
        rendered: m::render_with_images(
            "# export-to-pptx\n\n![PNG](native.png)\n",
            &[("native.png", bytes)],
        ),
        manifest_json: String::new(),
        slide_sources_json: String::new(),
        image_assets: vec![peitho_core::ResolvedImageAsset {
            source_abs: workspace.join("native.png"),
            dist_rel: image.clone(),
        }],
        fonts_source: None,
        input_paths: vec![],
    };
    let mut page = m::page("export-to-pptx", 0, vec![], vec![]);
    page["slots"][3] = m::slot(
        "image",
        vec![m::fragment(
            "image:0",
            serde_json::json!({
                "kind":"picture", "crop":null, "cornerRadius":{"px":0}, "opacity":1.0, "src":image.as_str()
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
        "layout-script",
        "validation",
        "capture",
        "build",
        "emission",
        "write",
    ] {
        let tmp = tempfile::Builder::new()
            .prefix("workspace-pptx-PowerPoint-")
            .tempdir()
            .unwrap();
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
            cdp::decode_export_measurement(&serde_json::json!({"exceptionDetails":{"exception":{
                "className":"ExportPageUnsettledError", "description":"ExportPageUnsettledError: measurement sentinel"
            }}}))
        } else if phase == "layout-script" {
            cdp::decode_export_measurement(&serde_json::json!({"exceptionDetails":{"exception":{
                "className":"Error", "description":"Error: PowerPoint layout script rejected export-to-pptx.pptx"
            }}}))
        } else {
            Ok(json)
        };
        let shared_error = measurement
            .as_ref()
            .err()
            .map(|error| (error.to_string(), diagnostics::report_help(error)));
        let mut client = FakeClient {
            measurement: Some(measurement),
            capture_fails: phase == "capture",
            captured_mode: None,
        };
        let out_path = path.join("out-pptx-PowerPoint.keyx");
        let cli = Cli::try_parse_from([
            "peitho",
            "export",
            "keyx",
            "deck.md",
            "-o",
            out_path.to_str().unwrap(),
        ])
        .unwrap();
        let Command::Export {
            command:
                ExportCommand::Keyx {
                    out: Some(selected),
                    ..
                },
        } = cli.command
        else {
            panic!("wrong output arguments")
        };
        assert_eq!(selected, out_path);
        let out = OutputFile::new(&selected, &[]).unwrap();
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
                vec![],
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
        let note = peitho::labels::render_keyx_diagnostic(
            &KeyxDiagnostic::Shared(
                PreMeasurementDiagnostic::NetworkIdleTimeout {
                    budget: cdp::EXPORT_MEASUREMENT_PAGE_TIMEOUT,
                    in_flight_urls: vec![IN_FLIGHT_URL.into()],
                }
                .into(),
            ),
            LabelStyle::PLAIN,
        );
        assert_eq!(report.matches(&note).count(), 1, "{phase}: {report}");
        assert_eq!(report.matches("workspace kept at").count(), 1, "{report}");
        assert!(
            report.contains(&format!("workspace kept at {}", path.display())),
            "{report}"
        );
        if let Some((message, help)) = shared_error {
            assert_eq!(error.to_string(), message);
            let help = match help {
                Some(inner) => format!("{inner}\n{note}"),
                None => note.clone(),
            };
            assert_eq!(
                diagnostics::report_help(&error).unwrap(),
                format!("{help}\nworkspace kept at {}", path.display())
            );
        }
        if phase == "capture" {
            assert_eq!(error.to_string(), CAPTURE_MESSAGE);
            assert_eq!(
                diagnostics::report_help(&error).unwrap(),
                format!(
                    "{CAPTURE_HELP}\n{note}\nworkspace kept at {}",
                    path.display()
                )
            );
        }
        if phase == "write" {
            assert!(
                error.to_string().starts_with(&format!(
                    "Keynote export failed\ncaused by: failed to write Keynote output at {}: ",
                    out_path.display()
                )),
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
            let build_error = error
                .chain()
                .find_map(|cause| cause.downcast_ref::<KeyxBuildDiagnostic>())
                .expect("the typed Keynote build error must remain inspectable");
            assert!(
                matches!(&build_error.0, keyx::KeyxBuildError::UnsupportedContent {
                location: MeasurementLocation::Fragment { key, .. }, ..
            } if key.as_str() == "export-to-pptx"),
                "{build_error:?}"
            );
            assert_eq!(
                error.to_string(),
                format!("Keynote export failed\ncaused by: {build_error}")
            );
            assert!(
                report.contains("border widths from 0.25 pt to 100 pt"),
                "{report}"
            );
            assert!(
                report.contains("slide 'export-to-pptx' step 0, slot 'title', fragment 'title:0'"),
                "{report}"
            );
        }
        if phase == "build" || phase == "emission" {
            assert!(!report.contains("Chrome"), "{report}");
        }
        fs::remove_dir_all(path).unwrap();
    }
}

#[test]
fn keyx_masked_animated_image_failure_exposes_its_typed_source() {
    let mut bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut bytes, 2, 2);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_animated(2, 0).unwrap();
        let mut writer = encoder.write_header().unwrap();
        for color in [[255, 0, 0, 255], [0, 0, 255, 255]] {
            writer.write_image_data(&color.repeat(4)).unwrap();
        }
        writer.finish().unwrap();
    }
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir(dir.path().join("assets")).unwrap();
    let (artifacts, json, image) = image_fixture_with_bytes(dir.path(), &bytes);
    fs::write(dir.path().join(image.as_str()), bytes).unwrap();
    let mut measurement: serde_json::Value = serde_json::from_str(&json).unwrap();
    measurement["pages"][0]["slots"][3]["fragments"][0]["content"]["cornerRadius"]["px"] = 8.into();
    let mut client = FakeClient {
        measurement: Some(Ok(measurement.to_string())),
        capture_fails: false,
        captured_mode: None,
    };
    let out = OutputFile::new(&dir.path().join("out.keyx"), &[]).unwrap();
    let error = run_export_with(
        dir.path(),
        &artifacts,
        &out,
        CHROME_ONE_SHOT_TIMEOUT,
        vec![],
        |capture| capture(&mut client, Instant::now() + CHROME_ONE_SHOT_TIMEOUT),
    )
    .unwrap_err();
    let build_error = error
        .chain()
        .find_map(|cause| cause.downcast_ref::<KeyxBuildDiagnostic>())
        .expect("the typed Keynote build error must remain inspectable");
    let keyx::KeyxBuildError::Image { source, .. } = &build_error.0 else {
        panic!("expected a masked animated image failure: {build_error:?}");
    };
    assert_eq!(format!("{source:?}"), "AnimatedMask");
    // Infer the media error's type through the public build-error variant.
    fn assert_source_in_chain<E: std::error::Error + 'static>(error: &miette::Report, source: &E) {
        assert!(error.chain().any(|cause| cause
            .downcast_ref::<E>()
            .is_some_and(|cause| std::ptr::eq(cause, source))));
    }
    assert_source_in_chain(&error, source);
    assert!(!out.path().exists());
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
            vec![],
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
        Some(export_background_capture_mode_from_env())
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
            vec![],
            |capture| capture(&mut client, Instant::now() + CHROME_ONE_SHOT_TIMEOUT),
        )
        .unwrap_err();
        assert_eq!(fs::read(out.path()).unwrap(), before);
        assert!(error
            .to_string()
            .starts_with("Keynote export failed\ncaused by: "));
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
                    in_flight_urls: vec![IN_FLIGHT_URL.into()],
                }
                .into(),
            ),
            KeyxDiagnostic::Shared(CaptureDiagnostic {
                location: MeasurementLocation::Deck,
                kind: DiagnosticKind::CustomFont {
                    family: "Example pptx PowerPoint".into(),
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
        // Successful diagnostics use Keynote wording while preserving user data.
        assert!(expected.contains("Example pptx PowerPoint"), "{expected}");
        assert!(expected.contains(IN_FLIGHT_URL), "{expected}");
        for part in expected
            .split(IN_FLIGHT_URL)
            .flat_map(|part| part.split("Example pptx PowerPoint"))
        {
            for forbidden in ["powerpoint", "pptx"] {
                assert!(!part.to_ascii_lowercase().contains(forbidden), "{expected}");
            }
        }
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
    let (artifacts, _, _) = image_fixture(&path);
    let out = OutputFile::new(&path.join("out.keyx"), &[]).unwrap();
    let error = crate::with_kept_workspace(tmp, |workspace| {
        run_chrome_export_with_timeout(
            Path::new("/bin/sh"),
            workspace,
            &artifacts,
            &out,
            Duration::from_secs(2),
            vec![],
        )
    })
    .unwrap_err();
    let report = render_diagnostic(&error);
    assert!(
        error
            .to_string()
            .starts_with("Chrome Keynote export failed\ncaused by: Chrome exited with status "),
        "{report}"
    );
    assert!(
        report.contains(
            "inspect export-measure.html and assets in the kept workspace for Keynote export"
        ),
        "{report}"
    );
    assert!(report.contains("chrome-stderr.log"), "{report}");
    assert!(path.join("chrome-stderr.log").is_file());
    assert!(!fs::read(path.join("chrome-stderr.log")).unwrap().is_empty());
    fs::remove_dir_all(path).unwrap();
}

#[test]
fn keyx_chrome_spawn_error_uses_keynote_operation_and_preserves_path() {
    let dir = tempfile::tempdir().unwrap();
    let chrome = dir.path().join("missing-pptx-PowerPoint-chrome");
    let (artifacts, _, _) = image_fixture(dir.path());
    let out = OutputFile::new(&dir.path().join("out.keyx"), &[]).unwrap();
    let error = run_chrome_export_with_timeout(
        &chrome,
        KeptWorkspace::for_test(dir.path()),
        &artifacts,
        &out,
        Duration::from_secs(2),
        vec![],
    )
    .unwrap_err();
    assert!(
        error.to_string().starts_with(&format!(
            "failed to run Chrome at {} for ordered Keynote capture\ncaused by: ",
            chrome.display()
        )),
        "{error}"
    );
    assert_eq!(
        diagnostics::report_help(&error).as_deref(),
        Some("install Google Chrome or set PEITHO_CHROME_PATH=<absolute-path>")
    );
}
