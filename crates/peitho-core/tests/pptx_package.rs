#![allow(clippy::result_large_err)]

use peitho_core::export::measured::test_support::{self, CapturePlanTestExt};

use std::collections::{BTreeMap, BTreeSet};
use std::io::Cursor;

use peitho_core::{
    export::measured::media::MediaKind,
    pptx::package::{DesignBodies, DesignXml, Package, SplitXml},
};
use roxmltree::Document;
use zip::{CompressionMethod, DateTime, ZipArchive};

#[path = "support/pptx_package.rs"]
mod support;

use support::{assert_package_structure, change_xml, entries, zip_entries};
#[path = "support/pptx_fixtures.rs"]
mod fixtures;
#[path = "support/export_measure.rs"]
mod measurement_fixtures;

const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const THEME: &str = "<a:themeElements/>";
const NOTES_THEME: &str = "<a:themeElements/><a:extraClrSchemeLst/>";
const NOTES_MASTER: &str = "<p:cSld name=\"notes master\"/>";

fn planned_capture<'a>(
    deck: &'a peitho_core::Deck<peitho_core::Rendered>,
    measured: &'a peitho_core::export::measured::measure::ExportMeasurement,
) -> peitho_core::export::measured::capture::PlannedCapture<'a> {
    use peitho_core::export::measured::measure::validate_measurement;
    let plan = peitho_core::export::measured::test_support::capture_plan(
        validate_measurement(deck, measured).unwrap(),
        1.0,
    )
    .unwrap();
    let mut results = measurement_fixtures::capture_results(&plan);
    for background in results.backgrounds.values_mut() {
        background.diagnostics.clear();
    }
    plan.complete(results).unwrap()
}

#[test]
fn pptx_layout_modes_inherit_and_override_deterministically() {
    use measurement_fixtures as m;
    use peitho_core::export::measured::{design::*, layout, measure::validate_measurement};
    use serde_json::json;

    let source = concat!(
        "---\npage_numbers: current\n---\n",
        "<!-- {\"key\":\"first\",\"layout\":\"measurement\"} -->\n# Short\n\nA\n\n---\n\n",
        "<!-- {\"key\":\"second\",\"layout\":\"measurement\"} -->\n# A much longer title\n\nB\n\n---\n\n",
        "<!-- {\"key\":\"third\",\"layout\":\"measurement\"} -->\n# Shift one\n\n---\n\n",
        "<!-- {\"key\":\"fourth\",\"layout\":\"measurement\"} -->\n# Shift two\n\n---\n\n",
        "<!-- {\"key\":\"last\",\"layout\":\"other\"} -->\n# Last\n"
    );
    let deck = m::render_with_layouts(source, "", &["unused", "other", "measurement"]);
    let mut pages: Vec<_> = ["first", "second", "third", "fourth", "last"]
        .into_iter()
        .enumerate()
        .map(|(i, key)| {
            m::page(
                key,
                0,
                if i < 2 {
                    vec![m::fragment("body:0", m::text("body"))]
                } else {
                    vec![]
                },
                vec![],
            )
        })
        .collect();
    for (i, height) in [30.0, 200.0, 900.0, 1000.0, 50.0].into_iter().enumerate() {
        pages[i]["slots"][0]["frame"]["h"] = json!(height);
    }
    pages[1]["slots"][0]["frame"]["x"] = json!(20.5000001);
    pages[2]["slots"][0]["frame"]["x"] = json!(50.0);
    pages[2]["slots"][0]["fragments"][0]["rect"]["x"] = json!(58.0);
    pages[3]["slots"][0]["frame"]["x"] = json!(50.0);
    pages[3]["slots"][0]["fragments"][0]["rect"]["x"] = json!(58.0);
    pages[1]["slots"][0]["fragments"][0]["content"]["paragraphs"][0]["runs"][0]["style"]
        ["sizePx"] = json!(24.500001);
    pages[1]["slots"][0]["fragments"][0]["content"]["paragraphs"][0]["linePitchPx"] = json!(30.3);

    let mut a = m::run("日");
    a["style"]["sizePx"] = json!(20.0);
    a["style"]["bold"] = json!(true);
    let mut b = m::run("bbbb語");
    b["style"]["fontFamily"] = json!("Other CSS");
    b["style"]["color"] = m::color(90, 80, 70, 0.5);
    b["style"]["italic"] = json!(true);
    let mut c = m::run("c日本c");
    c["style"]["sizePx"] = json!(24.500001);
    c["style"]["bold"] = json!(true);
    c["style"]["underline"] = json!(true);
    c["style"]["strike"] = json!(true);
    c["style"]["letterSpacingPx"] = json!(-0.5);
    c["style"]["baselineShift"] = json!("super");
    c["style"]["highlight"] = m::color(1, 2, 3, 0.25);
    c["href"] = json!("https://example.com/");
    for (i, runs) in [json!([a, b]), json!([c])].into_iter().enumerate() {
        let paragraph = &mut pages[i]["slots"][1]["fragments"][0]["content"]["paragraphs"][0];
        paragraph["runs"] = runs;
        paragraph["align"] = json!(if i == 0 { "right" } else { "center" });
        paragraph["marginLeftPx"] = json!(if i == 0 { 10.5 } else { 20.0 });
        paragraph["spaceBeforePx"] = json!(if i == 0 { 2.5 } else { 3.0 });
        paragraph["linePitchPx"] = json!(if i == 0 { 30.31 } else { 40.0 });
    }
    // Enabled measured numbers contribute their own geometry and resolved style.
    for (i, page) in pages.iter_mut().enumerate().take(2) {
        page["pageNumber"] = json!({"rect": {"x":1100.5,"y":680,"w":40,"h":20 + i}, "text":{"prefix":"","number":(i+1).to_string(),"suffix":""},"style":m::style(),"align":"right","softWrapped":false,"linePitchPx":23.25});
    }
    let measured = m::measurement(pages);
    let plan = peitho_core::export::measured::test_support::capture_plan(
        validate_measurement(&deck, &measured).unwrap(),
        1.0,
    )
    .unwrap();
    let mut results = m::capture_results(&plan);
    for report in results.fonts.values_mut() {
        report.fonts[0].font.family = ("Resolved first").into();
    }
    for (id, report) in &mut results.fonts {
        if id.script == peitho_core::export::measured::capture::FontScript::EastAsian {
            report.fonts[0].font.family = ("Resolved East Asian").into();
        } else if id.css_family == "Other CSS" {
            report.fonts[0].font.family = ("Resolved second").into();
        }
    }
    for background in results.backgrounds.values_mut() {
        background.diagnostics.clear();
    }
    // First and second are pixel-identical despite different PNG encodings.
    let ids: Vec<_> = plan
        .operations()
        .filter_map(|op| match op {
            peitho_core::export::measured::capture::CaptureOperation::Background(bg) => {
                Some(bg.id.clone())
            }
            peitho_core::export::measured::capture::CaptureOperation::Probe(_)
            | peitho_core::export::measured::capture::CaptureOperation::Raster(_) => None,
        })
        .collect();
    results.backgrounds.get_mut(&ids[1]).unwrap().png = m::capture_png(1280, 720, true);
    let first_bytes = results.backgrounds[&ids[0]].png.bytes().to_vec();
    assert_ne!(first_bytes, results.backgrounds[&ids[1]].png.bytes());
    for id in &ids[2..4] {
        let background = results.backgrounds.get_mut(id).unwrap();
        background.png = m::capture_png_color(1280, 720, false, [7, 8, 9, 255]);
    }
    let captured = plan.complete(results).unwrap();
    let derived = test_support::derive(&captured).unwrap().0;
    assert_eq!(derived, test_support::derive(&captured).unwrap().0);
    assert_eq!(
        derived
            .design()
            .layouts()
            .map(|l| l.name().as_str())
            .collect::<Vec<_>>(),
        ["measurement", "other"]
    );
    let first = derived.design().first_layout();
    assert_eq!(
        first
            .placeholders()
            .iter()
            .map(|p| p.name.as_str())
            .collect::<Vec<_>>(),
        ["title", "body"]
    );
    assert_eq!(first.background_png().unwrap().as_slice(), first_bytes);
    assert_eq!(
        first.placeholders()[0].frame,
        Rect {
            x: 195263,
            y: 497681,
            width: 5715000,
            height: 1790700
        }
    );
    assert!(derived.pages()[0].slots()[0].geometry() == layout::SlotGeometry::Inherited);
    assert!(derived.pages()[1].slots()[0].geometry() == layout::SlotGeometry::Inherited);
    assert!(matches!(
        derived.pages()[2].slots()[0].geometry(),
        layout::SlotGeometry::Override(Rect { x: 476250, .. })
    ));
    assert!(derived.pages()[0].background().is_none());
    assert!(derived.pages()[1].background().is_none());
    assert!(derived.pages()[2].background().is_some());
    let title = first.placeholders()[0]
        .content
        .text_styles()
        .unwrap()
        .first();
    assert_eq!(title.font_size.get(), 1838);
    assert_eq!(title.line_spacing.get(), 2273);
    assert!(
        derived.pages()[1].slots()[0]
            .paragraphs()
            .next()
            .unwrap()
            .style()
            .line_spacing()
            .is_none(),
        "30.3 and 30.31 px convert to the same line spacing"
    );
    let body = first.placeholders()[1]
        .content
        .text_styles()
        .unwrap()
        .first();
    assert_eq!(body.font_size.get(), 1838);
    assert_eq!(body.color, RgbColor::new(17, 34, 51));
    assert!(body.bold);
    assert!(!body.italic);
    assert_eq!(body.fonts.latin.as_str(), "Resolved first");
    assert_eq!(body.fonts.east_asian.as_str(), "Resolved East Asian");
    assert_eq!(body.alignment, TextAlignment::Right);
    assert_eq!(body.line_spacing.get(), 2273);
    assert_eq!(body.space_before.get(), 0);
    // An unwrapped right-aligned paragraph keeps its right anchor and opens left.
    assert_eq!(body.indent.margin_left(), 0);
    assert!(derived.pages()[1].slots()[0]
        .paragraphs()
        .next()
        .unwrap()
        .runs()[0]
        .style()
        .font_size()
        .is_none());
    let run = &derived.pages()[1].slots()[1]
        .paragraphs()
        .next()
        .unwrap()
        .runs()[0];
    assert!(run.style().font_size().is_none());
    assert_eq!(run.style().letter_spacing().unwrap().get(), -38);
    assert!(run.style().underline() && run.style().strike());
    assert_eq!(run.style().highlight().unwrap().alpha().get(), 25000);
    assert!(run.link().is_some());
    assert_eq!(first.page_number().unwrap().frame.height, 200025);
    assert_eq!(derived.pages()[0].page_number().unwrap().transform(), None);
    assert!(derived.pages()[2].page_number().is_none());
    let bytes = peitho_core::pptx::test_support::build_design(derived.design(), |package, _| {
        Ok(package.finish().unwrap())
    })
    .unwrap();
    support::assert_package_valid(&bytes).unwrap();
    let layout_xml = xml(&entries(&bytes), "ppt/slideLayouts/slideLayout1.xml");
    assert!(layout_xml.contains("sz=\"1838\""));
    assert!(layout_xml.contains("<a:spcPts val=\"2273\"/>"));
    assert_list_layout_modes();
    assert_independent_indent_modes();
    assert_reveal_list_fallback();
    assert_list_continuation_indents();
    assert_converted_native_content();
}

fn assert_list_continuation_indents() {
    use measurement_fixtures as m;
    use peitho_core::export::measured::design::*;
    use serde_json::json;
    let deck = m::render("# List\n\n1. one\n\n   continuation paragraph\n\n2. two\n");
    let mut continuation = m::item("continuation paragraph", 0, true, None);
    continuation["list"]["continuation"] = json!(true);
    let measured = m::measurement(vec![m::page(
        "list",
        0,
        vec![m::fragment(
            "body:0",
            json!({"kind":"text","paragraphs":[m::item("one",0,true,Some(1)),continuation,m::item("two",0,true,None)]}),
        )],
        vec![],
    )]);
    let captured = planned_capture(&deck, &measured);
    let derived = test_support::derive(&captured).unwrap().0;
    let style = derived.design().first_layout().placeholders()[1]
        .content
        .text_styles()
        .unwrap()
        .first();
    assert_eq!(
        style.indent.first_line(),
        0,
        "a continuation has no bullet to hang"
    );
    assert_eq!(style.bullet, Bullet::None);
    let paragraphs: Vec<_> = derived.pages()[0].slots()[1].paragraphs().collect();
    assert!(paragraphs[1].style().first_line().is_none());
    assert_eq!(paragraphs[0].style().first_line().unwrap().get(), -233363);
    assert!(
        matches!(paragraphs[0].style().bullet(), Some(Bullet::AutoNumber { start_at, .. }) if start_at.get() == 1)
    );
    assert!(paragraphs[1].style().bullet().is_none());
    assert!(
        matches!(paragraphs[2].style().bullet(), Some(Bullet::AutoNumber { start_at, .. }) if start_at.get() == 2)
    );
    for start in [0, 32768] {
        let deck = m::render(&format!("# Background\n\n{start}. kept as pixels\n"));
        let mut paragraph = m::item("kept as pixels", 0, false, None);
        paragraph["list"]["marker"] = json!({"style":"none"});
        let measured = m::measurement(vec![m::page(
            "background",
            0,
            vec![m::fragment(
                "body:0",
                json!({"kind":"text","paragraphs":[paragraph]}),
            )],
            vec![],
        )]);
        let captured = planned_capture(&deck, &measured);
        let derived = test_support::derive(&captured).unwrap().0;
        let style = derived.design().first_layout().placeholders()[1]
            .content
            .text_styles()
            .unwrap()
            .first();
        assert_eq!(style.indent.first_line(), 0);
        assert_eq!(style.bullet, Bullet::None);
        let paragraph = derived.pages()[0].slots()[1].paragraphs().next().unwrap();
        assert!(paragraph.style().bullet().is_none());
        assert!(paragraph.style().first_line().is_none());
    }
}

fn assert_independent_indent_modes() {
    use measurement_fixtures as m;
    use peitho_core::export::measured::design::*;
    use serde_json::json;
    let deck = m::render("# Independent\n\n- aaaa\n- bbb\n- ccc\n");
    let paragraphs: Vec<_> = [("aaaa", 10.0, 1.0), ("bbb", 10.0, 2.0), ("ccc", 20.0, 2.0)]
        .into_iter()
        .map(|(text, margin, hanging)| {
            let mut p = m::item(text, 0, false, None);
            p["marginLeftPx"] = json!(margin);
            p["list"]["hangingPx"] = json!(hanging);
            p
        })
        .collect();
    let measured = m::measurement(vec![m::page(
        "independent",
        0,
        vec![m::fragment(
            "body:0",
            json!({"kind":"text","paragraphs":paragraphs}),
        )],
        vec![],
    )]);
    let captured = planned_capture(&deck, &measured);
    let derived = test_support::derive(&captured).unwrap().0;
    let style = derived.design().first_layout().placeholders()[1]
        .content
        .text_styles()
        .unwrap()
        .first();
    assert_eq!(style.indent, ParagraphIndent::new(95250, -19050).unwrap());
    let paragraphs: Vec<_> = derived.pages()[0].slots()[1].paragraphs().collect();
    assert!(paragraphs[0].style().margin_left().is_none());
    assert_eq!(paragraphs[0].style().first_line().unwrap().get(), -9525);
    assert!(paragraphs[1].style().first_line().is_none());
    assert_eq!(paragraphs[2].style().margin_left().unwrap().get(), 190500);
}

fn assert_reveal_list_fallback() {
    use measurement_fixtures as m;
    use peitho_core::export::measured::design::Bullet;
    use serde_json::json;
    let deck=m::render("---\npublic_reveal: steps\n---\n# Limit\n\n::: {reveal}\n\n32767. one\n32768. two\n\n:::\n");
    let body = |count| {
        let paragraphs = [m::item("one", 0, true, Some(32767)), background_item("two")]
            .into_iter()
            .take(count)
            .collect::<Vec<_>>();
        vec![m::fragment(
            "body:0",
            json!({"kind":"text","paragraphs":paragraphs}),
        )]
    };
    let measured = m::measurement(vec![
        m::page("limit", 0, vec![], vec![]),
        m::page("limit", 1, body(1), vec![]),
        m::page("limit", 2, body(2), vec![]),
    ]);
    let captured = planned_capture(&deck, &measured);
    let derived = test_support::derive(&captured).unwrap().0;
    let inherited = derived.design().first_layout().placeholders()[1]
        .content
        .text_styles()
        .unwrap()
        .first();
    for page in &derived.pages()[1..] {
        let first = page.slots()[1].paragraphs().next().unwrap();
        assert!(
            matches!(first.style().bullet().unwrap_or(inherited.bullet), Bullet::AutoNumber { start_at, .. } if start_at.get() == 32767)
        );
    }
}

fn assert_converted_native_content() {
    use measurement_fixtures as m;
    use peitho_core::export::measured::layout::{ContentOverrides, ShapeGeometry};
    let source = m::RICH.replace(
        "Text with `code` and [link](https://example.com).\n\n> Quote.\n\n",
        "",
    );
    let deck = m::render(&source);
    let mut measured = m::rich();
    let mut quote = measured.pages[0].slots[1].fragments[1].clone();
    measured.pages[0].slots[1].fragments.drain(..2);
    for (index, fragment) in measured.pages[0].slots[1].fragments.iter_mut().enumerate() {
        fragment.id = format!("body:{index}");
    }
    let captured = planned_capture(&deck, &measured);
    let derived = test_support::derive(&captured).unwrap().0;
    let page = &derived.pages()[0];
    let ContentOverrides::Table { table, .. } = &page.slots()[1]
        .content_fragments()
        .next()
        .unwrap()
        .content()
    else {
        panic!("table retained")
    };
    assert_eq!(table.columns()[0].get(), 2859881);
    assert_eq!(table.rows()[0].height().get(), 347662);
    assert_eq!(table.rows()[0].cells()[0].padding()[0].get(), 11906);
    assert_eq!(
        table.rows()[0].cells()[0].borders()[1]
            .as_ref()
            .unwrap()
            .width()
            .get(),
        14288
    );
    assert_eq!(
        page.slots()[2]
            .text_fragments()
            .next()
            .unwrap()
            .box_style()
            .geometry(),
        ShapeGeometry::RoundRect(
            peitho_core::export::measured::design::CornerAdjustment::new(7423).unwrap()
        )
    );
    assert!(matches!(
        page.slots()[3]
            .content_fragments()
            .next()
            .unwrap()
            .content(),
        ContentOverrides::Picture { .. }
    ));
    let ContentOverrides::Raster {
        frame, placement, ..
    } = &page.slots()[3]
        .content_fragments()
        .nth(1)
        .unwrap()
        .content()
    else {
        panic!("raster retained")
    };
    assert_eq!(placement.x, 152400);
    assert_eq!(placement.y, 304800);
    assert_ne!(
        *placement, *frame,
        "ink clip survives separately from border box"
    );
    // Text retains independent decoration alongside native content shapes.
    let deck = m::render("# Quote\n\n> Quote.\n");
    let mut measured = m::measurement(vec![m::page(
        "quote",
        0,
        vec![m::fragment("body:0", m::text("Quote."))],
        vec![],
    )]);
    quote.id = "body:0".into();
    measured.pages[0].slots[1].fragments[0] = quote;
    let captured = planned_capture(&deck, &measured);
    let derived = test_support::derive(&captured).unwrap().0;
    assert_eq!(
        derived.pages()[0].slots()[1]
            .text_fragments()
            .next()
            .unwrap()
            .decorations()
            .len(),
        1
    );
}

