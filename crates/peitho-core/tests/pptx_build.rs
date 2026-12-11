#![allow(clippy::result_large_err)]

use m::{fragment_fallback_fixture, inline_slot_raster_fixture};
use peitho_core::export::measured::layout;

use peitho_core::export::measured::test_support::CapturePlanTestExt;
use peitho_core::export::measured::test_support::CaptureResults;
use peitho_core::export::measured::test_support::PlannedCaptureTestExt;

#[path = "support/export_measure.rs"]
mod m;
#[path = "support/pptx_package.rs"]
#[allow(dead_code)]
mod support;

use peitho_core::{
    export::measured::{
        capture::{
            BackgroundCapture, BackgroundPng, CaptureDiagnostic, CaptureExecutionError,
            CaptureExecutor, CapturePlan, DiagnosticKind, FontProbe, FontProbeReport,
            PlannedCapture, PreMeasurementDiagnostic, RasterCapture, RasterPng,
        },
        measure::{validate_measurement, ExportMeasurement, MeasuredContent, MeasurementLocation},
        ImageBytes,
    },
    pptx,
};
use serde_json::json;
use std::io::{Cursor, Read};

fn part(bytes: &[u8], name: &str) -> String {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut xml = String::new();
    zip.by_name(name).unwrap().read_to_string(&mut xml).unwrap();
    xml
}

fn mixed_deck() -> (peitho_core::Deck<peitho_core::Rendered>, ExportMeasurement) {
    let source = format!(
        "---\npublic_reveal: steps\npage_numbers: current_of_total\n---\n<!-- {{\"layout\":\"first\"}} -->\n{}\n::: {{reveal}}\n\nLater.\n\n:::\n\n<!-- Speaker notes. -->\n\n---\n<!-- {{\"layout\":\"second\"}} -->\n# Closing\n\nDone.\n",
        m::MIXED.replace("Before.", "[Before.](../talk.md)")
    );
    let deck = m::render_with_layouts(&source, "", &["first", "second"]);
    let mut first = m::mixed().pages.remove(0);
    if let MeasuredContent::Text { paragraphs, .. } = &mut first.slots[1].fragments[0].content {
        paragraphs[0].runs[0].href = Some("../talk.md".into());
    } else {
        panic!("text fixture");
    }
    if let MeasuredContent::Table { rows, .. } = &mut first.slots[1].fragments[1].content {
        rows[0].cells[0].paragraphs[0].runs[0].href = Some("https://example.com/cell".into());
    } else {
        panic!("table fixture");
    }
    let number = json!({"rect":m::rect(), "text":{"prefix":"", "number":"1", "suffix":" / 2"},
        "style":m::style(), "align":"right", "linePitchPx":23.25,"softWrapped":false});
    first.page_number = Some(serde_json::from_value(number.clone()).unwrap());
    let mut last = first.clone();
    last.step = 1;
    let later = m::measurement(vec![m::page(
        "later",
        0,
        vec![m::fragment("body:5", m::text("Later."))],
        vec![],
    )]);
    let mut later = later.pages[0].slots[1].fragments[0].clone();
    later.rect.as_mut().unwrap().y = 500.0;
    last.slots[1].fragments.push(later);
    let mut closing = m::page(
        "closing",
        0,
        vec![m::fragment("body:0", m::text("Done."))],
        vec![],
    );
    closing["pageNumber"] = number;
    closing["pageNumber"]["text"]["number"] = json!("2");
    let closing = m::measurement(vec![closing]).pages.remove(0);
    (
        deck,
        ExportMeasurement {
            canvas: m::mixed().canvas,
            pages: vec![first, last, closing],
        },
    )
}

fn captured<'a>(
    deck: &'a peitho_core::Deck<peitho_core::Rendered>,
    measured: &'a ExportMeasurement,
    mutate: impl FnOnce(&mut CaptureResults),
) -> Result<PlannedCapture<'a>, peitho_core::export::measured::measure::InvalidMeasurement> {
    let plan = peitho_core::export::measured::test_support::capture_plan(
        validate_measurement(deck, measured)?,
        1.0,
    )?;
    let mut results = m::capture_results(&plan);
    mutate(&mut results);
    plan.complete(results)
}

fn assemble(capture: &PlannedCapture<'_>) -> pptx::PptxOutput {
    pptx::build(&ImageBytes::load(capture, m::read_image_bytes).unwrap()).unwrap()
}

#[test]
fn pptx_readiness_note_reaches_the_output_and_uses_the_builders_deduplication() {
    let (deck, measured) = mixed_deck();
    let diagnostic = PreMeasurementDiagnostic::NetworkIdleTimeout {
        budget: std::time::Duration::from_secs(20),
        in_flight_urls: vec!["https://example.test/pending".into()],
    };
    let output = execute_fixture_with_diagnostics(
        &deck,
        &measured,
        [diagnostic.clone(), diagnostic.clone()],
    );
    let diagnostic = CaptureDiagnostic::from(diagnostic);
    assert_eq!(output.diagnostics.first(), Some(&diagnostic));
    assert_eq!(
        output
            .diagnostics
            .iter()
            .filter(|item| **item == diagnostic)
            .count(),
        1
    );
    assert_eq!(output.bytes, execute_fixture(&deck, &measured).bytes);
}

fn execute_fixture(
    deck: &peitho_core::Deck<peitho_core::Rendered>,
    measured: &ExportMeasurement,
) -> pptx::PptxOutput {
    execute_fixture_with_diagnostics(deck, measured, [])
}

fn execute_fixture_with_diagnostics(
    deck: &peitho_core::Deck<peitho_core::Rendered>,
    measured: &ExportMeasurement,
    diagnostics: impl IntoIterator<Item = PreMeasurementDiagnostic>,
) -> pptx::PptxOutput {
    let plan = peitho_core::export::measured::test_support::capture_plan(
        validate_measurement(deck, measured).unwrap(),
        1.0,
    )
    .unwrap();
    let plan = diagnostics.into_iter().fold(plan, |plan, diagnostic| {
        plan.with_pre_measurement_diagnostic(Some(diagnostic))
    });
    let mut executor = FixtureCapture {
        results: m::capture_results(&plan),
        phases: vec![],
    };
    for (id, report) in &mut executor.results.fonts {
        if id.css_family == "Diagnostic fonts" {
            use peitho_core::export::measured::capture::FontUsage;
            report.fonts = [
                (
                    if id.variant.bold { "Variant" } else { ".Brand" },
                    !id.variant.bold,
                    9,
                ),
                ("Fallback glyphs", false, 1),
            ]
            .into_iter()
            .map(|(family, custom, glyph_count)| FontUsage {
                font: peitho_core::export::measured::font_names::ReportedFont::new(family, custom),
                glyph_count,
            })
            .collect();
        }
    }
    let capture = plan.execute(&mut executor).unwrap();
    assemble(&capture)
}

