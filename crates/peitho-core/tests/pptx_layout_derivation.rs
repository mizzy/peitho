#![allow(clippy::result_large_err)]

use peitho_core::pptx::test_support::PlannedCaptureTestExt;
use peitho_core::pptx::test_support::{self, CapturePlanTestExt};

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

fn design_xml(derived: &layout::DerivedLayouts, part: &str) -> String {
    let bytes =
        test_support::build_design(derived.design(), |package, _| Ok(package.finish().unwrap()))
            .unwrap();
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut xml = String::new();
    std::io::Read::read_to_string(&mut zip.by_name(part).unwrap(), &mut xml).unwrap();
    xml
}

#[test]
fn pptx_slot_geometry_distinguishes_inheritance_override_no_frame_and_no_placeholder() {
    use layout::SlotGeometry;
    let deck = m::render("# One\n\nBody.\n\n---\n\n# Two\n\n---\n\n# Three\n\nBody.\n");
    let mut pages: Vec<_> = ["one", "two", "three"]
        .into_iter()
        .map(|key| {
            m::page(
                key,
                0,
                if key == "two" {
                    vec![]
                } else {
                    vec![m::fragment("body:0", m::text("Body."))]
                },
                vec![],
            )
        })
        .collect();
    pages[2]["slots"][1]["frame"]["x"] = json!(100);
    pages[2]["slots"][1]["fragments"][0]["rect"]["x"] = json!(108);
    let measured = m::measurement(pages);
    let captured = capture(&deck, &measured);
    let (derived, diagnostics) = test_support::derive(&captured).unwrap();
    assert_eq!(
        derived.pages()[0].slots()[1].geometry(),
        SlotGeometry::Inherited
    );
    assert_eq!(
        derived.pages()[1].slots()[1].geometry(),
        SlotGeometry::NoFrame
    );
    assert_eq!(
        derived.pages()[2].slots()[1].geometry(),
        SlotGeometry::Override(Rect {
            x: 952500,
            y: 497681,
            width: 5715000,
            height: 838200
        })
    );
    for page in derived.pages() {
        assert_eq!(page.slots()[2].geometry(), SlotGeometry::NoPlaceholder);
    }
    let unfilled: Vec<_> = diagnostics
        .iter()
        .filter_map(|d| match &d.kind {
            peitho_core::pptx::capture::DiagnosticKind::UnfilledSlot { layout, slot } => {
                assert_eq!(layout, "measurement");
                Some(slot.as_str())
            }
            _ => None,
        })
        .collect();
    assert_eq!(unfilled, ["code", "image"]);
}

#[test]
fn pptx_decoration_geometry_matches_the_root_box_on_the_stroke_inset_frame() {
    use layout::ShapeGeometry;
    let deck = m::render(m::CODE_BOX_SOURCE);
    for (radius, border, expected) in [
        (0.0, Some(4.0), ShapeGeometry::Rect),
        (
            12.0,
            Some(4.0),
            ShapeGeometry::RoundRect(design::CornerAdjustment::new(10417).unwrap()),
        ),
        (
            1.0,
            Some(4.0),
            ShapeGeometry::RoundRect(design::CornerAdjustment::ZERO),
        ),
        (
            12.0,
            None,
            ShapeGeometry::RoundRect(design::CornerAdjustment::new(12000).unwrap()),
        ),
        (
            1000.0,
            Some(4.0),
            ShapeGeometry::RoundRect(design::CornerAdjustment::new(50000).unwrap()),
        ),
        // Preserve the root box's existing once-converted zero-radius rule.
        (0.00001, Some(4.0), ShapeGeometry::Rect),
    ] {
        let mut measured = m::code_box_measurement(radius, border, false);
        let root = measured.pages[0].slots[2].fragments[0].clone();
        measured.pages[0].slots[2].fragments[0].decorations.push(
            serde_json::from_value(json!({
                "rect":root.rect,"fill":root.r#box.fill,"border":root.r#box.border,"radiusPx":radius
            }))
            .unwrap(),
        );
        let captured = capture(&deck, &measured);
        let derived = test_support::derive(&captured).unwrap().0;
        let fragment = derived.pages()[0].slots()[2]
            .text_fragments()
            .next()
            .unwrap();
        let root = fragment.box_style();
        let decoration = &fragment.decorations()[0];
        assert_eq!(decoration.geometry(), expected);
        assert_eq!(decoration.geometry(), root.geometry());
        assert_eq!(Some(decoration.frame()), root.frame());
        assert_eq!(decoration.fill(), root.fill());
        assert_eq!(decoration.border(), root.border());
        if border == Some(4.0) {
            assert_eq!(
                decoration.frame(),
                Rect {
                    x: 209550,
                    y: 971550,
                    width: 5676900,
                    height: 914400
                }
            );
        }
    }
}