fn assert_list_layout_modes() {
    use measurement_fixtures as m;
    use peitho_core::export::measured::design::*;
    use serde_json::json;
    let deep = (0..10)
        .map(|level| format!("{}- d\n", "    ".repeat(level)))
        .collect::<String>();
    let source = format!(
        "# Lists\n\n1. aaaaaaaaaaaaaaaaaaaa\n   - bb\n2. ccc\n\nbreak\n\n32767. x\n32768. y\n\nbreak\n\n{deep}"
    );
    let deck = m::render(&source);
    let mut regular = vec![
        m::item("aaaaaaaaaaaaaaaaaaaa", 0, true, Some(1)),
        m::item("bb", 1, false, None),
        m::item("ccc", 0, true, None),
    ];
    regular[1]["runs"][0]["style"]["sizePx"] = json!(36.0);
    regular[1]["list"]["marker"]["style"] = json!("circle");
    regular[1]["list"]["marker"]["color"] = m::color(80, 90, 100, 0.25);
    let overflow = vec![m::item("x", 0, true, Some(32767)), background_item("y")];
    let mut deep: Vec<_> = (0..10)
        .map(|level| m::item("d", level, false, None))
        .collect();
    deep[9]["runs"][0]["text"] = json!("z".repeat(1000));
    deep[9]["runs"][0]["style"]["sizePx"] = json!(90.0);
    deep[9]["list"]["marker"]["style"] = json!("square");
    let measured = m::measurement(vec![m::page(
        "lists",
        0,
        vec![
            m::fragment("body:0", json!({"kind":"text","paragraphs":regular})),
            m::fragment("body:1", m::text("break")),
            m::fragment("body:2", json!({"kind":"text","paragraphs":overflow})),
            m::fragment("body:3", m::text("break")),
            m::fragment("body:4", json!({"kind":"text","paragraphs":deep})),
        ],
        vec![],
    )]);
    let captured = planned_capture(&deck, &measured);
    let derived = test_support::derive(&captured).unwrap().0;
    let body = &derived.design().first_layout().placeholders()[1];
    let styles = body.content.text_styles().unwrap();
    assert_eq!(styles.levels().count(), 9);
    assert_eq!(styles.first().font_size.get(), 1838);
    assert_eq!(
        styles.first().bullet,
        Bullet::AutoNumber {
            scheme: NumberingScheme::DecimalPeriod,
            start_at: BulletStart::new(1).unwrap()
        },
        "the dominant native list style wins over background markers"
    );
    assert_eq!(styles.deeper()[0].font_size.get(), 2700);
    assert!(styles.deeper()[1..]
        .iter()
        .all(|style| style.font_size.get() == 1838));
    assert_eq!(
        styles.deeper()[7].bullet,
        Bullet::Character(BulletCharacter::new('•').unwrap())
    );
    assert_eq!(styles.deeper()[0].indent.first_line(), -233363);
    assert_eq!(
        styles.deeper()[0].bullet_color,
        Some(
            RgbColor::from_measurement(peitho_core::export::measured::measure::MeasuredColor {
                r: 80,
                g: 90,
                b: 100,
                a: 0.25
            })
            .unwrap()
        )
    );
    assert_eq!(
        styles.deeper()[0].bullet,
        Bullet::Character(BulletCharacter::new('◦').unwrap())
    );
    let paragraphs: Vec<_> = derived.pages()[0].slots()[1].paragraphs().collect();
    assert!(
        matches!(paragraphs[4].style().bullet(), Some(Bullet::AutoNumber { start_at, .. }) if start_at.get() == 32767)
    );
    assert_eq!(paragraphs[5].style().bullet(), Some(Bullet::None));
    let last = paragraphs.last().unwrap();
    assert_eq!(last.level(), ListLevel::Nine);
    assert!(last.list().unwrap().clamped());
    assert_eq!(last.runs()[0].style().font_size().unwrap().get(), 6750);
    assert_eq!(
        last.style().bullet(),
        Some(Bullet::Character(BulletCharacter::new('▪').unwrap()))
    );
    let bytes = peitho_core::pptx::test_support::build_design(derived.design(), |package, _| {
        Ok(package.finish().unwrap())
    })
    .unwrap();
    support::assert_package_valid(&bytes).unwrap();
    assert!(
        xml(&entries(&bytes), "ppt/slideLayouts/slideLayout1.xml").contains(
            "<a:buClr><a:srgbClr val=\"505A64\"><a:alpha val=\"25000\"/></a:srgbClr></a:buClr>"
        )
    );
}

#[test]
fn pptx_layout_conversion_range_errors_include_context() {
    use measurement_fixtures as m;
    use peitho_core::export::measured::{design::*, layout, measure::MeasuredContent};
    let deck = m::render("# Title\n\nBody.\n");
    for (fixture, field, value) in [
        ("font-1px-below-minimum", "sizePx", 1.0),
        ("font-too-large", "sizePx", 6000.0),
        ("letter-spacing-too-large", "letterSpacingPx", 6000.0),
        ("letter-spacing-too-small", "letterSpacingPx", -6000.0),
    ] {
        let mut paragraph = m::paragraph("Body.");
        paragraph["runs"][0]["style"][field] = serde_json::json!(value);
        let measured = m::measurement(vec![m::page(
            "title",
            0,
            vec![m::fragment(
                "body:0",
                serde_json::json!({"kind":"text","paragraphs":[paragraph]}),
            )],
            vec![],
        )]);
        let captured = planned_capture(&deck, &measured);
        let error = test_support::derive(&captured).unwrap_err();
        let layout::LayoutDerivationError::Conversion {
            layout,
            location,
            value: rejected,
        } = &error
        else {
            panic!("expected a conversion error: {error}")
        };
        assert_eq!(layout.as_str(), "measurement", "{fixture}: {error}");
        assert!(
            matches!(location, peitho_core::export::measured::measure::MeasurementLocation::Fragment {slot,line:Some(3),..} if slot=="body"),
            "{fixture}: {error}"
        );
        assert!(
            error.to_string().contains("layout 'measurement'"),
            "{error}"
        );
        if fixture == "font-1px-below-minimum" {
            assert!(rejected.to_string().contains("75"), "{error}");
        }
    }
    for field in ["line", "before", "margin", "y", "x", "width"] {
        let mut measured = m::measurement(vec![m::page(
            "title",
            0,
            vec![m::fragment("body:0", m::text("Body."))],
            vec![],
        )]);
        let fragment = &mut measured.pages[0].slots[1].fragments[0];
        let MeasuredContent::Text {
            paragraphs,
            text_end_px,
        } = &mut fragment.content
        else {
            panic!("text fixture")
        };
        *text_end_px = 4000.0;
        match field {
            "line" => paragraphs[0].line_pitch_px = 3000.0,
            "before" => paragraphs[0].space_before_px = 3000.0,
            "margin" => paragraphs[0].margin_left_px = 6000.0,
            "y" => {
                measured.pages[0].slots[1].frame.as_mut().unwrap().y = 300000.0;
            }
            "x" => fragment.rect.as_mut().unwrap().x = 300000.0,
            "width" => fragment.rect.as_mut().unwrap().w = 500000.0,
            _ => unreachable!(),
        }
        let captured = planned_capture(&deck, &measured);
        let error = test_support::derive(&captured).unwrap_err();
        assert!(
            error.to_string().contains("layout 'measurement'"),
            "{field}: {error}"
        );
        assert!(
            error.to_string().contains("slot 'body'"),
            "{field}: {error}"
        );
        assert!(
            (field == "y" || error.to_string().contains("source line 3")),
            "{field}: {error}"
        );
    }
    let list_deck = m::render("# List\n\n- body\n");
    let mut item = m::item("body", 0, false, None);
    item["list"]["hangingPx"] = serde_json::json!(6000.0);
    let measured = m::measurement(vec![m::page(
        "list",
        0,
        vec![m::fragment(
            "body:0",
            serde_json::json!({"kind":"text","paragraphs":[item]}),
        )],
        vec![],
    )]);
    let captured = planned_capture(&list_deck, &measured);
    let error = test_support::derive(&captured).unwrap_err();
    // The unified column extension first exposes the oversized list overhang
    // as a paragraph margin; both numeric domains have the same EMU bound.
    assert!(error.to_string().contains("paragraph margin"), "{error}");
    assert!(FirstLineIndent::from_px(-6000.0).is_err());
    assert!(error.to_string().contains("slot 'body'"), "{error}");
    assert!(error.to_string().contains("source line 3"), "{error}");
    assert_eq!(FontSize::from_px(24.5).unwrap().get(), 1838);
    assert_eq!(FontSize::from_px(24.500001).unwrap().get(), 1838);
    assert_eq!(LineSpacing::from_px(30.31).unwrap().get(), 2273);
    assert_eq!(LineSpacing::from_px(30.3).unwrap().get(), 2273);
    assert_eq!(LetterSpacing::from_px(-0.5).unwrap().get(), -38);
    assert_eq!(EmuOffset::from_px(-0.5).unwrap().get(), -4763);
    assert_eq!(Alpha::from_fraction(0.5).unwrap().get(), 50000);
    for value in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert!(FontSize::from_px(value).is_err());
        assert!(LineSpacing::from_px(value).is_err());
        assert!(TextSpacing::from_px(value).is_err());
        assert!(EmuOffset::from_px(value).is_err());
        assert!(EmuExtent::from_px(value).is_err());
        assert!(LetterSpacing::from_px(value).is_err());
        assert!(ParagraphMargin::from_px(value).is_err());
        assert!(FirstLineIndent::from_px(value).is_err());
        assert!(LineWidth::from_px(value).is_err());
        assert!(CellMargin::from_px(value).is_err());
        assert!(Alpha::from_fraction(value).is_err());
    }
    assert!(EmuExtent::from_px(-1.0).is_err());
    assert!(Alpha::from_fraction(1.1).is_err());
}

fn make_package() -> Vec<u8> {
    Package::build(
        DesignBodies::new(
            DesignXml {
                presentation_body: "<p:sldSz cx=\"12192000\" cy=\"6858000\"/>".into(),
                slide_theme_body: THEME.into(),
                notes_theme_body: NOTES_THEME.into(),
            },
            |_| SplitXml::new("<p:cSld name=\"master\"/>", "<p:txStyles/>"),
            |_| "<p:cSld name=\"first layout\"/>",
            |_| NOTES_MASTER,
        ),
        |mut package, master, first_layout| {
            let second_layout = package.add_layout(master, |_| "<p:cSld name=\"second layout\"/>");

            let mut shared_media = None;
            let first_slide = package.add_slide(second_layout, |body| {
                let (media, image_id) = body.add_media(b"shared image bytes", MediaKind::Png);
                shared_media = Some(media);
                let hyperlink_id = body.add_external_hyperlink(
                    &relationship_target("https://example.com/?a=1&b=\"two\"").unwrap(),
                );
                format!(
                    "<p:cSld name=\"first slide\"><a:blip r:embed=\"{image_id}\"/><a:hlinkClick r:id=\"{hyperlink_id}\"/></p:cSld>"
                )
            });
            package.add_slide(first_layout, |body| {
                let image_id = body.attach_media(shared_media.unwrap());
                // Reattaching to the same owner keeps the existing relationship.
                assert_eq!(body.attach_media(shared_media.unwrap()), image_id);
                format!("<p:cSld name=\"second slide\"><a:blip r:embed=\"{image_id}\"/></p:cSld>")
            });
            package.add_slide(second_layout, |_| "<p:cSld name=\"third slide\"/>");
            package
                .add_notes(first_slide, |_| "<p:cSld name=\"speaker notes\"/>")
                .unwrap();
            package.finish().unwrap()
        },
    )
}

fn make_all_kinds_package() -> Vec<u8> {
    Package::build(
        DesignBodies::new(
            DesignXml {
                presentation_body: "".into(),
                slide_theme_body: THEME.into(),
                notes_theme_body: THEME.into(),
            },
            |_| SplitXml::new("<p:cSld/>", ""),
            |_| "<p:cSld/>",
            |_| NOTES_MASTER,
        ),
        |mut package, _, layout| {
            let slide = package.add_slide(layout, |body| {
                let mut xml = String::from("<p:cSld>");
                for (kind, bytes) in [
                    (MediaKind::Png, b"png".as_slice()),
                    (MediaKind::Jpeg, b"jpeg".as_slice()),
                    (MediaKind::Gif, b"gif".as_slice()),
                ] {
                    let (_, id) = body.add_media(bytes, kind);
                    xml.push_str(&format!("<a:blip r:embed=\"{id}\"/>"));
                }
                let hyperlink = body
                    .add_external_hyperlink(&relationship_target("https://example.com/").unwrap());
                xml.push_str(&format!("<a:hlinkClick r:id=\"{hyperlink}\"/></p:cSld>"));
                xml
            });
            package.add_notes(slide, |_| "<p:cSld/>").unwrap();
            package.finish().unwrap()
        },
    )
}

fn xml(entries: &[(String, Vec<u8>)], name: &str) -> String {
    String::from_utf8(
        entries
            .iter()
            .find(|entry| entry.0 == name)
            .unwrap()
            .1
            .clone(),
    )
    .unwrap()
}

fn assert_rejected(bytes: &[u8], expected: &str) {
    let error = assert_package_structure(bytes).unwrap_err();
    assert!(
        error.contains(expected),
        "expected {expected:?}, got {error:?}"
    );
}

fn remove_element(body: &str, tag: &str) -> String {
    let document = Document::parse(body).unwrap();
    let range = document
        .descendants()
        .find(|node| node.has_tag_name(tag))
        .unwrap()
        .range();
    let mut result = body.to_owned();
    result.replace_range(range, "");
    result
}

fn remove_element_with_attribute(body: &str, attribute: &str, value: &str) -> String {
    let document = Document::parse(body).unwrap();
    let range = document
        .descendants()
        .find(|node| node.attribute(attribute) == Some(value))
        .unwrap()
        .range();
    let mut result = body.to_owned();
    result.replace_range(range, "");
    result
}

#[test]
fn pptx_package_checker_parses_xml_content_types_in_the_media_directory() {
    let mut parts = entries(&make_package());
    for (name, body) in &mut parts {
        match name.as_str() {
            "[Content_Types].xml" => {
                *body = String::from_utf8(body.clone())
                    .unwrap()
                    .replace("/ppt/slides/slide3.xml", "/ppt/media/slide3.bin")
                    .into_bytes();
            }
            "ppt/_rels/presentation.xml.rels" => {
                *body = String::from_utf8(body.clone())
                    .unwrap()
                    .replace("slides/slide3.xml", "media/slide3.bin")
                    .into_bytes();
            }
            "ppt/slides/_rels/slide3.xml.rels" => {
                *name = "ppt/media/_rels/slide3.bin.rels".into();
            }
            "ppt/slides/slide3.xml" => {
                *name = "ppt/media/slide3.bin".into();
                *body = vec![0xff, 0x00];
            }
            _ => {}
        }
    }
    assert_rejected(&zip_entries(parts), "ppt/media/slide3.bin");
}

#[test]
fn pptx_package_checker_rejects_a_master_without_layouts() {
    let bytes = Package::build(
        DesignBodies::new(
            DesignXml {
                presentation_body: "".into(),
                slide_theme_body: THEME.into(),
                notes_theme_body: THEME.into(),
            },
            |_| SplitXml::default(),
            |_| "<p:cSld/>",
            |_| NOTES_MASTER,
        ),
        |package, _, _| package.finish().unwrap(),
    );
    assert_package_structure(&bytes).unwrap();
    let bytes = change_xml(&bytes, "ppt/slideMasters/slideMaster1.xml", |body| {
        remove_element(body, "sldLayoutIdLst")
    });
    let bytes = change_xml(
        &bytes,
        "ppt/slideMasters/_rels/slideMaster1.xml.rels",
        |body| remove_element_with_attribute(body, "Type", &format!("{R}/slideLayout")),
    );
    let bytes = change_xml(&bytes, "[Content_Types].xml", |body| {
        remove_element_with_attribute(body, "PartName", "/ppt/slideLayouts/slideLayout1.xml")
    });
    let bytes = zip_entries(
        entries(&bytes)
            .into_iter()
            .filter(|(name, _)| !name.starts_with("ppt/slideLayouts/"))
            .collect(),
    );
    assert_rejected(&bytes, "slide master has no sldLayoutId list entry");
}

#[test]
fn pptx_package_checker_requires_relationship_content_types() {
    let bytes = change_xml(&make_package(), "[Content_Types].xml", |body| {
        body.replace(
            "application/vnd.openxmlformats-package.relationships+xml",
            "application/xml",
        )
    });
    assert_rejected(&bytes, "invalid relationships content type: _rels/.rels");
}

#[test]
fn pptx_package_checker_rejects_relationships_owned_by_content_types() {
    let mut parts = entries(&make_package());
    parts.push((
        "_rels/[Content_Types].xml.rels".into(),
        b"<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"/>"
            .to_vec(),
    ));
    assert_rejected(
        &zip_entries(parts),
        "relationship source has no content type: [Content_Types].xml",
    );
}

#[test]
fn pptx_package_checker_requires_standard_parts_even_when_all_references_are_removed() {
    for (part, relationships, kind) in [
        (
            "ppt/presProps.xml",
            "ppt/_rels/presentation.xml.rels",
            "presProps",
        ),
        ("docProps/core.xml", "_rels/.rels", "core-properties"),
    ] {
        let relationship_type = if kind == "core-properties" {
            format!("http://schemas.openxmlformats.org/package/2006/relationships/metadata/{kind}")
        } else {
            format!("{R}/{kind}")
        };
        let bytes = change_xml(&make_package(), relationships, |body| {
            remove_element_with_attribute(body, "Type", &relationship_type)
        });
        let bytes = change_xml(&bytes, "[Content_Types].xml", |body| {
            remove_element_with_attribute(body, "PartName", &format!("/{part}"))
        });
        let bytes = zip_entries(
            entries(&bytes)
                .into_iter()
                .filter(|(name, _)| name != part)
                .collect(),
        );
        assert_rejected(
            &bytes,
            &format!("expected exactly one internal {kind} relationship"),
        );
    }
}

#[test]
fn pptx_package_checker_requires_reciprocal_notes_relationships() {
    let bytes = change_xml(
        &make_package(),
        "ppt/notesSlides/_rels/notesSlide1.xml.rels",
        |body| {
            body.replace(
                "Target=\"../slides/slide1.xml\"",
                "Target=\"../slides/slide2.xml\"",
            )
        },
    );
    assert_rejected(&bytes, "nonreciprocal notesSlide relationship");
}

#[test]
fn pptx_package_checker_rejects_multiple_notes_slide_relationships() {
    let bytes = change_xml(
        &make_package(),
        "ppt/slides/_rels/slide1.xml.rels",
        |body| {
            let document = Document::parse(body).unwrap();
            let range = document
                .descendants()
                .find(|node| node.attribute("Type") == Some(&format!("{R}/notesSlide")))
                .unwrap()
                .range();
            let duplicate = body[range.clone()].replace("Id=\"", "Id=\"duplicate");
            let mut result = body.to_owned();
            result.insert_str(range.end, &duplicate);
            result
        },
    );
    assert_rejected(
        &bytes,
        "expected at most one internal notesSlide relationship",
    );
}

fn make_two_masters_package() -> Vec<u8> {
    let mut parts = entries(&make_package());
    let master = "ppt/slideMasters/slideMaster1.xml";
    let master_rels = "ppt/slideMasters/_rels/slideMaster1.xml.rels";
    let second_master =
        remove_element(&xml(&parts, master), "sldLayoutId").replace("rId", "rIdSecond");
    let second_master_rels = remove_element_with_attribute(
        &xml(&parts, master_rels),
        "Target",
        "../slideLayouts/slideLayout1.xml",
    )
    .replace("rId", "rIdSecond");
    for (name, body) in &mut parts {
        let xml = std::str::from_utf8(body).unwrap();
        let changed = match name.as_str() {
            "[Content_Types].xml" => xml.replace("</Types>", "<Override PartName=\"/ppt/slideMasters/slideMaster2.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.presentationml.slideMaster+xml\"/></Types>"),
            "ppt/presentation.xml" => xml.replace("</p:sldMasterIdLst>", "<p:sldMasterId id=\"2147483651\" r:id=\"rIdSecondMaster\"/></p:sldMasterIdLst>"),
            "ppt/_rels/presentation.xml.rels" => xml.replace("</Relationships>", &format!("<Relationship Id=\"rIdSecondMaster\" Type=\"{R}/slideMaster\" Target=\"slideMasters/slideMaster2.xml\"/></Relationships>")),
            name if name == master => remove_element_with_attribute(xml, "id", "2147483650"),
            name if name == master_rels => remove_element_with_attribute(xml, "Target", "../slideLayouts/slideLayout2.xml"),
            "ppt/slideLayouts/_rels/slideLayout2.xml.rels" => xml.replace("slideMaster1.xml", "slideMaster2.xml"),
            _ => continue,
        };
        *body = changed.into_bytes();
    }
    parts.push((
        "ppt/slideMasters/slideMaster2.xml".into(),
        second_master.into_bytes(),
    ));
    parts.push((
        "ppt/slideMasters/_rels/slideMaster2.xml.rels".into(),
        second_master_rels.into_bytes(),
    ));
    zip_entries(parts)
}