struct FixtureCapture {
    results: CaptureResults,
    phases: Vec<u8>,
}
impl CaptureExecutor for FixtureCapture {
    type Error = std::io::Error;
    fn probe(&mut self, probe: &FontProbe) -> Result<FontProbeReport, Self::Error> {
        self.phases.push(0);
        self.results
            .fonts
            .remove(&probe.id)
            .ok_or_else(|| std::io::Error::other("missing probe"))
    }
    fn raster(&mut self, raster: &RasterCapture) -> Result<RasterPng, Self::Error> {
        self.phases.push(1);
        self.results
            .rasters
            .remove(&raster.id)
            .ok_or_else(|| std::io::Error::other("missing raster"))
    }
    fn background(&mut self, background: &BackgroundCapture) -> Result<BackgroundPng, Self::Error> {
        self.phases.push(2);
        self.results
            .backgrounds
            .remove(&background.id)
            .ok_or_else(|| std::io::Error::other("missing background"))
    }
}

#[test]
fn pptx_raster_only_slot_with_an_empty_step_exports_only_visible_content() {
    assert_reveal_only_content_exports(
        "- Marked.",
        json!({"kind":"raster","reason":{"kind":"fragment","reason":{"kind":"embeddedElement","tag":"svg"}}}),
    );
}

#[test]
fn pptx_math_only_slot_with_an_empty_step_exports_only_visible_content() {
    assert_reveal_only_content_exports("```math\nx^2\n```", json!({"kind":"raster"}));
}

fn assert_reveal_only_content_exports(body: &str, content: serde_json::Value) {
    let (deck, measured) = m::reveal_only_body(body, content);
    let plan = peitho_core::export::measured::test_support::capture_plan(
        validate_measurement(&deck, &measured).unwrap(),
        1.0,
    )
    .unwrap();
    let rasters: Vec<_> = plan
        .operations()
        .filter_map(|operation| match operation {
            peitho_core::export::measured::capture::CaptureOperation::Raster(raster) => {
                Some(raster)
            }
            _ => None,
        })
        .collect();
    assert_eq!(rasters.len(), 1);
    assert_eq!(rasters[0].id.step, 1);
    assert_eq!(rasters[0].id.fragment, "body:0");
    let capture = captured(&deck, &measured, |results| {
        for background in results.backgrounds.values_mut() {
            background.diagnostics.clear();
        }
    })
    .unwrap();
    let output = assemble(&capture);
    support::assert_package_valid(&output.bytes).unwrap();
    for (slide, pictures) in [(1, 0), (2, 1)] {
        let xml = part(&output.bytes, &format!("ppt/slides/slide{slide}.xml"));
        let doc = roxmltree::Document::parse(&xml).unwrap();
        assert_eq!(
            doc.descendants().filter(|n| n.has_tag_name("pic")).count(),
            pictures
        );
        assert_eq!(
            doc.descendants()
                .filter(|n| n.has_tag_name("txBody"))
                .count(),
            1
        );
        assert!(!xml.contains("name=\"body\""));
    }
    assert!(!part(&output.bytes, "ppt/slideLayouts/slideLayout1.xml").contains("name=\"body\""));
    assert!(!output.diagnostics.iter().any(|d| matches!(&d.kind,
        DiagnosticKind::UnfilledSlot { slot, .. } if slot == "body")));
}

