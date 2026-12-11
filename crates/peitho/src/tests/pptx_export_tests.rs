use super::*;
use peitho_core::export::measured::test_support::PlannedCaptureTestExt;
#[allow(dead_code)]
#[path = "../../../peitho-core/tests/support/pptx_package.rs"]
mod pptx_package_support;
use super::export_measure_tests::{export_error_report, measurement_fixture, FakeExportClient};
use peitho_core::{
    export::measured::{
        capture::{CaptureDiagnostic, DiagnosticKind},
        measure::{InvalidMeasurement, MeasurementLocation},
        InvalidImageBytes,
    },
    pptx::{PackageBuildError, PptxOutput},
};

#[test]
fn pptx_font_snapshot_precedes_chrome_profile_and_cache() {
    super::export_measure_tests::assert_profile_font_is_not_read(
        MeasuredExportKind::PowerPoint,
        |workspace, font_files, artifacts, out, client| {
            run_pptx_export_with(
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

#[cfg(unix)]
#[test]
fn pptx_network_note_survives_measurement_capture_build_and_write_errors_as_one_help_line() {
    use measurement_fixture as m;
    use peitho_core::export::measured::measure::ExportMeasurement;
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
        let measured: ExportMeasurement = m::measurement(vec![page]);
        let measurement = if phase == "measurement" {
            cdp::decode_export_measurement(&serde_json::json!({"exceptionDetails": {"exception": {
                "className": "ExportPageUnsettledError", "description": "ExportPageUnsettledError: measurement sentinel"
            }}}))
        } else {
            Ok(serde_json::to_string(&measured).unwrap())
        };
        let mut client = FakeExportClient {
            measurement: Some(measurement),
            capture_fails: phase == "capture",
            captured_mode: None,
            prepared_kind: None,
        };
        let output_path = workspace.path().join("out.pptx");
        let output = OutputFile::new(&output_path, &[]).unwrap();
        if phase == "write" {
            fs::create_dir(&output_path).unwrap();
        }
        // This is the production workflow. The runner replaces Chrome startup
        // only; with_export_capture and the post-capture error mapping both run.
        let error = run_pptx_export_with(
            workspace.path(),
            &artifacts,
            &output,
            CHROME_ONE_SHOT_TIMEOUT,
            vec![],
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
        export_image_error(peitho_core::export::measured::ImageLoadError::Image(
            InvalidImageBytes::Read {
                location: location.clone(),
                source: peitho_core::ResolvedImagePath::from_hashed_asset(
                    "picture.png",
                    &measurement_fixture::fixture_image_bytes("picture.png"),
                )
                .unwrap(),
                error: io::Error::other("image read sentinel"),
            },
        )),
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
        export_image_error(peitho_core::export::measured::ImageLoadError::Image(image)),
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
            assert!(error
                .chain()
                .any(|source| source.is::<peitho_core::export::measured::ImageLoadError>()));
            assert!(error.chain().any(|source| source.is::<InvalidImageBytes>()));
            assert!(error.chain().any(|source| source.is::<io::Error>()));
        }
        fs::remove_dir_all(workspace).unwrap();
    }
}

use super::export_capture_tests::{
    links_numbers_notes_fixture_path, mixed_slots_fixture_path, paragraph_columns_fixture_path,
    ExportTestClip,
};

fn chrome_paragraph_anchors(
    client: &mut cdp::CdpClient,
    deadline: Instant,
) -> miette::Result<Vec<Vec<(String, i64)>>> {
    client.evaluate_json(r#"(() => Array.from(document.querySelectorAll('section.peitho-slide'), slide => {
        const origin = slide.getBoundingClientRect().left;
        return Array.from(slide.querySelectorAll('[data-peitho-slot]')).flatMap(slot => {
            const paragraphs = slot.dataset.peithoAccepts === 'inline' ? [slot] : Array.from(slot.querySelectorAll('p,li'));
            return paragraphs.map(paragraph => {
                const range = document.createRange();
                range.selectNodeContents(paragraph);
                const rects = Array.from(range.getClientRects()).filter(rect => rect.width > 0 && rect.height > 0);
                if (!rects.length) throw new Error('Fixture paragraph has no text rects');
                const firstLine = rects.filter(rect => rect.top === rects[0].top);
                const left = Math.min(...firstLine.map(rect => rect.left));
                const right = Math.max(...firstLine.map(rect => rect.right));
                const computed = getComputedStyle(paragraph).textAlign;
                const alignment = computed === 'start' ? 'left' : computed === 'end' ? 'right' : computed;
                const anchor = alignment === 'right' ? right : alignment === 'center' ? (left + right) / 2 : left;
                return [alignment, Math.round((anchor - origin) * 9525)];
            });
        });
    }))()"#, deadline)
}

const PPTX_ANCHOR_TOLERANCE_EMU: i64 = 2;

fn xml_inherited_shape<'a>(
    shape: roxmltree::Node<'_, '_>,
    layout: &'a roxmltree::Document<'a>,
) -> Option<roxmltree::Node<'a, 'a>> {
    let reference = shape.descendants().find(|n| n.has_tag_name("ph"))?;
    layout.descendants().find(|n| {
        n.has_tag_name("sp")
            && n.descendants().any(|p| {
                p.has_tag_name("ph")
                    && p.attribute("type") == reference.attribute("type")
                    && p.attribute("idx").unwrap_or("0")
                        == reference.attribute("idx").unwrap_or("0")
            })
    })
}

fn xml_shape_frame(shape: roxmltree::Node<'_, '_>, layout: &roxmltree::Document<'_>) -> [i64; 4] {
    let frame = shape
        .descendants()
        .find(|n| n.has_tag_name("xfrm"))
        .or_else(|| {
            xml_inherited_shape(shape, layout)?
                .descendants()
                .find(|n| n.has_tag_name("xfrm"))
        })
        .unwrap();
    let off = frame.children().find(|n| n.has_tag_name("off")).unwrap();
    let ext = frame.children().find(|n| n.has_tag_name("ext")).unwrap();
    [
        off.attribute("x").unwrap(),
        off.attribute("y").unwrap(),
        ext.attribute("cx").unwrap(),
        ext.attribute("cy").unwrap(),
    ]
    .map(|value| value.parse().unwrap())
}

fn xml_horizontal_anchor(
    paragraph: roxmltree::Node<'_, '_>,
    defaults: roxmltree::Node<'_, '_>,
    frame: [i64; 4],
) -> (String, i64) {
    let properties = paragraph.children().find(|n| n.has_tag_name("pPr"));
    let property = |name| {
        properties
            .and_then(|p| p.attribute(name))
            .or_else(|| defaults.attribute(name))
    };
    let left = frame[0] + property("marL").unwrap_or("0").parse::<i64>().unwrap();
    let right = frame[0] + frame[2] - property("marR").unwrap_or("0").parse::<i64>().unwrap();
    let (alignment, anchor) = match property("algn").unwrap_or("l") {
        "l" => ("left", left),
        "r" => ("right", right),
        "ctr" => ("center", (left + right) / 2),
        "just" => ("justify", left),
        other => panic!("unexpected paragraph alignment {other}"),
    };
    (alignment.into(), anchor)
}

/// Resolve placeholder inheritance and the master's other/default style for a
/// plain text box. Shared by the paragraph-column and mixed-content fixtures.
fn xml_paragraph_anchors(slide: &str, layout: &str, master: &str) -> Vec<(String, i64)> {
    let slide = roxmltree::Document::parse(slide).unwrap();
    let layout = roxmltree::Document::parse(layout).unwrap();
    let master = roxmltree::Document::parse(master).unwrap();
    let other = master
        .descendants()
        .find(|n| n.has_tag_name("otherStyle"))
        .unwrap();
    let mut anchors = Vec::new();
    for shape in slide.descendants().filter(|n| n.has_tag_name("sp")) {
        let Some(body) = shape.children().find(|n| n.has_tag_name("txBody")) else {
            continue;
        };
        let inherited = xml_inherited_shape(shape, &layout).unwrap_or(other);
        let frame = xml_shape_frame(shape, &layout);
        for paragraph in body.children().filter(|n| n.has_tag_name("p")) {
            let level = paragraph
                .children()
                .find(|n| n.has_tag_name("pPr"))
                .and_then(|n| n.attribute("lvl"))
                .unwrap_or("0")
                .parse::<usize>()
                .unwrap()
                + 1;
            let tag = format!("lvl{level}pPr");
            let defaults = inherited
                .descendants()
                .find(|n| n.has_tag_name(tag.as_str()))
                .unwrap();
            anchors.push(xml_horizontal_anchor(paragraph, defaults, frame));
        }
    }
    anchors
}