#[test]
fn pptx_package_checker_requires_a_layout_to_be_listed_by_its_master() {
    let bytes = make_two_masters_package();
    assert_package_structure(&bytes).unwrap();
    let bytes = change_xml(
        &bytes,
        "ppt/slideLayouts/_rels/slideLayout1.xml.rels",
        |body| body.replace("slideMaster1.xml", "slideMaster2.xml"),
    );
    assert_rejected(&bytes, "layout is not listed by its slide master");
}

#[test]
fn pptx_package_checker_rejects_an_unlisted_master_reached_through_a_layout() {
    let bytes = make_two_masters_package();
    assert_package_structure(&bytes).unwrap();
    let bytes = change_xml(&bytes, "ppt/presentation.xml", |body| {
        remove_element_with_attribute(body, "id", "2147483651")
    });
    let bytes = change_xml(&bytes, "ppt/_rels/presentation.xml.rels", |body| {
        remove_element_with_attribute(body, "Target", "slideMasters/slideMaster2.xml")
    });
    assert_rejected(
        &bytes,
        "slide master is not listed by the presentation: ppt/slideMasters/slideMaster2.xml",
    );
}

#[test]
fn pptx_package_checker_rejects_an_unlisted_notes_master_reached_through_notes() {
    let bytes = make_package();
    assert_package_structure(&bytes).unwrap();
    let mut parts = entries(&bytes);
    for (source, target) in [
        (
            "ppt/notesMasters/notesMaster1.xml",
            "ppt/notesMasters/notesMaster2.xml",
        ),
        (
            "ppt/notesMasters/_rels/notesMaster1.xml.rels",
            "ppt/notesMasters/_rels/notesMaster2.xml.rels",
        ),
    ] {
        let body = xml(&parts, source).into_bytes();
        parts.push((target.into(), body));
    }
    let bytes = change_xml(&zip_entries(parts), "[Content_Types].xml", |body| {
        body.replace("</Types>", "<Override PartName=\"/ppt/notesMasters/notesMaster2.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.presentationml.notesMaster+xml\"/></Types>")
    });
    let bytes = change_xml(
        &bytes,
        "ppt/notesSlides/_rels/notesSlide1.xml.rels",
        |body| body.replace("notesMaster1.xml", "notesMaster2.xml"),
    );
    assert_rejected(
        &bytes,
        "notes slide does not use the presentation's notes master: ppt/notesSlides/notesSlide1.xml",
    );
}