#[test]
fn pptx_text_slot_with_an_empty_step_keeps_existing_bytes() {
    use sha2::{Digest, Sha256};
    // Captured before the empty-slot geometry fix, for both frame decisions.
    for inherits in [false, true] {
        let (deck, mut measured) = m::reveal_only_body("Later.", m::text("Later."));
        if inherits {
            measured.pages[0].slots[1].frame.as_mut().unwrap().y = 52.25;
        }
        let capture = captured(&deck, &measured, |results| {
            for background in results.backgrounds.values_mut() {
                background.diagnostics.clear();
            }
        })
        .unwrap();
        let output = assemble(&capture);
        support::assert_package_valid(&output.bytes).unwrap();
        let hash: String = Sha256::digest(&output.bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        assert_eq!(
            hash,
            "be91df8f3e8c4bc1405f2ae0c2ccbebff5aeb14d849c365971c830b475e3d7ca"
        );
    }
}

#[test]
fn pptx_capture_keys_preserve_each_fragments_pixels_and_clip_across_pages_and_steps() {
    use peitho_core::export::measured::{
        capture::{ExportCaptureClip, ExportPageIdentity, ExportRasterIdentity},
        design,
        layout::ContentOverrides,
        measure::Rect,
        test_support,
    };
    use std::collections::BTreeMap;

    // Deck order deliberately differs from the identity maps' lexical order.
    let deck = m::render(
        "---\npublic_reveal: steps\n---\n# Zebra\n\n```math\na^2\n```\n\n```math\nb^2\n```\n\n::: {reveal}\n\nLater.\n\n:::\n\n---\n# Alpha\n\n```math\nc^2\n```\n",
    );
    let body = vec![
        m::fragment("body:0", json!({"kind":"raster"})),
        m::fragment("body:1", json!({"kind":"raster"})),
    ];
    let mut step_body = body.clone();
    step_body.push(m::fragment("body:2", m::text("Later.")));
    let measured = m::measurement(vec![
        m::page("zebra", 0, body, vec![]),
        m::page("zebra", 1, step_body, vec![]),
        m::page(
            "alpha",
            0,
            vec![m::fragment("body:0", json!({"kind":"raster"}))],
            vec![],
        ),
    ]);
    let clip = |[x, y, width, height]: [f64; 4]| ExportCaptureClip {
        x,
        y,
        width,
        height,
    };
    let rasters: BTreeMap<_, _> = [
        (
            "zebra",
            0,
            "body:0",
            [31.0, 120.0, 11.0, 7.0],
            [255, 0, 0, 255],
        ),
        (
            "zebra",
            0,
            "body:1",
            [47.0, 150.0, 13.0, 9.0],
            [0, 255, 0, 255],
        ),
        (
            "zebra",
            1,
            "body:0",
            [53.0, 1030.0, 17.0, 11.0],
            [0, 0, 255, 255],
        ),
        (
            "zebra",
            1,
            "body:1",
            [79.0, 1070.0, 19.0, 13.0],
            [255, 255, 0, 255],
        ),
        (
            "alpha",
            0,
            "body:0",
            [97.0, 2050.0, 23.0, 17.0],
            [255, 0, 255, 255],
        ),
    ]
    .into_iter()
    .map(|(key, step, fragment, geometry, color)| {
        let clip = clip(geometry);
        (
            ExportRasterIdentity {
                key: key.into(),
                step,
                fragment: fragment.into(),
            },
            (
                clip,
                m::capture_png_color(clip.width as u32, clip.height as u32, true, color),
            ),
        )
    })
    .collect();
    let backgrounds: BTreeMap<_, _> = [
        ("zebra", 0, [20.0, 100.0, 1280.0, 720.0], [10, 20, 30, 255]),
        ("zebra", 1, [40.0, 1000.0, 1280.0, 720.0], [40, 50, 60, 255]),
        ("alpha", 0, [60.0, 2000.0, 1280.0, 720.0], [70, 80, 90, 255]),
    ]
    .into_iter()
    .map(|(key, step, geometry, color)| {
        (
            ExportPageIdentity {
                key: key.into(),
                step,
            },
            BackgroundPng {
                clip: clip(geometry),
                png: m::capture_png_color(1280, 720, false, color),
                diagnostics: vec![],
            },
        )
    })
    .collect();
    let plan = peitho_core::export::measured::test_support::capture_plan(
        validate_measurement(&deck, &measured).unwrap(),
        1.0,
    )
    .unwrap();
    let mut executor = FixtureCapture {
        results: m::capture_results_with(
            &plan,
            |raster| {
                let (clip, png) = &rasters[&raster.id];
                m::raster_png(&raster.id, *clip, png.clone())
            },
            |background| backgrounds[&background.id].clone(),
        ),
        phases: vec![],
    };
    let capture = plan.execute(&mut executor).unwrap();
    let (derived, _) = test_support::derive(&capture).unwrap();
    let layout = derived.design().layouts().next().unwrap();
    let mut remaining = rasters.clone();
    for page in derived.pages() {
        let background = &backgrounds[page.page()];
        assert_eq!(
            page.background()
                .or_else(|| layout.background_png())
                .unwrap()
                .as_slice(),
            background.png.bytes(),
            "{:?} background",
            page.page(),
        );
        for fragment in page
            .slots()
            .iter()
            .flat_map(|slot| slot.content_fragments())
        {
            let ContentOverrides::Raster {
                id, png, placement, ..
            } = fragment.content()
            else {
                panic!("unexpected content: {fragment:?}");
            };
            assert_eq!(id.page(), *page.page());
            assert_eq!(id.fragment, fragment.id());
            let expected = remaining
                .remove(id)
                .expect("each raster identity occurs once");
            let (expected_clip, expected_png) = expected;
            assert_eq!(png.as_slice(), expected_png.bytes(), "{id:?} pixels");
            assert_eq!(
                capture.images().rasters()[id].clip(),
                expected_clip,
                "{id:?} clip"
            );
            assert_eq!(
                *placement,
                design::Rect::from_px(Rect {
                    x: expected_clip.x - background.clip.x,
                    y: expected_clip.y - background.clip.y,
                    w: expected_clip.width,
                    h: expected_clip.height,
                })
                .unwrap(),
                "{id:?} placement",
            );
        }
    }
    assert!(
        remaining.is_empty(),
        "missing derived rasters: {remaining:?}"
    );
    assert!(executor.results.rasters.is_empty());
    assert!(executor.results.backgrounds.is_empty());
    support::assert_package_valid(&assemble(&capture).bytes).unwrap();
}

#[test]
fn pptx_public_pipeline_owns_capture_order_and_locates_executor_failures() {
    let (deck, measured) = mixed_deck();
    let plan = peitho_core::export::measured::test_support::capture_plan(
        validate_measurement(&deck, &measured).unwrap(),
        1.0,
    )
    .unwrap();
    let mut executor = FixtureCapture {
        results: m::capture_results(&plan),
        phases: vec![],
    };
    let captured = plan.execute(&mut executor).unwrap();
    assert!(executor.phases.windows(2).all(|pair| pair[0] <= pair[1]));
    assert_eq!(executor.phases.iter().filter(|&&p| p == 1).count(), 6);
    assert_eq!(executor.phases.iter().filter(|&&p| p == 2).count(), 3);
    let output = assemble(&captured);
    support::assert_package_valid(&output.bytes).unwrap();

    let plan = peitho_core::export::measured::test_support::capture_plan(
        validate_measurement(&deck, &measured).unwrap(),
        1.0,
    )
    .unwrap();
    let mut executor = FixtureCapture {
        results: m::capture_results(&plan),
        phases: vec![],
    };
    executor.results.rasters.clear();
    let error = plan.execute(&mut executor).unwrap_err();
    assert!(
        matches!(error, CaptureExecutionError::Capture {location:MeasurementLocation::Fragment {key,step:0,slot,fragment,line:Some(_)},source} if key=="mixed" && slot=="body" && fragment=="body:3" && source.to_string()=="missing raster")
    );
    assert!(!executor.phases.contains(&2));
}

#[test]
fn pptx_build_is_total_and_repeatable() {
    let (deck, measured) = mixed_deck();
    let capture = captured(&deck, &measured, |_| {}).unwrap();
    let one = assemble(&capture);
    let two = assemble(&capture);
    assert_eq!(one.bytes, two.bytes);
    assert_eq!(one.diagnostics, two.diagnostics);
    support::assert_package_valid(&one.bytes).unwrap();
    let presentation = part(&one.bytes, "ppt/presentation.xml");
    let presentation = roxmltree::Document::parse(&presentation).unwrap();
    assert_eq!(
        presentation
            .descendants()
            .filter(|n| n.has_tag_name("sldId"))
            .count(),
        3
    );
    for slide in 1..=2 {
        let xml = part(&one.bytes, &format!("ppt/slides/slide{slide}.xml"));
        let doc = roxmltree::Document::parse(&xml).unwrap();
        assert_eq!(
            doc.descendants().filter(|n| n.has_tag_name("pic")).count(),
            7
        );
        assert_eq!(
            doc.descendants().filter(|n| n.has_tag_name("tbl")).count(),
            1
        );
        assert!(!doc.descendants().any(|n| n.has_tag_name("fld")));
        for text in [
            "Before.",
            "Between.",
            "After.",
            "first code",
            "second code",
            "Head",
            "Other",
            "Cell",
            "1 / 2",
        ] {
            assert_eq!(
                doc.descendants()
                    .filter(|n| n.has_tag_name("t") && n.text() == Some(text))
                    .count(),
                1,
                "slide {slide}: {text}"
            );
        }
        assert_eq!(
            doc.descendants()
                .filter(|n| n.has_tag_name("t") && n.text() == Some("Later."))
                .count(),
            usize::from(slide == 2)
        );
    }
    assert_eq!(
        part(&one.bytes, "ppt/notesSlides/notesSlide1.xml"),
        part(&one.bytes, "ppt/notesSlides/notesSlide2.xml")
    );
    // Planning, derivation and emission share one ordered output stream.
    assert!(one.diagnostics.starts_with(capture.diagnostics()));
    assert!(one
        .diagnostics
        .iter()
        .any(|d| matches!(d.kind, DiagnosticKind::UnfilledSlot { .. })));
    for diagnostic in &one.diagnostics {
        if let DiagnosticKind::UnfilledSlot { layout, slot } = &diagnostic.kind {
            assert_eq!(diagnostic.location, MeasurementLocation::Deck);
            assert_eq!(layout, "second");
            assert!(["code", "image"].contains(&slot.as_str()));
        }
    }
}

fn emission_diagnostics_fixture() -> (peitho_core::Deck<peitho_core::Rendered>, ExportMeasurement) {
    let nested = (0..10)
        .map(|level| format!("{}- Deep\n", "    ".repeat(level)))
        .collect::<String>();
    let bad = "\u{b}\u{c}\u{fffe}";
    let source = format!("---\npublic_reveal: steps\n---\n# Diagnostics\n\n1. A\n2. B\n\n1) C\n\n{nested}\nBody.\n\n```\nCode\n```\n\n::: {{reveal}}\n\nLater.\n\n:::\n\n<!-- Notes{bad} -->\n");
    let body = vec![
        m::fragment(
            "body:0",
            json!({"kind":"text", "paragraphs":[m::item("A",0,true,Some(1)), m::item("B",0,true,None)]}),
        ),
        m::fragment(
            "body:1",
            json!({"kind":"text", "paragraphs":[m::item("C",0,true,Some(1))]}),
        ),
        m::fragment(
            "body:2",
            json!({"kind":"text", "paragraphs":(0..10).map(|l| m::item("Deep",l,false,None)).collect::<Vec<_>>()}),
        ),
        m::fragment("body:3", m::text(&format!("Body{bad}."))),
    ];
    let code = vec![m::fragment("code:0", m::text(&format!("Code{bad}")))];
    let mut pages = Vec::new();
    for step in 0..=1 {
        let mut body = body.clone();
        if step == 1 {
            body.push(m::fragment("body:4", m::text("Later.")));
        }
        let mut page = m::page("diagnostics", step, body, code.clone());
        page["slots"][1]["frame"]["h"] = json!(670);
        pages.push(page);
    }
    let deck = m::render(&source);
    let measured = m::measurement(pages);
    (deck, measured)
}

#[test]
fn pptx_build_reports_every_emission_kind_once_with_logical_locations() {
    let bad = "\u{b}\u{c}\u{fffe}";
    let (deck, measured) = emission_diagnostics_fixture();
    let output = execute_fixture(&deck, &measured);

    support::assert_package_valid(&output.bytes).unwrap();
    let emitted: Vec<_> = output
        .diagnostics
        .iter()
        .filter(|d| {
            matches!(
                d.kind,
                DiagnosticKind::AdjacentOrderedLists
                    | DiagnosticKind::ListLevelClamped { .. }
                    | DiagnosticKind::ForbiddenXmlCharacters { .. }
            )
        })
        .collect();
    assert_eq!(emitted.len(), 5, "{emitted:?}");
    assert_eq!(
        emitted[0],
        &CaptureDiagnostic {
            location: MeasurementLocation::Slot {
                key: "diagnostics".into(),
                step: 0,
                slot: "body".into()
            },
            kind: DiagnosticKind::AdjacentOrderedLists
        }
    );
    assert!(
        matches!(&emitted[1], CaptureDiagnostic {location:MeasurementLocation::Fragment {key,step:0,slot,fragment,line:Some(_)},kind:DiagnosticKind::ListLevelClamped {..}} if key=="diagnostics" && slot=="body" && fragment=="body:2")
    );
    for (diagnostic, identity) in emitted[2..].iter().zip(["body:3", "code:0", "notes"]) {
        assert_eq!(
            diagnostic.kind,
            DiagnosticKind::ForbiddenXmlCharacters {
                characters: bad.chars().collect()
            }
        );
        match &diagnostic.location {
            MeasurementLocation::Fragment {
                key,
                step: 0,
                slot,
                fragment,
                line: Some(_),
            } => {
                assert_eq!(key, "diagnostics");
                assert_eq!(fragment, identity);
                assert_eq!(slot, identity.split_once(':').unwrap().0);
            }
            MeasurementLocation::NotesBody { key, step: 0 } => {
                assert_eq!(key, "diagnostics");
                assert_eq!(identity, "notes");
            }
            other => panic!("unexpected emission location {other:?}"),
        }
    }
}

#[test]
fn inline_slot_raster_has_one_capture_one_picture_and_one_slot_note() {
    let (deck, measured) = inline_slot_raster_fixture();
    let plan = peitho_core::export::measured::test_support::capture_plan(
        validate_measurement(&deck, &measured).unwrap(),
        1.0,
    )
    .unwrap();
    assert_eq!(
        plan.operations()
            .filter(|op| matches!(
                op,
                peitho_core::export::measured::capture::CaptureOperation::Raster(_)
            ))
            .count(),
        1
    );
    let mut results = m::capture_results(&plan);
    for background in results.backgrounds.values_mut() {
        background.diagnostics.clear();
    }
    let completed = plan.complete(results).unwrap();
    let output = assemble(&completed);
    let slide = part(&output.bytes, "ppt/slides/slide1.xml");
    let doc = roxmltree::Document::parse(&slide).unwrap();
    assert_eq!(
        doc.descendants().filter(|n| n.has_tag_name("pic")).count(),
        1
    );
    assert!(!doc.descendants().any(|n| n.has_tag_name("txBody")));
    let description = doc
        .descendants()
        .find(|n| n.has_tag_name("cNvPr") && n.attribute("descr").is_some())
        .unwrap();
    assert_eq!(description.attribute("descr"), Some("First\nSecond"));
    assert_eq!(
        output
            .diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.severity()
                == peitho_core::export::measured::capture::DiagnosticSeverity::Note)
            .count(),
        1,
        "{:?}",
        output.diagnostics
    );
    assert!(!part(&output.bytes, "ppt/slideLayouts/slideLayout1.xml").contains("name=\"title\""));
}