#[test]
#[ignore = "requires real Chrome; verifies paragraph anchors in intrinsic flex/grid containers"]
fn pptx_paragraph_columns_preserve_chrome_anchors() {
    // Rounding bounds: right <= 1.5 EMU, centre <= 1.25 EMU plus integer division.
    use peitho_core::export::measured::measure::{
        validate_measurement, ExportMeasurement, ListMarkerKind, MeasuredContent, TextAlign,
    };
    use std::io::Read;

    let chrome = chrome_test_util::test_chrome_path()
        .expect("Chrome is required for the paragraph anchor test");
    let artifacts =
        build_cli_artifacts(&paragraph_columns_fixture_path(), BuildTarget::Public).unwrap();
    let workspace = tempfile::tempdir().unwrap();
    write_export_workspace(
        &test_output_root(workspace.path(), &artifacts),
        &artifacts,
        "index.html",
        |imports| core(peitho_core::render_export_measure_document(imports)),
    )
    .unwrap();
    let url = file_url(&workspace.path().join("index.html")).unwrap();
    let profile = tempfile::tempdir().unwrap();
    run_chrome_cdp_with_timeout(
        &chrome,
        KeptWorkspace::for_test(profile.path()),
        CHROME_ONE_SHOT_TIMEOUT,
        CdpExportKind::Pptx,
        |client, deadline| {
            let ratio = artifacts.rendered.settings().aspect_ratio();
            client.set_device_metrics(
                cdp::DeviceMetrics::new(ratio.width(), ratio.height(), 1.0)?,
                deadline,
            )?;
            client.page_enable(deadline)?;
            let mut tracking = client.enable_network_tracking(deadline)?;
            tracking.page_navigate(&url, deadline)?;
            cdp::wait_for_export_measure_ready(&mut tracking, deadline)?;
            let json: String = cdp::measure_export(
                tracking.wait_for_idle(cdp::export_operation_deadline(CHROME_ONE_SHOT_TIMEOUT))?,
                cdp::export_operation_deadline(CHROME_ONE_SHOT_TIMEOUT),
            )?;
            let measured: ExportMeasurement = serde_json::from_str(&json).into_diagnostic()?;
            let chrome_anchors = chrome_paragraph_anchors(client, deadline)?;
            assert_eq!(measured.pages.len(), 14);
            assert_eq!(chrome_anchors.len(), measured.pages.len());
            let mut wrapped = Vec::new();
            for (page, expected) in measured.pages.iter().zip(&chrome_anchors) {
                let mut facts = Vec::new();
                for slot in &page.slots {
                    let frame = slot.frame.unwrap();
                    for fragment in &slot.fragments {
                        let MeasuredContent::Text { paragraphs, .. } = &fragment.content else {
                            panic!("fixture has text only")
                        };
                        for (index, p) in paragraphs.iter().enumerate() {
                            if ["centred-list", "right-list"].contains(&page.key.as_str()) {
                                if let Some(list) = &p.list {
                                    assert!(matches!(list.marker, ListMarkerKind::None {}));
                                    assert_eq!(list.start, None);
                                }
                            }
                            if p.soft_wrapped {
                                wrapped.push((page.key.as_str(), fragment.id.as_str(), index));
                            }
                            let l = frame.x + p.margin_left_px;
                            let r = frame.x + frame.w - p.margin_right_px;
                            let (align, anchor) = match p.align {
                                TextAlign::Left => ("left", l),
                                TextAlign::Right => ("right", r),
                                TextAlign::Center => ("center", (l + r) / 2.0),
                                TextAlign::Justify => ("justify", l),
                            };
                            facts.push((align.to_string(), (anchor * 9525.0).round() as i64));
                        }
                    }
                }
                assert_eq!(facts.len(), expected.len(), "{}", page.key);
                for (fact, chrome) in facts.iter().zip(expected) {
                    assert_eq!(fact.0, chrome.0, "{}", page.key);
                    assert!(
                        (fact.1 - chrome.1).abs() <= PPTX_ANCHOR_TOLERANCE_EMU,
                        "{} measurement: {fact:?} vs Chrome {chrome:?}",
                        page.key
                    );
                }
            }
            assert_eq!(wrapped, [("narrow-column", "body:0", 0)]);
            for pair in [(0, 1), (2, 3), (4, 5)] {
                let frames = |index: usize| {
                    measured.pages[index]
                        .slots
                        .iter()
                        .map(|s| s.frame)
                        .collect::<Vec<_>>()
                };
                assert_eq!(
                    frames(pair.0),
                    frames(pair.1),
                    "content length changed slot frames for {pair:?}"
                );
            }
            let plan = peitho_core::export::measured::test_support::capture_plan(
                validate_measurement(&artifacts.rendered, &measured)
                    .map_err(cdp::measurement_error)?,
                1.0,
            )
            .map_err(cdp::measurement_error)?;
            let captured = cdp::execute_export_capture(
                client,
                plan,
                CHROME_ONE_SHOT_TIMEOUT,
                cdp::BackgroundCaptureMode::ProbeThenCapture,
            )?;
            let output = build_pptx_output(workspace.path(), &artifacts, &captured)?;
            pptx_package_support::assert_package_structure(&output.bytes)
                .map_err(|error| miette::miette!("{error}"))?;
            let mut zip = zip::ZipArchive::new(io::Cursor::new(&output.bytes)).into_diagnostic()?;
            let mut read_part = |name: &str| {
                let mut text = String::new();
                zip.by_name(name)
                    .unwrap()
                    .read_to_string(&mut text)
                    .unwrap();
                text
            };
            let master = read_part("ppt/slideMasters/slideMaster1.xml");
            for (index, expected) in chrome_anchors.iter().enumerate() {
                let slide = read_part(&format!("ppt/slides/slide{}.xml", index + 1));
                let rels = read_part(&format!("ppt/slides/_rels/slide{}.xml.rels", index + 1));
                let rels = roxmltree::Document::parse(&rels).unwrap();
                let target = rels
                    .descendants()
                    .find(|n| {
                        n.attribute("Type")
                            .is_some_and(|t| t.ends_with("/slideLayout"))
                    })
                    .unwrap()
                    .attribute("Target")
                    .unwrap();
                let layout = read_part(&format!("ppt/{}", target.strip_prefix("../").unwrap()));
                let anchors = xml_paragraph_anchors(&slide, &layout, &master);
                assert_eq!(anchors.len(), expected.len(), "slide {}", index + 1);
                for (xml, chrome) in anchors.iter().zip(expected) {
                    assert_eq!(xml.0, chrome.0);
                    assert!(
                        (xml.1 - chrome.1).abs() <= PPTX_ANCHOR_TOLERANCE_EMU,
                        "slide {}: XML {xml:?} vs Chrome {chrome:?}",
                        index + 1
                    );
                }
                if index < 6 {
                    let doc = roxmltree::Document::parse(&slide).unwrap();
                    assert!(
                        !doc.descendants().any(|n| n.has_tag_name("sp")
                            && n.descendants().any(|n| n.has_tag_name("xfrm"))),
                        "slide {} overrides a shared placeholder frame",
                        index + 1
                    );
                }
            }
            Ok(())
        },
    )
    .unwrap();
}