#[test]
fn pptx_huge_root_radius_derives_as_a_pill() {
    assert_huge_radius_derives_as_a_pill(false);
}

#[test]
fn pptx_huge_decoration_radius_derives_as_a_pill() {
    assert_huge_radius_derives_as_a_pill(true);
}

fn assert_huge_radius_derives_as_a_pill(descendant: bool) {
    use layout::ShapeGeometry;
    let deck = m::render(m::CODE_BOX_SOURCE);
    for border in [None, Some(4.0), Some(1.25)] {
        let measured = m::code_box_measurement(999999.0, border, descendant);
        let captured = capture(&deck, &measured);
        let derived = test_support::derive(&captured).unwrap().0;
        let fragment = derived.pages()[0].slots()[2]
            .text_fragments()
            .next()
            .unwrap();
        let geometry = if descendant {
            fragment.decorations()[0].geometry()
        } else {
            fragment.box_style().geometry()
        };
        assert_eq!(
            geometry,
            ShapeGeometry::RoundRect(design::CornerAdjustment::new(50000).unwrap()),
            "descendant={descendant}, border={border:?}"
        );
    }
}

#[test]
fn pptx_boxless_fragment_frame_remains_absent_through_derivation() {
    let deck = m::render("# \n");
    let mut page = m::page("slide-1", 0, vec![], vec![]);
    page["slots"][0]["fragments"][0]["rect"] = json!(null);
    page["slots"][0]["fragments"][0]["content"] = m::text("");
    page["slots"][0]["fragments"][0]["content"]["paragraphs"] = json!([]);
    let measured = m::measurement(vec![page]);
    let captured = capture(&deck, &measured);
    let derived = test_support::derive(&captured).unwrap().0;
    assert!(derived.pages()[0].slots()[0]
        .text_fragments()
        .next()
        .unwrap()
        .content()
        .paragraphs()
        .is_empty());
    assert_eq!(derived.pages()[0].slots()[0].paragraphs().count(), 0);
}

#[test]
fn pptx_visible_content_variants_carry_required_frames() {
    // Framed native tables, pictures and rasters retain their measured frames.
    let source = m::RICH.replace(
        "Text with `code` and [link](https://example.com).\n\n> Quote.\n\n",
        "",
    );
    let deck = m::render(&source);
    let mut measured = m::rich();
    measured.pages[0].slots[1].fragments.drain(..2);
    for (index, fragment) in measured.pages[0].slots[1].fragments.iter_mut().enumerate() {
        fragment.id = format!("body:{index}");
    }
    let captured = capture(&deck, &measured);
    let (derived, diagnostics) = test_support::derive(&captured).unwrap();
    assert!(
        !diagnostics.iter().any(|d| matches!(&d.kind,
        peitho_core::pptx::capture::DiagnosticKind::UnfilledSlot { slot, .. } if slot=="body")),
        "native-only content fills its slot without needing a text placeholder"
    );
    for (slot, fragment) in [(0, 0), (1, 0), (1, 1), (2, 0), (3, 0), (3, 1)] {
        let slot_data = &derived.pages()[0].slots()[slot];
        let frame: Rect = if let Some(text) = slot_data
            .text_fragments()
            .find(|f| f.id() == measured.pages[0].slots[slot].fragments[fragment].id)
        {
            assert!(!text.content().paragraphs().is_empty());
            text.box_style().frame().unwrap()
        } else {
            let content = slot_data
                .content_fragments()
                .find(|f| f.id() == measured.pages[0].slots[slot].fragments[fragment].id)
                .unwrap();
            match content.content() {
                layout::ContentOverrides::Table { frame, .. }
                | layout::ContentOverrides::Picture { frame, .. }
                | layout::ContentOverrides::Raster { frame, .. } => *frame,
            }
        };
        assert_eq!(
            frame,
            Rect::from_px(
                measured.pages[0].slots[slot].fragments[fragment]
                    .rect
                    .unwrap()
            )
            .unwrap()
        );
    }
}

#[test]
fn pptx_raster_only_slot_with_an_empty_step_needs_no_placeholder() {
    assert_reveal_only_content_needs_no_placeholder(
        "- Marked.",
        json!({"kind":"raster","reason":{"kind":"fragment","reason":{"kind":"embeddedElement","tag":"svg"}}}),
    );
}