#[test]
fn table_rasters_keep_main_empty_alt_unless_they_have_a_fragment_reason() {
    use peitho_core::export::measured::measure::{
        FragmentRasterReason, RasterReason, TableRasterReason,
    };
    let deck = m::render(m::RICH);
    for (reason, expected) in [
        (
            Some(RasterReason::Table(TableRasterReason::NonTilingCells)),
            "",
        ),
        (
            Some(RasterReason::Fragment(FragmentRasterReason::RightToLeft)),
            "Head Other\nCell ",
        ),
    ] {
        let mut measured = m::rich();
        measured.pages[0].slots[1].fragments[2].content = MeasuredContent::Raster { reason };
        let output = execute_fixture(&deck, &measured);
        let slide = part(&output.bytes, "ppt/slides/slide1.xml");
        let doc = roxmltree::Document::parse(&slide).unwrap();
        let picture = doc.descendants().find(|n| n.has_tag_name("pic")).unwrap();
        let alt = picture
            .descendants()
            .find(|n| n.has_tag_name("cNvPr"))
            .unwrap()
            .attribute("descr")
            .unwrap();
        assert_eq!(alt, expected);
    }
}

#[test]
fn pptx_build_fixture_matrix_covers_every_diagnostic_kind() {
    // One exhaustive list supplies both the classifier and expected coverage.
    // Adding an enum variant requires a list entry, which then requires a fixture.
    macro_rules! diagnostic_kinds {
        ($($pattern:pat => $name:literal),* $(,)?) => {
            const ALL_KINDS: &[&str] = &[$($name),*];
            fn kind_name(kind: &DiagnosticKind) -> &'static str {
                match kind { $($pattern => $name),* }
            }
        };
    }
    diagnostic_kinds! {
        DiagnosticKind::UnconfirmedWebfontFamily { .. } => "UnconfirmedWebfontFamily",
        DiagnosticKind::NetworkIdleTimeout { .. } => "NetworkIdleTimeout",
        DiagnosticKind::AdjacentOrderedLists => "AdjacentOrderedLists",
        DiagnosticKind::ListLevelClamped { .. } => "ListLevelClamped",
        DiagnosticKind::ForbiddenXmlCharacters { .. } => "ForbiddenXmlCharacters",
        DiagnosticKind::UnfilledSlot { .. } => "UnfilledSlot",
        DiagnosticKind::RasterizedFragment { .. } => "RasterizedFragment",
        DiagnosticKind::RasterizedSlot { .. } => "RasterizedSlot",
        DiagnosticKind::HiddenFragment => "HiddenFragment",
        DiagnosticKind::RasterizedTable { .. } => "RasterizedTable",
        DiagnosticKind::Decoration { .. } => "Decoration",
        DiagnosticKind::PlainTextLink { .. } => "PlainTextLink",
        DiagnosticKind::FontFallback { .. } => "FontFallback",
        DiagnosticKind::FontVariant { .. } => "FontVariant",
        DiagnosticKind::CustomFont { .. } => "CustomFont",
        DiagnosticKind::PrivateSystemFont { .. } => "PrivateSystemFont",
        DiagnosticKind::MissingPageNumber { .. } => "MissingPageNumber",
    }
    let mut raster_table = m::rich();
    raster_table.pages[0].slots[1].fragments[2].content = MeasuredContent::Raster {
        reason: Some(peitho_core::export::measured::measure::RasterReason::Table(
            peitho_core::export::measured::measure::TableRasterReason::NonTilingCells,
        )),
    };
    raster_table.pages[0].page_number = None;
    let mut paragraph = m::paragraph("Regular bold");
    paragraph["runs"] = json!([m::run("Regular "), m::run("bold")]);
    paragraph["runs"][1]["style"]["bold"] = json!(true);
    let fonts = m::measurement(vec![m::page(
        "font-diagnostics",
        0,
        vec![m::fragment(
            "body:0",
            json!({"kind":"text", "paragraphs":[paragraph]}),
        )],
        vec![],
    )]);
    let fonts = serde_json::from_str(
        &serde_json::to_string(&fonts)
            .unwrap()
            .replace("Inter, sans-serif", "Diagnostic fonts"),
    )
    .unwrap();
    use peitho_core::export::measured::measure::FragmentRasterReason;
    macro_rules! reasons {
        ($($pattern:pat => $value:expr),* $(,)?) => {
            const ALL_REASONS: &[Option<usize>] = &[$($value),*];
            fn reason_index(reason: &FragmentRasterReason) -> Option<usize> {
                match reason { $($pattern => $value),* }
            }
        }
    }
    reasons! {
        FragmentRasterReason::EmbeddedElement { .. } => Some(0),
        FragmentRasterReason::RightToLeft => Some(1),
        FragmentRasterReason::UnsupportedAlignment { .. } => Some(2),
        FragmentRasterReason::TextAlignLast { .. } => Some(3),
        FragmentRasterReason::PartiallyHidden => Some(4),
        FragmentRasterReason::FlexOrGrid => Some(5),
        FragmentRasterReason::MultiColumn => Some(6),
        FragmentRasterReason::InlineMidLineWrap => Some(7),
        FragmentRasterReason::AmbiguousInlineStart => Some(8),
        FragmentRasterReason::UnsupportedPictureGeometry { .. } => Some(9),
        FragmentRasterReason::BoxlessRoot => Some(10),
        FragmentRasterReason::NoGlyphInk => Some(11),
        FragmentRasterReason::ZeroLineExtent => Some(12),
        FragmentRasterReason::UnsupportedPicturePainting => Some(13),
        FragmentRasterReason::InlineProbeRewrap => Some(14),
        FragmentRasterReason::UnseparableMarkerPaint => Some(15),
        FragmentRasterReason::NonLeftListMarker => Some(16),
        FragmentRasterReason::MultipleCellParagraphs => Some(17),
        FragmentRasterReason::TextLeavingCell => Some(18),
        FragmentRasterReason::UnrepresentableInlineContent => Some(19),
        FragmentRasterReason::ExifOrientation => Some(20),
        FragmentRasterReason::UnreliableImageOrientation => Some(21),
        FragmentRasterReason::NonStackedParagraphs => Some(22),
        FragmentRasterReason::FirstParagraphAboveBox => Some(23),
        FragmentRasterReason::RawHtmlInContainer => None,
        FragmentRasterReason::ThematicBreakInContainer => None,
    }
    let reasons = [
        FragmentRasterReason::ExifOrientation,
        FragmentRasterReason::UnreliableImageOrientation,
        FragmentRasterReason::EmbeddedElement { tag: "svg".into() },
        FragmentRasterReason::RightToLeft,
        FragmentRasterReason::UnsupportedAlignment {
            value: "match-parent".into(),
        },
        FragmentRasterReason::TextAlignLast {
            value: "center".into(),
        },
        FragmentRasterReason::PartiallyHidden,
        FragmentRasterReason::FlexOrGrid,
        FragmentRasterReason::MultiColumn,
        FragmentRasterReason::NonStackedParagraphs,
        FragmentRasterReason::FirstParagraphAboveBox,
        FragmentRasterReason::InlineMidLineWrap,
        FragmentRasterReason::AmbiguousInlineStart,
        FragmentRasterReason::BoxlessRoot,
        FragmentRasterReason::NoGlyphInk,
        FragmentRasterReason::ZeroLineExtent,
        FragmentRasterReason::UnsupportedPicturePainting,
        FragmentRasterReason::InlineProbeRewrap,
        FragmentRasterReason::UnrepresentableInlineContent,
        FragmentRasterReason::UnseparableMarkerPaint,
        FragmentRasterReason::NonLeftListMarker,
        FragmentRasterReason::MultipleCellParagraphs,
        FragmentRasterReason::TextLeavingCell,
        FragmentRasterReason::UnsupportedPictureGeometry {
            property: "object-position".into(),
            value: "min(10px, 20%) 50%".into(),
        },
    ];
    let reason_fixtures = reasons.iter().map(|reason| {
        if matches!(
            reason,
            FragmentRasterReason::ExifOrientation
                | FragmentRasterReason::UnreliableImageOrientation
        ) {
            let deck = m::render_with_images(
                m::RICH,
                &[(
                    "native.png",
                    if matches!(reason, FragmentRasterReason::ExifOrientation) {
                        include_bytes!("fixtures/exif-jpeg/rot.png").as_slice()
                    } else {
                        &include_bytes!("fixtures/exif-jpeg/rot.jpg")[..24]
                    },
                )],
            );
            let mut measured = m::rich();
            measured.pages[0].slots[3].fragments[0].content = MeasuredContent::Raster {
                reason: Some(
                    peitho_core::export::measured::measure::RasterReason::Fragment(reason.clone()),
                ),
            };
            return (deck, measured);
        }
        if matches!(
            reason,
            FragmentRasterReason::InlineMidLineWrap
                | FragmentRasterReason::AmbiguousInlineStart
                | FragmentRasterReason::InlineProbeRewrap
        ) {
            let (deck, mut measured) = inline_slot_raster_fixture();
            measured.pages[0].slots[0].raster.as_mut().unwrap().reasons[0].reason = reason.clone();
            return (deck, measured);
        }
        let picture_reason = matches!(
            reason,
            FragmentRasterReason::UnsupportedPictureGeometry { .. }
                | FragmentRasterReason::UnsupportedPicturePainting
        );
        let cell_reason = matches!(
            reason,
            FragmentRasterReason::MultipleCellParagraphs | FragmentRasterReason::TextLeavingCell
        );
        let (deck, mut measured) = if cell_reason {
            (m::render(m::RICH), m::rich())
        } else if picture_reason {
            (m::render(m::MIXED), m::mixed())
        } else {
            fragment_fallback_fixture()
        };
        for page in &mut measured.pages {
            let fragment = if cell_reason {
                &mut page.slots[1].fragments[2]
            } else if picture_reason {
                &mut page.slots[3].fragments[0]
            } else {
                &mut page.slots[1].fragments[1]
            };
            fragment.content = MeasuredContent::Raster {
                reason: Some(
                    peitho_core::export::measured::measure::RasterReason::Fragment(reason.clone()),
                ),
            };
        }
        (deck, measured)
    });
    let mut seen_reasons = std::collections::BTreeSet::new();
    let mut seen = std::collections::BTreeSet::new();
    for (source, measured) in [
        (m::BASELINE.to_owned(), m::baseline()),
        (m::RICH.to_owned(), m::rich()),
        (m::MIXED.to_owned(), m::mixed()),
        (m::RICH.to_owned(), raster_table),
        ("# Font diagnostics\n\nRegular **bold**\n".into(), fonts),
        (
            m::links_numbers_notes_source(false),
            m::links_numbers_notes(false),
        ),
        (
            m::links_numbers_notes_source(true),
            m::links_numbers_notes(true),
        ),
    ]
    .into_iter()
    .map(|(source, measured)| (m::render(&source), measured))
    .chain([emission_diagnostics_fixture(), fragment_fallback_fixture()])
    .chain(reason_fixtures)
    {
        let output = if source.slides()[0].slots().get_by_str("body").is_none() {
            assemble(
                &captured(&source, &measured, |results| {
                    for background in results.backgrounds.values_mut() {
                        background.diagnostics.clear();
                    }
                })
                .unwrap(),
            )
        } else {
            execute_fixture(&source, &measured)
        };
        support::assert_package_valid(&output.bytes).unwrap();
        seen.extend(output.diagnostics.iter().map(|d| kind_name(&d.kind)));
        seen_reasons.extend(output.diagnostics.iter().filter_map(|d| match &d.kind {
            DiagnosticKind::RasterizedFragment {
                reason: Some(reason),
            } => reason_index(reason),
            _ => None,
        }));
        for diagnostic in &output.diagnostics {
            if let DiagnosticKind::RasterizedSlot { reasons } = &diagnostic.kind {
                for trigger in reasons {
                    if let Some(index) = reason_index(&trigger.reason) {
                        seen_reasons.insert(index);
                    }
                }
            }
        }
    }
    let (deck, measured) = mixed_deck();
    let output = execute_fixture_with_diagnostics(
        &deck,
        &measured,
        [PreMeasurementDiagnostic::NetworkIdleTimeout {
            budget: std::time::Duration::from_secs(20),
            in_flight_urls: vec!["https://example.test/pending".into()],
        }],
    );
    seen.extend(output.diagnostics.iter().map(|d| kind_name(&d.kind)));
    let (deck, measured) = inline_slot_raster_fixture();
    let output = assemble(
        &captured(&deck, &measured, |results| {
            for background in results.backgrounds.values_mut() {
                background.diagnostics.clear();
            }
        })
        .unwrap(),
    );
    for diagnostic in &output.diagnostics {
        seen.insert(kind_name(&diagnostic.kind));
    }
    assert_eq!(
        seen_reasons,
        ALL_REASONS.iter().copied().flatten().collect()
    );
    let deck = m::render(m::BASELINE);
    let measured = m::baseline();
    let plan = CapturePlan::new(
        validate_measurement(&deck, &measured).unwrap(),
        1.0,
        Vec::new,
    )
    .unwrap();
    let mut executor = FixtureCapture {
        results: m::capture_results(&plan),
        phases: vec![],
    };
    let capture = plan.execute(&mut executor).unwrap();
    let output = assemble(&capture);
    seen.extend(
        output
            .diagnostics
            .iter()
            .map(|diagnostic| kind_name(&diagnostic.kind)),
    );
    let expected = ALL_KINDS.iter().copied().collect();
    assert_eq!(
        seen, expected,
        "every diagnostic must be triggered through plan → execute → load → build"
    );
}