#[derive(Debug, serde::Deserialize)]
struct ChromeMixedShape {
    kind: String,
    fragment: String,
    text: String,
    frame: [i64; 4],
    anchor: Option<(String, i64, i64)>,
    columns: Vec<i64>,
    rows: Vec<i64>,
    cells: Vec<Option<(String, i64, i64)>>,
    borders: Vec<Vec<ChromeCellBorder>>,
    crop: Option<[i64; 4]>,
    corner: Option<i64>,
}
#[derive(Debug, serde::Deserialize)]
struct ChromeCellBorder {
    width: i64,
    color: String,
}

fn chrome_mixed_shapes(
    client: &mut cdp::CdpClient,
    deadline: Instant,
    measured: &peitho_core::export::measured::measure::ExportMeasurement,
) -> miette::Result<Vec<ChromeMixedShape>> {
    client.evaluate_json(&r#"((measured) => {
        const slide = document.querySelector('section.peitho-slide');
        const origin = slide.getBoundingClientRect();
        const emu = px => Math.round(px * 9525);
        const frame = element => { const r = element.getBoundingClientRect();
            return [emu(r.left-origin.left),emu(r.top-origin.top),emu(r.width),emu(r.height)]; };
        // Read horizontal ink before inserting a probe, as in the shared
        // paragraph-column fixture. An out-of-flow inline probe reads the
        // line-box top, including vertical-align:middle inside a table cell.
        const anchor = element => {
            if (!element.textContent.trim()) return null;
            const range = document.createRange(); range.selectNodeContents(element);
            const rects = Array.from(range.getClientRects()).filter(r => r.width>0 && r.height>0);
            const line = rects.filter(r => r.top === rects[0].top);
            const l = Math.min(...line.map(r=>r.left)), r = Math.max(...line.map(r=>r.right));
            const computed = getComputedStyle(element).textAlign;
            const align = computed === 'start' ? 'left' : computed === 'end' ? 'right' : computed;
            const x = align === 'right' ? r : align === 'center' ? (l+r)/2 : l;
            const probe = document.createElement('span');
            probe.style.cssText = 'all:initial!important;position:absolute!important;display:inline!important;width:0!important;height:0!important;margin:0!important;padding:0!important;border:0!important;visibility:hidden!important';
            element.prepend(probe);
            const y = probe.getBoundingClientRect().top;
            probe.remove();
            return [align,emu(x-origin.left),emu(y-origin.top)];
        };
        const facts = [];
        const api = document[Symbol.for('peitho.export.measure')];
        const slots = Array.from(slide.querySelectorAll('[data-peitho-slot]'));
        const seen = new Set();
        for (const slot of slots) {
            const name = slot.dataset.peithoSlot;
            if (seen.has(name)) continue;
            seen.add(name);
            const inline = slot.dataset.peithoAccepts === 'inline';
            const roots = inline ? [slot] : slots.filter(s=>s.dataset.peithoSlot === name)
                .flatMap(s=>s.matches('[data-peitho-frag]') ? [s] : Array.from(s.querySelectorAll('[data-peitho-frag]')));
            let firstText = true;
            for (const root of roots) {
                const fragment = inline ? `${slot.dataset.peithoSlot}:0` : root.dataset.peithoFrag;
                const fact = {kind:'',fragment,text:root.textContent.trim(),frame:frame(root),anchor:null,columns:[],rows:[],cells:[],borders:[],crop:null,corner:null};
                const decision = measured.pages[0].slots.flatMap(s=>s.fragments).find(f=>f.id===fragment).content;
                if (decision.kind === 'raster') {
                    const captured = JSON.parse(api.isolateRaster({key:slide.dataset.slideKey,step:Number(slide.dataset.peithoStep),fragment}));
                    fact.frame = [emu(captured.clip.x-origin.left),emu(captured.clip.y-origin.top),emu(captured.clip.width),emu(captured.clip.height)];
                    api.restoreRaster();
                    fact.kind = 'pic';
                } else if (root.matches('table')) {
                    fact.kind = 'graphicFrame';
                    const cells = Array.from(root.rows).flatMap(row=>Array.from(row.cells,c=>c.getBoundingClientRect()));
                    const l = Math.min(...cells.map(c=>c.left)), t = Math.min(...cells.map(c=>c.top));
                    const r = Math.max(...cells.map(c=>c.right)), b = Math.max(...cells.map(c=>c.bottom));
                    fact.frame = [emu(l-origin.left),emu(t-origin.top),emu(r-l),emu(b-t)];
                    fact.columns = Array.from(root.rows[0].cells,c=>emu(c.getBoundingClientRect().width));
                    fact.rows = Array.from(root.rows,r=>emu(r.getBoundingClientRect().height));
                    fact.cells = Array.from(root.rows).flatMap(r=>Array.from(r.cells,c=>anchor(c)));
                    fact.borders = Array.from(root.rows).flatMap(row=>Array.from(row.cells,cell=> {
                        const style = getComputedStyle(cell);
                        return ['Left','Top','Right','Bottom'].map(side=>({width:emu(parseFloat(style[`border${side}Width`])),
                            color:style[`border${side}Color`].match(/\d+/g).slice(0,3).map(n=>Number(n).toString(16).padStart(2,'0')).join('').toUpperCase()}));
                    }));
                } else if (slot.dataset.peithoAccepts === 'image') {
                    fact.kind = 'pic';
                    const image = root.matches('img') ? root : root.querySelector('img');
                    const style = getComputedStyle(image), r = image.getBoundingClientRect();
                    const inset = ['Left','Top','Right','Bottom'].map(side=>parseFloat(style[`border${side}Width`])+parseFloat(style[`padding${side}`]));
                    const x = r.left+inset[0], y = r.top+inset[1];
                    const w = r.width-inset[0]-inset[2], h = r.height-inset[1]-inset[3];
                    fact.frame = [emu(x-origin.left),emu(y-origin.top),emu(w),emu(h)];
                    const radius = style.borderTopLeftRadius.endsWith('%')
                        ? parseFloat(style.borderTopLeftRadius)/100*r.width : parseFloat(style.borderTopLeftRadius);
                    fact.corner = Math.round(Math.min(Math.min(w,h)/2,Math.max(0,radius-inset[0]))/Math.min(w,h)*100000);
                    if (style.objectFit === 'cover') {
                        // Fixture: a 400x200 source in a 100x100 content clip at
                        // 25% 75%. Chrome supplies the actual content box/size.
                        const scale = Math.max(w/image.naturalWidth,h/image.naturalHeight);
                        const sourceW = image.naturalWidth*scale, sourceH = image.naturalHeight*scale;
                        const [px,py] = style.objectPosition.split(' ').map(v=>parseFloat(v)/100);
                        fact.crop = [Math.round((sourceW-w)*px/sourceW*100000),
                            Math.round((sourceH-h)*py/sourceH*100000),
                            Math.round((sourceW-w)*(1-px)/sourceW*100000),
                            Math.round((sourceH-h)*(1-py)/sourceH*100000)];
                    }
                } else {
                    fact.kind = firstText ? 'placeholder' : 'textbox'; firstText = false;
                    fact.anchor = anchor(root.matches('pre') ? root.querySelector('code') : root);
                }
                facts.push(fact);
            }
        }
        return facts;
    })(__MEASUREMENT__)"#.replace("__MEASUREMENT__", &serde_json::to_string(measured).into_diagnostic()?), deadline)
}

fn assert_emu_near(actual: i64, expected: i64, context: &str) {
    // Each emitted value is rounded once; adding two coordinates or resolving
    // a centre introduces at most 2 EMU of error (the paragraph-column bound).
    assert!(
        (actual - expected).abs() <= PPTX_ANCHOR_TOLERANCE_EMU,
        "{context}: XML {actual} vs Chrome {expected}"
    );
}

