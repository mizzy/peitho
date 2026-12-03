#![allow(clippy::result_large_err)]

#[path = "support/pptx_measure.rs"]
mod fixtures;

use fixtures as m;
use peitho_core::pptx::{
    capture::{CaptureOperation, CapturePlan, PlannedCapture},
    design::{self, OpaqueColor, Rect},
    layout,
    measure::{validate_measurement, PptxMeasurement},
};
use serde_json::json;

fn capture<'a>(
    deck: &'a peitho_core::Deck<peitho_core::Rendered>,
    measured: &'a PptxMeasurement,
) -> PlannedCapture<'a> {
    let plan = CapturePlan::new(validate_measurement(deck, measured).unwrap(), 1.0).unwrap();
    let mut results = m::capture_results(&plan);
    for background in results.backgrounds.values_mut() {
        background.diagnostics.clear();
    }
    plan.complete(results).unwrap()
}

#[test]
fn empty_slots_do_not_outvote_one_filled_body_on_four_pages() {
    let deck = m::render("# One\n\nBody.\n\n---\n\n# Two\n\n---\n\n# Three\n\n---\n\n# Four\n");
    let measured = m::measurement(
        ["one", "two", "three", "four"]
            .into_iter()
            .enumerate()
            .map(|(i, key)| {
                m::page(
                    key,
                    0,
                    if i == 0 {
                        vec![m::fragment("body:0", m::text("Body."))]
                    } else {
                        vec![]
                    },
                    vec![],
                )
            })
            .collect(),
    );
    let captured = capture(&deck, &measured);
    let (derived, diagnostics) = layout::derive(&captured).unwrap();
    let placeholders = derived.design.first_layout().placeholders();
    let body = placeholders
        .iter()
        .find(|p| p.name.as_str() == "body")
        .unwrap();
    assert_eq!(
        body.frame,
        Rect::from_px(measured.pages[0].slots[1].frame).unwrap()
    );
    assert!(derived
        .pages
        .iter()
        .flat_map(|page| &page.slots)
        .all(|slot| slot.transform.is_none()));
    assert_eq!(
        placeholders
            .iter()
            .map(|p| p.name.as_str())
            .collect::<Vec<_>>(),
        ["title", "body"]
    );
    use peitho_core::pptx::{
        capture::{DiagnosticKind, DiagnosticSeverity},
        measure::MeasurementLocation,
    };
    assert_eq!(
        diagnostics.iter().map(|d| &d.kind).collect::<Vec<_>>(),
        [
            &DiagnosticKind::UnfilledSlot {
                layout: "measurement".into(),
                slot: "code".into()
            },
            &DiagnosticKind::UnfilledSlot {
                layout: "measurement".into(),
                slot: "image".into()
            }
        ]
    );
    assert!(diagnostics.iter().all(
        |d| d.severity() == DiagnosticSeverity::Note && d.location == MeasurementLocation::Deck
    ));
    for page in captured.measurement.pages() {
        for slot in page.slots() {
            assert_eq!(slot.frame().is_none(), slot.source().fragments().is_empty());
        }
    }
}