#[test]
fn shape_id_overflow_reaches_shapes_and_page_number_allocations() {
    use peitho_core::pptx::slide::SlideEmissionError;
    let source = format!("---\npage_numbers: current_of_total\n---\n{}", m::BASELINE);
    let deck = m::render(&source);
    let mut measured = m::baseline();
    for (index, page) in measured.pages.iter_mut().enumerate() {
        page.page_number = Some(serde_json::from_value(json!({
            "rect": m::rect(), "text": {"prefix":"", "number":(index + 1).to_string(), "suffix":" / 2"},
            "style": m::style(), "align":"right", "linePitchPx":23.25,"softWrapped":false,
        })).unwrap());
    }
    let capture = captured(&deck, &measured, |_| {}).unwrap();
    let images = ImageBytes::load(&capture, m::read_image_bytes).unwrap();
    let output = pptx::build(&images).unwrap();
    let first_slide = part(&output.bytes, "ppt/slides/slide1.xml");
    let doc = roxmltree::Document::parse(&first_slide).unwrap();
    let shapes = doc
        .descendants()
        .filter(|node| node.has_tag_name("cNvPr"))
        .count()
        - 2;
    // The only other IDs are the group and page number. This fixture has no
    // fragment decorations, so overflow at MAX is in the shape allocation loop.
    assert_eq!(shapes, 3);
    let last_shape = u32::MAX - u32::try_from(shapes).unwrap();
    for initial in [u32::MAX, last_shape] {
        let error =
            peitho_core::pptx::test_support::emit_first_page_with_shape_id(&images, initial)
                .unwrap()
                .unwrap_err();
        assert_eq!(
            error,
            SlideEmissionError::ShapeIdOverflow {
                location: MeasurementLocation::Page {
                    key: "intro".into(),
                    step: 0
                },
            }
        );
    }
    // With one further ID available, all shapes and the page number emit.
    peitho_core::pptx::test_support::emit_first_page_with_shape_id(&images, last_shape - 1)
        .unwrap()
        .unwrap();
}