#[test]
#[ignore = "requires real Chrome; verifies native tables, pictures and mixed-slot anchors"]
fn pptx_mixed_slots_preserve_chrome_frames_anchors_and_source_order() {
    use peitho_core::domain::FragmentKind;
    use peitho_core::export::measured::measure::{validate_measurement, ExportMeasurement};
    use std::io::Read;
    let chrome =
        chrome_test_util::test_chrome_path().expect("Chrome is required for the mixed-slot test");
    let artifacts = build_cli_artifacts(&mixed_slots_fixture_path(), BuildTarget::Public).unwrap();
    let workspace = tempfile::tempdir().unwrap();
    write_export_workspace(
        &test_output_root(workspace.path(), &artifacts),
        &artifacts,
        "index.html",
        |imports| core(peitho_core::render_export_measure_document(imports)),
    )
    .unwrap();
    let profile = tempfile::tempdir().unwrap();
    let url = file_url(&workspace.path().join("index.html")).unwrap();
    run_chrome_cdp_with_timeout(
        &chrome,
        KeptWorkspace::for_test(profile.path()),
        CHROME_ONE_SHOT_TIMEOUT,
        CdpExportKind::Pptx,
        |client, deadline| {
            let ratio = artifacts.rendered.settings().aspect_ratio();
            client.set_device_metrics(
                cdp::DeviceMetrics::new(ratio.width(), ratio.height(), 1.0)?,
                deadline,
            )?;
            client.page_enable(deadline)?;
            let mut tracking = client.enable_network_tracking(deadline)?;
            tracking.page_navigate(&url, deadline)?;
            cdp::wait_for_export_measure_ready(&mut tracking, deadline)?;
            let json: String = cdp::measure_export(tracking.wait_for_idle(cdp::export_operation_deadline(CHROME_ONE_SHOT_TIMEOUT))?, cdp::export_operation_deadline(CHROME_ONE_SHOT_TIMEOUT))?;
            let measured: ExportMeasurement = serde_json::from_str(&json).into_diagnostic()?;
            let fitted = measured.pages[0]
                .slots
                .iter()
                .flat_map(|slot| &slot.fragments)
                .find(|fragment| fragment.id == "geometry:2")
                .unwrap();
            assert!(
                matches!(
                    &fitted.content,
                    peitho_core::export::measured::measure::MeasuredContent::Picture {
                        crop: None,
                        corner_radius,
                        ..
                    } if corner_radius.px == 9.0
                ),
                "fractional contain must remain a native rounded picture: {fitted:?}"
            );
            for id in ["spaced:0", "clipped:0", "rounded:0", "conflicting:0"] {
                let fragment = measured.pages[0].slots.iter().flat_map(|s| &s.fragments).find(|f| f.id == id).unwrap();
                assert!(matches!(fragment.content, peitho_core::export::measured::measure::MeasuredContent::Raster { .. }), "{id}: {fragment:?}");
            }
            let circle = measured.pages[0].slots.iter().flat_map(|s| &s.fragments).find(|f| f.id == "circle:0").unwrap();
            assert!(matches!(&circle.content, peitho_core::export::measured::measure::MeasuredContent::Picture { corner_radius, .. } if corner_radius.px == 4.5));
            let facts = chrome_mixed_shapes(client, deadline, &measured)?;
            assert_eq!(
                facts
                    .iter()
                    .map(|f| f.fragment.as_str())
                    .collect::<Vec<_>>(),
                [
                    "title:0",
                    "body:0",
                    "body:1",
                    "body:2",
                    "body:3",
                    "body:4",
                    "code:0",
                    "code:1",
                    "png:0",
                    "svg:0",
                    "columns:0",
                    "columns:1",
                    "geometry:0",
                    "geometry:1",
                    "geometry:2",
                    "spaced:0",
                    "clipped:0",
                    "circle:0",
                    "rounded:0",
                    "conflicting:0",
                    "dashed:0",
                    "row-border:0"
                ]
            );
            assert!(!facts[4].text.is_empty(), "math fixture must have DOM text");
            for id in ["dashed:0", "row-border:0"] {
                let content = &measured.pages[0].slots.iter().flat_map(|s| &s.fragments)
                    .find(|f| f.id == id).unwrap().content;
                assert_eq!(serde_json::to_value(content).unwrap(),
                    serde_json::json!({"kind":"raster", "reason":{"kind":"table","reason":"unsupportedCellBorders"}}), "{id}");
            }
            let table = &facts[2];
            assert!(
                table.rows[1] > table.rows[0],
                "fixture needs a taller neighbour for the middle cell"
            );
            assert!(
                table.cells[2].as_ref().unwrap().2 > table.cells[3].as_ref().unwrap().2,
                "middle alignment was not measured"
            );
            assert!(
                table.cells.last().unwrap().is_none(),
                "fixture needs an empty cell"
            );
            assert_eq!(
                facts[10].anchor.as_ref().unwrap().2,
                facts[11].anchor.as_ref().unwrap().2,
                "column fragments must overlap vertically"
            );
            let plan = peitho_core::export::measured::test_support::capture_plan(
                validate_measurement(&artifacts.rendered, &measured)
                    .map_err(cdp::measurement_error)?,
                1.0,
            )
            .map_err(cdp::measurement_error)?;
            let captured = cdp::execute_export_capture(client, plan, CHROME_ONE_SHOT_TIMEOUT, cdp::BackgroundCaptureMode::ProbeThenCapture)?;
            let output = build_pptx_output(workspace.path(), &artifacts, &captured)?;
            for (id, cause) in [
                ("spaced:0", "its cells do not tile the table box"),
                ("rounded:0", "the table is clipped or transformed by CSS"),
                ("conflicting:0", "adjacent cells draw different borders on one edge"),
                ("dashed:0", "its borders cannot be represented as table cell borders"),
                ("row-border:0", "its borders cannot be represented as table cell borders"),
            ] {
                let table_notes: Vec<_> = output.diagnostics.iter()
                    .filter(|diagnostic| matches!(&diagnostic.location, peitho_core::export::measured::measure::MeasurementLocation::Fragment { fragment, .. } if fragment == id))
                    .map(|diagnostic| peitho::labels::render_pptx_diagnostic(diagnostic, LabelStyle::PLAIN)).collect();
                assert_eq!(table_notes.len(), 1, "{id}: {table_notes:?}");
                assert_eq!(table_notes[0].matches("note:").count(), 1);
                assert!(table_notes[0].ends_with(&format!("table was exported as an image because {cause}")), "{id}: {table_notes:?}");
            }
            pptx_package_support::assert_package_valid(&output.bytes)
                .map_err(|error| miette::miette!("{error}"))?;
            let mut zip = zip::ZipArchive::new(io::Cursor::new(&output.bytes)).into_diagnostic()?;
            let mut read = |name: &str| {
                let mut text = String::new();
                zip.by_name(name)
                    .unwrap()
                    .read_to_string(&mut text)
                    .unwrap();
                text
            };
            let slide = read("ppt/slides/slide1.xml");
            let layout_xml = read("ppt/slideLayouts/slideLayout1.xml");
            let master_xml = read("ppt/slideMasters/slideMaster1.xml");
            let doc = roxmltree::Document::parse(&slide).unwrap();
            let layout_doc = roxmltree::Document::parse(&layout_xml).unwrap();
            let master = roxmltree::Document::parse(&master_xml).unwrap();
            let defaults = master
                .descendants()
                .find(|n| n.has_tag_name("otherStyle"))
                .unwrap()
                .descendants()
                .find(|n| n.has_tag_name("lvl1pPr"))
                .unwrap();
            let tree = doc
                .descendants()
                .find(|n| n.has_tag_name("spTree"))
                .unwrap();
            let shapes: Vec<_> = tree
                .children()
                .filter(|n| {
                    n.has_tag_name("pic")
                        || n.has_tag_name("graphicFrame")
                        || (n.has_tag_name("sp") && n.children().any(|c| c.has_tag_name("txBody")))
                })
                .collect();
            assert_eq!(shapes.len(), facts.len());
            let horizontal = xml_paragraph_anchors(&slide, &layout_xml, &master_xml);
            let expected_horizontal: Vec<_> =
                facts.iter().filter_map(|f| f.anchor.as_ref()).collect();
            assert_eq!(horizontal.len(), expected_horizontal.len());
            for (actual, expected) in horizontal.iter().zip(expected_horizontal) {
                assert_eq!(actual.0, expected.0);
                assert_emu_near(actual.1, expected.1, "text horizontal anchor");
            }
            let source_page = captured.measurement().pages().next().unwrap();
            for (shape, fact) in shapes.iter().zip(&facts) {
                let kind = if shape.has_tag_name("sp") {
                    if shape
                        .descendants()
                        .any(|n| n.attribute("txBox") == Some("1"))
                    {
                        "textbox"
                    } else {
                        "placeholder"
                    }
                } else {
                    shape.tag_name().name()
                };
                assert_eq!(kind, fact.kind, "{} source order", fact.fragment);
                let frame = xml_shape_frame(*shape, &layout_doc);
                if let Some(anchor) = &fact.anchor {
                    let text: String = shape
                        .descendants()
                        .filter(|n| n.has_tag_name("t"))
                        .filter_map(|n| n.text())
                        .collect();
                    assert_eq!(
                        text.trim(),
                        fact.text.trim(),
                        "{} source text",
                        fact.fragment
                    );
                    assert_emu_near(frame[1], anchor.2, &format!("{} first line", fact.fragment));
                } else {
                    for (actual, expected) in frame.iter().zip(fact.frame) {
                        assert_emu_near(*actual, expected, &format!("{} frame", fact.fragment));
                    }
                }
                if fact.fragment == "body:0" {
                    let own_transform = shape.children().find(|n| n.has_tag_name("spPr")).unwrap()
                        .children().find(|n| n.has_tag_name("xfrm")).expect("mixed body placeholder needs its own transform");
                    let first = &measured.pages[0].slots.iter().find(|s| s.name == "body").unwrap().fragments[0];
                    let peitho_core::export::measured::measure::MeasuredContent::Text { paragraphs, text_end_px } = &first.content else { panic!("text") };
                    let height = ((text_end_px - paragraphs[0].space_before_px) * 9525.0).round() as i64;
                    assert_eq!(own_transform.children().find(|n| n.has_tag_name("ext")).unwrap().attribute("cy").unwrap().parse::<i64>().unwrap(), height);
                    assert!(frame[1]+frame[3] <= facts[2].frame[1], "placeholder overlaps its following table");
                }
                if fact.fragment == "spaced:0" {
                    assert_eq!(kind, "pic");
                    assert!(!shape.descendants().any(|n| n.has_tag_name("ph")), "non-tiling table must be a free raster");
                }
                if fact.fragment == "circle:0" {
                    assert!(shape.descendants().any(|n| n.has_tag_name("prstGeom") && n.attribute("prst") == Some("roundRect")));
                    assert!(shape.descendants().any(|n| n.attribute("name") == Some("adj") && n.attribute("fmla") == Some("val 50000")));
                }
                if kind == "graphicFrame" {
                    let columns: Vec<_> = shape
                        .descendants()
                        .filter(|n| n.has_tag_name("gridCol"))
                        .map(|n| n.attribute("w").unwrap().parse::<i64>().unwrap())
                        .collect();
                    let rows: Vec<_> = shape
                        .descendants()
                        .filter(|n| n.has_tag_name("tr"))
                        .collect();
                    assert_eq!(columns.len(), fact.columns.len());
                    assert_eq!(rows.len(), fact.rows.len());
                    assert_eq!(columns.iter().sum::<i64>(), frame[2], "table columns must fill the graphic frame exactly");
                    assert_eq!(rows.iter().map(|row| row.attribute("h").unwrap().parse::<i64>().unwrap()).sum::<i64>(), frame[3], "table rows must fill the graphic frame exactly");
                    for (a, b) in columns.iter().zip(&fact.columns) {
                        assert_emu_near(*a, *b, "table column");
                    }
                    let mut y = frame[1];
                    let mut cell_index = 0;
                    for (row, expected_height) in rows.iter().zip(&fact.rows) {
                        let height = row.attribute("h").unwrap().parse::<i64>().unwrap();
                        assert_emu_near(height, *expected_height, "table row");
                        let mut x = frame[0];
                        for (cell, width) in row
                            .children()
                            .filter(|n| n.has_tag_name("tc"))
                            .zip(&columns)
                        {
                            let pr = cell.children().find(|n| n.has_tag_name("tcPr")).unwrap();
                            assert_eq!(pr.attribute("anchor"), Some("t"));
                            let margin = |name| pr.attribute(name).unwrap().parse::<i64>().unwrap();
                            for (tag, side) in [("lnL", 0), ("lnR", 2), ("lnT", 1), ("lnB", 3)] {
                                let own = &fact.borders[cell_index][side];
                                let columns = fact.columns.len();
                                let adjacent = match side {
                                    0 if cell_index % columns > 0 => Some((cell_index - 1, 2)),
                                    2 if cell_index % columns + 1 < columns => Some((cell_index + 1, 0)),
                                    1 if cell_index >= columns => Some((cell_index - columns, 3)),
                                    3 if cell_index + columns < fact.cells.len() => Some((cell_index + columns, 1)),
                                    _ => None,
                                };
                                // Chrome paints the one-sided header/row rule. Both
                                // facing DrawingML sides must carry that same rule.
                                let expected = if own.width > 0 { own } else {
                                    adjacent.map_or(own, |(cell, side)| &fact.borders[cell][side])
                                };
                                let line = pr.children().find(|n| n.has_tag_name(tag)).unwrap();
                                if expected.width == 0 {
                                    assert!(line.children().any(|n| n.has_tag_name("noFill")));
                                } else {
                                    assert_emu_near(line.attribute("w").unwrap().parse().unwrap(), expected.width,
                                        &format!("cell {cell_index} border side {side}"));
                                    assert_eq!(line.descendants().find(|n| n.has_tag_name("srgbClr")).unwrap().attribute("val"), Some(expected.color.as_str()));
                                }
                            }
                            if let Some(expected) = &fact.cells[cell_index] {
                                let paragraph =
                                    cell.descendants().find(|n| n.has_tag_name("p")).unwrap();
                                let anchor = xml_horizontal_anchor(
                                    paragraph,
                                    defaults,
                                    [
                                        x + margin("marL"),
                                        y + margin("marT"),
                                        width - margin("marL") - margin("marR"),
                                        height,
                                    ],
                                );
                                assert_eq!(anchor.0, expected.0);
                                assert_emu_near(anchor.1, expected.1, "cell horizontal anchor");
                                assert_emu_near(y + margin("marT"), expected.2, "cell first line");
                            } else {
                                assert!(cell
                                    .descendants()
                                    .filter(|n| n.has_tag_name("p"))
                                    .all(|p| !p.children().any(|n| n.is_element())));
                            }
                            cell_index += 1;
                            x += width;
                        }
                        y += height;
                    }
                    assert_eq!(cell_index, fact.cells.len());
                }
                if kind == "pic" {
                    let placeholder = shape
                        .descendants()
                        .any(|n| n.has_tag_name("ph") && n.attribute("type") == Some("pic"));
                    assert_eq!(
                        placeholder,
                        ["png:0", "svg:0", "geometry:0", "clipped:0", "circle:0"].contains(&fact.fragment.as_str())
                    );
                    let source = source_page
                        .slots()
                        .flat_map(|slot| slot.fragments())
                        .find(|fragment| fragment.id() == fact.fragment)
                        .unwrap()
                        .source()
                        .kind();
                    let descr = shape
                        .descendants()
                        .find(|n| n.has_tag_name("cNvPr"))
                        .unwrap()
                        .attribute("descr");
                    match source {
                        FragmentKind::Image { alt, .. } => assert_eq!(
                            descr,
                            Some(alt.as_str()),
                            "{} IR image alt text",
                            fact.fragment
                        ),
                        FragmentKind::Table
                        | FragmentKind::Math { .. }
                        | FragmentKind::EmbedCard { .. }
                        | FragmentKind::GenericEmbedCard { .. } => assert_eq!(
                            descr,
                            Some(""),
                            "{} raster has no IR alt text",
                            fact.fragment
                        ),
                        other => panic!("{} unexpected picture source: {other:?}", fact.fragment),
                    }
                }
                if let Some(corner) = fact.corner {
                    let geometry = shape
                        .descendants()
                        .find(|n| n.has_tag_name("prstGeom"))
                        .unwrap();
                    assert_eq!(
                        geometry.attribute("prst"),
                        Some(if corner == 0 { "rect" } else { "roundRect" })
                    );
                    if corner > 0 {
                        let adj = geometry
                            .descendants()
                            .find(|n| n.attribute("name") == Some("adj"))
                            .unwrap()
                            .attribute("fmla")
                            .unwrap()
                            .strip_prefix("val ")
                            .unwrap()
                            .parse()
                            .unwrap();
                        assert_emu_near(adj, corner, "picture radius adjustment");
                    }
                    let crop = shape.descendants().find(|n| n.has_tag_name("srcRect"));
                    match fact.crop {
                        Some(expected) => {
                            let crop = crop.expect("cover image requires source crop");
                            for (side, expected) in ["l", "t", "r", "b"].iter().zip(expected) {
                                assert_emu_near(
                                    crop.attribute(*side).unwrap().parse().unwrap(),
                                    expected,
                                    "picture source crop",
                                );
                            }
                            assert_eq!(expected, [12500, 0, 37500, 0], "known fixture source crop");
                        }
                        None => assert!(crop.is_none(), "no source crop on a fitted image"),
                    }
                }
            }
            Ok(())
        },
    )
    .unwrap();
}