#[test]
fn pptx_math_only_slot_with_an_empty_step_needs_no_placeholder() {
    assert_reveal_only_content_needs_no_placeholder("```math\nx^2\n```", json!({"kind":"raster"}));
}

fn assert_reveal_only_content_needs_no_placeholder(body: &str, content: serde_json::Value) {
    let (deck, measured) = m::reveal_only_body(body, content);
    assert!(measured.pages[0].slots[1].frame.is_some());
    assert_eq!(
        measured.pages[0].slots[1].frame,
        measured.pages[1].slots[1].frame
    );
    assert!(measured.pages[0].slots[1].fragments.is_empty());
    let captured = capture(&deck, &measured);
    let (derived, diagnostics) = test_support::derive(&captured).unwrap();
    assert!(!derived
        .design()
        .first_layout()
        .placeholders()
        .iter()
        .any(|p| p.name.as_str() == "body"));
    for page in derived.pages() {
        assert_eq!(
            page.slots()[1].geometry(),
            layout::SlotGeometry::NoPlaceholder
        );
    }
    assert!(derived.pages()[0].slots()[1].groups().is_empty());
    let contents: Vec<_> = derived.pages()[1].slots()[1].content_fragments().collect();
    assert_eq!(contents.len(), 1);
    assert!(matches!(
        contents[0].content(),
        layout::ContentOverrides::Raster { .. }
    ));
    assert!(!diagnostics.iter().any(|d| matches!(&d.kind,
        peitho_core::pptx::capture::DiagnosticKind::UnfilledSlot { slot, .. } if slot == "body")));
}

#[test]
fn pptx_text_slot_with_an_empty_step_keeps_its_placeholder_geometry() {
    for inherits in [false, true] {
        let (deck, mut measured) = m::reveal_only_body("Later.", m::text("Later."));
        if inherits {
            measured.pages[0].slots[1].frame.as_mut().unwrap().y = 52.25;
        }
        let captured = capture(&deck, &measured);
        let derived = test_support::derive(&captured).unwrap().0;
        assert!(derived
            .design()
            .first_layout()
            .placeholders()
            .iter()
            .any(|p| p.name.as_str() == "body"));
        assert_eq!(
            derived.pages()[0].slots()[1].geometry(),
            if inherits {
                layout::SlotGeometry::Inherited
            } else {
                layout::SlotGeometry::Override(
                    Rect::from_px(measured.pages[0].slots[1].frame.unwrap()).unwrap(),
                )
            }
        );
        assert!(derived.pages()[0].slots()[1].groups().is_empty());
        assert_eq!(
            derived.pages()[1].slots()[1].geometry(),
            layout::SlotGeometry::Inherited
        );
        assert_eq!(derived.pages()[1].slots()[1].text_fragments().count(), 1);
    }
}

#[test]
fn pptx_slot_override_frame_cannot_round_to_zero_emu() {
    let deck =
        m::render("---\npublic_reveal: steps\n---\n# One\n\n::: {reveal}\n\nLater.\n\n:::\n");
    for dimension in ["w", "h"] {
        let mut first = m::page("one", 0, vec![], vec![]);
        first["slots"][0]["frame"][dimension] = json!(0.000001);
        let measured = m::measurement(vec![
            first,
            m::page(
                "one",
                1,
                vec![m::fragment("body:0", m::text("Later."))],
                vec![],
            ),
        ]);
        let captured = capture(&deck, &measured);
        let error = test_support::derive(&captured).unwrap_err();
        assert!(matches!(&error, layout::LayoutDerivationError::Conversion {
            layout, location:peitho_core::pptx::measure::MeasurementLocation::Slot { key, step:0, slot }, ..
        } if layout == "measurement" && key == "one" && slot == "title"));
        assert!(
            error
                .to_string()
                .contains("rectangle size must be positive"),
            "{error}"
        );
    }
}