#[test]
fn pptx_fragment_fallbacks_preserve_native_groups_and_skip_hidden_shapes_and_votes() {
    let (deck, measured) = fragment_fallback_fixture();
    let plan = peitho_core::export::measured::test_support::capture_plan(
        validate_measurement(&deck, &measured).unwrap(),
        1.0,
    )
    .unwrap();
    assert_eq!(
        plan.operations()
            .filter(|op| matches!(
                op,
                peitho_core::export::measured::capture::CaptureOperation::Raster(_)
            ))
            .count(),
        2
    );
    let output = execute_fixture(&deck, &measured);
    support::assert_package_valid(&output.bytes).unwrap();
    let slide = part(&output.bytes, "ppt/slides/slide1.xml");
    let doc = roxmltree::Document::parse(&slide).unwrap();
    assert_eq!(
        doc.descendants().filter(|n| n.has_tag_name("pic")).count(),
        1
    );
    assert!(slide.contains("Before.") && slide.contains("After."));
    assert!(doc
        .descendants()
        .any(|n| n.has_tag_name("cNvPr") && n.attribute("descr") == Some("Marker.")));
    assert!(!doc
        .descendants()
        .filter(|n| n.has_tag_name("t"))
        .any(|n| n.text() == Some("Marker.")));
    assert!(!slide.contains("Hidden code"));
    assert_eq!(
        doc.descendants()
            .filter(|n| n.has_tag_name("txBody"))
            .count(),
        3
    );
    let layout = part(&output.bytes, "ppt/slideLayouts/slideLayout1.xml");
    assert!(!layout.contains("name=\"code\""));
    assert!(!output.diagnostics.iter().any(|d| matches!(&d.kind,
        DiagnosticKind::UnfilledSlot { slot, .. } if slot == "code")));
    let notes: Vec<_> = output.diagnostics.iter().filter(|d| matches!(&d.location,
        MeasurementLocation::Fragment {fragment, ..} if fragment == "code:0" || fragment == "body:1")).collect();
    assert_eq!(
        notes.len(),
        2,
        "one fallback note per logical fragment: {notes:?}"
    );
    assert!(notes
        .iter()
        .all(|d| d.severity() == peitho_core::export::measured::capture::DiagnosticSeverity::Note));
}