#[test]
#[ignore = "requires real Chrome; verifies the tour's collapsed header rule"]
fn pptx_tour_collapsed_header_rule_stays_native_on_both_facing_sides() {
    use peitho_core::export::measured::measure::{
        validate_measurement, ExportMeasurement, MeasuredContent,
    };
    let chrome =
        chrome_test_util::test_chrome_path().expect("Chrome is required for the tour test");
    let deck = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/peitho-tour/deck.md");
    let artifacts = build_cli_artifacts(&deck, BuildTarget::Public).unwrap();
    let workspace = tempfile::tempdir().unwrap();
    write_export_workspace(
        &test_output_root(workspace.path(), &artifacts),
        &artifacts,
        "index.html",
        |imports| core(peitho_core::render_export_measure_document(imports)),
    )
    .unwrap();
    let profile = tempfile::tempdir().unwrap();
    let url = file_url(&workspace.path().join("index.html")).unwrap();
    run_chrome_cdp_with_timeout(
        &chrome,
        KeptWorkspace::for_test(profile.path()),
        CHROME_ONE_SHOT_TIMEOUT,
        CdpExportKind::Pptx,
        |client, deadline| {
            let ratio = artifacts.rendered.settings().aspect_ratio();
            client.set_device_metrics(
                cdp::DeviceMetrics::new(ratio.width(), ratio.height(), 1.0)?,
                deadline,
            )?;
            client.page_enable(deadline)?;
            let mut tracking = client.enable_network_tracking(deadline)?;
            tracking.page_navigate(&url, deadline)?;
            cdp::wait_for_export_measure_ready(&mut tracking, deadline)?;
            let json: String = cdp::measure_export(
                tracking.wait_for_idle(cdp::export_operation_deadline(CHROME_ONE_SHOT_TIMEOUT))?,
                cdp::export_operation_deadline(CHROME_ONE_SHOT_TIMEOUT),
            )?;
            let measured: ExportMeasurement = serde_json::from_str(&json).into_diagnostic()?;
            let index = measured
                .pages
                .iter()
                .position(|p| p.key == "gfm-body")
                .unwrap();
            assert_eq!(index, 6, "the regression covers the tour's actual slide 7");
            let table = measured.pages[index]
                .slots
                .iter()
                .flat_map(|s| &s.fragments)
                .find(|f| f.id == "body:0")
                .unwrap();
            let MeasuredContent::Table { rows, .. } = &table.content else {
                panic!("tour table must stay native: {table:?}")
            };
            let rule = rows[0].cells[0].borders[3]
                .as_ref()
                .expect("header bottom rule");
            assert_eq!(rule.width_px, 2.0);
            assert!(
                rows[1].cells[0].borders[1].is_none(),
                "the next row has no authored top rule"
            );
            let plan = peitho_core::export::measured::test_support::capture_plan(
                validate_measurement(&artifacts.rendered, &measured)
                    .map_err(cdp::measurement_error)?,
                1.0,
            )
            .map_err(cdp::measurement_error)?;
            let captured = cdp::execute_export_capture(
                client,
                plan,
                CHROME_ONE_SHOT_TIMEOUT,
                cdp::BackgroundCaptureMode::ProbeThenCapture,
            )?;
            let output = build_pptx_output(workspace.path(), &artifacts, &captured)?;
            let mut zip = zip::ZipArchive::new(io::Cursor::new(output.bytes)).into_diagnostic()?;
            let mut xml = String::new();
            zip.by_name("ppt/slides/slide7.xml")
                .unwrap()
                .read_to_string(&mut xml)
                .unwrap();
            let doc = roxmltree::Document::parse(&xml).unwrap();
            let cells: Vec<_> = doc
                .descendants()
                .filter(|n| n.has_tag_name("tcPr"))
                .collect();
            assert_eq!(cells.len(), 8);
            for column in 0..2 {
                for (cell, side) in [(column, "lnB"), (column + 2, "lnT")] {
                    let line = cells[cell]
                        .children()
                        .find(|n| n.has_tag_name(side))
                        .unwrap();
                    assert_eq!(line.attribute("w"), Some("19050"));
                    assert_eq!(
                        line.descendants()
                            .find(|n| n.has_tag_name("srgbClr"))
                            .unwrap()
                            .attribute("val"),
                        Some("38BDF8")
                    );
                    assert_eq!(
                        line.descendants()
                            .find(|n| n.has_tag_name("alpha"))
                            .unwrap()
                            .attribute("val")
                            .unwrap()
                            .parse::<u32>()
                            .unwrap(),
                        (rule.color.a * 100_000.0).round() as u32
                    );
                }
            }
            Ok(())
        },
    )
    .unwrap();
}