#[test]
fn pptx_fragment_frame_cannot_round_to_zero_emu() {
    let deck = m::render("# One\n\nBody.\n");
    for dimension in ["w", "h"] {
        let mut page = m::page(
            "one",
            0,
            vec![m::fragment("body:0", m::text("Body."))],
            vec![],
        );
        page["slots"][1]["fragments"][0]["rect"][dimension] = json!(0.000001);
        let measured = m::measurement(vec![page]);
        let captured = capture(&deck, &measured);
        let error = test_support::derive(&captured).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("rectangle size must be positive"),
            "{error}"
        );
    }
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
    let derived = test_support::derive(&captured).unwrap().0;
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
fn pptx_step_page_number_without_voting_defaults_is_a_located_invariant() {
    let deck = m::render("---\npublic_reveal: steps\npage_numbers: current\n---\n# One\n\n::: {reveal}\n\nLater.\n\n:::\n");
    let mut first = m::page("one", 0, vec![], vec![]);
    first["pageNumber"] = json!({"rect":m::rect(),"text":{"prefix":"","number":"1","suffix":""},"style":m::style(),"align":"right","softWrapped":false,"linePitchPx":30});
    let measured = m::measurement(vec![
        first,
        m::page(
            "one",
            1,
            vec![m::fragment("body:0", m::text("Later."))],
            vec![],
        ),
    ]);
    let captured = capture(&deck, &measured);
    let error = test_support::derive(&captured).unwrap_err();
    assert!(matches!(&error, layout::LayoutDerivationError::Invariant {
        layout, location:peitho_core::pptx::measure::MeasurementLocation::PageNumber {key,step:0}, ..
    } if layout == "measurement" && key == "one"));
    assert!(error
        .to_string()
        .contains("page number has no layout defaults"));
}

#[test]
fn pptx_slot_conversion_error_keeps_slot_location_and_original_source() {
    use std::error::Error;
    let deck = m::render("# One\n");
    let mut page = m::page("one", 0, vec![], vec![]);
    page["slots"][0]["frame"]["w"] = json!(1e9);
    let measured = m::measurement(vec![page]);
    let captured = capture(&deck, &measured);
    let error = test_support::derive(&captured).unwrap_err();
    assert!(matches!(&error, layout::LayoutDerivationError::Conversion {
        layout, location:peitho_core::pptx::measure::MeasurementLocation::Slot {key,step:0,slot}, ..
    } if layout == "measurement" && key == "one" && slot == "title"));
    let rect_error = error.source().unwrap();
    assert!(rect_error.to_string().contains("rectangle width"));
    assert!(rect_error.source().unwrap().to_string().contains("outside"));
}

#[test]
fn pptx_only_the_selected_background_requires_an_opaque_dominant_pixel() {
    let deck = m::render("# One\n\n---\n\n# Two\n\n---\n\n# Three\n");
    let measured = m::measurement(
        ["one", "two", "three"]
            .into_iter()
            .map(|key| m::page(key, 0, vec![], vec![]))
            .collect(),
    );
    let plan = CapturePlan::new(validate_measurement(&deck, &measured).unwrap(), 1.0).unwrap();
    let mut results = m::capture_results(&plan);
    for (id, background) in &mut results.backgrounds {
        background.diagnostics.clear();
        background.png = m::capture_png_color(
            1280,
            720,
            true,
            if id.key == "one" {
                [1, 2, 3, 100]
            } else {
                [3, 4, 5, 255]
            },
        );
    }
    let captured = plan.complete(results).unwrap();
    assert_eq!(
        test_support::derive(&captured)
            .unwrap()
            .0
            .design()
            .theme()
            .colors
            .light1,
        OpaqueColor::new(3, 4, 5)
    );
    let plan = CapturePlan::new(validate_measurement(&deck, &measured).unwrap(), 1.0).unwrap();
    let mut results = m::capture_results(&plan);
    for background in results.backgrounds.values_mut() {
        background.diagnostics.clear();
        background.png = m::capture_png_color(1280, 720, true, [1, 2, 3, 100]);
    }
    let captured = plan.complete(results).unwrap();
    assert!(test_support::derive(&captured)
        .unwrap_err()
        .to_string()
        .contains("dominant background pixel must be opaque"));
}