#[test]
fn pptx_inconsistent_reveal_measurements_keep_the_missing_placeholder_invariant() {
    let source = "---\npublic_reveal: steps\n---\n# Changing\n\nBody.\n\n```\nSource code\n```\n\n![PNG](native.png)\n\n::: {reveal}\n\nLater.\n\n:::\n";
    let deck = m::render(source);
    for hide_code in [true, false] {
        let mut pages = Vec::new();
        for step in 0..=1 {
            let mut body = vec![m::fragment("body:0", m::text("Body."))];
            if step == 1 {
                body.push(m::fragment("body:1", m::text("Later.")));
            }
            let content = if step == 0 {
                m::text("Source code")
            } else if hide_code {
                json!({"kind":"hidden"})
            } else {
                json!({"kind":"raster","reason":{"kind":"fragment","reason":{"kind":"rightToLeft"}}})
            };
            let mut code = m::fragment("code:0", content);
            if step == 1 && hide_code {
                code["rect"] = serde_json::Value::Null;
            }
            let mut page = m::page("changing", step, body, vec![code]);
            let mut image =
                serde_json::to_value(&m::mixed().pages[0].slots[3].fragments[0]).unwrap();
            if step == 1 {
                image["content"] = json!({"kind":"hidden"});
                image["rect"] = serde_json::Value::Null;
                image["box"] = json!({"fill":null,"border":null,"radiusPx":0,"ownership":"shape"});
                image["decorations"] = json!([]);
            }
            page["slots"][3] = m::slot("image", vec![image]);
            pages.push(page);
        }
        let measured = m::measurement(pages);
        // This synthetic measurement has no demonstrated Markdown/CSS source.
        // It must not authorize an earlier native slot to bypass the invariant.
        let capture = captured(&deck, &measured, |_| {}).unwrap();
        let error = match ImageBytes::load(&capture, m::read_image_bytes) {
            Ok(_) => panic!("inconsistent reveal measurements must fail derivation"),
            Err(error) => error,
        };
        assert!(
            error
                .to_string()
                .contains("slot frame has no layout placeholder"),
            "{error}"
        );
    }
}

#[test]
fn inline_slot_raster_alt_text_excludes_hidden_fragments() {
    let (deck, mut measured) = inline_slot_raster_fixture();
    measured.pages[0].slots[0].fragments[0].content = MeasuredContent::Hidden;
    let capture = captured(&deck, &measured, |results| {
        for background in results.backgrounds.values_mut() {
            background.diagnostics.clear();
        }
    })
    .unwrap();
    let output = assemble(&capture);
    let slide = part(&output.bytes, "ppt/slides/slide1.xml");
    let doc = roxmltree::Document::parse(&slide).unwrap();
    let picture = doc.descendants().find(|n| n.has_tag_name("pic")).unwrap();
    let description = picture
        .descendants()
        .find(|n| n.has_tag_name("cNvPr"))
        .unwrap();
    assert_eq!(description.attribute("descr"), Some("Second"));
    assert_eq!(
        output
            .diagnostics
            .iter()
            .filter(|note| matches!(
                note.kind,
                peitho_core::export::measured::capture::DiagnosticKind::HiddenFragment
            ))
            .count(),
        1
    );
}

fn design_xml(derived: &layout::DerivedLayouts, part: &str) -> String {
    let bytes = peitho_core::pptx::test_support::build_design(derived.design(), |package, _| {
        Ok(package.finish().unwrap())
    })
    .unwrap();
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut xml = String::new();
    std::io::Read::read_to_string(&mut zip.by_name(part).unwrap(), &mut xml).unwrap();
    xml
}

#[test]
fn pptx_master_defaults_follow_modal_root_and_level_one_title_styles() {
    let deck = m::render("# One\n\nBody.\n\n---\n\n# Two\n\nBody.\n\n---\n\n# Three\n\nBody.\n");
    let pages = ["one", "two", "three"]
        .into_iter()
        .enumerate()
        .map(|(i, key)| {
            let mut page = m::page(
                key,
                0,
                vec![m::fragment("body:0", m::text("Body."))],
                vec![],
            );
            page["rootStyle"]["style"]["sizePx"] = json!(if i == 0 { 20 } else { 32 });
            page["rootStyle"]["style"]["bold"] = json!(true);
            page["rootStyle"]["style"]["italic"] = json!(true);
            page["rootStyle"]["style"]["color"] = m::color(90, 80, 70, 1.0);
            page["rootStyle"]["align"] = json!("right");
            page["rootStyle"]["linePitchPx"] = json!(37.5);
            let style = &mut page["slots"][0]["fragments"][0]["content"]["paragraphs"][0];
            style["align"] = json!("center");
            style["linePitchPx"] = json!(50);
            style["runs"][0]["style"]["sizePx"] = json!(48);
            style["runs"][0]["style"]["bold"] = json!(false);
            page
        })
        .collect();
    let measured = m::measurement(pages);
    let captured = capture(&deck, &measured);
    let derived = peitho_core::export::measured::test_support::derive(&captured)
        .unwrap()
        .0;
    let master = design_xml(&derived, "ppt/slideMasters/slideMaster1.xml");
    for tag in ["bodyStyle", "otherStyle"] {
        let style = master
            .split(&format!("<p:{tag}>"))
            .nth(1)
            .unwrap()
            .split(&format!("</p:{tag}>"))
            .next()
            .unwrap();
        assert!(style.contains("sz=\"2400\" b=\"1\" i=\"1\""), "{style}");
        assert!(style.contains("algn=\"r\""), "{style}");
        assert!(style.contains("<a:spcPts val=\"2813\"/>"), "{style}");
        assert!(style.contains("<a:srgbClr val=\"5A5046\"/>"), "{style}");
    }
    let title = master
        .split("<p:titleStyle>")
        .nth(1)
        .unwrap()
        .split("</p:titleStyle>")
        .next()
        .unwrap();
    assert!(title.contains("sz=\"3600\" b=\"0\" i=\"0\""), "{title}");
    assert!(title.contains("algn=\"ctr\""), "{title}");
    assert!(title.contains("<a:spcPts val=\"3750\"/>"), "{title}");
    let presentation = design_xml(&derived, "ppt/presentation.xml");
    assert!(presentation.contains("sz=\"2400\" b=\"1\" i=\"1\""));
}