#[derive(Debug, serde::Deserialize)]
struct ChromeTableGrid {
    key: String,
    step: usize,
    frame: [i64; 4],
    paint: ExportTestClip,
    before_end: i64,
    after_top: i64,
}

#[test]
#[ignore = "requires real Chrome; verifies links, page-number geometry, and IR notes in steps and final modes"]
fn pptx_links_numbers_notes_preserve_chrome_facts_in_both_modes() {
    use peitho_core::export::measured::{
        capture::DiagnosticKind,
        measure::{validate_measurement, ExportMeasurement, MeasurementLocation},
    };
    use std::io::Read;
    const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    let chrome =
        chrome_test_util::test_chrome_path().expect("Chrome is required for links/numbers/notes");
    for final_mode in [false, true] {
        let artifacts = build_cli_artifacts(
            &links_numbers_notes_fixture_path(final_mode),
            BuildTarget::Public,
        )
        .unwrap();
        let workspace = tempfile::tempdir().unwrap();
        write_export_workspace(
            &test_output_root(workspace.path(), &artifacts),
            &artifacts,
            "index.html",
            |imports| {
                let html = core(peitho_core::render_export_measure_document(imports))?;
                assert!(!html.contains("Speaker line one."));
                Ok(html)
            },
        )
        .unwrap();
        let profile = tempfile::tempdir().unwrap();
        let url = file_url(&workspace.path().join("index.html")).unwrap();
        run_chrome_cdp_with_timeout(&chrome,KeptWorkspace::for_test(profile.path()),CHROME_ONE_SHOT_TIMEOUT,CdpExportKind::Pptx,|client,deadline| {
            let ratio = artifacts.rendered.settings().aspect_ratio();
            client.set_device_metrics(cdp::DeviceMetrics::new(ratio.width(),ratio.height(),1.0)?,deadline)?;
            client.page_enable(deadline)?;
            let mut tracking = client.enable_network_tracking(deadline)?;
            tracking.page_navigate(&url,deadline)?;
            cdp::wait_for_export_measure_ready(&mut tracking, deadline)?;
            let json: String = cdp::measure_export(tracking.wait_for_idle(cdp::export_operation_deadline(CHROME_ONE_SHOT_TIMEOUT))?, cdp::export_operation_deadline(CHROME_ONE_SHOT_TIMEOUT))?;
            let measured: ExportMeasurement = serde_json::from_str(&json).into_diagnostic()?;
            // Independent DOM facts: native geometry comes from the cell union,
            // while the whole table paint (including the half-border outside it)
            // must disappear from the background PNG.
            let table_facts: Vec<ChromeTableGrid> = client.evaluate_json(r#"Array.from(document.querySelectorAll('section.peitho-slide[data-slide-key="links"]')).map(slide => {
                const table = slide.querySelector('table[data-peitho-frag="body:2"]');
                const origin = slide.getBoundingClientRect(), box = table.getBoundingClientRect();
                const cells = Array.from(table.rows).flatMap(row=>Array.from(row.cells,c=>c.getBoundingClientRect()));
                const l = Math.min(...cells.map(c=>c.left)), t = Math.min(...cells.map(c=>c.top));
                const r = Math.max(...cells.map(c=>c.right)), b = Math.max(...cells.map(c=>c.bottom));
                return {key:slide.dataset.slideKey,step:Number(slide.dataset.peithoStep),
                    frame:[l-origin.left,t-origin.top,r-l,b-t].map(px=>Math.round(px*9525)),
                    paint:{x:box.left-origin.left,y:box.top-origin.top,width:box.width,height:box.height},
                    before_end:Math.round((table.previousElementSibling.getBoundingClientRect().bottom-origin.top)*9525),
                    after_top:Math.round((table.nextElementSibling.getBoundingClientRect().top-origin.top)*9525)};
            })"#,deadline)?;
            assert_eq!(table_facts.len(),if final_mode {1} else {2});
            for page in measured.pages.iter().filter(|page| page.key == "links") {
                let table = page.slots.iter().flat_map(|slot| &slot.fragments).find(|fragment| fragment.id == "body:2").expect("links table fragment");
                let peitho_core::export::measured::measure::MeasuredContent::Table { rows, .. } = &table.content else {
                    panic!("links table must stay native at step {}: {:?}", page.step, table.content);
                };
                assert!(rows[0].cells.iter().all(|cell| cell.fill.as_ref().is_some_and(|fill| (fill.r,fill.g,fill.b,fill.a)==(238,243,248,1.0))), "filled header must stay native");
                let fact = table_facts.iter().find(|f| f.key==page.key && f.step==page.step).unwrap();
                let rect = table.rect.unwrap();
                for (actual,expected) in [rect.x,rect.y,rect.w,rect.h].map(|px|(px*9525.0).round() as i64).into_iter().zip(fact.frame) {
                    assert_emu_near(actual,expected,"measured table cell grid");
                }
                assert_eq!(rect.x-fact.paint.x,0.5,"collapsed left half-border");
                assert_eq!(rect.y-fact.paint.y,0.5,"collapsed top half-border");
                assert_eq!(fact.paint.width-rect.w,1.0,"collapsed horizontal half-borders");
                assert_eq!(fact.paint.height-rect.h,1.0,"collapsed vertical half-borders");
            }
            // Independent pseudo-style facts before capture hides the numbers.
            let facts: Vec<(String,usize,Option<[i64;4]>)> = client.evaluate_json(r#"Array.from(document.querySelectorAll('section.peitho-slide')).map(slide => {
                const key = slide.dataset.slideKey;
                const step = Number(slide.dataset.peithoStep);
                if (!slide.hasAttribute('data-peitho-page-number')) return [key,step,null];
                const s = getComputedStyle(slide,'::after');
                const root = getComputedStyle(slide);
                const px = value => parseFloat(value);
                const l = px(s.paddingLeft) + px(s.borderLeftWidth);
                const r = px(s.paddingRight) + px(s.borderRightWidth);
                const t = px(s.paddingTop) + px(s.borderTopWidth);
                const b = px(s.paddingBottom) + px(s.borderBottomWidth);
                return [key,step,[px(root.borderLeftWidth)+px(s.left)+px(s.marginLeft)+l,
                    px(root.borderTopWidth)+px(s.top)+px(s.marginTop)+t,
                    px(s.width)-l-r,px(s.height)-t-b].map(value=>Math.round(value*9525))];
            })"#,deadline)?;
            assert_eq!(measured.pages.len(),if final_mode {3} else {4});
            assert_eq!(facts.len(),measured.pages.len());
            for (page,(key,step,fact)) in measured.pages.iter().zip(&facts) {
                assert_eq!((&page.key,page.step),(key,*step));
                assert_eq!(page.page_number.is_some(),fact.is_some());
                if let (Some(number),Some(fact)) = (&page.page_number,fact) {
                    let logical = if key == "links" { "1" } else { "3" };
                    assert_eq!(number.text.prefix, format!("Day {logical} · "));
                    assert_eq!(number.text.number, logical);
                    assert_eq!(number.text.suffix, "");
                    let rect = number.rect;
                    for (actual,expected) in [rect.x,rect.y,rect.w,rect.h].map(|px|(px*9525.0).round() as i64).into_iter().zip(fact) {
                        assert!((actual-expected).abs()<=PPTX_ANCHOR_TOLERANCE_EMU,"{key} step {step}: measured {actual}, Chrome {expected}");
                    }
                }
            }
            let plan = peitho_core::export::measured::test_support::capture_plan(validate_measurement(&artifacts.rendered,&measured).map_err(cdp::measurement_error)?,1.0).map_err(cdp::measurement_error)?;
            let captured = cdp::execute_export_capture(client, plan, CHROME_ONE_SHOT_TIMEOUT, cdp::BackgroundCaptureMode::ProbeThenCapture)?;
            for fact in &table_facts {
                let (_,background) = captured.images().backgrounds().iter().find(|(id,_)| id.key==fact.key && id.step==fact.step).unwrap();
                let pixels = ExportTestPixels::decode(background.png.bytes())?;
                let scale = f64::from(pixels.width)/measured.canvas.w;
                // One extra pixel includes antialiasing beyond every outer edge.
                // This checks every cell border and the header fill, not just ink
                // inside the smaller native frame.
                for y in (fact.paint.y*scale).floor() as u32-1..((fact.paint.y+fact.paint.height)*scale).ceil() as u32+1 {
                    for x in (fact.paint.x*scale).floor() as u32-1..((fact.paint.x+fact.paint.width)*scale).ceil() as u32+1 {
                        assert_eq!(pixels.pixel(x,y),[255,255,255,255],"table paint remains in background: {} step {} at {x},{y}",fact.key,fact.step);
                    }
                }
            }
            let plain: Vec<_> = captured.diagnostics().iter().filter(|d|matches!(d.kind,DiagnosticKind::PlainTextLink{..})).collect();
            assert_eq!(plain.len(),7,"{plain:?}");
            for expected in ["../table", "#table"] {
                assert!(plain.iter().any(|diagnostic| {
                    matches!(&diagnostic.location, MeasurementLocation::Fragment { key, slot, fragment, .. } if key == "links" && slot == "body" && fragment == "body:2")
                        && matches!(&diagnostic.kind, DiagnosticKind::PlainTextLink { href, .. } if href == expected)
                }), "missing table link diagnostic for {expected}: {plain:?}");
            }
            for (i,diagnostic) in plain.iter().enumerate() {
                let DiagnosticKind::PlainTextLink{href,reason} = &diagnostic.kind else {panic!("plain link")};
                let MeasurementLocation::Fragment{key,slot,fragment,..} = &diagnostic.location else {panic!("fragment location")};
                assert_eq!(key,"links");
                assert!(plain.iter().skip(i+1).all(|other| {
                    let same_fragment = matches!(&other.location,MeasurementLocation::Fragment{key:k,slot:s,fragment:f,..} if k==key && s==slot && f==fragment);
                    !same_fragment || other.kind != (DiagnosticKind::PlainTextLink{href:href.clone(),reason:*reason})
                }));
                assert!(peitho::labels::render_pptx_diagnostic(diagnostic,LabelStyle::PLAIN).contains("note:"));
            }
            let output = build_pptx_output(workspace.path(), &artifacts, &captured)?;
            pptx_package_support::assert_package_valid(&output.bytes).map_err(|e|miette::miette!("{e}"))?;
            let mut zip = zip::ZipArchive::new(io::Cursor::new(&output.bytes)).into_diagnostic()?;
            let mut read = |name: &str| {
                let mut text = String::new();
                zip.by_name(name).unwrap().read_to_string(&mut text).unwrap();
                text
            };
            let layout = read("ppt/slideLayouts/slideLayout1.xml");
            let layout = roxmltree::Document::parse(&layout).unwrap();
            let mut note_index = 0;
            for (i,(page,(_,_,fact))) in measured.pages.iter().zip(&facts).enumerate() {
                let physical = i+1;
                let slide = read(&format!("ppt/slides/slide{physical}.xml"));
                let doc = roxmltree::Document::parse(&slide).unwrap();
                let number = doc.descendants().find(|n|n.has_tag_name("sp") && n.descendants().any(|n|n.has_tag_name("ph") && n.attribute("type")==Some("sldNum")));
                assert_eq!(number.is_some(),page.key!="hidden");
                if let Some(number) = number {
                    assert_eq!(number.descendants().any(|n|n.has_tag_name("fld")),final_mode);
                    let text: String = number.descendants().filter(|n|n.has_tag_name("t")).filter_map(|n|n.text()).collect();
                    let logical = if page.key=="links" {"1"} else {"3"};
                    assert_eq!(text,format!("Day {logical} · {logical}"));
                    if final_mode {
                        let field = number.descendants().find(|n|n.has_tag_name("fld")).unwrap();
                        assert_eq!(field.descendants().find(|n|n.has_tag_name("t")).unwrap().text(),Some(logical));
                        let children: Vec<_> = field.parent().unwrap().children().filter(|n|n.has_tag_name("r") || n.has_tag_name("fld")).collect();
                        assert!(children[0].has_tag_name("r"));
                        assert_eq!(children[0].descendants().find(|n|n.has_tag_name("t")).unwrap().text(),Some(format!("Day {logical} · ").as_str()));
                        assert_eq!(children[1],field);
                    }
                    for (actual,expected) in xml_shape_frame(number,&layout).into_iter().zip(fact.unwrap()) {
                        assert!((actual-expected).abs()<=PPTX_ANCHOR_TOLERANCE_EMU,"{page:?}: emitted {actual}, Chrome {expected}");
                    }
                }
                let relationships = read(&format!("ppt/slides/_rels/slide{physical}.xml.rels"));
                let rels = roxmltree::Document::parse(&relationships).unwrap();
                if page.key=="links" {
                    let targets: Vec<_> = rels.descendants().filter(|n|n.attribute("Type")==Some(&format!("{R}/hyperlink"))).map(|n| {assert_eq!(n.attribute("TargetMode"),Some("External")); n.attribute("Target").unwrap()}).collect();
                    for expected in ["https://example.com/body","mailto:speaker@example.com","https://example.com/cell","mailto:cell@example.com","tel:+1234",
                        "https://example.com/a%5B1%5D?q=%5Bx%5D","https://example.com/%25zz","https://example.com/#a%23b"] { assert!(targets.contains(&expected),"missing {expected}"); }
                    assert!(targets.iter().all(|t|t.starts_with("https:") || t.starts_with("mailto:") || t.starts_with("tel:")));
                    let links: Vec<_> = doc.descendants().filter(|n|n.has_tag_name("hlinkClick")).collect();
                    assert!(links.len()>=8);
                    for link in links {
                        assert!(link.attribute((R,"id")).is_some_and(|id|!id.is_empty()));
                        assert!(link.descendants().any(|n|n.has_tag_name(("http://schemas.microsoft.com/office/drawing/2018/hyperlinkcolor","hlinkClr")) && n.attribute("val")==Some("tx")));
                    }
                    let table = doc.descendants().find(|n|n.has_tag_name("tbl")).unwrap();
                    assert_eq!(table.descendants().filter(|n|n.has_tag_name("hlinkClick")).count(),2);
                    let graphic = table.ancestors().find(|n|n.has_tag_name("graphicFrame")).unwrap();
                    let frame = xml_shape_frame(graphic,&layout);
                    let fact = table_facts.iter().find(|f|f.key==page.key && f.step==page.step).unwrap();
                    for (actual,expected) in frame.into_iter().zip(fact.frame) {
                        assert_emu_near(actual,expected,"emitted table cell grid");
                    }
                    let sum = |tag: &str,attr: &str| table.descendants().filter(|n|n.has_tag_name(tag))
                        .map(|n|n.attribute(attr).unwrap().parse::<i64>().unwrap()).sum::<i64>();
                    assert_eq!(sum("gridCol","w"),frame[2],"grid columns must fill the frame");
                    assert_eq!(sum("tr","h"),frame[3],"grid rows must fill the frame");
                    let before = graphic.prev_siblings().find(|n|n.has_tag_name("sp")).unwrap();
                    let after = graphic.next_siblings().find(|n|n.has_tag_name("sp")).unwrap();
                    let before = xml_shape_frame(before,&layout);
                    let after = xml_shape_frame(after,&layout);
                    assert_emu_near(frame[1]-before[1]-before[3],fact.frame[1]-fact.before_end,"text end to table grid gap");
                    assert_emu_near(after[1]-frame[1]-frame[3],fact.after_top-fact.frame[1]-fact.frame[3],"table grid to following text gap");
                    // DrawingML centres these outer cell strokes on the grid edge.
                    for cell in table.descendants().filter(|n|n.has_tag_name("tc")) {
                        for tag in ["lnL","lnT","lnR","lnB"] {
                            let line = cell.descendants().find(|n|n.has_tag_name(tag)).unwrap();
                            assert_emu_near(line.attribute("w").unwrap().parse().unwrap(),9525,"cell border width");
                        }
                    }
                    if page.step==1 {
                        let later = doc.descendants().find(|n|n.has_tag_name("sp") && n.descendants().any(|n|n.has_tag_name("t") && n.text()==Some("Later"))).unwrap();
                        assert!(later.descendants().any(|n|n.has_tag_name("hlinkClick")));
                    }
                }
                let notes_rel = rels.descendants().find(|n|n.attribute("Type")==Some(&format!("{R}/notesSlide")));
                if page.key=="closing" {assert!(notes_rel.is_none()); continue;}
                note_index+=1;
                assert_eq!(notes_rel.unwrap().attribute("Target"),Some(format!("../notesSlides/notesSlide{note_index}.xml").as_str()));
                let notes = read(&format!("ppt/notesSlides/notesSlide{note_index}.xml"));
                let notes_doc = roxmltree::Document::parse(&notes).unwrap();
                let paragraphs: Vec<_> = notes_doc.descendants().filter(|n|n.has_tag_name("p")).map(|p|p.descendants().filter(|n|n.has_tag_name("t")).filter_map(|n|n.text()).collect::<String>()).collect();
                assert_eq!(paragraphs,if page.key=="links" {vec!["Speaker line one.","","Speaker line three."]} else {vec!["Hidden notes."]});
                let notes_rels = read(&format!("ppt/notesSlides/_rels/notesSlide{note_index}.xml.rels"));
                assert!(notes_rels.contains("../notesMasters/notesMaster1.xml"));
                assert!(notes_rels.contains(&format!("../slides/slide{physical}.xml")));
            }
            assert_eq!(note_index,if final_mode {2} else {3});
            if let Some(directory) = std::env::var_os("PPTX_ARTIFACT_DIR") {
                fs::create_dir_all(&directory).into_diagnostic()?;
                fs::write(PathBuf::from(directory).join(if final_mode {"chrome-links-numbers-notes-final.pptx"} else {"chrome-links-numbers-notes-steps.pptx"}),&output.bytes).into_diagnostic()?;
            }
            Ok(())
        }).unwrap();
    }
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
        let diagnostic = export_network_diagnostic(cdp::NetworkIdleOutcome::TimedOut {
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
        let diagnostic = export_network_diagnostic(cdp::NetworkIdleOutcome::TimedOut {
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
    assert!(export_network_diagnostic(cdp::NetworkIdleOutcome::Idle).is_none());
}