#[test]
fn layout_modes_count_fully_revealed_slides_once_despite_nine_steps() {
    let mut source = "---\npublic_reveal: steps\n---\n# Stepped\n\nBase.\n\n".to_owned();
    for step in 1..=9 {
        source.push_str(&format!("::: {{reveal}}\n\nStep {step}.\n\n:::\n\n"));
    }
    source.push_str("---\n\n# Plain one\n\nPlain.\n\n---\n\n# Plain two\n\nPlain.\n");
    let deck = m::render(&source);
    let mut pages: Vec<_> = (0..=9)
        .map(|step| {
            let body = (0..=step)
                .map(|i| m::fragment(&format!("body:{i}"), m::text("text")))
                .collect();
            let mut page = m::page("stepped", step, body, vec![]);
            page["slots"][0]["frame"]["x"] = json!(if step == 9 { 100 } else { 50 });
            page["slots"][0]["fragments"][0]["content"]["paragraphs"][0]["runs"][0]["text"] =
                json!("S");
            page["slots"][0]["fragments"][0]["content"]["paragraphs"][0]["runs"][0]["style"]
                ["sizePx"] = json!(40);
            page["rootStyle"]["style"]["fontFamily"] = json!("Stepped Root");
            page
        })
        .collect();
    for key in ["plain-one", "plain-two"] {
        let mut page = m::page(
            key,
            0,
            vec![m::fragment("body:0", m::text("Plain."))],
            vec![],
        );
        page["slots"][0]["frame"]["x"] = json!(200);
        page["slots"][0]["fragments"][0]["content"]["paragraphs"][0]["runs"][0]["text"] =
            json!("P");
        page["rootStyle"]["style"]["fontFamily"] = json!("Plain Root");
        page["rootStyle"]["style"]["sizePx"] = json!(if key == "plain-one" { 28 } else { 32 });
        pages.push(page);
    }
    let measured = m::measurement(pages);
    let plan = CapturePlan::new(validate_measurement(&deck, &measured).unwrap(), 1.0).unwrap();
    let mut results = m::capture_results(&plan);
    for (id, report) in &mut results.fonts {
        if id.css_family == "Plain Root" {
            report.fonts[0].font.family =
                peitho_core::pptx::design::Typeface::new("Resolved Plain Root").unwrap();
        }
    }
    for (id, background) in &mut results.backgrounds {
        background.diagnostics.clear();
        if id.key == "stepped" {
            background.png = m::capture_png_color(1280, 720, false, [200, 100, 50, 255]);
        }
    }
    let captured = plan.complete(results).unwrap();
    let derived = layout::derive(&captured).unwrap().0;
    let title = &derived.design.first_layout().placeholders()[0];
    assert_eq!(title.frame.x, 200 * 9525);
    assert_eq!(
        title.content.text_styles().unwrap().first().font_size.get(),
        1838
    );
    assert_eq!(
        derived.design.theme().fonts.minor.latin.as_str(),
        "Resolved Plain Root"
    );
    assert!(derived.pages[..10]
        .iter()
        .all(|page| page.slots[0].transform.is_some() && page.background.is_some()));
    assert!(derived.pages[10..]
        .iter()
        .all(|page| page.slots[0].transform.is_none() && page.background.is_none()));
}

#[test]
fn bullets_inherit_matching_text_colour() {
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
    let derived = layout::derive(&captured).unwrap().0;
    assert_eq!(
        derived.design.first_layout().placeholders()[1]
            .content
            .text_styles()
            .unwrap()
            .first()
            .bullet_color,
        None
    );
    let bytes = design::build(&derived.design, |package, _| Ok(package.finish().unwrap())).unwrap();
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut xml = String::new();
    std::io::Read::read_to_string(
        &mut zip.by_name("ppt/slideLayouts/slideLayout1.xml").unwrap(),
        &mut xml,
    )
    .unwrap();
    assert!(!xml.contains("<a:buClr>"));
}