#[test]
fn pptx_root_only_font_warnings_are_deferred_until_the_family_reaches_the_design() {
    use peitho_core::pptx::{capture::DiagnosticKind, design::Typeface};
    let deck = m::render("# One\n\n---\n\n# Two\n\n---\n\n# Three\n");
    let pages = ["one", "two", "three"]
        .into_iter()
        .enumerate()
        .map(|(i, key)| {
            let mut page = m::page(key, 0, vec![], vec![]);
            page["rootStyle"]["style"]["fontFamily"] = json!(if i == 0 {
                "Losing Root"
            } else {
                "Winning Root"
            });
            page
        })
        .collect();
    let measured = m::measurement(pages);
    let plan = CapturePlan::new(validate_measurement(&deck, &measured).unwrap(), 1.0).unwrap();
    let mut results = m::capture_results(&plan);
    for (id, report) in &mut results.fonts {
        if id.css_family.ends_with("Root") {
            report.fonts[0].font.family = Typeface::new(format!(".{}", id.css_family)).unwrap();
            report.fonts[0].font.custom = true;
        }
    }
    for background in results.backgrounds.values_mut() {
        background.diagnostics.clear();
    }
    let captured = plan.complete(results).unwrap();
    assert!(!captured.diagnostics().iter().any(|d| matches!(&d.kind,
        DiagnosticKind::CustomFont {family} | DiagnosticKind::PrivateSystemFont {family} if family.ends_with("Root"))));
    let (derived, diagnostics) = test_support::derive(&captured).unwrap();
    assert_eq!(
        derived.design().theme().fonts.minor.latin.as_str(),
        ".Winning Root"
    );
    assert!(!diagnostics.iter().any(|d| matches!(&d.kind,
        DiagnosticKind::CustomFont {family} | DiagnosticKind::PrivateSystemFont {family} if family == ".Losing Root")));
    assert_eq!(diagnostics.iter().filter(|d| matches!(&d.kind,
        DiagnosticKind::CustomFont {family} | DiagnosticKind::PrivateSystemFont {family} if family == ".Winning Root")).count(), 2);
}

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
fn pptx_root_family_used_later_in_content_keeps_its_content_warning() {
    use peitho_core::pptx::{
        capture::DiagnosticKind, design::Typeface, measure::MeasurementLocation,
    };
    let deck = m::render("# One\n\n---\n\n# Two\n\n---\n\n# Three\n");
    let mut pages: Vec<_> = ["one", "two", "three"]
        .into_iter()
        .map(|key| {
            let mut page = m::page(key, 0, vec![], vec![]);
            page["rootStyle"]["style"]["fontFamily"] = json!(if key == "one" {
                "Shared Root"
            } else {
                "Winning Root"
            });
            page
        })
        .collect();
    pages[1]["slots"][0]["fragments"][0]["content"]["paragraphs"][0]["runs"][0]["style"]
        ["fontFamily"] = json!("Shared Root");
    let measured = m::measurement(pages);
    let plan = CapturePlan::new(validate_measurement(&deck, &measured).unwrap(), 1.0).unwrap();
    let mut results = m::capture_results(&plan);
    for (id, report) in &mut results.fonts {
        if id.css_family.ends_with("Root") {
            report.fonts[0].font.family = Typeface::new(format!(".{}", id.css_family)).unwrap();
            report.fonts[0].font.custom = true;
        }
    }
    for background in results.backgrounds.values_mut() {
        background.diagnostics.clear();
    }
    let captured = plan.complete(results).unwrap();
    let warnings: Vec<_> = captured.diagnostics().iter().filter(|d| matches!(&d.kind,
        DiagnosticKind::CustomFont {family} | DiagnosticKind::PrivateSystemFont {family} if family == ".Shared Root")).collect();
    assert_eq!(warnings.len(), 2);
    assert!(warnings.iter().all(|warning| matches!(&warning.location,
        MeasurementLocation::Fragment {key, step:0, slot, fragment, ..} if key == "two" && slot == "title" && fragment == "title:0")));
    let (derived, diagnostics) = test_support::derive(&captured).unwrap();
    assert_eq!(
        derived.design().root_style().fonts.latin.as_str(),
        ".Winning Root"
    );
    assert!(!diagnostics.iter().any(|d| matches!(&d.kind,
        DiagnosticKind::CustomFont {family} | DiagnosticKind::PrivateSystemFont {family} if family == ".Shared Root")));
}

#[test]
fn pptx_empty_slots_do_not_outvote_one_filled_body_on_four_pages() {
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
    let (derived, diagnostics) = test_support::derive(&captured).unwrap();
    let placeholders = derived.design().first_layout().placeholders();
    let body = placeholders
        .iter()
        .find(|p| p.name.as_str() == "body")
        .unwrap();
    assert_eq!(
        body.frame,
        Rect {
            x: 195263,
            y: 497681,
            width: 5715000,
            height: 838200
        }
    );
    assert!(derived
        .pages()
        .iter()
        .flat_map(|page| page.slots())
        .all(|slot| !matches!(slot.geometry(), layout::SlotGeometry::Override(_))));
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
    for page in captured.measurement().pages() {
        for slot in page.slots() {
            assert_eq!(slot.frame().is_none(), slot.source().fragments().is_empty());
        }
    }
}