#[test]
fn pptx_package_checker_restricts_relationship_types_by_source_content_type() {
    for (part, kind, target) in [
        ("_rels/.rels", "theme", "/ppt/theme/theme1.xml"),
        (
            "ppt/_rels/presentation.xml.rels",
            "slideLayout",
            "/ppt/slideLayouts/slideLayout1.xml",
        ),
        (
            "ppt/slideMasters/_rels/slideMaster1.xml.rels",
            "slide",
            "/ppt/slides/slide1.xml",
        ),
        (
            "ppt/slideLayouts/_rels/slideLayout1.xml.rels",
            "notesMaster",
            "/ppt/notesMasters/notesMaster1.xml",
        ),
        (
            "ppt/slides/_rels/slide1.xml.rels",
            "theme",
            "/ppt/theme/theme1.xml",
        ),
        (
            "ppt/notesMasters/_rels/notesMaster1.xml.rels",
            "slide",
            "/ppt/slides/slide1.xml",
        ),
        (
            "ppt/notesSlides/_rels/notesSlide1.xml.rels",
            "slideLayout",
            "/ppt/slideLayouts/slideLayout1.xml",
        ),
        (
            "ppt/theme/_rels/theme1.xml.rels",
            "slide",
            "/ppt/slides/slide1.xml",
        ),
        (
            "ppt/_rels/presProps.xml.rels",
            "slide",
            "/ppt/slides/slide1.xml",
        ),
        (
            "ppt/_rels/viewProps.xml.rels",
            "slide",
            "/ppt/slides/slide1.xml",
        ),
        (
            "ppt/_rels/tableStyles.xml.rels",
            "slide",
            "/ppt/slides/slide1.xml",
        ),
        (
            "docProps/_rels/core.xml.rels",
            "slide",
            "/ppt/slides/slide1.xml",
        ),
        (
            "docProps/_rels/app.xml.rels",
            "slide",
            "/ppt/slides/slide1.xml",
        ),
        (
            "ppt/media/_rels/image1.png.rels",
            "slide",
            "/ppt/slides/slide1.xml",
        ),
    ] {
        for mode in ["Internal", "External"] {
            let mut parts = entries(&make_package());
            let relationship = format!("<Relationship Id=\"rIdUnexpected\" Type=\"{R}/{kind}\" Target=\"{target}\" TargetMode=\"{mode}\"/>");
            if let Some((_, body)) = parts.iter_mut().find(|(name, _)| name == part) {
                *body = std::str::from_utf8(body)
                    .unwrap()
                    .replace(
                        "</Relationships>",
                        &format!("{relationship}</Relationships>"),
                    )
                    .into_bytes();
            } else {
                parts.push((part.into(), format!("<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">{relationship}</Relationships>").into_bytes()));
            }
            assert_rejected(&zip_entries(parts), "relationship type not allowed");
        }
    }
}

#[test]
fn pptx_package_derives_reachable_parts_and_identical_bytes() {
    let bytes = make_package();
    assert_eq!(bytes, make_package());
    assert_package_structure(&bytes).unwrap();

    let parts = entries(&bytes);
    let names: Vec<_> = parts.iter().map(|entry| entry.0.as_str()).collect();
    let mut sorted_names = names.clone();
    sorted_names.sort_unstable();
    assert_eq!(names, sorted_names);
    assert_eq!(
        names
            .iter()
            .filter(|name| name.starts_with("ppt/media/"))
            .count(),
        1
    );
    assert!(names.contains(&"docProps/core.xml"));
    assert!(names.contains(&"docProps/app.xml"));
    for required in [
        "ppt/presProps.xml",
        "ppt/viewProps.xml",
        "ppt/tableStyles.xml",
    ] {
        assert!(names.contains(&required));
    }

    let mut archive = ZipArchive::new(Cursor::new(&bytes)).unwrap();
    assert!(archive.comment().is_empty());
    for index in 0..archive.len() {
        let entry = archive.by_index(index).unwrap();
        assert_eq!(entry.last_modified(), Some(DateTime::default()));
        assert_eq!(entry.unix_mode(), Some(0o100644));
        assert_eq!(entry.compression(), CompressionMethod::Deflated);
        assert!(entry.comment().is_empty());
        assert!(entry.extra_data().is_none_or(|extra| extra.is_empty()));
    }

    let presentation_rels = xml(&parts, "ppt/_rels/presentation.xml.rels");
    let presentation_rels = Document::parse(&presentation_rels).unwrap();
    let slides: Vec<_> = presentation_rels
        .descendants()
        .filter(|node| node.attribute("Type") == Some(&format!("{R}/slide")))
        .map(|node| {
            (
                node.attribute("Id").unwrap(),
                node.attribute("Target").unwrap(),
            )
        })
        .collect();
    assert_eq!(
        slides.iter().map(|slide| slide.1).collect::<Vec<_>>(),
        [
            "slides/slide1.xml",
            "slides/slide2.xml",
            "slides/slide3.xml"
        ]
    );
    assert_eq!(
        presentation_rels
            .descendants()
            .find(|node| node.attribute("Type") == Some(&format!("{R}/theme")))
            .unwrap()
            .attribute("Target"),
        Some("theme/theme1.xml")
    );
    for (owner, theme) in [
        ("slideMasters/slideMaster1", 1),
        ("notesMasters/notesMaster1", 2),
    ] {
        let (directory, file) = owner.split_once('/').unwrap();
        let rels = xml(&parts, &format!("ppt/{directory}/_rels/{file}.xml.rels"));
        let rels = Document::parse(&rels).unwrap();
        assert_eq!(
            rels.descendants()
                .find(|node| node.attribute("Type") == Some(&format!("{R}/theme")))
                .unwrap()
                .attribute("Target"),
            Some(format!("../theme/theme{theme}.xml").as_str())
        );
    }
    for (theme, expected) in [(1, THEME), (2, NOTES_THEME)] {
        assert!(xml(&parts, &format!("ppt/theme/theme{theme}.xml")).contains(expected));
    }
    let presentation = xml(&parts, "ppt/presentation.xml");
    let presentation = Document::parse(&presentation).unwrap();
    assert_eq!(
        presentation
            .root_element()
            .children()
            .filter(roxmltree::Node::is_element)
            .map(|node| node.tag_name().name())
            .collect::<Vec<_>>(),
        ["sldMasterIdLst", "notesMasterIdLst", "sldIdLst", "sldSz"]
    );
    let slide_ids: Vec<_> = presentation
        .descendants()
        .filter(|node| node.has_tag_name("sldId"))
        .map(|node| {
            (
                node.attribute("id").unwrap(),
                node.attribute((R, "id")).unwrap(),
            )
        })
        .collect();
    assert_eq!(
        slide_ids.iter().map(|slide| slide.0).collect::<Vec<_>>(),
        ["256", "257", "258"]
    );
    assert_eq!(
        slide_ids.iter().map(|slide| slide.1).collect::<Vec<_>>(),
        slides.iter().map(|slide| slide.0).collect::<Vec<_>>()
    );
    let master_id = presentation
        .descendants()
        .find(|node| node.has_tag_name("sldMasterId"))
        .unwrap();
    assert_eq!(master_id.attribute("id"), Some("2147483648"));
    assert_eq!(
        presentation
            .descendants()
            .filter(|node| node.has_tag_name("notesMasterId"))
            .count(),
        1
    );

    let master = xml(&parts, "ppt/slideMasters/slideMaster1.xml");
    let master = Document::parse(&master).unwrap();
    assert_eq!(
        master
            .root_element()
            .children()
            .filter(roxmltree::Node::is_element)
            .map(|node| node.tag_name().name())
            .collect::<Vec<_>>(),
        ["cSld", "sldLayoutIdLst", "txStyles"]
    );
    assert_eq!(
        master
            .descendants()
            .filter(|node| node.has_tag_name("sldLayoutId"))
            .map(|node| node.attribute("id").unwrap())
            .collect::<Vec<_>>(),
        ["2147483649", "2147483650"]
    );
    for (slide, layout) in [(1, 2), (2, 1), (3, 2)] {
        let rels = xml(&parts, &format!("ppt/slides/_rels/slide{slide}.xml.rels"));
        let rels = Document::parse(&rels).unwrap();
        let layout_rel = rels
            .descendants()
            .find(|node| node.attribute("Type") == Some(&format!("{R}/slideLayout")))
            .unwrap();
        assert_eq!(
            layout_rel.attribute("Target"),
            Some(format!("../slideLayouts/slideLayout{layout}.xml").as_str())
        );
    }
    for slide in [1, 2] {
        let rels = xml(&parts, &format!("ppt/slides/_rels/slide{slide}.xml.rels"));
        let rels = Document::parse(&rels).unwrap();
        let images: Vec<_> = rels
            .descendants()
            .filter(|node| node.attribute("Type") == Some(&format!("{R}/image")))
            .collect();
        assert_eq!(images.len(), 1);
        assert_eq!(images[0].attribute("Target"), Some("../media/image1.png"));
        let slide = xml(&parts, &format!("ppt/slides/slide{slide}.xml"));
        let slide = Document::parse(&slide).unwrap();
        assert_eq!(
            slide
                .descendants()
                .find(|node| node.has_tag_name("blip"))
                .unwrap()
                .attribute((R, "embed")),
            images[0].attribute("Id")
        );
    }
    let first_rels = xml(&parts, "ppt/slides/_rels/slide1.xml.rels");
    let first_rels = Document::parse(&first_rels).unwrap();
    let hyperlink = first_rels
        .descendants()
        .find(|node| node.attribute("Type") == Some(&format!("{R}/hyperlink")))
        .unwrap();
    assert_eq!(hyperlink.attribute("TargetMode"), Some("External"));
    assert_eq!(
        hyperlink.attribute("Target"),
        Some("https://example.com/?a=1&b=%22two%22")
    );

    let notes_rels = xml(&parts, "ppt/notesSlides/_rels/notesSlide1.xml.rels");
    let notes_rels = Document::parse(&notes_rels).unwrap();
    for (kind, target) in [
        ("slide", "../slides/slide1.xml"),
        ("notesMaster", "../notesMasters/notesMaster1.xml"),
    ] {
        assert_eq!(
            notes_rels
                .descendants()
                .find(|node| node.attribute("Type") == Some(&format!("{R}/{kind}")))
                .unwrap()
                .attribute("Target"),
            Some(target)
        );
    }

    let without_content_type = change_xml(&bytes, "[Content_Types].xml", |body| {
        let document = Document::parse(body).unwrap();
        let range = document
            .descendants()
            .find(|node| node.attribute("Extension") == Some("png"))
            .unwrap()
            .range();
        let mut result = body.to_owned();
        result.replace_range(range, "");
        result
    });
    assert_eq!(
        assert_package_structure(&without_content_type).unwrap_err(),
        "missing content type: ppt/media/image1.png"
    );
    let without_media = zip_entries(
        parts
            .iter()
            .filter(|entry| entry.0 != "ppt/media/image1.png")
            .cloned()
            .collect(),
    );
    assert_rejected(&without_media, "missing target");
    let mut orphan = parts;
    orphan.push(("ppt/orphan.xml".into(), b"<orphan/>".to_vec()));
    assert_rejected(&zip_entries(orphan), "unreachable");
}

#[test]
fn pptx_package_allocates_distinct_master_and_layout_ids_in_creation_order() {
    let bytes = Package::build(
        DesignBodies::new(
            DesignXml {
                presentation_body: "".into(),
                slide_theme_body: THEME.into(),
                notes_theme_body: THEME.into(),
            },
            |_| SplitXml::default(),
            |_| "<p:cSld/>",
            |_| NOTES_MASTER,
        ),
        |mut package, master, _| {
            for _ in 0..2 {
                package.add_layout(master, |_| "<p:cSld/>");
            }
            package.finish().unwrap()
        },
    );
    assert_package_structure(&bytes).unwrap();
    let parts = entries(&bytes);
    let ids = |part, tag| {
        let body = xml(&parts, part);
        Document::parse(&body)
            .unwrap()
            .descendants()
            .filter(|node| node.has_tag_name(tag))
            .map(|node| node.attribute("id").unwrap().parse::<u32>().unwrap())
            .collect::<Vec<_>>()
    };
    let masters = ids("ppt/presentation.xml", "sldMasterId");
    let layouts = ids("ppt/slideMasters/slideMaster1.xml", "sldLayoutId");
    let all_ids: Vec<_> = masters.iter().chain(&layouts).copied().collect();
    let unique: std::collections::BTreeSet<_> = all_ids.iter().copied().collect();
    assert_eq!(unique.len(), all_ids.len(), "IDs must be package-wide");
    assert_eq!(masters, [2147483648]);
    assert_eq!(layouts, [2147483649, 2147483650, 2147483651]);
    assert!(all_ids
        .iter()
        .all(|id| (2147483648..=u32::MAX).contains(id)));
}

#[test]
fn pptx_package_checker_rejects_theme_shared_by_slide_and_notes_master() {
    let bytes = make_package();
    assert_package_structure(&bytes).unwrap();
    let bytes = shared_notes_theme(&bytes);
    assert_rejected(
        &bytes,
        "theme shared by slide master and notes master: ppt/theme/theme1.xml",
    );
}

// Reproduce the shared-theme package without leaving an orphan second theme.
fn shared_notes_theme(bytes: &[u8]) -> Vec<u8> {
    let bytes = change_xml(
        bytes,
        "ppt/notesMasters/_rels/notesMaster1.xml.rels",
        |body| {
            let result = body.replace(
                "Target=\"../theme/theme2.xml\"",
                "Target=\"../theme/theme1.xml\"",
            );
            assert_ne!(result, body);
            result
        },
    );
    let bytes = change_xml(&bytes, "[Content_Types].xml", |body| {
        let document = Document::parse(body).unwrap();
        let range = document
            .descendants()
            .find(|node| node.attribute("PartName") == Some("/ppt/theme/theme2.xml"))
            .unwrap()
            .range();
        let mut result = body.to_owned();
        result.replace_range(range, "");
        result
    });
    zip_entries(
        entries(&bytes)
            .into_iter()
            .filter(|(name, _)| name != "ppt/theme/theme2.xml")
            .collect(),
    )
}

#[test]
fn pptx_package_checker_rejects_content_type_overrides_for_missing_parts() {
    let bytes = change_xml(&make_package(), "[Content_Types].xml", |body| {
        body.replace(
            "</Types>",
            "<Override PartName=\"/ppt/missing.xml\" ContentType=\"application/xml\"/></Types>",
        )
    });
    assert_rejected(
        &bytes,
        "content type Override names missing part: ppt/missing.xml",
    );
}

#[test]
fn pptx_package_checker_rejects_a_slide_without_its_content_type_override() {
    let bytes = change_xml(&make_package(), "[Content_Types].xml", |body| {
        let document = Document::parse(body).unwrap();
        let range = document
            .descendants()
            .find(|node| node.attribute("PartName") == Some("/ppt/slides/slide1.xml"))
            .unwrap()
            .range();
        let mut result = body.to_owned();
        result.replace_range(range, "");
        result
    });
    assert_rejected(&bytes, "ppt/slides/slide1.xml has application/xml");
}

#[test]
fn pptx_package_checker_rejects_a_slide_layout_relationship_targeting_a_master() {
    let bytes = change_xml(
        &make_package(),
        "ppt/slides/_rels/slide1.xml.rels",
        |body| {
            let result = body.replace(
                "Target=\"../slideLayouts/slideLayout2.xml\"",
                "Target=\"../slideMasters/slideMaster1.xml\"",
            );
            assert_ne!(result, body);
            result
        },
    );
    assert_rejected(&bytes, "relationship target content type");
}

#[test]
fn pptx_package_checker_rejects_a_blip_image_relationship_targeting_a_theme() {
    let bytes = change_xml(
        &make_package(),
        "ppt/slides/_rels/slide1.xml.rels",
        |body| {
            let result = body.replace(
                "Target=\"../media/image1.png\"",
                "Target=\"../theme/theme1.xml\"",
            );
            assert_ne!(result, body);
            result
        },
    );
    assert_rejected(&bytes, "relationship target content type");
}

#[test]
fn pptx_package_checker_requires_the_root_for_each_content_type() {
    let bytes = make_all_kinds_package();
    for (name, body) in entries(&bytes)
        .iter()
        .filter(|(name, _)| name.ends_with(".xml") && name != "[Content_Types].xml")
    {
        let document = Document::parse(std::str::from_utf8(body).unwrap()).unwrap();
        let root = document.root_element();
        for (namespace, tag) in [
            (root.tag_name().namespace().unwrap(), "unexpected"),
            ("urn:unexpected", root.tag_name().name()),
        ] {
            let mutated = change_xml(&bytes, name, |_| format!("<{tag} xmlns=\"{namespace}\"/>"));
            assert_rejected(&mutated, &format!("unexpected root in {name}"));
        }
    }
}

#[test]
fn pptx_package_checker_rejects_the_notes_theme_as_the_presentation_theme() {
    let bytes = change_xml(&make_package(), "ppt/_rels/presentation.xml.rels", |body| {
        let result = body.replace("Target=\"theme/theme1.xml\"", "Target=\"theme/theme2.xml\"");
        assert_ne!(result, body);
        result
    });
    assert_rejected(
        &bytes,
        "presentation theme is not a slide master theme: ppt/presentation.xml",
    );
}

#[test]
fn pptx_package_checker_reports_empty_relationship_ids() {
    let bytes = change_xml(&make_package(), "_rels/.rels", |body| {
        body.replace("Id=\"rId1\"", "Id=\"\"")
    });
    assert_rejected(&bytes, "empty relationship id");
}

#[test]
fn pptx_package_checker_rejects_relationship_ids_captured_from_another_part() {
    for (prefix, attribute) in [
        ("r", "id"),
        ("rel", "embed"),
        ("r", "link"),
        ("rel", "other"),
    ] {
        let mut captured_id = None;
        let bytes = Package::build(
            DesignBodies::new(
                DesignXml {
                    presentation_body: "".into(),
                    slide_theme_body: THEME.into(),
                    notes_theme_body: THEME.into(),
                },
                |_| SplitXml::default(),
                |_| "<p:cSld/>",
                |_| NOTES_MASTER,
            ),
            |mut package, _, layout| {
                package.add_slide(layout, |body| {
                    let id = body.add_external_hyperlink(
                        &relationship_target("https://example.com/").unwrap(),
                    );
                    captured_id = Some(id);
                    format!("<p:cSld><a:hlinkClick r:id=\"{id}\"/></p:cSld>")
                });
                package.add_slide(layout, |_| {
                    format!(
                        "<p:cSld xmlns:rel=\"{R}\"><a:blip {prefix}:{attribute}=\"{}\"/></p:cSld>",
                        captured_id.unwrap()
                    )
                });
                package.finish().unwrap()
            },
        );
        let parts = entries(&bytes);
        let slide_rels = xml(&parts, "ppt/slides/_rels/slide2.xml.rels");
        let slide_rels = Document::parse(&slide_rels).unwrap();
        let captured_id = captured_id.unwrap().to_string();
        assert!(slide_rels
            .descendants()
            .all(|node| node.attribute("Id") != Some(captured_id.as_str())));
        assert_rejected(
            &bytes,
            &format!("unresolved relationship in ppt/slides/slide2.xml: {captured_id}"),
        );
    }
}

#[test]
fn pptx_package_relationship_ids_are_unique_across_the_whole_package() {
    let mut owners = BTreeMap::new();
    for (name, body) in entries(&make_package())
        .iter()
        .filter(|(name, _)| name.ends_with(".rels"))
    {
        let document = Document::parse(std::str::from_utf8(body).unwrap()).unwrap();
        for node in document
            .root_element()
            .children()
            .filter(roxmltree::Node::is_element)
        {
            let id = node.attribute("Id").unwrap();
            assert!(
                owners.insert(id.to_owned(), name.clone()).is_none(),
                "relationship {id} repeats in {name}"
            );
        }
    }
}

#[test]
fn pptx_package_checker_rejects_foreign_image_ids_despite_local_relationships() {
    // With per-part counters both slides would allocate rId2 for their image
    // or hyperlink, silently resolving slide 1's image ID against slide 2.
    for local_image in [false, true] {
        let mut captured_id = None;
        let bytes = Package::build(
            DesignBodies::new(
                DesignXml {
                    presentation_body: "".into(),
                    slide_theme_body: THEME.into(),
                    notes_theme_body: THEME.into(),
                },
                |_| SplitXml::default(),
                |_| "<p:cSld/>",
                |_| NOTES_MASTER,
            ),
            |mut package, _, layout| {
                package.add_slide(layout, |body| {
                    let (_, id) = body.add_media(b"first slide image", MediaKind::Png);
                    captured_id = Some(id);
                    format!("<p:cSld><a:blip r:embed=\"{id}\"/></p:cSld>")
                });
                package.add_slide(layout, |body| {
                    let local_id = if local_image {
                        body.add_media(b"second slide image", MediaKind::Png).1
                    } else {
                        body.add_external_hyperlink(
                            &relationship_target("https://example.com/").unwrap(),
                        )
                    };
                    let local_xml = if local_image {
                        format!("<a:blip r:embed=\"{local_id}\"/>")
                    } else {
                        format!("<a:hlinkClick r:id=\"{local_id}\"/>")
                    };
                    format!(
                        "<p:cSld>{local_xml}<a:blip r:embed=\"{}\"/></p:cSld>",
                        captured_id.unwrap()
                    )
                });
                package.finish().unwrap()
            },
        );
        assert_rejected(
            &bytes,
            &format!(
                "unresolved relationship in ppt/slides/slide2.xml: {}",
                captured_id.unwrap()
            ),
        );
    }
}

#[test]
fn pptx_package_checker_binds_drawing_attributes_to_relationship_types() {
    for (tag, attribute, expected) in [
        ("blip", "embed", "image"),
        ("blip", "link", "image"),
        ("hlinkClick", "id", "hyperlink"),
        ("hlinkHover", "id", "hyperlink"),
    ] {
        let bytes = Package::build(
            DesignBodies::new(
                DesignXml {
                    presentation_body: "".into(),
                    slide_theme_body: THEME.into(),
                    notes_theme_body: THEME.into(),
                },
                |_| SplitXml::default(),
                |_| "<p:cSld/>",
                |_| NOTES_MASTER,
            ),
            |mut package, _, layout| {
                package.add_slide(layout, |body| {
                    let id = if tag == "blip" {
                        body.add_external_hyperlink(
                            &relationship_target("https://example.com/").unwrap(),
                        )
                    } else {
                        body.add_media(b"image", MediaKind::Png).1
                    };
                    // Namespace aliases must receive the same checks as r:.
                    format!(
                        "<p:cSld xmlns:rel=\"{R}\"><a:{tag} rel:{attribute}=\"{id}\"/></p:cSld>"
                    )
                });
                package.finish().unwrap()
            },
        );
        assert_rejected(&bytes, &format!("{tag} requires {expected} relationship"));
    }
}

#[test]
fn pptx_package_checker_requires_internal_blip_images() {
    let bytes = change_xml(
        &make_package(),
        "ppt/slides/_rels/slide1.xml.rels",
        |body| {
            body.replace(
                "Target=\"../media/image1.png\"",
                "Target=\"https://example.com/image.png\" TargetMode=\"External\"",
            )
        },
    );
    assert_rejected(&bytes, "blip requires image relationship");
}

#[test]
fn pptx_package_checker_requires_each_part_kind_relationship() {
    for (part, kind) in [
        ("ppt/slides/_rels/slide3.xml.rels", "slideLayout"),
        (
            "ppt/slideLayouts/_rels/slideLayout1.xml.rels",
            "slideMaster",
        ),
        ("ppt/slideMasters/_rels/slideMaster1.xml.rels", "theme"),
        ("ppt/_rels/presentation.xml.rels", "theme"),
        ("ppt/_rels/presentation.xml.rels", "presProps"),
        ("ppt/_rels/presentation.xml.rels", "viewProps"),
        ("ppt/_rels/presentation.xml.rels", "tableStyles"),
        ("ppt/_rels/presentation.xml.rels", "notesMaster"),
        ("_rels/.rels", "officeDocument"),
        ("_rels/.rels", "core-properties"),
        ("_rels/.rels", "extended-properties"),
        ("ppt/notesSlides/_rels/notesSlide1.xml.rels", "slide"),
        ("ppt/notesSlides/_rels/notesSlide1.xml.rels", "notesMaster"),
        ("ppt/notesMasters/_rels/notesMaster1.xml.rels", "theme"),
    ] {
        // Each required relationship must occur once, and must be internal.
        for mutation in ["remove", "duplicate", "external"] {
            let relationship_type = if kind == "core-properties" {
                format!(
                    "http://schemas.openxmlformats.org/package/2006/relationships/metadata/{kind}"
                )
            } else {
                format!("{R}/{kind}")
            };
            let bytes = change_xml(&make_package(), part, |body| {
                let document = Document::parse(body).unwrap();
                let node = document
                    .descendants()
                    .find(|node| node.attribute("Type") == Some(&relationship_type))
                    .unwrap();
                let range = node.range();
                let replacement = match mutation {
                    "remove" => String::new(),
                    "duplicate" => format!(
                        "{}{}",
                        &body[range.clone()],
                        body[range.clone()].replace(
                            &format!("Id=\"{}\"", node.attribute("Id").unwrap()),
                            "Id=\"rIdDuplicate\"",
                        )
                    ),
                    "external" => body[range.clone()].replace("/>", " TargetMode=\"External\"/>"),
                    _ => unreachable!(),
                };
                let mut result = body.to_owned();
                result.replace_range(range, &replacement);
                result
            });
            assert_rejected(
                &bytes,
                &format!("expected exactly one internal {kind} relationship"),
            );
        }
    }
}

#[test]
fn pptx_package_checker_requires_lists_to_match_relationships() {
    for (part, tag, list, kind) in [
        (
            "ppt/slideMasters/slideMaster1.xml",
            "sldLayoutId",
            "sldLayoutIdLst",
            "slideLayout",
        ),
        ("ppt/presentation.xml", "sldId", "sldIdLst", "slide"),
        (
            "ppt/presentation.xml",
            "notesMasterId",
            "notesMasterIdLst",
            "notesMaster",
        ),
    ] {
        let bytes = change_xml(&make_package(), part, |body| remove_element(body, tag));
        assert_rejected(
            &bytes,
            &format!("{list} does not match {kind} relationships"),
        );
    }
    let bytes = change_xml(&make_package(), "ppt/presentation.xml", |body| {
        remove_element(body, "sldMasterId")
    });
    assert_rejected(&bytes, "officeDocument has no sldMasterId list entry");
}

#[test]
fn pptx_package_checker_requires_the_correct_list_entry_elements() {
    for (part, tag, list, kind) in [
        (
            "ppt/slideMasters/slideMaster1.xml",
            "sldLayoutId",
            "sldLayoutIdLst",
            "slideLayout",
        ),
        ("ppt/presentation.xml", "sldId", "sldIdLst", "slide"),
        (
            "ppt/presentation.xml",
            "notesMasterId",
            "notesMasterIdLst",
            "notesMaster",
        ),
    ] {
        let bytes = change_xml(&make_package(), part, |body| {
            body.replace(&format!("<p:{tag} "), "<p:cSld ")
        });
        assert_rejected(
            &bytes,
            &format!("{list} does not match {kind} relationships"),
        );
    }
}

#[test]
fn pptx_package_checker_accepts_blip_links_and_hover_hyperlinks() {
    let bytes = change_xml(&make_package(), "ppt/slides/slide1.xml", |body| {
        body.replace("r:embed=", "r:link=")
            .replace("a:hlinkClick", "a:hlinkHover")
    });
    assert_package_structure(&bytes).unwrap();
}

#[test]
fn pptx_package_checker_rejects_repeated_relationships_in_id_lists() {
    for (part, tag, old_id, new_id) in [
        ("ppt/presentation.xml", "sldId", "256", "259"),
        (
            "ppt/presentation.xml",
            "sldMasterId",
            "2147483648",
            "2147483651",
        ),
        (
            "ppt/slideMasters/slideMaster1.xml",
            "sldLayoutId",
            "2147483649",
            "2147483651",
        ),
        ("ppt/presentation.xml", "notesMasterId", "", ""),
    ] {
        let bytes = change_xml(&make_package(), part, |body| {
            let document = Document::parse(body).unwrap();
            let range = document
                .descendants()
                .find(|node| node.has_tag_name(tag))
                .unwrap()
                .range();
            let duplicate = body[range.clone()]
                .replace(&format!("id=\"{old_id}\""), &format!("id=\"{new_id}\""));
            let mut result = body.to_owned();
            result.insert_str(range.end, &duplicate);
            result
        });
        assert_rejected(&bytes, &format!("duplicate {tag} relationship id"));
    }
}

#[test]
fn pptx_package_checker_rejects_id_entries_outside_their_list() {
    for (part, tag, list) in [
        ("ppt/presentation.xml", "sldId", "sldIdLst"),
        ("ppt/presentation.xml", "sldMasterId", "sldMasterIdLst"),
        ("ppt/presentation.xml", "notesMasterId", "notesMasterIdLst"),
        (
            "ppt/slideMasters/slideMaster1.xml",
            "sldLayoutId",
            "sldLayoutIdLst",
        ),
    ] {
        let bytes = change_xml(&make_package(), part, |body| {
            let document = Document::parse(body).unwrap();
            let range = document
                .descendants()
                .find(|node| node.has_tag_name(tag))
                .unwrap()
                .range();
            let entry = &body[range.clone()];
            let mut result = body.to_owned();
            result.replace_range(range, &format!("<p:cSld>{entry}</p:cSld>"));
            result
        });
        assert_rejected(&bytes, &format!("{tag} outside {list}"));
    }
}

#[test]
fn pptx_package_checker_requires_numeric_ids_on_list_entries() {
    for (part, tag) in [
        ("ppt/presentation.xml", "sldId"),
        ("ppt/presentation.xml", "sldMasterId"),
        ("ppt/slideMasters/slideMaster1.xml", "sldLayoutId"),
    ] {
        let bytes = change_xml(&make_package(), part, |body| {
            let document = Document::parse(body).unwrap();
            let id = document
                .descendants()
                .find(|node| node.has_tag_name(tag))
                .unwrap()
                .attribute("id")
                .unwrap();
            body.replace(&format!(" id=\"{id}\""), "")
        });
        assert_rejected(&bytes, &format!("missing id on {tag}"));
    }
}

#[test]
fn pptx_package_checker_enforces_numeric_id_ranges() {
    for (part, old, invalid_ids, label) in [
        (
            "ppt/presentation.xml",
            "256",
            ["0", "255", "2147483648", "4294967295"],
            "slide",
        ),
        (
            "ppt/presentation.xml",
            "2147483648",
            ["0", "256", "2147483647", "4294967296"],
            "master/layout",
        ),
        (
            "ppt/slideMasters/slideMaster1.xml",
            "2147483649",
            ["0", "256", "2147483647", "4294967296"],
            "master/layout",
        ),
    ] {
        for new in invalid_ids {
            let bytes = change_xml(&make_package(), part, |body| {
                body.replace(&format!(" id=\"{old}\""), &format!(" id=\"{new}\""))
            });
            assert_rejected(&bytes, &format!("invalid {label} id"));
        }
    }
}

#[test]
fn pptx_package_checker_accepts_numeric_id_range_boundaries() {
    for (part, old, new) in [
        ("ppt/presentation.xml", "256", "2147483647"),
        ("ppt/presentation.xml", "2147483648", "4294967295"),
        (
            "ppt/slideMasters/slideMaster1.xml",
            "2147483649",
            "4294967295",
        ),
    ] {
        let bytes = change_xml(&make_package(), part, |body| {
            body.replace(&format!(" id=\"{old}\""), &format!(" id=\"{new}\""))
        });
        assert_package_structure(&bytes).unwrap();
    }
}

#[test]
fn pptx_package_checker_rejects_svg_images_without_parsing_the_media() {
    // Opaque image bytes must reach the content-type check, not XML parsing.
    let mut parts = entries(&make_package());
    for (name, body) in &mut parts {
        match name.as_str() {
            "[Content_Types].xml" => {
                *body = String::from_utf8(body.clone())
                    .unwrap()
                    .replace(
                        "Extension=\"png\" ContentType=\"image/png\"",
                        "Extension=\"svg\" ContentType=\"image/svg+xml\"",
                    )
                    .into_bytes();
            }
            "ppt/media/image1.png" => {
                *name = "ppt/media/image1.svg".into();
                *body = b"<!DOCTYPE svg PUBLIC \"-//W3C//DTD SVG 1.1//EN\" \"http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd\"><svg xmlns=\"http://www.w3.org/2000/svg\"/>".to_vec();
            }
            _ if name.ends_with(".rels") => {
                *body = String::from_utf8(body.clone())
                    .unwrap()
                    .replace("image1.png", "image1.svg")
                    .into_bytes();
            }
            _ => {}
        }
    }
    assert_rejected(&zip_entries(parts), "relationship target content type");
}

#[test]
fn pptx_package_checker_rejects_id_lists_with_the_wrong_relationship_type() {
    let bytes = make_package();
    let parts = entries(&bytes);
    for (part, rels, tag) in [
        (
            "ppt/presentation.xml",
            "ppt/_rels/presentation.xml.rels",
            "sldId",
        ),
        (
            "ppt/presentation.xml",
            "ppt/_rels/presentation.xml.rels",
            "sldMasterId",
        ),
        (
            "ppt/presentation.xml",
            "ppt/_rels/presentation.xml.rels",
            "notesMasterId",
        ),
        (
            "ppt/slideMasters/slideMaster1.xml",
            "ppt/slideMasters/_rels/slideMaster1.xml.rels",
            "sldLayoutId",
        ),
    ] {
        let relationships = xml(&parts, rels);
        let relationships = Document::parse(&relationships).unwrap();
        let theme_id = relationships
            .descendants()
            .find(|node| node.attribute("Type") == Some(&format!("{R}/theme")))
            .unwrap()
            .attribute("Id")
            .unwrap();
        let mutated = change_xml(&bytes, part, |body| {
            let document = Document::parse(body).unwrap();
            let id = document
                .descendants()
                .find(|node| node.has_tag_name(tag))
                .unwrap()
                .attribute((R, "id"))
                .unwrap();
            body.replace(&format!("r:id=\"{id}\""), &format!("r:id=\"{theme_id}\""))
        });
        assert_rejected(&mutated, &format!("{tag} relationship type"));
    }
}

#[test]
fn pptx_package_checker_rejects_duplicate_numeric_ids() {
    let bytes = Package::build(
        DesignBodies::new(
            DesignXml {
                presentation_body: "".into(),
                slide_theme_body: THEME.into(),
                notes_theme_body: THEME.into(),
            },
            |_| SplitXml::default(),
            |_| "<p:cSld/>",
            |_| NOTES_MASTER,
        ),
        |mut package, master, layout| {
            package.add_layout(master, |_| "<p:cSld/>");
            package.add_layout(master, |_| "<p:cSld/>");
            package.add_slide(layout, |_| "<p:cSld/>");
            package.add_slide(layout, |_| "<p:cSld/>");
            package.finish().unwrap()
        },
    );
    assert_package_structure(&bytes).unwrap();
    for (part, old, new, error) in [
        ("ppt/presentation.xml", "257", "0256", "duplicate slide id"),
        (
            "ppt/slideMasters/slideMaster1.xml",
            "2147483650",
            "2147483649",
            "duplicate master/layout id",
        ),
        (
            "ppt/slideMasters/slideMaster1.xml",
            "2147483651",
            "2147483649",
            "duplicate master/layout id",
        ),
        (
            "ppt/slideMasters/slideMaster1.xml",
            "2147483649",
            "2147483648",
            "duplicate master/layout id",
        ),
    ] {
        let mutated = change_xml(&bytes, part, |body| {
            let result = body.replace(&format!("id=\"{old}\""), &format!("id=\"{new}\""));
            assert_ne!(result, body);
            result
        });
        assert_rejected(&mutated, error);
    }
}

#[test]
fn pptx_package_checker_rejects_malformed_xml_parts() {
    let bytes = make_all_kinds_package();
    for (name, _) in entries(&bytes).iter().filter(|(name, _)| {
        !name.starts_with("ppt/media/") && (name.ends_with(".xml") || name.ends_with(".rels"))
    }) {
        let mutated = change_xml(&bytes, name, |body| format!("{body}<"));
        assert_rejected(&mutated, name);
    }
}

#[test]
fn pptx_package_checker_rejects_case_equivalent_part_names() {
    let mut parts = entries(&make_package());
    let mut duplicate = parts
        .iter()
        .find(|(name, _)| name == "ppt/slides/slide1.xml")
        .unwrap()
        .clone();
    duplicate.0 = "PPT/SLIDES/SLIDE1.XML".into();
    parts.push(duplicate);
    assert_rejected(&zip_entries(parts), "duplicate part name");
}

#[test]
fn pptx_package_checker_requires_a_master_from_the_office_document() {
    let bytes = change_xml(&make_package(), "ppt/_rels/presentation.xml.rels", |body| {
        let document = Document::parse(body).unwrap();
        let range = document
            .descendants()
            .find(|node| node.attribute("Type") == Some(&format!("{R}/slideMaster")))
            .unwrap()
            .range();
        let mut result = body.to_owned();
        result.replace_range(range, "");
        result
    });
    assert_rejected(&bytes, "officeDocument has no slideMaster relationship");
}

#[test]
fn pptx_package_starts_every_xml_entry_with_the_standard_declaration() {
    for (name, content) in entries(&make_all_kinds_package())
        .iter()
        .filter(|(name, _)| {
            !name.starts_with("ppt/media/") && (name.ends_with(".xml") || name.ends_with(".rels"))
        })
    {
        assert!(
            content.starts_with(b"<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>"),
            "missing XML declaration: {name}"
        );
    }
}

#[test]
fn pptx_package_deduplicates_media_by_bytes_and_kind() {
    let bytes = Package::build(
        DesignBodies::new(
            DesignXml {
                presentation_body: "".into(),
                slide_theme_body: THEME.into(),
                notes_theme_body: THEME.into(),
            },
            |body| {
                let (_, png) = body.add_media(b"same bytes", MediaKind::Png);
                let (_, jpeg_id) = body.add_media(b"same bytes", MediaKind::Jpeg);
                assert_ne!(png, jpeg_id, "different kinds need distinct parts");
                assert_eq!(body.add_media(b"same bytes", MediaKind::Jpeg).1, jpeg_id);
                SplitXml::default()
            },
            |body| {
                let (jpeg, id) = body.add_media(b"same bytes", MediaKind::Jpeg);
                assert_eq!(body.attach_media(jpeg), id);
                body.add_media(b"different bytes", MediaKind::Png);
                "<p:cSld/>"
            },
            |_| NOTES_MASTER,
        ),
        |package, _, _| package.finish().unwrap(),
    );
    assert_package_structure(&bytes).unwrap();
    let parts = entries(&bytes);
    assert_eq!(
        parts
            .iter()
            .filter(|entry| entry.0.starts_with("ppt/media/"))
            .map(|entry| (entry.0.as_str(), entry.1.as_slice()))
            .collect::<Vec<_>>(),
        [
            ("ppt/media/image1.png", b"same bytes".as_slice()),
            ("ppt/media/image2.jpeg", b"same bytes".as_slice()),
            ("ppt/media/image3.png", b"different bytes".as_slice()),
        ]
    );
}

#[test]
fn pptx_package_serializes_parsed_external_hyperlinks() {
    let targets = [
        relationship_target("https://example.com/a b/\u{0001}?a=1&b=\"two\"").unwrap(),
        relationship_target("mailto:speaker@example.com").unwrap(),
        relationship_target("https://example.com/\u{000b}\u{000c}\u{fffe}\u{ffff}?a=1&b=two")
            .unwrap(),
    ];
    let bytes = Package::build(
        DesignBodies::new(
            DesignXml {
                presentation_body: "".into(),
                slide_theme_body: THEME.into(),
                notes_theme_body: THEME.into(),
            },
            |body| {
                for target in &targets {
                    let id = body.add_external_hyperlink(target);
                    assert_eq!(body.add_external_hyperlink(target), id);
                }
                SplitXml::default()
            },
            |_| "<p:cSld/>",
            |_| NOTES_MASTER,
        ),
        |package, _, _| package.finish().unwrap(),
    );
    assert_package_structure(&bytes).unwrap();
    let parts = entries(&bytes);
    let rels = xml(&parts, "ppt/slideMasters/_rels/slideMaster1.xml.rels");
    let rels = Document::parse(&rels).unwrap();
    let hyperlinks: Vec<_> = rels
        .descendants()
        .filter(|node| node.attribute("Type") == Some(&format!("{R}/hyperlink")))
        .collect();
    assert_eq!(hyperlinks.len(), targets.len());
    for (relationship, target) in hyperlinks.iter().zip(&targets) {
        assert_eq!(relationship.attribute("TargetMode"), Some("External"));
        assert_eq!(relationship.attribute("Target"), Some(target.as_str()));
    }
}

#[test]
fn pptx_relationship_targets_encode_userinfo_path_query_and_fragment_preserving_host_and_port() {
    let pairs = [
        (
            "https://example.com/a[1]?q=[x]",
            "https://example.com/a%5B1%5D?q=%5Bx%5D",
        ),
        ("https://example.com/%zz", "https://example.com/%25zz"),
        ("https://example.com/#a#b", "https://example.com/#a%23b"),
        ("https://[::1]:8080/a[1]", "https://[::1]:8080/a%5B1%5D"),
        (
            "https://user:pass@[::1]:8080/%5b?x=%aF&y=%#z%20#[]",
            "https://user:pass@[::1]:8080/%5b?x=%aF&y=%25#z%20%23%5B%5D",
        ),
        (
            "mailto:a@example.com?subject=[x]%zz#first#second",
            "mailto:a@example.com?subject=%5Bx%5D%25zz#first%23second",
        ),
        ("tel:+1234", "tel:+1234"),
    ];
    let bytes = Package::build(
        DesignBodies::new(
            DesignXml::default(),
            |body| {
                for (raw, _) in pairs {
                    let target = relationship_target(raw).unwrap();
                    let id = body.add_external_hyperlink(&target);
                    assert_eq!(body.add_external_hyperlink(&target), id);
                }
                SplitXml::default()
            },
            |_| "<p:cSld/>",
            |_| NOTES_MASTER,
        ),
        |package, _, _| package.finish().unwrap(),
    );
    let parts = entries(&bytes);
    let relationships = xml(&parts, "ppt/slideMasters/_rels/slideMaster1.xml.rels");
    let doc = Document::parse(&relationships).unwrap();
    let actual: Vec<_> = doc
        .descendants()
        .filter(|n| n.attribute("Type") == Some(&format!("{R}/hyperlink")))
        .map(|n| n.attribute("Target").unwrap())
        .collect();
    assert_eq!(actual, pairs.map(|(_, encoded)| encoded));
}

#[test]
fn pptx_package_serializes_the_design_without_slides() {
    let bytes = Package::build(
        DesignBodies::new(
            DesignXml {
                presentation_body: "".into(),
                slide_theme_body: THEME.into(),
                notes_theme_body: THEME.into(),
            },
            |_| SplitXml::new("<p:cSld/>", ""),
            |body| {
                let (_, image) = body.add_media(b"layout background", MediaKind::Png);
                format!("<p:cSld><a:blip r:embed=\"{image}\"/></p:cSld>")
            },
            |_| NOTES_MASTER,
        ),
        |package, _, _| package.finish().unwrap(),
    );
    assert_package_structure(&bytes).unwrap();
    let parts = entries(&bytes);
    assert!(!parts.iter().any(|entry| entry.0.starts_with("ppt/slides/")));
    assert!(!parts
        .iter()
        .any(|entry| entry.0.starts_with("ppt/notesSlides/")));
    assert_eq!(
        parts
            .iter()
            .filter(|(name, _)| name.starts_with("ppt/slideLayouts/") && name.ends_with(".xml"))
            .count(),
        1
    );
    let presentation = xml(&parts, "ppt/presentation.xml");
    let presentation = Document::parse(&presentation).unwrap();
    assert_eq!(
        presentation
            .descendants()
            .filter(|node| node.has_tag_name("sldId"))
            .count(),
        0
    );
}

#[test]
fn pptx_package_checker_rejects_duplicate_ids_escapes_and_unreachable_cycles() {
    let bytes = make_package();
    assert_rejected(
        &change_xml(&bytes, "_rels/.rels", |body| {
            let document = Document::parse(body).unwrap();
            let ids: Vec<_> = document
                .root_element()
                .children()
                .filter(roxmltree::Node::is_element)
                .map(|node| node.attribute("Id").unwrap())
                .collect();
            body.replace(&format!("Id=\"{}\"", ids[1]), &format!("Id=\"{}\"", ids[0]))
        }),
        "duplicate relationship id",
    );
    for target in ["../ppt/presentation.xml", "%2e%2e/ppt/presentation.xml"] {
        assert_rejected(
            &change_xml(&bytes, "_rels/.rels", |body| {
                body.replace(
                    "Target=\"ppt/presentation.xml\"",
                    &format!("Target=\"{target}\""),
                )
            }),
            "escapes",
        );
    }
    let mut cycle = entries(&bytes);
    let types = cycle
        .iter_mut()
        .find(|(name, _)| name == "[Content_Types].xml")
        .unwrap();
    types.1 = String::from_utf8(types.1.clone()).unwrap().replace(
        "</Types>",
        concat!(
            "<Override PartName=\"/ppt/a.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.presentationml.slideMaster+xml\"/>",
            "<Override PartName=\"/ppt/b.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.presentationml.slideLayout+xml\"/>",
            "</Types>"
        ),
    ).into_bytes();
    cycle.push(("ppt/a.xml".into(), format!("<p:sldMaster xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\" xmlns:r=\"{R}\"><p:sldLayoutIdLst><p:sldLayoutId id=\"2147483651\" r:id=\"rIdCycleLayout\"/></p:sldLayoutIdLst></p:sldMaster>").into_bytes()));
    cycle.push((
        "ppt/b.xml".into(),
        b"<p:sldLayout xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\"/>"
            .to_vec(),
    ));
    cycle.push(("ppt/_rels/a.xml.rels".into(), format!("<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rIdCycleLayout\" Type=\"{R}/slideLayout\" Target=\"b.xml\"/><Relationship Id=\"rIdCycleTheme\" Type=\"{R}/theme\" Target=\"theme/theme1.xml\"/></Relationships>").into_bytes()));
    cycle.push(("ppt/_rels/b.xml.rels".into(), format!("<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rIdCycleMaster\" Type=\"{R}/slideMaster\" Target=\"a.xml\"/></Relationships>").into_bytes()));
    assert_rejected(&zip_entries(cycle), "unreachable");

    // zip's name-indexed reader collapses duplicate central-directory entries.
    // Rename equal-length ZIP header names to exercise the independent guard.
    let mut duplicates = entries(&bytes);
    duplicates.push(("ppt/orphan1.xml".into(), b"<orphan/>".to_vec()));
    duplicates.push(("ppt/orphan2.xml".into(), b"<orphan/>".to_vec()));
    let mut duplicates = zip_entries(duplicates);
    let old = b"ppt/orphan2.xml";
    let new = b"ppt/orphan1.xml";
    for offset in 0..=duplicates.len() - old.len() {
        if &duplicates[offset..offset + old.len()] == old {
            duplicates[offset..offset + old.len()].copy_from_slice(new);
        }
    }
    assert_rejected(&duplicates, "duplicate part name");
}

#[test]
fn pptx_package_rejects_duplicate_notes_without_changing_parts() {
    let bytes = Package::build(
        DesignBodies::new(
            DesignXml {
                presentation_body: "".into(),
                slide_theme_body: THEME.into(),
                notes_theme_body: THEME.into(),
            },
            |_| SplitXml::default(),
            |_| "<p:cSld/>",
            |_| NOTES_MASTER,
        ),
        |mut package, _, layout| {
            let slide = package.add_slide(layout, |_| "<p:cSld/>");
            assert!(matches!(package.add_notes(slide, |_| "<p:cSld/>"), Ok(())));
            assert!(package
                .add_notes(slide, |_| -> &str {
                    panic!("duplicate notes must not call the body writer")
                })
                .is_err());
            package.finish().unwrap()
        },
    );
    assert_package_structure(&bytes).unwrap();
    assert_eq!(
        entries(&bytes)
            .iter()
            .filter(|entry| entry.0.starts_with("ppt/notesSlides/") && entry.0.ends_with(".xml"))
            .count(),
        1
    );
}

#[test]
fn pptx_package_pins_content_types_and_relationship_types() {
    let bytes = make_all_kinds_package();
    assert_package_structure(&bytes).unwrap();
    let parts = entries(&bytes);
    let types = xml(&parts, "[Content_Types].xml");
    let types = Document::parse(&types).unwrap();
    let defaults: BTreeMap<_, _> = types
        .descendants()
        .filter(|node| node.has_tag_name("Default"))
        .map(|node| {
            (
                node.attribute("Extension").unwrap(),
                node.attribute("ContentType").unwrap(),
            )
        })
        .collect();
    assert_eq!(
        defaults,
        BTreeMap::from([
            (
                "rels",
                "application/vnd.openxmlformats-package.relationships+xml"
            ),
            ("xml", "application/xml"),
            ("png", "image/png"),
            ("jpeg", "image/jpeg"),
            ("gif", "image/gif"),
        ])
    );
    let overrides: BTreeMap<_, _> = types
        .descendants()
        .filter(|node| node.has_tag_name("Override"))
        .map(|node| {
            (
                node.attribute("PartName").unwrap(),
                node.attribute("ContentType").unwrap(),
            )
        })
        .collect();
    assert_eq!(overrides, BTreeMap::from([
        ("/ppt/presentation.xml", "application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"),
        ("/ppt/slideMasters/slideMaster1.xml", "application/vnd.openxmlformats-officedocument.presentationml.slideMaster+xml"),
        ("/ppt/slideLayouts/slideLayout1.xml", "application/vnd.openxmlformats-officedocument.presentationml.slideLayout+xml"),
        ("/ppt/slides/slide1.xml", "application/vnd.openxmlformats-officedocument.presentationml.slide+xml"),
        ("/ppt/notesMasters/notesMaster1.xml", "application/vnd.openxmlformats-officedocument.presentationml.notesMaster+xml"),
        ("/ppt/notesSlides/notesSlide1.xml", "application/vnd.openxmlformats-officedocument.presentationml.notesSlide+xml"),
        ("/ppt/theme/theme1.xml", "application/vnd.openxmlformats-officedocument.theme+xml"),
        ("/ppt/theme/theme2.xml", "application/vnd.openxmlformats-officedocument.theme+xml"),
        ("/ppt/presProps.xml", "application/vnd.openxmlformats-officedocument.presentationml.presProps+xml"),
        ("/ppt/viewProps.xml", "application/vnd.openxmlformats-officedocument.presentationml.viewProps+xml"),
        ("/ppt/tableStyles.xml", "application/vnd.openxmlformats-officedocument.presentationml.tableStyles+xml"),
        ("/docProps/core.xml", "application/vnd.openxmlformats-package.core-properties+xml"),
        ("/docProps/app.xml", "application/vnd.openxmlformats-officedocument.extended-properties+xml"),
    ]));

    let sources = [
        ("", "_rels/.rels"),
        ("ppt/presentation.xml", "ppt/_rels/presentation.xml.rels"),
        (
            "ppt/slideMasters/slideMaster1.xml",
            "ppt/slideMasters/_rels/slideMaster1.xml.rels",
        ),
        (
            "ppt/slideLayouts/slideLayout1.xml",
            "ppt/slideLayouts/_rels/slideLayout1.xml.rels",
        ),
        ("ppt/slides/slide1.xml", "ppt/slides/_rels/slide1.xml.rels"),
        (
            "ppt/notesMasters/notesMaster1.xml",
            "ppt/notesMasters/_rels/notesMaster1.xml.rels",
        ),
        (
            "ppt/notesSlides/notesSlide1.xml",
            "ppt/notesSlides/_rels/notesSlide1.xml.rels",
        ),
    ];
    assert_eq!(
        parts
            .iter()
            .filter(|(name, _)| name.ends_with(".rels"))
            .count(),
        sources.len()
    );
    let mut relationships = BTreeSet::new();
    for (source, rels) in sources {
        let rels = xml(&parts, rels);
        let rels = Document::parse(&rels).unwrap();
        for node in rels
            .root_element()
            .children()
            .filter(roxmltree::Node::is_element)
        {
            let kind = node.attribute("Type").unwrap();
            let target = node.attribute("Target").unwrap();
            assert_eq!(node.attribute("TargetMode"),
                (kind == "http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink").then_some("External"));
            assert!(relationships.insert((source.to_owned(), kind.to_owned(), target.to_owned())));
        }
    }
    let expected = [
        ("", "http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument", "ppt/presentation.xml"),
        ("", "http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties", "docProps/core.xml"),
        ("", "http://schemas.openxmlformats.org/officeDocument/2006/relationships/extended-properties", "docProps/app.xml"),
        ("ppt/presentation.xml", "http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster", "slideMasters/slideMaster1.xml"),
        ("ppt/presentation.xml", "http://schemas.openxmlformats.org/officeDocument/2006/relationships/notesMaster", "notesMasters/notesMaster1.xml"),
        ("ppt/presentation.xml", "http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide", "slides/slide1.xml"),
        ("ppt/presentation.xml", "http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme", "theme/theme1.xml"),
        ("ppt/presentation.xml", "http://schemas.openxmlformats.org/officeDocument/2006/relationships/presProps", "presProps.xml"),
        ("ppt/presentation.xml", "http://schemas.openxmlformats.org/officeDocument/2006/relationships/viewProps", "viewProps.xml"),
        ("ppt/presentation.xml", "http://schemas.openxmlformats.org/officeDocument/2006/relationships/tableStyles", "tableStyles.xml"),
        ("ppt/slideMasters/slideMaster1.xml", "http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout", "../slideLayouts/slideLayout1.xml"),
        ("ppt/slideMasters/slideMaster1.xml", "http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme", "../theme/theme1.xml"),
        ("ppt/slideLayouts/slideLayout1.xml", "http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster", "../slideMasters/slideMaster1.xml"),
        ("ppt/slides/slide1.xml", "http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout", "../slideLayouts/slideLayout1.xml"),
        ("ppt/slides/slide1.xml", "http://schemas.openxmlformats.org/officeDocument/2006/relationships/notesSlide", "../notesSlides/notesSlide1.xml"),
        ("ppt/slides/slide1.xml", "http://schemas.openxmlformats.org/officeDocument/2006/relationships/image", "../media/image1.png"),
        ("ppt/slides/slide1.xml", "http://schemas.openxmlformats.org/officeDocument/2006/relationships/image", "../media/image2.jpeg"),
        ("ppt/slides/slide1.xml", "http://schemas.openxmlformats.org/officeDocument/2006/relationships/image", "../media/image3.gif"),
        ("ppt/slides/slide1.xml", "http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink", "https://example.com/"),
        ("ppt/notesSlides/notesSlide1.xml", "http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide", "../slides/slide1.xml"),
        ("ppt/notesSlides/notesSlide1.xml", "http://schemas.openxmlformats.org/officeDocument/2006/relationships/notesMaster", "../notesMasters/notesMaster1.xml"),
        ("ppt/notesMasters/notesMaster1.xml", "http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme", "../theme/theme2.xml"),
    ].map(|(source, kind, target)| (source.to_owned(), kind.to_owned(), target.to_owned())).into_iter().collect();
    assert_eq!(relationships, expected);

    for (part, rels, tag, target) in [
        (
            "ppt/presentation.xml",
            "ppt/_rels/presentation.xml.rels",
            "sldMasterId",
            "slideMasters/slideMaster1.xml",
        ),
        (
            "ppt/presentation.xml",
            "ppt/_rels/presentation.xml.rels",
            "sldId",
            "slides/slide1.xml",
        ),
        (
            "ppt/presentation.xml",
            "ppt/_rels/presentation.xml.rels",
            "notesMasterId",
            "notesMasters/notesMaster1.xml",
        ),
        (
            "ppt/slideMasters/slideMaster1.xml",
            "ppt/slideMasters/_rels/slideMaster1.xml.rels",
            "sldLayoutId",
            "../slideLayouts/slideLayout1.xml",
        ),
    ] {
        let body = xml(&parts, part);
        let body = Document::parse(&body).unwrap();
        let id = body
            .descendants()
            .find(|node| node.has_tag_name(tag))
            .unwrap()
            .attribute((R, "id"))
            .unwrap();
        let rels = xml(&parts, rels);
        let rels = Document::parse(&rels).unwrap();
        assert_eq!(
            rels.descendants()
                .find(|node| node.attribute("Id") == Some(id))
                .unwrap()
                .attribute("Target"),
            Some(target)
        );
    }
}

#[test]
fn pptx_package_initial_parts_receive_owner_bound_relationship_ids() {
    let bytes = Package::build(
        DesignBodies::new(
            DesignXml {
                presentation_body: "".into(),
                slide_theme_body: THEME.into(),
                notes_theme_body: THEME.into(),
            },
            |body| {
                let (_, image) = body.add_media(b"slide master image", MediaKind::Png);
                SplitXml::new(
                    format!("<p:cSld><a:blip r:embed=\"{image}\"/></p:cSld>"),
                    "",
                )
            },
            |body| {
                let (_, image) = body.add_media(b"first layout image", MediaKind::Png);
                format!("<p:cSld><a:blip r:embed=\"{image}\"/></p:cSld>")
            },
            |body| {
                let (_, image) = body.add_media(b"notes master image", MediaKind::Png);
                format!("<p:cSld><a:blip r:embed=\"{image}\"/></p:cSld>")
            },
        ),
        |package, _, _| package.finish().unwrap(),
    );
    assert_package_structure(&bytes).unwrap();
    let parts = entries(&bytes);
    for (directory, file, target) in [
        ("slideMasters", "slideMaster1", "../media/image1.png"),
        ("notesMasters", "notesMaster1", "../media/image2.png"),
        ("slideLayouts", "slideLayout1", "../media/image3.png"),
    ] {
        let body = xml(&parts, &format!("ppt/{directory}/{file}.xml"));
        let body = Document::parse(&body).unwrap();
        let image_id = body
            .descendants()
            .find(|node| node.has_tag_name("blip"))
            .unwrap()
            .attribute((R, "embed"))
            .unwrap();
        let rels = xml(&parts, &format!("ppt/{directory}/_rels/{file}.xml.rels"));
        let rels = Document::parse(&rels).unwrap();
        assert_eq!(
            rels.descendants()
                .find(|node| node.attribute("Id") == Some(image_id))
                .unwrap()
                .attribute("Target"),
            Some(target)
        );
    }
}

#[test]
fn pptx_master_parts_prevent_151_regressions() {
    for with_notes in [false, true] {
        let bytes = fixtures::minimal_package(with_notes);
        support::assert_package_valid(&bytes).unwrap();
        let parts = entries(&bytes);
        let theme_target = |name| {
            let rels = xml(&parts, name);
            let rels = Document::parse(&rels).unwrap();
            let themes: Vec<_> = rels
                .descendants()
                .filter(|node| node.attribute("Type") == Some(&format!("{R}/theme")))
                .collect();
            assert_eq!(themes.len(), 1);
            themes[0].attribute("Target").unwrap().to_owned()
        };
        assert_eq!(
            theme_target("ppt/_rels/presentation.xml.rels"),
            "theme/theme1.xml"
        );
        assert_eq!(
            theme_target("ppt/slideMasters/_rels/slideMaster1.xml.rels"),
            "../theme/theme1.xml"
        );
        assert_eq!(
            theme_target("ppt/notesMasters/_rels/notesMaster1.xml.rels"),
            "../theme/theme2.xml"
        );

        let presentation = xml(&parts, "ppt/presentation.xml");
        let presentation = Document::parse(&presentation).unwrap();
        let size = presentation
            .descendants()
            .find(|node| node.has_tag_name("sldSz"))
            .unwrap();
        assert_eq!(size.attribute("cx"), Some("12192000"));
        assert_eq!(size.attribute("cy"), Some("6858000"));
        let notes_size = presentation
            .descendants()
            .find(|node| node.has_tag_name("notesSz"))
            .unwrap();
        assert_eq!(notes_size.attribute("cx"), Some("6858000"));
        assert_eq!(notes_size.attribute("cy"), Some("9144000"));
        assert_populated_style(&presentation, "defaultTextStyle", 3);

        let master = xml(&parts, "ppt/slideMasters/slideMaster1.xml");
        let master = Document::parse(&master).unwrap();
        let background = master
            .descendants()
            .find(|node| node.has_tag_name("bg"))
            .unwrap();
        assert_eq!(
            background
                .descendants()
                .find(|node| node.has_tag_name("srgbClr"))
                .unwrap()
                .attribute("val"),
            Some("FFFFFF")
        );
        for tag in ["titleStyle", "bodyStyle", "otherStyle"] {
            assert_populated_style(&master, tag, 3);
        }
        let notes_master = xml(&parts, "ppt/notesMasters/notesMaster1.xml");
        let notes_master = Document::parse(&notes_master).unwrap();
        assert_eq!(
            notes_master
                .descendants()
                .filter(|node| node.has_tag_name("ph"))
                .map(|node| (
                    node.attribute("type").unwrap(),
                    node.attribute("idx").unwrap()
                ))
                .collect::<Vec<_>>(),
            [("body", "1"), ("sldImg", "2"), ("sldNum", "3")]
        );
        assert_populated_style(&notes_master, "notesStyle", 3);
        for theme in ["ppt/theme/theme1.xml", "ppt/theme/theme2.xml"] {
            let theme = xml(&parts, theme);
            let theme = Document::parse(&theme).unwrap();
            for tag in [
                "fillStyleLst",
                "lnStyleLst",
                "effectStyleLst",
                "bgFillStyleLst",
            ] {
                let list = theme
                    .descendants()
                    .find(|node| node.has_tag_name(tag))
                    .unwrap();
                assert_eq!(
                    list.children().filter(roxmltree::Node::is_element).count(),
                    3
                );
            }
            for font in theme.descendants().filter(|node| {
                node.has_tag_name("latin") || node.has_tag_name("ea") || node.has_tag_name("cs")
            }) {
                assert!(!font.attribute("typeface").unwrap().trim().is_empty());
            }
        }
        assert_layout_design(&parts);
        assert_eq!(
            parts
                .iter()
                .any(|(name, _)| name == "ppt/notesSlides/notesSlide1.xml"),
            with_notes
        );
        if with_notes {
            fixtures::save_artifact("minimal.pptx", &bytes);
        }

        // The measured #151 cause, independent of typography/background hygiene.
        let shared = shared_notes_theme(&bytes);
        assert_rejected(&shared, "theme shared by slide master and notes master");
        if with_notes {
            support::assert_package_xsd(&shared).unwrap();
        }
    }
}

#[test]
fn pptx_notes_body_reference_matches_master_and_notes_slides() {
    let (bytes, reference) = peitho_core::pptx::test_support::build_design(
        &fixtures::design_input(),
        |package, parts| Ok((package.finish().unwrap(), parts.notes_body_reference_xml())),
    )
    .unwrap();
    assert_eq!(reference, "<p:ph type=\"body\" idx=\"1\"/>");
    for bytes in [bytes, fixtures::minimal_package(true)] {
        support::assert_package_valid(&bytes).unwrap();
        let parts = entries(&bytes);
        for (name, _) in parts.iter().filter(|(name, _)| {
            name == "ppt/notesMasters/notesMaster1.xml"
                || (name.starts_with("ppt/notesSlides/") && name.ends_with(".xml"))
        }) {
            let body = xml(&parts, name);
            let document = Document::parse(&body).unwrap();
            let placeholders: Vec<_> = document
                .descendants()
                .filter(|node| node.has_tag_name("ph") && node.attribute("type") == Some("body"))
                .collect();
            assert_eq!(placeholders.len(), 1, "{name}");
            assert_eq!(&body[placeholders[0].range()], reference, "{name}");
        }
    }
}

#[test]
fn pptx_master_text_styles_use_major_titles_and_minor_body_fonts() {
    use peitho_core::export::measured::design::{DesignInput, FontPair, Typeface};
    let input = fixtures::design_input();
    let mut theme = input.theme().clone();
    theme.fonts.major = FontPair {
        latin: Typeface::new("Major Latin").unwrap(),
        east_asian: Typeface::new("Major East Asian").unwrap(),
    };
    theme.fonts.minor = FontPair {
        latin: Typeface::new("Minor Latin").unwrap(),
        east_asian: Typeface::new("Minor East Asian").unwrap(),
    };
    theme.colors.light1 = peitho_core::export::measured::design::OpaqueColor::new(0xaa, 0xbb, 0xcc);
    let mut root_style = input.root_style().clone();
    root_style.fonts = theme.fonts.minor.clone();
    let mut title_style = input.title_style().clone();
    title_style.fonts = theme.fonts.major.clone();
    let input = DesignInput::new(
        input.slide_size(),
        theme,
        root_style,
        title_style,
        input.first_layout().clone(),
        input.remaining_layouts().to_vec(),
    )
    .unwrap();
    let bytes = peitho_core::pptx::test_support::build_design(&input, |package, _| {
        Ok(package.finish().unwrap())
    })
    .unwrap();
    let parts = entries(&bytes);
    let master = xml(&parts, "ppt/slideMasters/slideMaster1.xml");
    let master = Document::parse(&master).unwrap();
    for (tag, size, bold, latin, east_asian) in [
        ("titleStyle", "4400", "1", "Major Latin", "Major East Asian"),
        ("bodyStyle", "2400", "0", "Minor Latin", "Minor East Asian"),
        ("otherStyle", "2400", "0", "Minor Latin", "Minor East Asian"),
    ] {
        let style = master
            .descendants()
            .find(|node| node.has_tag_name(tag))
            .unwrap();
        // These are the fixture's supplied metrics, including the title's
        // 30 pt line spacing and 6 pt paragraph gap, rather than size ratios.
        for (spacing, expected) in [("lnSpc", "3000"), ("spcBef", "600")] {
            let values: Vec<_> = style
                .descendants()
                .filter(|node| node.has_tag_name(spacing))
                .map(|node| {
                    node.children()
                        .find(|child| child.has_tag_name("spcPts"))
                        .unwrap()
                        .attribute("val")
                        .unwrap()
                })
                .collect();
            assert_eq!(values, [expected; 3], "{tag}/{spacing}");
        }
        let runs: Vec<_> = style
            .descendants()
            .filter(|node| node.has_tag_name("defRPr"))
            .collect();
        assert_eq!(runs.len(), 3, "{tag}");
        for run in runs {
            assert_eq!(run.attribute("sz"), Some(size), "{tag}");
            assert_eq!(run.attribute("b"), Some(bold), "{tag}");
            for (font_tag, expected) in [("latin", latin), ("ea", east_asian)] {
                let font = run
                    .children()
                    .find(|node| node.has_tag_name(font_tag))
                    .unwrap();
                assert_eq!(
                    font.attribute("typeface"),
                    Some(expected),
                    "{tag}/{font_tag}"
                );
            }
        }
    }
    let notes = xml(&parts, "ppt/notesMasters/notesMaster1.xml");
    let notes = Document::parse(&notes).unwrap();
    let slide = notes
        .root_element()
        .children()
        .find(|node| node.has_tag_name("cSld"))
        .unwrap();
    let background = slide
        .children()
        .find(|node| node.has_tag_name("bg"))
        .unwrap();
    let color = background
        .descendants()
        .find(|node| node.has_tag_name("srgbClr"))
        .unwrap();
    assert_eq!(color.attribute("val"), Some("AABBCC"));
}

#[test]
fn pptx_layout_text_bodies_have_top_anchor_zero_insets_and_no_autofit() {
    let bytes = fixtures::design_only_package();
    let parts = entries(&bytes);
    for (name, count) in [
        ("ppt/slideLayouts/slideLayout1.xml", 3),
        ("ppt/slideLayouts/slideLayout2.xml", 2),
    ] {
        let body = xml(&parts, name);
        let layout = Document::parse(&body).unwrap();
        let bodies: Vec<_> = layout
            .descendants()
            .filter(|node| node.has_tag_name("txBody"))
            .collect();
        assert_eq!(bodies.len(), count, "{name}");
        for body in bodies {
            let properties = body
                .children()
                .find(|node| node.has_tag_name("bodyPr"))
                .unwrap();
            assert_eq!(properties.attribute("anchor"), Some("t"));
            for inset in ["lIns", "tIns", "rIns", "bIns"] {
                assert_eq!(properties.attribute(inset), Some("0"), "{name}/{inset}");
            }
            assert!(properties
                .children()
                .any(|node| node.has_tag_name("noAutofit")));
        }
    }
}

#[test]
fn pptx_bullet_styles_emit_none_and_all_numbering_schemes() {
    use peitho_core::export::measured::design::{
        Bullet, BulletStart, DesignInput, LayoutInput, Name, NumberingScheme, PlaceholderContent,
        TextStyles,
    };
    let schemes = [
        (NumberingScheme::DecimalPeriod, "arabicPeriod"),
        (NumberingScheme::DecimalParenRight, "arabicParenR"),
        (NumberingScheme::LowerAlphaPeriod, "alphaLcPeriod"),
        (NumberingScheme::UpperAlphaPeriod, "alphaUcPeriod"),
        (NumberingScheme::LowerRomanPeriod, "romanLcPeriod"),
        (NumberingScheme::UpperRomanPeriod, "romanUcPeriod"),
    ];
    let first = fixtures::text_style();
    assert_eq!(first.bullet, Bullet::None);
    let deeper = schemes
        .iter()
        .enumerate()
        .map(|(index, (scheme, _))| {
            let mut style = first.clone();
            style.bullet = Bullet::AutoNumber {
                scheme: *scheme,
                start_at: BulletStart::new(index as u16 + 3).unwrap(),
            };
            style
        })
        .collect();
    let input = fixtures::design_input();
    let mut body = input.first_layout().placeholders()[1].clone();
    body.content = PlaceholderContent::Body(TextStyles::new(first, deeper).unwrap());
    let layout = LayoutInput::new(Name::new("Bullets").unwrap(), None, vec![body], None).unwrap();
    let input = DesignInput::new(
        input.slide_size(),
        input.theme().clone(),
        input.root_style().clone(),
        input.title_style().clone(),
        layout,
        vec![],
    )
    .unwrap();
    let bytes = peitho_core::pptx::test_support::build_design(&input, |package, _| {
        Ok(package.finish().unwrap())
    })
    .unwrap();
    let parts = entries(&bytes);
    let layout = xml(&parts, "ppt/slideLayouts/slideLayout1.xml");
    let layout = Document::parse(&layout).unwrap();
    let styles = layout
        .descendants()
        .find(|node| node.has_tag_name("lstStyle"))
        .unwrap();
    let levels: Vec<_> = styles
        .children()
        .filter(roxmltree::Node::is_element)
        .collect();
    assert_eq!(levels.len(), 7);
    assert!(levels[0].children().any(|node| node.has_tag_name("buNone")));
    for (index, (_, expected)) in schemes.iter().enumerate() {
        let number = levels[index + 1]
            .children()
            .find(|node| node.has_tag_name("buAutoNum"))
            .unwrap();
        assert_eq!(number.attribute("type"), Some(*expected));
        assert_eq!(
            number.attribute("startAt").unwrap().parse::<u32>().unwrap(),
            index as u32 + 3
        );
    }
}

fn inject_notes_master_placeholder(bytes: &[u8], placeholder: &str) -> Vec<u8> {
    change_xml(bytes, "ppt/notesMasters/notesMaster1.xml", |body| {
        let shape = format!(
            "<p:sp><p:nvSpPr><p:cNvPr id=\"6\" name=\"Injected placeholder\"/><p:cNvSpPr/><p:nvPr>{placeholder}</p:nvPr></p:nvSpPr><p:spPr/></p:sp>"
        );
        let changed = body.replacen("</p:spTree>", &format!("{shape}</p:spTree>"), 1);
        assert_ne!(changed, body);
        changed
    })
}

#[test]
fn pptx_package_checker_rejects_title_notes_master_placeholder() {
    let bytes = fixtures::design_only_package();
    support::assert_package_valid(&bytes).unwrap();
    let mutated = inject_notes_master_placeholder(&bytes, "<p:ph type=\"title\" idx=\"0\"/>");
    assert_rejected(
        &mutated,
        "invalid notes master placeholder type in ppt/notesMasters/notesMaster1.xml: title",
    );
}

#[test]
fn pptx_package_checker_rejects_other_invalid_notes_master_placeholders() {
    let bytes = fixtures::design_only_package();
    support::assert_package_valid(&bytes).unwrap();
    for kind in [
        None,
        Some("obj"),
        Some("pic"),
        Some("ctrTitle"),
        Some("subTitle"),
        Some("Body"),
        Some("unknown"),
    ] {
        let attribute = kind
            .map(|kind| format!(" type=\"{kind}\""))
            .unwrap_or_default();
        let mutated =
            inject_notes_master_placeholder(&bytes, &format!("<p:ph{attribute} idx=\"0\"/>"));
        assert_rejected(
            &mutated,
            &format!(
                "invalid notes master placeholder type in ppt/notesMasters/notesMaster1.xml: {}",
                kind.unwrap_or("obj")
            ),
        );
    }
}

#[test]
fn pptx_package_checker_accepts_allowed_notes_master_placeholders() {
    let bytes = fixtures::design_only_package();
    for kind in ["hdr", "dt", "sldImg", "body", "ftr", "sldNum"] {
        let mutated =
            inject_notes_master_placeholder(&bytes, &format!("<p:ph type=\"{kind}\" idx=\"0\"/>"));
        assert_package_structure(&mutated).unwrap();
    }
}

#[test]
fn pptx_placeholder_reference_xml_matches_layout_and_slide_references() {
    let (bytes, references) = peitho_core::pptx::test_support::build_design(
        &fixtures::design_input(),
        |package, parts| {
            let references: Vec<Vec<String>> = parts
                .layouts()
                .map(|layout| {
                    layout
                        .placeholders()
                        .iter()
                        .chain(layout.page_number())
                        .map(|placeholder| placeholder.reference_xml())
                        .collect()
                })
                .collect();
            assert_eq!(
                references[0],
                [
                    "<p:ph type=\"title\"/>",
                    "<p:ph type=\"body\" idx=\"1\"/>",
                    "<p:ph type=\"pic\" idx=\"2\"/>",
                    "<p:ph type=\"sldNum\" idx=\"3\"/>"
                ]
            );
            assert_eq!(
                references[1],
                ["<p:ph type=\"body\" idx=\"1\"/>", "<p:ph type=\"title\"/>"]
            );
            Ok((package.finish().unwrap(), references))
        },
    )
    .unwrap();
    let layouts = entries(&bytes);
    let slides = entries(&fixtures::minimal_package(false));
    for (index, expected) in references.iter().enumerate() {
        let number = index + 1;
        let body = xml(
            &layouts,
            &format!("ppt/slideLayouts/slideLayout{number}.xml"),
        );
        let layout = Document::parse(&body).unwrap();
        assert_eq!(
            layout
                .descendants()
                .filter(|node| node.has_tag_name("ph"))
                .map(|node| &body[node.range()])
                .collect::<Vec<_>>(),
            *expected
        );
        let body = xml(&slides, &format!("ppt/slides/slide{number}.xml"));
        let slide = Document::parse(&body).unwrap();
        assert_eq!(
            slide
                .descendants()
                .filter(|node| node.has_tag_name("ph"))
                .map(|node| &body[node.range()])
                .collect::<Vec<_>>(),
            expected[..2]
        );
    }
}

#[test]
fn pptx_slide_number_placeholders_contain_deterministic_fields() {
    let bytes = fixtures::design_only_package();
    assert_eq!(bytes, fixtures::design_only_package());
    let parts = entries(&bytes);
    for name in [
        "ppt/slideLayouts/slideLayout1.xml",
        "ppt/notesMasters/notesMaster1.xml",
    ] {
        let body = xml(&parts, name);
        let document = Document::parse(&body).unwrap();
        let shape = document
            .descendants()
            .find(|node| {
                node.has_tag_name("sp")
                    && node.descendants().any(|child| {
                        child.has_tag_name("ph") && child.attribute("type") == Some("sldNum")
                    })
            })
            .unwrap();
        let paragraph = shape
            .descendants()
            .find(|node| node.has_tag_name("p"))
            .unwrap();
        let field = paragraph
            .children()
            .find(|node| node.has_tag_name("fld"))
            .expect("slide number must contain a real field");
        assert_eq!(field.attribute("type"), Some("slidenum"));
        assert_eq!(
            field.attribute("id"),
            Some("{7D01B867-1873-4EE1-85C6-786748B35920}")
        );
        assert_eq!(
            field
                .children()
                .filter(roxmltree::Node::is_element)
                .map(|node| node.tag_name().name())
                .collect::<Vec<_>>(),
            ["rPr", "pPr", "t"]
        );
        let run = field
            .children()
            .find(|node| node.has_tag_name("rPr"))
            .unwrap();
        assert_eq!(
            run.attribute("sz"),
            Some(if name.contains("notesMasters") {
                "1200"
            } else {
                "2400"
            })
        );
        assert_eq!(
            run.children()
                .find(|node| node.has_tag_name("latin"))
                .unwrap()
                .attribute("typeface"),
            Some("Arial")
        );
        assert_eq!(
            field
                .children()
                .find(|node| node.has_tag_name("t"))
                .unwrap()
                .text(),
            Some("‹#›")
        );
    }
}

#[test]
fn pptx_layout_names_include_the_synthesized_slide_number() {
    use peitho_core::export::measured::design::{LayoutInput, Name};
    let input = fixtures::design_input();
    let mut placeholder = input.first_layout().placeholders()[1].clone();
    placeholder.name = Name::new("Slide number").unwrap();
    let error = LayoutInput::new(
        Name::new("collision").unwrap(),
        None,
        vec![placeholder.clone()],
        input.first_layout().page_number().cloned(),
    )
    .unwrap_err();
    assert_eq!(error.to_string(), "placeholder name \"Slide number\" is reserved for the page-number placeholder in layout \"collision\"");
    assert!(LayoutInput::new(
        Name::new("number disabled").unwrap(),
        None,
        vec![placeholder],
        None
    )
    .is_ok());
}

#[test]
fn pptx_typefaces_reject_theme_font_references() {
    use peitho_core::export::measured::design::{Name, Typeface};
    for value in ["+", "+mn-lt", "+mj-lt", "+mn-ea", "+mj-cs"] {
        let error = Typeface::new(value).unwrap_err();
        assert_eq!(
            error.to_string(),
            format!(
                "typeface {value:?} is a DrawingML theme-font reference; use a resolved typeface"
            )
        );
        assert!(
            Name::new(value).is_ok(),
            "layout/placeholder names may start with plus"
        );
    }
    assert_eq!(
        Typeface::new("Font + Symbols").unwrap().as_str(),
        "Font + Symbols"
    );
}

#[test]
fn pptx_package_checker_rejects_duplicate_nonvisual_shape_ids() {
    let bytes = fixtures::minimal_package(true);
    support::assert_package_valid(&bytes).unwrap();
    for part in [
        "ppt/slideMasters/slideMaster1.xml",
        "ppt/slideLayouts/slideLayout1.xml",
        "ppt/slideLayouts/slideLayout2.xml",
        "ppt/notesMasters/notesMaster1.xml",
        "ppt/slides/slide1.xml",
        "ppt/slides/slide2.xml",
        "ppt/notesSlides/notesSlide1.xml",
        "ppt/notesSlides/notesSlide2.xml",
    ] {
        for namespace in [
            "http://schemas.openxmlformats.org/presentationml/2006/main",
            "http://schemas.openxmlformats.org/drawingml/2006/main",
            "http://schemas.openxmlformats.org/drawingml/2006/picture",
        ] {
            for id in ["1", "01"] {
                let mutated = change_xml(&bytes, part, |body| {
                    body.replace("</p:spTree>", &format!("<p:sp><p:nvSpPr><props:cNvPr xmlns:props=\"{namespace}\" id=\"{id}\" name=\"Duplicate shape\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr/></p:sp></p:spTree>"))
                });
                assert_rejected(&mutated, &format!("duplicate cNvPr id in {part}: 1"));
            }
        }
    }
}

#[test]
fn pptx_bullet_characters_reject_whitespace_and_controls() {
    use peitho_core::export::measured::design::BulletCharacter;
    for character in [
        ' ', '\t', '\n', '\r', '\u{a0}', '\u{2003}', '\u{2028}', '\u{85}', '\u{7f}',
    ] {
        assert!(BulletCharacter::new(character).is_err(), "{character:?}");
    }
    assert_eq!(BulletCharacter::new('•').unwrap().get(), '•');
}

#[test]
fn pptx_design_errors_identify_rejected_values_and_names() {
    use peitho_core::export::measured::design::{
        BulletCharacter, DesignInput, FontSize, LayoutInput, LineSpacing, Name, ParagraphIndent,
        PngBytes, SlideSize, TextStyles, Typeface,
    };
    let error = FontSize::new(0).unwrap_err();
    let standard_error: &dyn std::error::Error = &error;
    assert_eq!(
        standard_error.to_string(),
        "font size 0 is outside 100..=400000 hundredths of a point"
    );
    assert_eq!(
        LineSpacing::new(99).unwrap_err().to_string(),
        "line spacing 99 is outside 100..=158400 hundredths of a point"
    );
    assert!(Typeface::new(" \t")
        .unwrap_err()
        .to_string()
        .contains("\" \\t\""));
    assert!(Name::new("bad\0name")
        .unwrap_err()
        .to_string()
        .contains("\"bad\\0name\""));
    assert!(BulletCharacter::new('\t')
        .unwrap_err()
        .to_string()
        .contains("'\\t'"));
    assert!(SlideSize::new(123, 6858000)
        .unwrap_err()
        .to_string()
        .contains("123"));
    assert!(ParagraphIndent::new(0, -51206401)
        .unwrap_err()
        .to_string()
        .contains("-51206401"));
    assert!(PngBytes::new(vec![1, 2])
        .unwrap_err()
        .to_string()
        .contains("[01, 02]"));
    let style = fixtures::text_style();
    assert!(TextStyles::new(style.clone(), vec![style; 9])
        .unwrap_err()
        .to_string()
        .contains("9 deeper levels"));
    let input = fixtures::design_input();
    let mut body = input.first_layout().placeholders()[1].clone();
    body.name = Name::new("body").unwrap();
    assert_eq!(
        LayoutInput::new(
            Name::new("Repeated").unwrap(),
            None,
            vec![body.clone(), body],
            None
        )
        .unwrap_err()
        .to_string(),
        "duplicate placeholder name \"body\""
    );
    let title = input.first_layout().placeholders()[0].clone();
    let mut other_title = title.clone();
    other_title.name = Name::new("second title").unwrap();
    let message = LayoutInput::new(
        Name::new("Two titles").unwrap(),
        None,
        vec![title, other_title],
        None,
    )
    .unwrap_err()
    .to_string();
    assert!(message.contains("\"title\"") && message.contains("\"second title\""));
    let layout = LayoutInput::new(Name::new("Title").unwrap(), None, vec![], None).unwrap();
    assert_eq!(
        DesignInput::new(
            input.slide_size(),
            input.theme().clone(),
            input.root_style().clone(),
            input.title_style().clone(),
            layout.clone(),
            vec![layout]
        )
        .unwrap_err()
        .to_string(),
        "duplicate layout name \"Title\""
    );
}

#[test]
fn pptx_line_spacing_is_positive_and_paragraph_spacing_may_be_zero() {
    use peitho_core::export::measured::design::{LineSpacing, TextSpacing};
    for value in [0, 1, 99, 158401] {
        assert!(LineSpacing::new(value).is_err());
    }
    assert_eq!(LineSpacing::new(100).unwrap().get(), 100);
    assert_eq!(LineSpacing::new(158400).unwrap().get(), 158400);
    assert_eq!(TextSpacing::new(0).unwrap().get(), 0);
}

#[test]
fn pptx_design_input_rejects_duplicate_layout_names() {
    use peitho_core::export::measured::design::DesignInput;
    let input = fixtures::design_input();
    assert!(DesignInput::new(
        input.slide_size(),
        input.theme().clone(),
        input.root_style().clone(),
        input.title_style().clone(),
        input.first_layout().clone(),
        vec![input.first_layout().clone()]
    )
    .is_err());
    assert!(DesignInput::new(
        input.slide_size(),
        input.theme().clone(),
        input.root_style().clone(),
        input.title_style().clone(),
        input.first_layout().clone(),
        vec![
            input.remaining_layouts()[0].clone(),
            input.remaining_layouts()[0].clone()
        ]
    )
    .is_err());
    let valid = DesignInput::new(
        input.slide_size(),
        input.theme().clone(),
        input.root_style().clone(),
        input.title_style().clone(),
        input.first_layout().clone(),
        input.remaining_layouts().to_vec(),
    )
    .unwrap();
    assert_eq!(valid.slide_size(), input.slide_size());
    assert_eq!(valid.theme(), input.theme());
    assert_eq!(valid.first_layout(), input.first_layout());
    assert_eq!(valid.remaining_layouts(), input.remaining_layouts());
}

#[test]
fn pptx_indices_reserve_zero_for_title_and_number_other_slots_from_one() {
    use peitho_core::export::measured::design::{DesignInput, LayoutInput, Name, PlaceholderKind};
    let input = fixtures::design_input();
    let title = input.first_layout().placeholders()[0].clone();
    let body = input.first_layout().placeholders()[1].clone();
    let picture = input.first_layout().placeholders()[2].clone();
    let cases = [
        (
            vec![title.clone(), body.clone(), picture.clone()],
            vec![0, 1, 2],
            3,
        ),
        (
            vec![body.clone(), title.clone(), picture.clone()],
            vec![1, 0, 2],
            3,
        ),
        (vec![body.clone(), picture], vec![1, 2], 3),
        (vec![title], vec![0], 1),
        (vec![], vec![], 1),
    ];
    for (placeholders, indices, number_index) in cases {
        let layout = LayoutInput::new(
            Name::new("allocation").unwrap(),
            None,
            placeholders,
            input.first_layout().page_number().cloned(),
        )
        .unwrap();
        let design = DesignInput::new(
            input.slide_size(),
            input.theme().clone(),
            input.root_style().clone(),
            input.title_style().clone(),
            layout,
            vec![],
        )
        .unwrap();
        let bytes = peitho_core::pptx::test_support::build_design(&design, |package, parts| {
            let layout = parts.first_layout();
            assert_eq!(
                layout
                    .placeholders()
                    .iter()
                    .map(|placeholder| placeholder.index())
                    .collect::<Vec<_>>(),
                indices
            );
            assert_eq!(layout.page_number().unwrap().index(), number_index);
            for placeholder in layout.placeholders() {
                assert_eq!(
                    placeholder.index() == 0,
                    placeholder.kind() == PlaceholderKind::Title
                );
            }
            Ok(package.finish().unwrap())
        })
        .unwrap();
        let parts = entries(&bytes);
        let body = xml(&parts, "ppt/slideLayouts/slideLayout1.xml");
        let layout = Document::parse(&body).unwrap();
        for placeholder in layout.descendants().filter(|node| node.has_tag_name("ph")) {
            if placeholder.attribute("type") == Some("title") {
                assert!(
                    placeholder.attribute("idx").is_none(),
                    "title uses the schema's default index zero"
                );
            } else {
                assert!(
                    placeholder
                        .attribute("idx")
                        .unwrap()
                        .parse::<u32>()
                        .unwrap()
                        >= 1
                );
            }
        }
    }
}

#[test]
fn pptx_minimal_fixture_exercises_both_layouts() {
    let bytes = fixtures::minimal_package(true);
    support::assert_package_valid(&bytes).unwrap();
    let parts = entries(&bytes);
    assert_eq!(
        parts
            .iter()
            .filter(|(name, _)| name.starts_with("ppt/slides/") && name.ends_with(".xml"))
            .count(),
        2
    );
    for number in [1, 2] {
        let relationships = xml(&parts, &format!("ppt/slides/_rels/slide{number}.xml.rels"));
        let relationships = Document::parse(&relationships).unwrap();
        assert_eq!(
            relationships
                .descendants()
                .find(|node| node.attribute("Type") == Some(&format!("{R}/slideLayout")))
                .unwrap()
                .attribute("Target"),
            Some(format!("../slideLayouts/slideLayout{number}.xml").as_str())
        );
        let slide = xml(&parts, &format!("ppt/slides/slide{number}.xml"));
        let slide = Document::parse(&slide).unwrap();
        let identities: Vec<_> = slide
            .descendants()
            .filter(|node| node.has_tag_name("ph"))
            .map(|node| {
                (
                    node.attribute("type").unwrap(),
                    node.attribute("idx").unwrap_or("0"),
                )
            })
            .collect();
        assert_eq!(
            identities,
            if number == 1 {
                vec![("title", "0"), ("body", "1")]
            } else {
                vec![("body", "1"), ("title", "0")]
            }
        );
    }
}

fn assert_populated_style(document: &Document<'_>, tag: &str, level_count: u8) {
    let style = document
        .descendants()
        .find(|node| node.has_tag_name(tag))
        .unwrap();
    let levels: Vec<_> = style
        .children()
        .filter(roxmltree::Node::is_element)
        .collect();
    assert_eq!(
        levels
            .iter()
            .map(|node| node.tag_name().name())
            .collect::<Vec<_>>(),
        (1..=level_count)
            .map(|level| format!("lvl{level}pPr"))
            .collect::<Vec<_>>(),
        "{tag} must cover all levels used by the layouts"
    );
    for level in levels {
        let run = level
            .children()
            .find(|node| node.has_tag_name("defRPr"))
            .unwrap();
        assert!(run.attribute("sz").unwrap().parse::<u32>().unwrap() > 0);
        for font in ["latin", "ea"] {
            assert!(!run
                .children()
                .find(|node| node.has_tag_name(font))
                .unwrap()
                .attribute("typeface")
                .unwrap()
                .trim()
                .is_empty());
        }
    }
}

fn assert_layout_design(parts: &[(String, Vec<u8>)]) {
    for (number, names, indices) in [
        (
            1,
            vec!["title", "zeta", "alpha", "Slide number"],
            vec!["0", "1", "2", "3"],
        ),
        (2, vec!["zeta", "title"], vec!["1", "0"]),
    ] {
        let layout = xml(parts, &format!("ppt/slideLayouts/slideLayout{number}.xml"));
        let layout = Document::parse(&layout).unwrap();
        assert_eq!(layout.root_element().attribute("preserve"), Some("1"));
        let shapes: Vec<_> = layout
            .descendants()
            .filter(|node| node.has_tag_name("sp"))
            .collect();
        assert_eq!(
            shapes
                .iter()
                .map(|shape| shape
                    .descendants()
                    .find(|node| node.has_tag_name("cNvPr"))
                    .unwrap()
                    .attribute("name")
                    .unwrap())
                .collect::<Vec<_>>(),
            names
        );
        assert_eq!(
            shapes
                .iter()
                .map(|shape| shape
                    .descendants()
                    .find(|node| node.has_tag_name("ph"))
                    .unwrap()
                    .attribute("idx")
                    .unwrap_or("0"))
                .collect::<Vec<_>>(),
            indices
        );
        let types: Vec<_> = shapes
            .iter()
            .map(|shape| {
                shape
                    .descendants()
                    .find(|node| node.has_tag_name("ph"))
                    .unwrap()
                    .attribute("type")
                    .unwrap()
            })
            .collect();
        assert_eq!(
            types,
            if number == 1 {
                vec!["title", "body", "pic", "sldNum"]
            } else {
                vec!["body", "title"]
            }
        );
        let body = shapes
            .iter()
            .find(|shape| {
                shape
                    .descendants()
                    .any(|node| node.attribute("name") == Some("zeta"))
            })
            .unwrap();
        let styles = body
            .descendants()
            .find(|node| node.has_tag_name("lstStyle"))
            .unwrap();
        let offset = body
            .descendants()
            .find(|node| node.has_tag_name("off"))
            .unwrap();
        assert_eq!(offset.attribute("x"), Some("457200"));
        assert_eq!(offset.attribute("y"), Some("1600200"));
        let extent = body
            .descendants()
            .find(|node| node.has_tag_name("ext"))
            .unwrap();
        assert_eq!(extent.attribute("cx"), Some("11277600"));
        assert_eq!(extent.attribute("cy"), Some("4572000"));
        for (tag, size) in [
            ("lvl1pPr", "2400"),
            ("lvl2pPr", "2100"),
            ("lvl3pPr", "1200"),
        ] {
            let level = styles
                .children()
                .find(|node| node.has_tag_name(tag))
                .unwrap();
            assert_eq!(
                level
                    .children()
                    .find(|node| node.has_tag_name("defRPr"))
                    .unwrap()
                    .attribute("sz"),
                Some(size)
            );
        }
        assert_eq!(
            styles
                .children()
                .filter(roxmltree::Node::is_element)
                .map(|node| node.tag_name().name())
                .collect::<Vec<_>>(),
            ["lvl1pPr", "lvl2pPr", "lvl3pPr"]
        );
        let level = styles
            .children()
            .find(|node| node.has_tag_name("lvl2pPr"))
            .unwrap();
        assert_eq!(level.attribute("algn"), Some("ctr"));
        assert_eq!(level.attribute("marL"), Some("457200"));
        assert_eq!(level.attribute("indent"), Some("-228600"));
        let spacing = |tag| {
            level
                .children()
                .find(|node| node.has_tag_name(tag))
                .unwrap()
                .children()
                .find(roxmltree::Node::is_element)
                .unwrap()
                .attribute("val")
                .unwrap()
        };
        assert_eq!(spacing("lnSpc"), "2700");
        assert_eq!(spacing("spcBef"), "300");
        assert_eq!(
            level
                .children()
                .find(|node| node.has_tag_name("buChar"))
                .unwrap()
                .attribute("char"),
            Some("•")
        );
        let run = level
            .children()
            .find(|node| node.has_tag_name("defRPr"))
            .unwrap();
        assert_eq!(run.attribute("sz"), Some("2100"));
        assert_eq!(run.attribute("b"), Some("0"));
        assert_eq!(run.attribute("i"), Some("1"));
        for (tag, attribute, value) in [
            ("srgbClr", "val", "123456"),
            ("latin", "typeface", "Arial"),
            ("ea", "typeface", "Hiragino Sans"),
        ] {
            assert_eq!(
                run.descendants()
                    .find(|node| node.has_tag_name(tag))
                    .unwrap()
                    .attribute(attribute),
                Some(value)
            );
        }
        assert_eq!(
            layout.descendants().any(|node| node.has_tag_name("bg")),
            number == 1
        );
    }
}

#[test]
fn pptx_package_validity_checks_root_per_part_beyond_xsd_globals() {
    let bytes = fixtures::minimal_package(false);
    support::assert_package_valid(&bytes).unwrap();
    let schema_root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/ooxml-xsd");
    support::assert_package_valid_with(&bytes, &schema_root).unwrap();
    let layout = xml(&entries(&bytes), "ppt/slideLayouts/slideLayout2.xml");
    let path = "ppt/slides/slide1.xml";
    let invalid = change_xml(&bytes, path, |_| layout);
    support::assert_package_xsd(&invalid).unwrap();
    for error in [
        support::assert_package_valid(&invalid).unwrap_err(),
        support::assert_package_valid_with(&invalid, &schema_root).unwrap_err(),
    ] {
        assert!(error.contains(path), "{error}");
        assert!(error.contains("unexpected root"), "{error}");
    }
}

#[test]
fn pptx_design_only_package_is_valid() {
    // Hand-built DesignInput, with a scope that only consumes the package.
    let input = fixtures::design_input();
    let bytes = peitho_core::pptx::test_support::build_design(&input, |package, _parts| {
        Ok(package.finish().unwrap())
    })
    .unwrap();
    assert_eq!(bytes, fixtures::design_only_package());
    support::assert_package_valid(&bytes).unwrap();
    let parts = entries(&bytes);
    for (directory, count) in [
        ("slideMasters", 1),
        ("slideLayouts", 2),
        ("notesMasters", 1),
        ("theme", 2),
    ] {
        assert_eq!(
            parts
                .iter()
                .filter(|(name, _)| name.starts_with(&format!("ppt/{directory}/"))
                    && name.ends_with(".xml"))
                .count(),
            count
        );
    }
    for name in [
        "ppt/presentation.xml",
        "ppt/theme/theme1.xml",
        "ppt/theme/theme2.xml",
        "ppt/slideMasters/slideMaster1.xml",
        "ppt/slideLayouts/slideLayout1.xml",
        "ppt/slideLayouts/slideLayout2.xml",
        "ppt/notesMasters/notesMaster1.xml",
        "ppt/presProps.xml",
        "ppt/viewProps.xml",
        "ppt/tableStyles.xml",
        "ppt/media/image1.png",
    ] {
        assert!(parts.iter().any(|(part, _)| part == name), "missing {name}");
    }
    assert!(
        !parts.iter().any(|(name, _)| name.starts_with("ppt/slides/")
            || name.starts_with("ppt/notesSlides/")
            || name.starts_with("ppt/handoutMasters/"))
    );
    let presentation = xml(&parts, "ppt/presentation.xml");
    let presentation = Document::parse(&presentation).unwrap();
    assert!(!presentation
        .descendants()
        .any(|node| node.has_tag_name("sldId")));
    assert_layout_design(&parts);
    fixtures::save_artifact("design-only.pptx", &bytes);
}

#[test]
fn pptx_design_requires_positive_text_and_page_number_extents() {
    use peitho_core::export::measured::design::LayoutInput;
    let input = fixtures::design_input();
    let layout = input.first_layout();
    for zero_width in [false, true] {
        let mut placeholders = layout.placeholders().to_vec();
        if zero_width {
            placeholders[0].frame.width = 0;
        } else {
            placeholders[0].frame.height = 0;
        }
        let result = LayoutInput::new(layout.name().clone(), None, placeholders, None);
        assert!(result
            .unwrap_err()
            .to_string()
            .contains("placeholder frame size must be positive"));
        let mut number = layout.page_number().unwrap().clone();
        if zero_width {
            number.frame.width = 0;
        } else {
            number.frame.height = 0;
        }
        let error =
            LayoutInput::new(layout.name().clone(), None, vec![], Some(number)).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("page-number frame size must be positive"),
            "{error}"
        );
    }
}

#[test]
fn pptx_design_parts_keep_layout_scoped_placeholder_identities() {
    use peitho_core::export::measured::design::{DesignInput, PlaceholderKind};

    let input = fixtures::design_input();
    let bytes = peitho_core::pptx::test_support::build_design(&input, |mut package, parts| {
        assert_eq!(parts.layouts().count(), 2);
        assert_eq!(parts.remaining_layouts().len(), 1);
        for (layout, expected) in parts.layouts().zip(input.layouts()) {
            assert_eq!(layout.placeholders().len(), expected.placeholders().len());
            for (placeholder, definition) in
                layout.placeholders().iter().zip(expected.placeholders())
            {
                assert_eq!(placeholder.name(), &definition.name);
                assert_eq!(placeholder.frame(), definition.frame);
                assert_eq!(placeholder.text_styles(), definition.content.text_styles());
            }
            match (expected.page_number(), layout.page_number()) {
                (Some(expected), Some(actual)) => {
                    assert_eq!(actual.kind(), PlaceholderKind::SlideNumber);
                    assert_eq!(
                        actual.index(),
                        layout
                            .placeholders()
                            .iter()
                            .filter(|placeholder| placeholder.kind() != PlaceholderKind::Title)
                            .count() as u32
                            + 1
                    );
                    assert_eq!(actual.frame(), expected.frame);
                    assert_eq!(*actual.text_styles().unwrap().first(), expected.style);
                }
                (None, None) => {}
                _ => panic!("page-number definition was lost or invented"),
            }
            package.add_slide(layout.handle(), |_| "<p:cSld/>");
        }
        Ok(package.finish().unwrap())
    })
    .unwrap();
    assert_package_structure(&bytes).unwrap();
    let parts = entries(&bytes);
    for number in [1, 2] {
        let relationships = xml(&parts, &format!("ppt/slides/_rels/slide{number}.xml.rels"));
        let relationships = Document::parse(&relationships).unwrap();
        assert_eq!(
            relationships
                .descendants()
                .find(|node| node.attribute("Type") == Some(&format!("{R}/slideLayout")))
                .unwrap()
                .attribute("Target"),
            Some(format!("../slideLayouts/slideLayout{number}.xml").as_str())
        );
    }

    // The first handle is supplied by Package, with no add_layout fallback.
    let single = DesignInput::new(
        input.slide_size(),
        input.theme().clone(),
        input.root_style().clone(),
        input.title_style().clone(),
        input.first_layout().clone(),
        vec![],
    )
    .unwrap();
    peitho_core::pptx::test_support::build_design(&single, |package, parts| {
        assert_eq!(parts.layouts().count(), 1);
        assert!(parts.remaining_layouts().is_empty());
        assert_package_structure(&package.finish().unwrap()).unwrap();
        Ok(())
    })
    .unwrap();
}

#[test]
fn pptx_design_values_reject_invalid_states() {
    use peitho_core::export::measured::design::{
        BulletCharacter, BulletStart, FontSize, Name, ParagraphIndent, SlideSize, TextSpacing,
        Typeface,
    };
    for value in ["", " \t\n", "bad\0font", "bad\u{1f}font", "bad\u{fffe}font"] {
        assert!(Typeface::new(value).is_err(), "{value:?}");
        assert!(Name::new(value).is_err(), "{value:?}");
    }
    assert!(BulletCharacter::new('\0').is_err());
    assert!(FontSize::new(99).is_err());
    assert_eq!(FontSize::new(100).unwrap().get(), 100);
    assert_eq!(FontSize::new(400000).unwrap().get(), 400000);
    assert!(FontSize::new(400001).is_err());
    assert!(TextSpacing::new(158401).is_err());
    assert!(BulletStart::new(0).is_err());
    assert!(BulletStart::new(32768).is_err());
    assert!(ParagraphIndent::new(51206401, 0).is_err());
    assert!(ParagraphIndent::new(0, -51206401).is_err());
    assert!(SlideSize::new(914399, 6858000).is_err());
    assert!(SlideSize::new(12192000, 51206401).is_err());
}

#[test]
fn pptx_text_styles_require_first_and_contiguous_deeper_levels() {
    use peitho_core::export::measured::design::{FontSize, TextStyles};
    let first = fixtures::text_style();
    for depth in 0..=8 {
        let deeper: Vec<_> = (0..depth)
            .map(|index| {
                let mut style = first.clone();
                style.font_size = FontSize::new(1000 + index as u32).unwrap();
                style
            })
            .collect();
        let styles = TextStyles::new(first.clone(), deeper.clone()).unwrap();
        assert_eq!(styles.first(), &first);
        assert_eq!(styles.deeper(), deeper);
        assert_eq!(
            styles
                .levels()
                .map(|(level, _)| level.number())
                .collect::<Vec<_>>(),
            (1..=depth as u8 + 1).collect::<Vec<_>>()
        );
        assert_eq!(
            styles.levels().map(|(_, style)| style).collect::<Vec<_>>(),
            std::iter::once(&first).chain(&deeper).collect::<Vec<_>>()
        );
    }
    assert!(TextStyles::new(first.clone(), vec![first.clone(); 9]).is_err());
}

#[test]
fn pptx_layout_input_rejects_duplicate_titles_and_names() {
    use peitho_core::export::measured::design::{LayoutInput, Name, PlaceholderContent};
    let input = fixtures::design_input();
    let title = input.first_layout().placeholders()[0].clone();
    let mut second_title = title.clone();
    second_title.name = Name::new("other title").unwrap();
    assert!(LayoutInput::new(
        Name::new("two titles").unwrap(),
        None,
        vec![title.clone(), second_title],
        None
    )
    .is_err());
    let mut same_name = title.clone();
    same_name.content = PlaceholderContent::Picture;
    assert!(LayoutInput::new(
        Name::new("duplicate names").unwrap(),
        None,
        vec![title.clone(), same_name],
        None
    )
    .is_err());
    let layout =
        LayoutInput::new(Name::new("valid").unwrap(), None, vec![title.clone()], None).unwrap();
    assert_eq!(layout.name().as_str(), "valid");
    assert_eq!(layout.placeholders(), [title]);
    assert!(layout.background_png().is_none());
    assert!(layout.page_number().is_none());
    assert!(LayoutInput::new(Name::new("blank").unwrap(), None, vec![], None).is_ok());
}

#[test]
fn pptx_png_bytes_require_the_complete_signature() {
    use peitho_core::export::measured::design::PngBytes;
    let signature = b"\x89PNG\r\n\x1a\n";
    for length in 0..signature.len() {
        assert!(PngBytes::new(signature[..length].to_vec()).is_err());
    }
    for index in 0..signature.len() {
        let mut invalid = signature.to_vec();
        invalid[index] ^= 1;
        assert!(PngBytes::new(invalid).is_err());
    }
    let mut bytes = signature.to_vec();
    bytes.extend_from_slice(b"opaque PNG payload");
    assert_eq!(PngBytes::new(bytes.clone()).unwrap().as_slice(), bytes);
}

#[test]
fn pptx_master_styles_include_depth_from_remaining_layouts() {
    use peitho_core::export::measured::design::{DesignInput, LayoutInput, PlaceholderContent};
    let input = fixtures::design_input();
    let first = input.first_layout();
    let title = first
        .placeholders()
        .iter()
        .find(|placeholder| matches!(placeholder.content, PlaceholderContent::Title(_)))
        .unwrap()
        .clone();
    assert!(title.content.text_styles().unwrap().deeper().is_empty());
    let first_layout = LayoutInput::new(
        first.name().clone(),
        first.background_png().cloned(),
        vec![title],
        None,
    )
    .unwrap();
    let input = DesignInput::new(
        input.slide_size(),
        input.theme().clone(),
        input.root_style().clone(),
        input.title_style().clone(),
        first_layout,
        input.remaining_layouts().to_vec(),
    )
    .unwrap();
    let bytes = peitho_core::pptx::test_support::build_design(&input, |package, _| {
        Ok(package.finish().unwrap())
    })
    .unwrap();
    let parts = entries(&bytes);
    let presentation = xml(&parts, "ppt/presentation.xml");
    assert_populated_style(
        &Document::parse(&presentation).unwrap(),
        "defaultTextStyle",
        3,
    );
    let master = xml(&parts, "ppt/slideMasters/slideMaster1.xml");
    let master = Document::parse(&master).unwrap();
    for tag in ["titleStyle", "bodyStyle", "otherStyle"] {
        assert_populated_style(&master, tag, 3);
    }
}

#[test]
fn pptx_design_serializes_theme_fonts_colors_and_all_supplied_list_levels() {
    use peitho_core::export::measured::design::{
        Bullet, BulletCharacter, BulletStart, DesignInput, LayoutInput, Name, NumberingScheme,
        PlaceholderContent, TextAlignment, TextStyles, Typeface,
    };
    let input = fixtures::design_input();
    let mut theme = input.theme().clone();
    theme.fonts.major.latin = Typeface::new("Title & \"Display\"").unwrap();
    theme.fonts.major.east_asian = Typeface::new("East <Heading>").unwrap();
    theme.fonts.minor.latin = Typeface::new("Body Serif").unwrap();
    theme.fonts.minor.east_asian = Typeface::new("East Body").unwrap();
    let mut placeholders = input.first_layout().placeholders().to_vec();
    placeholders[0].name = Name::new("Title & \"name\"").unwrap();
    let mut style = fixtures::text_style();
    style.fonts = theme.fonts.major.clone();
    style.bullet = Bullet::AutoNumber {
        scheme: NumberingScheme::LowerRomanPeriod,
        start_at: BulletStart::new(7).unwrap(),
    };
    style.alignment = TextAlignment::Right;
    let last = style.clone();
    style.bullet = Bullet::Character(BulletCharacter::new('&').unwrap());
    style.alignment = TextAlignment::Justify;
    let mut deeper = vec![style.clone(); 7];
    deeper.push(last);
    let styles = TextStyles::new(style, deeper).unwrap();
    placeholders[0].content = PlaceholderContent::Title(styles);
    let first_layout = LayoutInput::new(
        Name::new("Layout \"One\" & <Two>\t\r\n").unwrap(),
        input.first_layout().background_png().cloned(),
        placeholders,
        input.first_layout().page_number().cloned(),
    )
    .unwrap();
    let input = DesignInput::new(
        input.slide_size(),
        theme,
        input.root_style().clone(),
        input.title_style().clone(),
        first_layout,
        input.remaining_layouts().to_vec(),
    )
    .unwrap();
    let bytes = peitho_core::pptx::test_support::build_design(&input, |package, _| {
        Ok(package.finish().unwrap())
    })
    .unwrap();
    support::assert_package_valid(&bytes).unwrap();
    let parts = entries(&bytes);
    let presentation = xml(&parts, "ppt/presentation.xml");
    assert_populated_style(
        &Document::parse(&presentation).unwrap(),
        "defaultTextStyle",
        9,
    );
    let master = xml(&parts, "ppt/slideMasters/slideMaster1.xml");
    let master = Document::parse(&master).unwrap();
    for tag in ["titleStyle", "bodyStyle", "otherStyle"] {
        assert_populated_style(&master, tag, 9);
    }
    for theme in ["ppt/theme/theme1.xml", "ppt/theme/theme2.xml"] {
        let theme = xml(&parts, theme);
        let theme = Document::parse(&theme).unwrap();
        for (tag, latin, east_asian) in [
            ("majorFont", "Title & \"Display\"", "East <Heading>"),
            ("minorFont", "Body Serif", "East Body"),
        ] {
            let fonts = theme
                .descendants()
                .find(|node| node.has_tag_name(tag))
                .unwrap();
            assert_eq!(
                fonts
                    .children()
                    .find(|node| node.has_tag_name("latin"))
                    .unwrap()
                    .attribute("typeface"),
                Some(latin)
            );
            assert_eq!(
                fonts
                    .children()
                    .find(|node| node.has_tag_name("ea"))
                    .unwrap()
                    .attribute("typeface"),
                Some(east_asian)
            );
        }
        let colors = theme
            .descendants()
            .find(|node| node.has_tag_name("clrScheme"))
            .unwrap();
        assert_eq!(
            colors
                .children()
                .filter(roxmltree::Node::is_element)
                .map(|node| (
                    node.tag_name().name(),
                    node.children()
                        .find(roxmltree::Node::is_element)
                        .unwrap()
                        .attribute("val")
                        .unwrap()
                ))
                .collect::<Vec<_>>(),
            [
                ("dk1", "123456"),
                ("lt1", "FFFFFF"),
                ("dk2", "234567"),
                ("lt2", "EEEEEE"),
                ("accent1", "2563EB"),
                ("accent2", "16A34A"),
                ("accent3", "DC2626"),
                ("accent4", "7C3AED"),
                ("accent5", "0891B2"),
                ("accent6", "CA8A04"),
                ("hlink", "2563EB"),
                ("folHlink", "7C3AED"),
            ]
        );
    }
    let layout = xml(&parts, "ppt/slideLayouts/slideLayout1.xml");
    let layout = Document::parse(&layout).unwrap();
    assert_eq!(layout.root_element().attribute("preserve"), Some("1"));
    assert_eq!(
        layout
            .descendants()
            .find(|node| node.has_tag_name("cSld"))
            .unwrap()
            .attribute("name"),
        Some(input.first_layout().name().as_str())
    );
    let shape = layout
        .descendants()
        .find(|node| node.has_tag_name("sp"))
        .unwrap();
    assert_eq!(
        shape
            .descendants()
            .find(|node| node.has_tag_name("cNvPr"))
            .unwrap()
            .attribute("name"),
        Some("Title & \"name\"")
    );
    let styles = shape
        .descendants()
        .find(|node| node.has_tag_name("lstStyle"))
        .unwrap();
    assert_eq!(
        styles
            .children()
            .filter(roxmltree::Node::is_element)
            .map(|node| node.tag_name().name())
            .collect::<Vec<_>>(),
        [
            "lvl1pPr", "lvl2pPr", "lvl3pPr", "lvl4pPr", "lvl5pPr", "lvl6pPr", "lvl7pPr", "lvl8pPr",
            "lvl9pPr"
        ]
    );
    let last = styles
        .children()
        .find(|node| node.has_tag_name("lvl9pPr"))
        .unwrap();
    assert_eq!(last.attribute("algn"), Some("r"));
    let bullet = last
        .children()
        .find(|node| node.has_tag_name("buAutoNum"))
        .unwrap();
    assert_eq!(bullet.attribute("type"), Some("romanLcPeriod"));
    assert_eq!(bullet.attribute("startAt"), Some("7"));
    let first = styles
        .children()
        .find(|node| node.has_tag_name("lvl1pPr"))
        .unwrap();
    assert_eq!(first.attribute("algn"), Some("just"));
    assert_eq!(
        first
            .children()
            .find(|node| node.has_tag_name("buChar"))
            .unwrap()
            .attribute("char"),
        Some("&")
    );
}

#[test]
fn pptx_design_propagates_the_scope_result() {
    let expected = peitho_core::BuildError::new(
        peitho_core::error::ErrorKind::Manifest,
        None,
        "fixture scope failed",
        "fixture help",
    );
    let actual =
        peitho_core::pptx::test_support::build_design::<()>(&fixtures::design_input(), |_, _| {
            Err(expected.clone())
        })
        .unwrap_err();
    assert_eq!(actual, expected);
}

fn background_item(text: &str) -> serde_json::Value {
    let mut item = measurement_fixtures::item(text, 0, true, None);
    item["list"]["marker"] = serde_json::json!({"style":"none"});
    item
}

#[test]
fn pptx_package_checker_requires_a_click_hyperlink_id_even_when_xsd_does_not() {
    for replacement in [
        "<a:hlinkClick/>",
        "<a:hlinkClick r:id=\"\"/>",
        "<a:hlinkClick r:id=\"missing\"/>",
    ] {
        let bytes = change_xml(&make_package(), "ppt/slides/slide1.xml", |body| {
            let doc = Document::parse(body).unwrap();
            let range = doc
                .descendants()
                .find(|n| n.has_tag_name("hlinkClick"))
                .unwrap()
                .range();
            format!(
                "{}{}{}",
                &body[..range.start],
                replacement,
                &body[range.end..]
            )
        });
        let error = assert_package_structure(&bytes)
            .expect_err("click hyperlinks must have a resolving, nonempty relationship ID");
        assert!(
            error.contains("hlinkClick") || error.contains("unresolved relationship"),
            "{error}"
        );
    }
}

#[test]
fn pptx_package_checker_requires_external_mode_for_click_hyperlinks() {
    let original = make_package();
    assert_package_structure(&original).unwrap();
    for mode in ["", " TargetMode=\"Internal\""] {
        let bytes = change_xml(&original, "ppt/slides/_rels/slide1.xml.rels", |body| {
            let doc = Document::parse(body).unwrap();
            let relationship = doc
                .descendants()
                .find(|node| node.attribute("Type") == Some(&format!("{R}/hyperlink")))
                .unwrap();
            let range = relationship.range();
            let replacement = body[range.clone()].replace(" TargetMode=\"External\"", mode);
            assert_ne!(replacement, &body[range.clone()]);
            format!(
                "{}{}{}",
                &body[..range.start],
                replacement,
                &body[range.end..]
            )
        });
        let error = assert_package_structure(&bytes).expect_err("click hyperlink must be external");
        assert!(
            error.contains("hyperlink") && error.contains("TargetMode=\"External\""),
            "{error}"
        );
    }
}

fn relationship_target(
    href: &str,
) -> Result<peitho_core::export::measured::links::RelationshipTarget, url::ParseError> {
    match peitho_core::export::measured::links::classify_link(href)? {
        peitho_core::export::measured::links::LinkTarget::External(external) => {
            Ok(external.relationship_target())
        }
        peitho_core::export::measured::links::LinkTarget::PlainText(reason) => {
            panic!("external fixture target: {reason:?}")
        }
    }
}