#[test]
fn theme_colours_come_from_runs_and_the_most_used_layout_background() {
    let deck = m::render_with_layouts("<!-- {\"layout\":\"other\"} -->\n# First\n\nBody.\n\n---\n\n<!-- {\"layout\":\"measurement\"} -->\n# Second\n\nBody.\n\n---\n\n<!-- {\"layout\":\"measurement\"} -->\n# Third\n\nBody.\n\n---\n\n<!-- {\"layout\":\"measurement\"} -->\n# Fourth\n\nBody.\n", "", &["measurement", "other"]);
    let mut pages: Vec<_> = ["first", "second", "third", "fourth"]
        .into_iter()
        .map(|key| {
            m::page(
                key,
                0,
                vec![m::fragment("body:0", m::text("Body."))],
                vec![],
            )
        })
        .collect();
    for page in &mut pages {
        let mut runs = vec![
            m::run("dominant text"),
            m::run("blue"),
            m::run("red!"),
            m::run("link"),
        ];
        runs[0]["style"]["color"] = m::color(200, 40, 20, 0.5);
        runs[1]["style"]["color"] = m::color(0, 0, 180, 1.0);
        runs[2]["style"]["color"] = m::color(180, 0, 0, 1.0);
        runs[3]["style"]["color"] = m::color(0, 120, 0, 1.0);
        runs[3]["href"] = json!("https://example.com");
        page["slots"][1]["fragments"][0]["content"]["paragraphs"][0]["runs"] = json!(runs);
        page["slots"][0]["fragments"][0]["content"]["paragraphs"][0]["runs"][0]["text"] =
            json!("T");
    }
    let measured = m::measurement(pages);
    let plan = CapturePlan::new(validate_measurement(&deck, &measured).unwrap(), 1.0).unwrap();
    let mut results = m::capture_results(&plan);
    for op in plan.operations() {
        if let CaptureOperation::Background(bg) = op {
            let background = results.backgrounds.get_mut(&bg.id).unwrap();
            background.diagnostics.clear();
            background.png = m::capture_png_color(
                1280,
                720,
                false,
                if bg.id.key == "first" {
                    [255, 255, 255, 255]
                } else if bg.id.key == "second" {
                    [8, 9, 10, 255]
                } else {
                    [20, 40, 60, 255]
                },
            );
        }
    }
    let captured = plan.complete(results).unwrap();
    let derived = layout::derive(&captured).unwrap().0;
    let colours = &derived.design.theme().colors;
    assert_eq!(colours.light1, OpaqueColor::new(20, 40, 60));
    assert_eq!(colours.dark1, OpaqueColor::new(110, 40, 40));
    assert_eq!(colours.dark2, colours.dark1);
    assert_eq!(colours.light2, colours.light1);
    assert_eq!(
        colours.accents,
        [
            OpaqueColor::new(0, 0, 180),
            OpaqueColor::new(180, 0, 0),
            OpaqueColor::new(0, 120, 0),
            OpaqueColor::new(17, 34, 51),
            colours.dark1,
            colours.dark1
        ]
    );
    assert_eq!(colours.hyperlink, OpaqueColor::new(0, 120, 0));
    assert_eq!(colours.followed_hyperlink, colours.hyperlink);
}

#[test]
fn image_only_deck_uses_the_resolved_root_style() {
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
        "slots":[m::slot("image",vec![m::fragment("image:0",json!({"kind":"picture","src":"assets/0123456789abcdef-native.png"}))])]
    })]);
    let captured = capture(&deck, &measured);
    let derived = layout::derive(&captured).unwrap().0;
    assert_eq!(
        derived.design.theme().fonts.minor.latin.as_str(),
        "Actual custom fallback"
    );
    assert_eq!(derived.design.first_layout().placeholders().len(), 1);
}

#[test]
fn page_number_metrics_use_checked_values_and_allow_independent_overrides() {
    use peitho_core::pptx::design::TextAlignment;
    let deck = m::render("---\npage_numbers: current\n---\n# One\n\n---\n\n# Two\n\n---\n\n# Three\n\n---\n\n# Four\n");
    let mut pages: Vec<_> = ["one", "two", "three", "four"].into_iter().enumerate().map(|(i,key)| {
        let mut page = m::page(key,0,vec![],vec![]);
        page["pageNumber"] = json!({"rect":{"x":100,"y":600,"w":80,"h":24},"text":(i+1).to_string(),"style":m::style(),"align":"right","linePitchPx":23.25});
        page
    }).collect();
    pages[2]["pageNumber"]["rect"] = json!({"x":110,"y":610,"w":90,"h":28});
    pages[2]["pageNumber"]["align"] = json!("center");
    pages[2]["pageNumber"]["linePitchPx"] = json!(32.5);
    pages[2]["pageNumber"]["style"]["sizePx"] = json!(18);
    pages[3]["pageNumber"]["rect"]["h"] = json!(20);
    let measured = m::measurement(pages);
    let captured = capture(&deck, &measured);
    let (derived, _) = layout::derive(&captured).unwrap();
    let default = derived.design.first_layout().page_number().unwrap();
    assert_eq!(default.style.alignment, TextAlignment::Right);
    assert_eq!(default.style.line_spacing.get(), 1744);
    assert_eq!(default.frame.height, 24 * 9525);
    let number = derived.pages[0].page_number.as_ref().unwrap();
    assert!(
        number.style.alignment.is_none()
            && number.style.line_spacing.is_none()
            && number.run.style.font_size.is_none()
    );
    let number = derived.pages[2].page_number.as_ref().unwrap();
    assert_eq!(
        number.transform.unwrap(),
        Rect::from_px(measured.pages[2].page_number.as_ref().unwrap().rect).unwrap()
    );
    assert_eq!(number.style.alignment, Some(TextAlignment::Center));
    assert_eq!(number.style.line_spacing.unwrap().get(), 2438);
    assert_eq!(number.run.style.font_size.unwrap().get(), 1350);
    assert_eq!(
        derived.pages[3]
            .page_number
            .as_ref()
            .unwrap()
            .transform
            .unwrap()
            .height,
        20 * 9525
    );
}