#[test]
fn pptx_image_only_deck_uses_the_resolved_root_style() {
    let deck = m::render_with_layout_sources(
        "![Image](native.png)\n",
        "",
        &[(
            "image-only",
            r#"<section class="slide"><slot name="image" accepts="image" arity="1"></slot></section>"#,
        )],
    );
    let mut root = m::style();
    root["fontFamily"] = json!("Root Family");
    let measured = m::measurement(vec![json!({
        "key":"slide-1", "step":0, "pageNumber":null,
        "rootStyle":{"style":root,"align":"right","linePitchPx":37.5},
        "slots":[m::slot("image",vec![m::fragment("image:0",json!({"kind":"picture","crop":null,"cornerRadius":{"px":0},"src":m::image_src("native.png"),"opacity":1.0}))])]
    })]);
    let captured = capture(&deck, &measured);
    let derived = peitho_core::export::measured::test_support::derive(&captured)
        .unwrap()
        .0;
    assert_eq!(
        derived.design().theme().fonts.minor.latin.as_str(),
        "Actual custom fallback"
    );
    assert_eq!(derived.design().first_layout().placeholders().len(), 1);
    let master = design_xml(&derived, "ppt/slideMasters/slideMaster1.xml");
    let title = master
        .split("<p:titleStyle>")
        .nth(1)
        .unwrap()
        .split("</p:titleStyle>")
        .next()
        .unwrap();
    let body = master
        .split("<p:bodyStyle>")
        .nth(1)
        .unwrap()
        .split("</p:bodyStyle>")
        .next()
        .unwrap();
    assert_eq!(
        title, body,
        "without a title placeholder both use the modal root"
    );
}

#[test]
fn pptx_hidden_fragments_never_vote_for_geometry_fonts_or_styles() {
    use peitho_core::export::measured::{
        capture::DiagnosticKind,
        measure::{MeasuredContent, ValidatedContent},
    };
    let deck = m::render("# Visible\n\nNormal.\n\n---\n\n# Hidden\n\nSuppressed.\n");
    let mut visible = m::page(
        "visible",
        0,
        vec![m::fragment("body:0", m::text("Normal."))],
        vec![],
    );
    visible["slots"][1]["frame"] = json!({"x":20,"y":40,"w":600,"h":100});
    let mut hidden = m::page(
        "hidden",
        0,
        vec![m::fragment("body:0", json!({"kind":"hidden"}))],
        vec![],
    );
    hidden["slots"][1]["frame"] = json!({"x":900,"y":500,"w":200,"h":100});
    hidden["slots"][1]["fragments"][0]["rect"] = json!(null);
    let measured = m::measurement(vec![visible, hidden]);
    let validated = validate_measurement(&deck, &measured).unwrap();
    let hidden = validated
        .pages()
        .nth(1)
        .unwrap()
        .slots()
        .nth(1)
        .unwrap()
        .fragments()
        .next()
        .unwrap();
    assert!(matches!(hidden.content(), ValidatedContent::Hidden));
    assert_eq!(hidden.runs().count(), 0);
    assert!(matches!(
        measured.pages[1].slots[1].fragments[0].content,
        MeasuredContent::Hidden
    ));
    let capture = capture(&deck, &measured);
    assert!(!capture
        .measurement()
        .pages()
        .flat_map(|p| p.slots())
        .flat_map(|s| s.fragments())
        .any(|f| matches!(
            f.content(),
            peitho_core::export::measured::measure::FontResolvedContent::Raster { .. }
        )));
    let derived = peitho_core::export::measured::test_support::derive(&capture)
        .unwrap()
        .0;
    assert_eq!(
        derived.pages()[1].slots()[1].geometry(),
        layout::SlotGeometry::NoFrame
    );
    assert_eq!(derived.pages()[1].slots()[1].paragraphs().count(), 0);
    let xml = design_xml(&derived, "ppt/slideLayouts/slideLayout1.xml");
    assert!(
        !xml.contains("x=\"8572500\""),
        "hidden slot frame voted: {xml}"
    );
    assert_eq!(
        capture
            .diagnostics()
            .iter()
            .filter(|d| matches!(d.kind, DiagnosticKind::HiddenFragment))
            .count(),
        1
    );
}

fn capture<'a>(
    deck: &'a peitho_core::Deck<peitho_core::Rendered>,
    measured: &'a ExportMeasurement,
) -> PlannedCapture<'a> {
    let plan = peitho_core::export::measured::test_support::capture_plan(
        validate_measurement(deck, measured).unwrap(),
        1.0,
    )
    .unwrap();
    let mut results = m::capture_results(&plan);
    for background in results.backgrounds.values_mut() {
        background.diagnostics.clear();
    }
    plan.complete(results).unwrap()
}

#[test]
fn pptx_bullets_inherit_matching_text_colour() {
    let deck = m::render("# List\n\n- One\n- Two\n");
    let measured = m::measurement(vec![m::page(
        "list",
        0,
        vec![m::fragment(
            "body:0",
            json!({
                "kind":"text", "paragraphs":[m::item("One",0,false,None),m::item("Two",0,false,None)]
            }),
        )],
        vec![],
    )]);
    let captured = capture(&deck, &measured);
    let derived = peitho_core::export::measured::test_support::derive(&captured)
        .unwrap()
        .0;
    assert_eq!(
        derived.design().first_layout().placeholders()[1]
            .content
            .text_styles()
            .unwrap()
            .first()
            .bullet_color,
        None
    );
    let bytes = peitho_core::pptx::test_support::build_design(derived.design(), |package, _| {
        Ok(package.finish().unwrap())
    })
    .unwrap();
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut xml = String::new();
    std::io::Read::read_to_string(
        &mut zip.by_name("ppt/slideLayouts/slideLayout1.xml").unwrap(),
        &mut xml,
    )
    .unwrap();
    assert!(!xml.contains("<a:buClr>"));
}