#[test]
fn pptx_layout_modes_count_fully_revealed_slides_once_despite_nine_steps() {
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
            page["slots"][0]["fragments"][0]["rect"]["x"] = json!(if step == 9 { 108 } else { 58 });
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
        page["slots"][0]["fragments"][0]["rect"]["x"] = json!(208);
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
    let derived = test_support::derive(&captured).unwrap().0;
    let title = &derived.design().first_layout().placeholders()[0];
    assert_eq!(title.frame.x, 200 * 9525);
    assert_eq!(
        title.content.text_styles().unwrap().first().font_size.get(),
        1838
    );
    assert_eq!(
        derived.design().theme().fonts.minor.latin.as_str(),
        "Resolved Plain Root"
    );
    assert!(derived.pages()[..10].iter().all(|page| matches!(
        page.slots()[0].geometry(),
        layout::SlotGeometry::Override(_)
    ) && page.background().is_some()));
    assert!(derived.pages()[10..]
        .iter()
        .all(
            |page| page.slots()[0].geometry() == layout::SlotGeometry::Inherited
                && page.background().is_none()
        ));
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
    let derived = test_support::derive(&captured).unwrap().0;
    assert_eq!(
        derived.design().first_layout().placeholders()[1]
            .content
            .text_styles()
            .unwrap()
            .first()
            .bullet_color,
        None
    );
    let bytes =
        test_support::build_design(derived.design(), |package, _| Ok(package.finish().unwrap()))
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

#[test]
fn pptx_theme_colours_come_from_runs_and_the_most_used_layout_background() {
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
            m::run(&"transparent gradient text".repeat(100)),
            m::run("background"),
        ];
        runs[0]["style"]["color"] = m::color(200, 40, 20, 0.5);
        runs[1]["style"]["color"] = m::color(0, 0, 180, 1.0);
        runs[2]["style"]["color"] = m::color(180, 0, 0, 1.0);
        runs[3]["style"]["color"] = m::color(0, 120, 0, 1.0);
        runs[3]["href"] = json!("https://example.com");
        runs[4]["style"]["color"] = m::color(200, 100, 50, 0.0);
        runs[4]["href"] = json!("https://example.com/transparent");
        runs[5]["style"]["color"] = m::color(20, 40, 60, 1.0);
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
    let derived = test_support::derive(&captured).unwrap().0;
    let colours = &derived.design().theme().colors;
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
    let derived = test_support::derive(&captured).unwrap().0;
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
fn pptx_page_number_wrap_votes_by_page_with_first_occurrence_breaking_ties() {
    use design::BodyWrap;
    for (wrapped, expected) in [
        (vec![false], BodyWrap::NoWrap),
        (vec![true], BodyWrap::Square),
        (vec![false, true], BodyWrap::NoWrap),
        (vec![true, false], BodyWrap::Square),
        (vec![true, false, false], BodyWrap::NoWrap),
        (vec![false, true, true], BodyWrap::Square),
    ] {
        let names = ["One", "Two", "Three"];
        let source = format!(
            "---\npage_numbers: current\n---\n{}",
            names[..wrapped.len()]
                .iter()
                .map(|name| format!("# {name}\n"))
                .collect::<Vec<_>>()
                .join("\n---\n\n")
        );
        let pages = wrapped.iter().enumerate().map(|(index, soft_wrapped)| {
            let mut page = m::page(&names[index].to_lowercase(), 0, vec![], vec![]);
            page["pageNumber"] = json!({"rect":m::rect(),"text":{"prefix":"","number":(index+1).to_string(),"suffix":""},
                "style":m::style(),"align":"right","linePitchPx":23.25,"softWrapped":soft_wrapped});
            page
        }).collect();
        let deck = m::render(&source);
        let measured = m::measurement(pages);
        let captured = capture(&deck, &measured);
        let derived = test_support::derive(&captured).unwrap().0;
        assert_eq!(
            derived.design().first_layout().page_number().unwrap().wrap,
            expected,
            "{wrapped:?}"
        );
        for (page, soft_wrapped) in derived.pages().iter().zip(wrapped) {
            let number = page.page_number().unwrap();
            assert_eq!(
                number.wrap(),
                if soft_wrapped {
                    BodyWrap::Square
                } else {
                    BodyWrap::NoWrap
                }
            );
            assert!(number.transform().is_none());
            assert!(number.style().alignment().is_none());
            assert!(number.run_style().font_size().is_none());
        }
    }
}

#[test]
fn pptx_page_number_wrap_votes_only_fully_revealed_pages() {
    use design::BodyWrap;
    let deck = m::render("---\npublic_reveal: steps\npage_numbers: current\n---\n# One\n\n::: {reveal}\n\nLater.\n\n:::\n\n---\n\n# Two\n");
    let mut pages = vec![
        m::page("one", 0, vec![], vec![]),
        m::page(
            "one",
            1,
            vec![m::fragment("body:0", m::text("Later."))],
            vec![],
        ),
        m::page("two", 0, vec![], vec![]),
    ];
    for (index, page) in pages.iter_mut().enumerate() {
        page["pageNumber"] = json!({"rect":m::rect(),"text":{"prefix":"","number":if index < 2 { "1" } else { "2" },"suffix":""},
            "style":m::style(),"align":"right","linePitchPx":23.25,"softWrapped":index != 1});
    }
    let measured = m::measurement(pages);
    let captured = capture(&deck, &measured);
    let derived = test_support::derive(&captured).unwrap().0;
    assert_eq!(
        derived.design().first_layout().page_number().unwrap().wrap,
        BodyWrap::NoWrap
    );
    assert_eq!(
        derived.pages()[0].page_number().unwrap().wrap(),
        BodyWrap::Square
    );
    assert_eq!(
        derived.pages()[1].page_number().unwrap().wrap(),
        BodyWrap::NoWrap
    );
}

#[test]
fn pptx_page_number_metrics_use_checked_values_and_allow_independent_overrides() {
    use peitho_core::pptx::design::TextAlignment;
    let deck = m::render("---\npage_numbers: current\n---\n# One\n\n---\n\n# Two\n\n---\n\n# Three\n\n---\n\n# Four\n");
    let mut pages: Vec<_> = ["one", "two", "three", "four"].into_iter().enumerate().map(|(i,key)| {
        let mut page = m::page(key,0,vec![],vec![]);
        page["pageNumber"] = json!({"rect":{"x":100,"y":600,"w":80,"h":24},"text":{"prefix":"","number":(i+1).to_string(),"suffix":""},"style":m::style(),"align":"right","softWrapped":false,"linePitchPx":23.25});
        page
    }).collect();
    pages[2]["pageNumber"]["rect"] = json!({"x":110,"y":610,"w":90,"h":28});
    pages[2]["pageNumber"]["align"] = json!("center");
    pages[2]["pageNumber"]["linePitchPx"] = json!(32.5);
    pages[2]["pageNumber"]["style"]["sizePx"] = json!(18);
    pages[3]["pageNumber"]["rect"]["h"] = json!(20);
    let measured = m::measurement(pages);
    let captured = capture(&deck, &measured);
    let (derived, _) = test_support::derive(&captured).unwrap();
    let default = derived.design().first_layout().page_number().unwrap();
    assert_eq!(default.style.alignment, TextAlignment::Right);
    assert_eq!(default.style.line_spacing.get(), 1744);
    assert_eq!(default.frame.height, 24 * 9525);
    let number = derived.pages()[0].page_number().unwrap();
    assert!(
        number.style().alignment().is_none()
            && number.style().line_spacing().is_none()
            && number.run_style().font_size().is_none()
    );
    let number = derived.pages()[2].page_number().unwrap();
    assert_eq!(
        number.transform().unwrap(),
        Rect::from_px(measured.pages[2].page_number.as_ref().unwrap().rect).unwrap()
    );
    assert_eq!(number.style().alignment(), Some(TextAlignment::Center));
    assert_eq!(number.style().line_spacing().unwrap().get(), 2438);
    assert_eq!(number.run_style().font_size().unwrap().get(), 1350);
    assert!(derived.pages()[3]
        .page_number()
        .unwrap()
        .transform()
        .is_none());
}

#[test]
fn pptx_absent_placeholder_style_uses_modal_root_metrics_and_font() {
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
                "align":"left","softWrapped":false,"level":0,"list":null,"marginLeftPx":0,"marginRightPx":0,"spaceBeforePx":0,"linePitchPx":30.31,"runs":[]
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
    let (derived, _) = test_support::derive(&captured).unwrap();
    assert_eq!(
        derived.design().theme().fonts.minor.latin.as_str(),
        "Resolved Root"
    );
    let code = derived
        .design()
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
fn pptx_missing_background_is_rejected_at_capture_completion() {
    use peitho_core::pptx::measure::MeasurementLocation;
    let deck = m::render("# Two\n");
    let measured = m::measurement(vec![m::page("two", 0, vec![], vec![])]);
    let plan = CapturePlan::new(validate_measurement(&deck, &measured).unwrap(), 1.0).unwrap();
    let mut results = m::capture_results(&plan);
    results.backgrounds.clear();
    let error = plan.complete(results).unwrap_err();
    assert_eq!(
        error.location,
        MeasurementLocation::Page {
            key: "two".into(),
            step: 0
        }
    );
    assert_eq!(error.message, "missing background PNG");
}

#[test]
fn pptx_picture_corner_adjustment_accepts_half_side_with_emu_rounding_only() {
    use design::{CornerAdjustment, EmuExtent};
    for (side, radius) in [(100, 50), (85725, 42863)] {
        let frame = Rect {
            x: 0,
            y: 0,
            width: side,
            height: side,
        };
        assert_eq!(
            CornerAdjustment::from_radius(EmuExtent::new(radius).unwrap(), frame)
                .unwrap()
                .get(),
            50000
        );
        assert!(CornerAdjustment::from_radius(EmuExtent::new(radius + 1).unwrap(), frame).is_err());
    }
}

#[test]
fn pptx_mixed_placeholder_uses_its_group_height_even_when_layout_matches() {
    let measured = m::mixed();
    let deck = m::render(m::MIXED);
    let captured = capture(&deck, &measured);
    let (derived, _) = test_support::derive(&captured).unwrap();
    let body = &derived.pages()[0].slots()[1];
    assert!(body.groups().len() > 1);
    let layout::SlotGeometry::Override(frame) = body.geometry() else {
        panic!("a mixed placeholder must have its own measured height");
    };
    let peitho_core::pptx::measure::MeasuredContent::Text {
        paragraphs,
        text_end_px,
    } = &measured.pages[0].slots[1].fragments[0].content
    else {
        panic!("text")
    };
    assert_eq!(
        frame.height,
        design::EmuExtent::from_px(text_end_px - paragraphs[0].space_before_px)
            .unwrap()
            .get()
    );
}

#[test]
fn pptx_hidden_fragments_never_vote_for_geometry_fonts_or_styles() {
    use peitho_core::pptx::{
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
            peitho_core::pptx::measure::FontResolvedContent::Raster { .. }
        )));
    let derived = test_support::derive(&capture).unwrap().0;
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

#[test]
fn native_table_cell_boundaries_match_page_preflight() {
    use peitho_core::pptx::CELL_PADDING_ROUNDING_PX;
    let deck = m::render_with_layout_sources(
        "<!-- {\"key\":\"cell\"} -->\n| One |\n| --- |\n",
        "",
        &[(
            "measurement",
            "<section><slot name=\"body\" accepts=\"blocks\" arity=\"1\"></slot></section>",
        )],
    );
    for (case, top, bottom, padding_bottom, native) in [
        (
            "top outside",
            -CELL_PADDING_ROUNDING_PX - 1.0 / 64.0,
            30.0,
            0.0,
            false,
        ),
        ("top equal", -CELL_PADDING_ROUNDING_PX, 30.0, 0.0, false),
        ("top inside", -1.0 / 64.0, 30.0, 0.0, true),
        ("line bottom inside", 0.0, 30.0 - 1.0 / 64.0, 0.0, true),
        ("line bottom equal", 0.0, 30.0, 0.0, true),
        ("line bottom outside, native on main", 0.0, 60.0, 0.0, true),
        ("body bottom inside", 20.0 - 1.0 / 64.0, 50.0, 10.0, true),
        ("body bottom equal", 20.0, 50.0, 10.0, false),
        ("body bottom outside", 20.0 + 1.0 / 64.0, 50.0, 10.0, false),
    ] {
        let mut paragraph = m::paragraph("One");
        // Wire input after TextMeasurement.finish's shared gap rounding.
        paragraph["spaceBeforePx"] = json!(if top < 0.0 && top > -CELL_PADDING_ROUNDING_PX {
            0.0
        } else {
            top
        });
        paragraph["linePitchPx"] = json!(bottom - top);
        let rect = json!({"x":20.5,"y":40.25,"w":200.0,"h":30.0});
        let mut fragment = m::fragment(
            "body:0",
            json!({"kind":"table","columns":[200.0],
            "rows":[{"heightPx":30.0,"cells":[{"rect":rect,"padding":{"l":0.0,"t":0.0,"r":0.0,"b":padding_bottom},
                "fill":null,"borders":[null,null,null,null],"paragraphs":[paragraph]}]}]}),
        );
        fragment["rect"] = rect;
        let measured = m::measurement(vec![
            json!({"key":"cell","step":0,"rootStyle":m::root_style(),"pageNumber":null,
            "slots":[m::slot("body", vec![fragment]) ]}),
        ]);
        if let Err(error) = validate_measurement(&deck, &measured) {
            assert!(!native, "{case}: {error}");
            assert!(
                error.message.contains("paragraph space before"),
                "{case}: {error}"
            );
            continue;
        }
        let captured = capture(&deck, &measured);
        let result = test_support::derive(&captured);
        assert_eq!(result.is_ok(), native, "{case}: {result:?}");
        if let Ok((derived, _)) = result {
            let table = &derived.pages()[0].slots()[0];
            assert!(format!("{table:?}").contains("Table"), "{case}: {table:?}");
        }
    }
}