#[test]
fn absent_placeholder_style_uses_modal_root_metrics_and_font() {
    use peitho_core::pptx::{
        capture::FontScript,
        design::{TextAlignment, Typeface},
    };
    let deck = m::render("# Empty code\n\n```rust\n\n```\n");
    let mut page = m::page(
        "empty-code",
        0,
        vec![],
        vec![m::fragment(
            "code:0",
            json!({"kind":"text","paragraphs":[{
                "align":"left","level":0,"list":null,"marginLeftPx":0,"spaceBeforePx":0,"linePitchPx":30.31,"runs":[]
            }]}),
        )],
    );
    page["rootStyle"]["style"]["fontFamily"] = json!("Root Family");
    page["rootStyle"]["style"]["sizePx"] = json!(28);
    page["rootStyle"]["style"]["color"] = m::color(90, 80, 70, 1.0);
    page["rootStyle"]["align"] = json!("right");
    page["rootStyle"]["linePitchPx"] = json!(37.5);
    let measured = m::measurement(vec![page]);
    let plan = CapturePlan::new(validate_measurement(&deck, &measured).unwrap(), 1.0).unwrap();
    let mut results = m::capture_results(&plan);
    for (id, report) in &mut results.fonts {
        if id.css_family == "Root Family" && id.script == FontScript::Latin {
            report.fonts[0].font.family = Typeface::new("Resolved Root").unwrap();
        }
    }
    for background in results.backgrounds.values_mut() {
        background.diagnostics.clear();
    }
    let captured = plan.complete(results).unwrap();
    let (derived, _) = layout::derive(&captured).unwrap();
    assert_eq!(
        derived.design.theme().fonts.minor.latin.as_str(),
        "Resolved Root"
    );
    let code = derived
        .design
        .first_layout()
        .placeholders()
        .iter()
        .find(|p| p.name.as_str() == "code")
        .unwrap()
        .content
        .text_styles()
        .unwrap()
        .first();
    assert_eq!(code.fonts.latin.as_str(), "Resolved Root");
    assert_eq!(code.font_size.get(), 2100);
    assert_eq!(code.line_spacing.get(), 2813);
    assert_eq!(code.alignment, TextAlignment::Right);
    assert_eq!(
        code.color,
        peitho_core::pptx::design::RgbColor::new(90, 80, 70)
    );
}

#[test]
fn missing_background_invariant_has_a_page_location() {
    use peitho_core::pptx::measure::MeasurementLocation;
    let first_deck = m::render("# One\n");
    let first_measurement = m::measurement(vec![m::page("one", 0, vec![], vec![])]);
    let first = capture(&first_deck, &first_measurement);
    let deck = m::render("# Two\n");
    let measured = m::measurement(vec![m::page("two", 0, vec![], vec![])]);
    let mut captured = capture(&deck, &measured);
    captured.images = first.images;
    assert!(
        matches!(layout::derive(&captured).unwrap_err(),layout::LayoutDerivationError::Invariant {location:MeasurementLocation::Page {key,step:0},kind:layout::LayoutInvariant::MissingBackgroundCapture,..} if key=="two")
    );
}
