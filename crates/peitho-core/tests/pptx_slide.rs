#![allow(clippy::result_large_err)]

#[path = "support/pptx_measure.rs"]
mod m;
#[path = "support/pptx_package.rs"]
mod support;

use std::io::{Cursor, Read, Write};

use peitho_core::pptx::{
    build_text,
    capture::{CaptureDiagnostic, CapturePlan, DiagnosticKind},
    design::{self, ListLevel},
    layout::{self, DerivedLayouts},
    measure::{validate_measurement, MeasurementLocation, PptxMeasurement},
    slide::{SlideEmissionError, UnsupportedContent, UnsupportedContentError},
    TextPackageError,
};
use roxmltree::{Document, Node};
use serde_json::{json, Value};

fn derive(source: &str, measured: &PptxMeasurement) -> DerivedLayouts {
    let deck = m::render(source);
    let plan = CapturePlan::new(validate_measurement(&deck, measured).unwrap(), 1.0).unwrap();
    let mut captures = m::capture_results(&plan);
    for (probe, report) in &mut captures.fonts {
        if ["Osaka", "Osaka-Mono"].contains(&probe.css_family.as_str()) {
            report.fonts[0].font.family = design::Typeface::new(&probe.css_family).unwrap();
        }
    }
    for (id, background) in &mut captures.backgrounds {
        background.diagnostics.clear();
        background.png = m::capture_png_color(
            1280,
            720,
            id.key == "matching",
            if id.key == "different" {
                [20, 30, 40, 255]
            } else {
                [17, 34, 51, 255]
            },
        );
    }
    layout::derive(&plan.complete(captures).unwrap()).unwrap().0
}

fn package(derived: &DerivedLayouts) -> (Vec<u8>, Vec<CaptureDiagnostic>) {
    let output = build_text(derived).unwrap();
    let result = (output.bytes, output.diagnostics);
    support::assert_package_valid(&result.0).unwrap();
    if let Some(directory) = std::env::var_os("PPTX_ARTIFACT_DIR") {
        let directory = std::path::PathBuf::from(directory);
        std::fs::create_dir_all(&directory).unwrap();
        let name = format!("text-{}.pptx", derived.pages()[0].page().key);
        std::fs::write(directory.join(name), &result.0).unwrap();
    }
    result
}

fn xml(bytes: &[u8], part: &str) -> String {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut text = String::new();
    zip.by_name(part)
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    text
}

fn replace_part(bytes: &[u8], path: &str, text: &str) -> Vec<u8> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut output = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for index in 0..archive.len() {
        let mut part = archive.by_index(index).unwrap();
        output
            .start_file(part.name(), zip::write::SimpleFileOptions::default())
            .unwrap();
        if part.name() == path {
            output.write_all(text.as_bytes()).unwrap();
        } else {
            std::io::copy(&mut part, &mut output).unwrap();
        }
    }
    output.finish().unwrap().into_inner()
}

fn shape<'a>(doc: &'a Document<'a>, name: &str) -> Node<'a, 'a> {
    doc.descendants()
        .find(|node| {
            node.has_tag_name("sp")
                && node
                    .descendants()
                    .any(|n| n.has_tag_name("cNvPr") && n.attribute("name") == Some(name))
        })
        .unwrap()
}

fn run<'a>(shape: Node<'a, 'a>, text: &str) -> Node<'a, 'a> {
    shape
        .descendants()
        .find(|n| {
            n.has_tag_name("r")
                && n.children()
                    .any(|t| t.has_tag_name("t") && t.text() == Some(text))
        })
        .unwrap()
}

fn paragraphs(items: Vec<Value>) -> Value {
    json!({"kind":"text", "paragraphs":items})
}

fn numbering_starts(bytes: &[u8], slide_number: usize) -> Vec<Option<u32>> {
    let slide = xml(bytes, &format!("ppt/slides/slide{slide_number}.xml"));
    let layout = xml(bytes, "ppt/slideLayouts/slideLayout1.xml");
    let slide_doc = Document::parse(&slide).unwrap();
    let layout_doc = Document::parse(&layout).unwrap();
    let inherited = shape(&layout_doc, "body");
    shape(&slide_doc, "body")
        .descendants()
        .filter(|p| p.has_tag_name("p"))
        .map(|p| {
            let marker = |n: &Node<'_, '_>| {
                ["buNone", "buChar", "buAutoNum"]
                    .iter()
                    .any(|tag| n.has_tag_name(*tag))
            };
            let level = p
                .children()
                .find(|n| n.has_tag_name("pPr"))
                .and_then(|n| n.attribute("lvl"))
                .unwrap_or("0")
                .parse::<usize>()
                .unwrap()
                + 1;
            let tag = format!("lvl{level}pPr");
            p.descendants()
                .find(marker)
                .or_else(|| {
                    inherited
                        .descendants()
                        .find(|n| n.has_tag_name(tag.as_str()))
                        .unwrap()
                        .descendants()
                        .find(marker)
                })
                .filter(|n| n.has_tag_name("buAutoNum"))
                .map(|n| n.attribute("startAt").unwrap().parse().unwrap())
        })
        .collect()
}

#[test]
fn pptx_placeholder_text_preserves_runs_and_inheritance() {
    assert_text_styles_and_geometry();
    assert_list_styles_and_continuations();
    assert_list_fallbacks_and_diagnostic_deduplication();
    assert_marker_variants();
    assert_empty_text_body();
}

fn assert_text_styles_and_geometry() {
    let source = "# Matching\n\nBody with styles.\n\n> Quote.\n\nFootnote.[^a]\n\n[^a]: Footnote.\n\n```rust title=\"Example\"\nfn main() {}\n```\n\n---\n\n# Same\n\nBody.\n\n---\n\n# Different\n\nBody.\n";
    let mut normal = m::paragraph("Body with styles.");
    normal["spaceBeforePx"] = json!(12.25);
    let mut runs = vec![
        m::run("ordinary body text with the dominant style"),
        m::run("bold"),
        m::run("italic"),
        m::run("underline"),
        m::run("strike"),
        m::run("spacing"),
        m::run("super"),
        m::run("sub"),
        m::run("highlight"),
        m::run("transparent"),
        m::run("fonts"),
        m::run("size"),
        m::run("  <&\"'\t  "),
        m::run("linked"),
        m::run("relative"),
    ];
    runs[1]["style"]["bold"] = json!(true);
    runs[2]["style"]["italic"] = json!(true);
    runs[3]["style"]["underline"] = json!(true);
    runs[4]["style"]["strike"] = json!(true);
    runs[5]["style"]["letterSpacingPx"] = json!(0.125);
    runs[6]["style"]["baselineShift"] = json!("super");
    runs[7]["style"]["baselineShift"] = json!("sub");
    runs[8]["style"]["highlight"] = m::color(200, 100, 50, 0.333333);
    runs[8]["style"]["color"] = m::color(1, 2, 3, 0.123456);
    runs[8]["style"]["fontFamily"] = json!("Osaka-Mono");
    runs[9]["style"]["color"] = m::color(90, 80, 70, 0.0);
    runs[10]["style"]["fontFamily"] = json!("Osaka");
    runs[11]["style"]["sizePx"] = json!(32.25);
    runs[12]["breakBefore"] = json!(3);
    runs[13]["href"] = json!("https://example.com");
    runs[14]["href"] = json!("#part");
    normal["runs"] = json!(runs);
    let mut quote = m::fragment("body:1", m::text("Quote."));
    quote["content"]["paragraphs"][0]["marginLeftPx"] = json!(26.25);
    quote["content"]["paragraphs"][0]["spaceBeforePx"] = json!(8.25);
    quote["content"]["paragraphs"][0]["linePitchPx"] = json!(30.3);
    quote["decorations"] = json!([{"rect":{"x":20.125,"y":70.375,"w":2.25,"h":30.5},"fill":m::color(5,6,7,0.25),"border":null}]);
    let mut note = m::item("Footnote.", 0, true, Some(1));
    note["marginLeftPx"] = json!(32.5);
    let mut marker = m::run("1");
    marker["style"]["baselineShift"] = json!("super");
    marker["href"] = json!("#fn-a");
    let mut reference = m::fragment("body:2", m::text("Footnote."));
    reference["content"]["paragraphs"][0]["runs"] = json!([m::run("Footnote."), marker]);
    let mut code = m::fragment(
        "code:0",
        paragraphs(vec![m::paragraph("Example"), m::paragraph("fn main() {}")]),
    );
    code["content"]["paragraphs"][0]["runs"][0]["style"]["sizePx"] = json!(18.5);
    code["content"]["paragraphs"][0]["runs"][0]["style"]["bold"] = json!(true);
    code["content"]["paragraphs"][0]["runs"][0]["style"]["fontFamily"] = json!("Osaka");
    let mut token = m::run("main");
    token["style"]["color"] = m::color(200, 50, 20, 0.5);
    code["content"]["paragraphs"][1]["runs"] = json!([m::run("fn "), token, m::run("() {}")]);
    code["box"] = json!({"fill":m::color(240,240,240,1.0),"border":{"color":m::color(1,2,3,0.5),"widthPx":1.25},"radiusPx":4.5,"ownership":"shape"});
    let mut matching = m::page(
        "matching",
        0,
        vec![
            m::fragment("body:0", paragraphs(vec![normal])),
            quote,
            reference,
            m::fragment("body:3", paragraphs(vec![note])),
        ],
        vec![code],
    );
    let mut same = m::page(
        "same",
        0,
        vec![m::fragment("body:0", m::text("Body."))],
        vec![],
    );
    same["slots"][1]["fragments"][0]["content"]["paragraphs"][0]["spaceBeforePx"] = json!(12.25);
    same["slots"][1]["fragments"][0]["content"]["paragraphs"][0]["runs"][0]["style"]["sizePx"] =
        json!(24.500001);
    same["slots"][1]["frame"]["h"] = json!(150.5);
    let mut different = m::page(
        "different",
        0,
        vec![m::fragment("body:0", m::text("Body."))],
        vec![],
    );
    different["slots"][1]["frame"]["x"] = json!(30.125);
    different["slots"][1]["fragments"][0]["rect"]["x"] = json!(38.125);
    different["slots"][1]["fragments"][0]["content"]["paragraphs"][0]["align"] = json!("right");
    different["slots"][1]["fragments"][0]["content"]["paragraphs"][0]["linePitchPx"] =
        json!(35.125);
    // The first paragraph offset has the same definition on layout and slide.
    matching["slots"][1]["frame"]["y"] = json!(40.25);
    let measured = m::measurement(vec![matching, same, different]);
    let derived = derive(source, &measured);
    let body_frame = derived.design().first_layout().placeholders()[1].frame;
    assert_eq!(body_frame.y, 614363);
    assert_eq!(body_frame.height, 1202531);
    assert!(
        derived.pages()[0].slots()[1]
            .paragraphs()
            .nth(1)
            .unwrap()
            .style()
            .line_spacing()
            .is_none(),
        "30.3 px ties to the same checked 2273 as 30.31 px"
    );
    let (bytes, diagnostics) = package(&derived);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let slide = xml(&bytes, "ppt/slides/slide1.xml");
    let doc = Document::parse(&slide).unwrap();
    let body = shape(&doc, "body");
    assert!(shape(&doc, "title")
        .descendants()
        .any(|n| n.has_tag_name("ph")
            && n.attribute("type") == Some("title")
            && n.attribute("idx").is_none()));
    assert!(body.descendants().any(|n| n.has_tag_name("ph")
        && n.attribute("type") == Some("body")
        && n.attribute("idx") == Some("1")));
    assert!(!body.descendants().any(|n| n.has_tag_name("xfrm")));
    assert!(run(body, "ordinary body text with the dominant style")
        .children()
        .all(|n| !n.has_tag_name("rPr")));
    assert!(run(body, "1")
        .children()
        .any(|n| n.has_tag_name("rPr") && n.attribute("baseline") == Some("30000")));
    for (text, attr, value) in [
        ("bold", "b", "1"),
        ("italic", "i", "1"),
        ("underline", "u", "sng"),
        ("strike", "strike", "sngStrike"),
        ("spacing", "spc", "9"),
        ("super", "baseline", "30000"),
        ("sub", "baseline", "-25000"),
        ("size", "sz", "2419"),
    ] {
        let r = run(body, text)
            .children()
            .find(|n| n.has_tag_name("rPr"))
            .unwrap();
        assert_eq!(r.attribute(attr), Some(value), "{text}");
        assert_eq!(
            r.attributes().len(),
            1,
            "only the differing property: {text}"
        );
        assert!(!r.children().any(|n| n.is_element()));
        assert_eq!(&slide[r.range()], format!("<a:rPr {attr}=\"{value}\"/>"));
    }
    let highlighted = run(body, "highlight")
        .children()
        .find(|n| n.has_tag_name("rPr"))
        .unwrap();
    let order: Vec<_> = highlighted
        .children()
        .filter(|n| n.is_element())
        .map(|n| n.tag_name().name())
        .collect();
    assert_eq!(order, ["solidFill", "highlight", "latin", "ea"]);
    let invalid = slide.replacen(
        "<a:highlight>",
        "<a:latin typeface=\"Osaka\"/><a:highlight>",
        1,
    );
    let invalid = replace_part(&bytes, "ppt/slides/slide1.xml", &invalid);
    support::assert_package_structure(&invalid).unwrap();
    assert!(support::assert_package_xsd(&invalid)
        .unwrap_err()
        .contains("highlight"));
    assert!(slide.contains("<a:alpha val=\"33333\"/>"));
    assert!(slide.contains("<a:alpha val=\"12346\"/>"));
    assert!(slide.contains("<a:alpha val=\"0\"/>"));
    assert_eq!(
        body.descendants().filter(|n| n.has_tag_name("br")).count(),
        3
    );
    assert!(body
        .descendants()
        .any(|n| n.has_tag_name("t") && n.text() == Some("  <&\"'\t  ")));
    assert!(!slide.contains("hlinkClick"));
    assert!(!slide.contains("xml:space"));
    assert!(!slide.contains("mc:Ignorable"));
    assert!(!slide.contains('\n'));
    let first = body.descendants().find(|n| n.has_tag_name("p")).unwrap();
    assert!(first
        .descendants()
        .any(|n| n.has_tag_name("spcPts") && n.attribute("val") == Some("0")));
    assert!(body.descendants().any(|n| n.has_tag_name("spcBef")));
    let body_pr = body
        .descendants()
        .find(|n| n.has_tag_name("bodyPr"))
        .unwrap();
    for attr in ["lIns", "tIns", "rIns", "bIns"] {
        assert_eq!(body_pr.attribute(attr), Some("0"));
    }
    assert_eq!(body_pr.attribute("anchor"), Some("t"));
    assert!(body_pr.children().any(|n| n.has_tag_name("noAutofit")));
    let text_pos = slide.find("<a:t>ordinary").unwrap();
    assert!(slide.find("val=\"050607\"").unwrap() < text_pos);
    let code = shape(&doc, "code");
    let code_title = run(code, "Example")
        .children()
        .find(|n| n.has_tag_name("rPr"))
        .unwrap();
    assert_eq!(code_title.attribute("sz"), Some("1388"));
    assert_eq!(code_title.attribute("b"), Some("1"));
    for tag in ["latin", "ea"] {
        assert!(code_title
            .children()
            .any(|n| n.has_tag_name(tag) && n.attribute("typeface") == Some("Osaka")));
        assert!(run(body, "fonts")
            .descendants()
            .any(|n| n.has_tag_name(tag) && n.attribute("typeface") == Some("Osaka")));
    }
    assert!(run(code, "main")
        .descendants()
        .any(|n| n.has_tag_name("alpha") && n.attribute("val") == Some("50000")));
    let code_box = doc
        .descendants()
        .find(|n| {
            n.has_tag_name("sp")
                && n.descendants()
                    .any(|n| n.has_tag_name("prstGeom") && n.attribute("prst") == Some("roundRect"))
        })
        .unwrap();
    assert!(code_box.range().start < code.range().start);
    assert!(code_box.descendants().any(|n| n.has_tag_name("gd")
        && n.attribute("name") == Some("adj")
        && n.attribute("fmla") == Some("val 6527")));
    let body_paragraphs: Vec<_> = body.descendants().filter(|n| n.has_tag_name("p")).collect();
    assert!(body_paragraphs[1]
        .descendants()
        .any(|n| n.attribute("marL") == Some("250031")));
    let footnote = body_paragraphs[3];
    assert!(footnote.descendants().any(|n| n.has_tag_name("buAutoNum")
        && n.attribute("type") == Some("arabicPeriod")
        && n.attribute("startAt") == Some("1")));
    assert!(
        footnote
            .descendants()
            .any(|n| n.attribute("marL") == Some("309563")
                && n.attribute("indent") == Some("-233363"))
    );
    assert!(run(code, "main")
        .descendants()
        .any(|n| n.attribute("val") == Some("C83214")));
    assert_eq!(
        code_box
            .descendants()
            .find(|n| n.has_tag_name("ln"))
            .unwrap()
            .attribute("w"),
        Some("11906")
    );
    let layout = xml(&bytes, "ppt/slideLayouts/slideLayout1.xml");
    let layout_doc = Document::parse(&layout).unwrap();
    let body_level = shape(&layout_doc, "body")
        .descendants()
        .find(|n| n.has_tag_name("lvl1pPr"))
        .unwrap();
    assert_eq!(
        body_level
            .children()
            .find(|n| n.has_tag_name("defRPr"))
            .unwrap()
            .attribute("sz"),
        Some("1838")
    );
    assert_eq!(
        body_level
            .children()
            .find(|n| n.has_tag_name("lnSpc"))
            .unwrap()
            .children()
            .find(|n| n.has_tag_name("spcPts"))
            .unwrap()
            .attribute("val"),
        Some("2273")
    );
    assert!(!slide.contains("<p:bg>"));
    let same = xml(&bytes, "ppt/slides/slide2.xml");
    let doc = Document::parse(&same).unwrap();
    let body = shape(&doc, "body");
    assert!(!body.descendants().any(|n| n.has_tag_name("xfrm")));
    assert!(run(body, "Body.")
        .children()
        .all(|n| !n.has_tag_name("rPr")));
    let different = xml(&bytes, "ppt/slides/slide3.xml");
    assert!(different.contains("<p:bg>"));
    let doc = Document::parse(&different).unwrap();
    let body = shape(&doc, "body");
    assert_eq!(
        body.descendants()
            .find(|n| n.has_tag_name("off"))
            .unwrap()
            .attribute("x"),
        Some("286941")
    );
    let ppr = body.descendants().find(|n| n.has_tag_name("pPr")).unwrap();
    assert_eq!(ppr.attribute("algn"), Some("r"));
    assert_eq!(
        ppr.descendants()
            .find(|n| n.has_tag_name("lnSpc"))
            .unwrap()
            .children()
            .find(|n| n.has_tag_name("spcPts"))
            .unwrap()
            .attribute("val"),
        Some("2634")
    );
}

fn assert_list_styles_and_continuations() {
    let source = "# Lists\n\n3. First\n\n   Continuation.\n\n4. Second\n\n   - Nested\n\nBreak.\n\n- Bullet\n";
    let mut first = m::item("First", 0, true, Some(3));
    first["runs"][0]["text"] = json!("First".repeat(10));
    first["marginLeftPx"] = json!(4.25);
    first["list"]["marker"]["color"] = m::color(10, 20, 30, 0.5);
    let mut continuation = first.clone();
    continuation["runs"][0]["text"] = json!("Continuation.");
    continuation["list"]["start"] = Value::Null;
    continuation["list"]["continuation"] = json!(true);
    let mut nested = m::item("Nested", 1, false, None);
    nested["list"]["marker"]["style"] = json!("circle");
    let measured = m::measurement(vec![m::page(
        "lists",
        0,
        vec![
            m::fragment(
                "body:0",
                paragraphs(vec![
                    first,
                    continuation,
                    m::item("Second", 0, true, None),
                    nested,
                ]),
            ),
            m::fragment("body:1", m::text("Break.")),
            m::fragment(
                "body:2",
                paragraphs(vec![m::item("Bullet", 0, false, None)]),
            ),
        ],
        vec![],
    )]);
    let derived = derive(source, &measured);
    let (bytes, _) = package(&derived);
    let slide = xml(&bytes, "ppt/slides/slide1.xml");
    let doc = Document::parse(&slide).unwrap();
    let body = shape(&doc, "body");
    let ps: Vec<_> = body.descendants().filter(|n| n.has_tag_name("p")).collect();
    let layout_xml = xml(&bytes, "ppt/slideLayouts/slideLayout1.xml");
    let layout_doc = Document::parse(&layout_xml).unwrap();
    let inherited = shape(&layout_doc, "body")
        .descendants()
        .find(|n| n.has_tag_name("lvl1pPr"))
        .unwrap();
    for (i, expected) in [(0, "3"), (2, "4")] {
        let numbering = ps[i]
            .descendants()
            .find(|n| n.has_tag_name("buAutoNum"))
            .or_else(|| {
                inherited
                    .descendants()
                    .find(|n| n.has_tag_name("buAutoNum"))
            })
            .unwrap();
        assert_eq!(numbering.attribute("startAt"), Some(expected));
    }
    assert!(ps[1].descendants().any(|n| n.has_tag_name("buNone")));
    assert!(ps[3].descendants().any(|n| n.attribute("lvl") == Some("1")));
    assert!(xml(&bytes, "ppt/slideLayouts/slideLayout1.xml")
        .contains("<a:buClr><a:srgbClr val=\"0A141E\"><a:alpha val=\"50000\"/>"));
    assert!(!ps[1]
        .descendants()
        .any(|n| n.has_tag_name("buClrTx") || n.has_tag_name("buClr")));
    let frame = derived.design().first_layout().placeholders()[1].frame;
    assert_eq!(frame.x, -38100);
    assert_eq!(inherited.attribute("marL"), Some("273844"));
    assert_eq!(inherited.attribute("indent"), Some("-233363"));
    assert!(ps[1]
        .descendants()
        .any(|n| n.attribute("indent") == Some("0")));
    assert!(ps[2]
        .descendants()
        .any(|n| n.attribute("marL") == Some("233363")));
    let bullet = ps[5]
        .descendants()
        .find(|n| n.has_tag_name("buChar"))
        .unwrap();
    assert_eq!(bullet.attribute("char"), Some("•"));
}

fn assert_list_fallbacks_and_diagnostic_deduplication() {
    let deep = (0..10)
        .map(|level| format!("{}- Deep\n", "    ".repeat(level)))
        .collect::<String>();
    let source=format!("---\npublic_reveal: steps\n---\n# Notes\n\n{deep}\n\nBody.\n\n```\nCode\n```\n\n::: {{reveal}}\n\nLater.\n\n:::\n");
    let mut deep: Vec<_> = (0..10).map(|l| m::item("Deep", l, false, None)).collect();
    deep[9]["runs"][0]["style"]["sizePx"] = json!(90);
    deep[9]["runs"][0]["text"] = json!("long".repeat(500));
    deep[9]["list"]["marker"]["style"] = json!("square");
    let corrupt = "\u{b}\u{c}\u{fffe}";
    let body = vec![
        m::fragment("body:0", paragraphs(deep)),
        m::fragment("body:1", m::text(&format!("Body{corrupt}."))),
    ];
    let code = vec![m::fragment("code:0", m::text(&format!("Code{corrupt}")))];
    let first = m::page("notes", 0, body.clone(), code.clone());
    let mut final_body = body;
    final_body.push(m::fragment("body:2", m::text("Later.")));
    let derived = derive(
        &source,
        &m::measurement(vec![first, m::page("notes", 1, final_body, code)]),
    );
    let styles = derived.design().first_layout().placeholders()[1]
        .content
        .text_styles()
        .unwrap();
    assert_eq!(styles.first().font_size.get(), 1838);
    assert_eq!(
        styles
            .levels()
            .find(|(l, _)| *l == ListLevel::Nine)
            .unwrap()
            .1
            .font_size
            .get(),
        1838
    );
    let (bytes, diagnostics) = package(&derived);
    assert_eq!(
        diagnostics
            .iter()
            .filter(|d| matches!(d.kind, DiagnosticKind::ListLevelClamped { .. }))
            .count(),
        1
    );
    assert_eq!(
        diagnostics
            .iter()
            .filter(|d| matches!(d.kind, DiagnosticKind::ForbiddenXmlCharacters { .. }))
            .count(),
        2
    );
    assert_eq!(diagnostics.len(), 3);
    for d in &diagnostics {
        assert!(
            matches!(&d.location,MeasurementLocation::Fragment{key,step:0,slot,fragment,..} if key=="notes" && ["body","code"].contains(&slot.as_str()) && fragment.starts_with(slot))
        );
    }
    for i in 1..=2 {
        let slide = xml(&bytes, &format!("ppt/slides/slide{i}.xml"));
        for c in corrupt.chars() {
            assert!(!slide.contains(c));
        }
        assert!(slide.contains("<a:t>Body.</a:t>"));
        assert!(slide.contains("<a:t>Code</a:t>"));
        assert!(slide.contains("lvl=\"8\""));
    }
}

fn assert_empty_text_body() {
    let mut page = m::page("slide-1", 0, vec![], vec![]);
    page["slots"][0]["fragments"][0]["rect"] = Value::Null;
    page["slots"][0]["fragments"][0]["content"] = paragraphs(vec![]);
    let derived = derive("# \n", &m::measurement(vec![page]));
    let (bytes, _) = package(&derived);
    let slide = xml(&bytes, "ppt/slides/slide1.xml");
    assert!(!Document::parse(&slide)
        .unwrap()
        .descendants()
        .any(|n| n.has_tag_name("p")));
}

fn assert_marker_variants() {
    let kinds = [
        ("disc", None, "•"),
        ("circle", None, "◦"),
        ("square", None, "▪"),
        ("decimal", Some(4), "arabicPeriod"),
        ("lower-alpha", Some(3), "alphaLcPeriod"),
        ("upper-alpha", Some(2), "alphaUcPeriod"),
        ("lower-roman", Some(5), "romanLcPeriod"),
        ("upper-roman", Some(6), "romanUcPeriod"),
        ("none", None, ""),
    ];
    let mut body = Vec::new();
    let mut source = "# Markers\n\n".to_owned();
    for (index, (kind, start, _)) in kinds.iter().enumerate() {
        if index > 0 {
            source.push_str("Break.\n\n");
            body.push(m::fragment(
                &format!("body:{}", body.len()),
                m::text("Break."),
            ));
        }
        source.push_str("- Item\n\n");
        let mut paragraph = m::item("Item", 0, start.is_some(), *start);
        if index == 0 {
            paragraph["runs"][0]["text"] = json!("Item".repeat(100));
        }
        paragraph["marginLeftPx"] = json!(12.25);
        paragraph["list"]["marker"] = if *kind == "none" {
            json!({"style":"none"})
        } else {
            json!({"style":kind,"color":m::color(17,34,51,1.0)})
        };
        body.push(m::fragment(
            &format!("body:{}", body.len()),
            paragraphs(vec![paragraph]),
        ));
    }
    let measured = m::measurement(vec![m::page("markers", 0, body, vec![])]);
    let derived = derive(&source, &measured);
    let (bytes, diagnostics) = package(&derived);
    assert!(diagnostics.is_empty());
    let slide = xml(&bytes, "ppt/slides/slide1.xml");
    let layout = xml(&bytes, "ppt/slideLayouts/slideLayout1.xml");
    for (index, (kind, start, expected)) in kinds.into_iter().enumerate() {
        if kind == "none" {
            continue;
        }
        let marker = if let Some(start) = start {
            format!("<a:buAutoNum type=\"{expected}\" startAt=\"{start}\"/>")
        } else {
            format!("<a:buChar char=\"{expected}\"/>")
        };
        let document = if index == 0 { &layout } else { &slide };
        let doc = Document::parse(document).unwrap();
        let body = shape(&doc, "body");
        let owner = if index == 0 {
            body.descendants()
                .find(|n| n.has_tag_name("lvl1pPr"))
                .unwrap()
        } else {
            body.descendants()
                .filter(|n| n.has_tag_name("p"))
                .nth(index * 2)
                .unwrap()
        };
        assert!(
            document[owner.range()].contains(&marker),
            "{kind}: {marker}"
        );
    }
    let doc = Document::parse(&slide).unwrap();
    let last = shape(&doc, "body")
        .descendants()
        .rfind(|n| n.has_tag_name("p"))
        .unwrap();
    assert!(last.descendants().any(|n| n.has_tag_name("buNone")));
    assert!(last.descendants().all(|n| n.attribute("lvl").is_none()));
    assert!(last
        .descendants()
        .any(|n| n.attribute("indent") == Some("0")));
}

#[test]
fn pptx_slide_refuses_non_text_with_typed_fragment_context() {
    let layout::LayoutDerivationError::UnsupportedContent(error) =
        derive_result(m::RICH, &m::rich()).unwrap_err()
    else {
        panic!("typed content error before positioning")
    };
    assert!(
        matches!(&error,UnsupportedContentError{location:MeasurementLocation::Fragment{key,slot,fragment,..},content:UnsupportedContent::Table} if key=="rich" && slot=="body" && fragment=="body:2")
    );
    assert!(error.to_string().contains("body:2"));
    let mut picture = m::page("picture", 0, vec![], vec![]);
    picture["slots"][3]["fragments"] = json!([m::fragment(
        "image:0",
        json!({"kind":"picture","src":"assets/0123456789abcdef-native.png"})
    )]);
    let raster = m::page(
        "raster",
        0,
        vec![m::fragment("body:0", json!({"kind":"raster"}))],
        vec![],
    );
    let codes = m::page(
        "codes",
        0,
        vec![],
        vec![
            m::fragment("code:0", m::text("a")),
            m::fragment("code:1", m::text("b")),
        ],
    );
    for (source, page, kind, slot) in [
        (
            "# Picture\n\n![Alt](native.png)\n",
            picture,
            UnsupportedContent::Picture,
            "image",
        ),
        (
            "# Raster\n\n```math\nx^2\n```\n",
            raster,
            UnsupportedContent::Raster,
            "body",
        ),
        (
            "# Codes\n\n```\na\n```\n\n```\nb\n```\n",
            codes,
            UnsupportedContent::IndependentCodeBlock,
            "code",
        ),
    ] {
        let derived = derive(source, &m::measurement(vec![page]));
        let TextPackageError::Slide(error) = build_text(&derived).unwrap_err() else {
            panic!("typed content error")
        };
        assert!(
            matches!(&error,SlideEmissionError::UnsupportedContent(UnsupportedContentError{content,location:MeasurementLocation::Fragment{slot:actual,..}}) if *content==kind && actual==slot)
        );
    }
}

#[test]
fn pptx_text_package_pairs_each_page_with_its_derived_layout() {
    let source =
        "<!-- {\"layout\":\"a\"} -->\n# One\n\n---\n\n<!-- {\"layout\":\"b\"} -->\n# Two\n";
    let deck = m::render_with_layouts(source, "", &["a", "b"]);
    let measured = m::measurement(vec![
        m::page("one", 0, vec![], vec![]),
        m::page("two", 0, vec![], vec![]),
    ]);
    let plan = CapturePlan::new(validate_measurement(&deck, &measured).unwrap(), 1.0).unwrap();
    let mut results = m::capture_results(&plan);
    for background in results.backgrounds.values_mut() {
        background.diagnostics.clear();
    }
    let capture = plan.complete(results).unwrap();
    let derived = layout::derive(&capture).unwrap().0;
    let output = build_text(&derived).unwrap();
    support::assert_package_valid(&output.bytes).unwrap();
    for i in 1..=2 {
        let rels = xml(
            &output.bytes,
            &format!("ppt/slides/_rels/slide{i}.xml.rels"),
        );
        assert!(rels.contains(&format!("Target=\"../slideLayouts/slideLayout{i}.xml\"")));
    }
}

fn derive_result(
    source: &str,
    measured: &PptxMeasurement,
) -> Result<DerivedLayouts, layout::LayoutDerivationError> {
    let deck = m::render(source);
    let plan = CapturePlan::new(validate_measurement(&deck, measured).unwrap(), 1.0).unwrap();
    let mut captures = m::capture_results(&plan);
    for background in captures.backgrounds.values_mut() {
        background.diagnostics.clear();
    }
    layout::derive(&plan.complete(captures).unwrap()).map(|(derived, _)| derived)
}

#[test]
fn pptx_fragment_origin_positions_padded_and_centered_text() {
    let page = |key: &str, y: f64| {
        let mut p = m::page(
            key,
            0,
            vec![m::fragment("body:0", m::text("Text."))],
            vec![],
        );
        p["slots"][1]["frame"] = json!({"x":20,"y":100,"w":600,"h":300});
        p["slots"][1]["fragments"][0]["rect"] = json!({"x":40,"y":y,"w":400,"h":50});
        p["slots"][1]["fragments"][0]["content"]["paragraphs"][0]["spaceBeforePx"] = json!(2.25);
        p["slots"][1]["fragments"][0]["content"]["paragraphs"][0]["marginLeftPx"] = json!(23.25);
        p["slots"][1]["fragments"][0]["content"]["paragraphs"][0]["marginRightPx"] = json!(180.0);
        p["slots"][1]["fragments"][0]["content"]["paragraphs"][0]["softWrapped"] = json!(true);
        p
    };
    let measured = m::measurement(vec![
        page("padded", 120.0),
        page("same", 120.0),
        page("centered", 200.0),
    ]);
    let derived = derive(
        "# Padded\n\nText.\n\n---\n\n# Same\n\nText.\n\n---\n\n# Centered\n\nText.\n",
        &measured,
    );
    let body = &derived.design().first_layout().placeholders()[1];
    assert_eq!(body.frame.y, 1164431);
    assert_eq!(body.frame.height, 2645569);
    assert_eq!(
        body.content
            .text_styles()
            .unwrap()
            .first()
            .indent
            .margin_left(),
        221456
    );
    let (bytes, _) = package(&derived);
    let layout = xml(&bytes, "ppt/slideLayouts/slideLayout1.xml");
    assert!(layout.contains("y=\"1164431\""));
    let slide = xml(&bytes, "ppt/slides/slide3.xml");
    assert!(shape(&Document::parse(&slide).unwrap(), "body")
        .descendants()
        .any(|n| n.has_tag_name("off") && n.attribute("y") == Some("1926431")));
    // A narrower fragment keeps its measured wrap width through a paragraph override.
    assert!(slide.contains("marR=\"1714500\""));
}

#[test]
fn pptx_refuses_non_vertical_fragment_flow() {
    let mut page = m::page(
        "columns",
        0,
        vec![
            m::fragment("body:0", m::text("First.")),
            m::fragment("body:1", m::text("Second.")),
        ],
        vec![],
    );
    page["slots"][1]["frame"] = json!({"x":0,"y":0,"w":600,"h":400});
    page["slots"][1]["fragments"][0]["rect"] = json!({"x":0,"y":100,"w":200,"h":50});
    page["slots"][1]["fragments"][1]["rect"] = json!({"x":300,"y":100,"w":200,"h":50});
    let error = derive_result(
        "# Columns\n\nFirst.\n\nSecond.\n",
        &m::measurement(vec![page]),
    )
    .unwrap_err();
    assert!(
        matches!(error,layout::LayoutDerivationError::UnsupportedContent(UnsupportedContentError {
        location: MeasurementLocation::Fragment{ref key,ref slot,ref fragment,..},content:UnsupportedContent::NonVerticalTextFlow
    }) if key=="columns" && slot=="body" && fragment=="body:1")
    );
}

#[test]
fn pptx_first_line_at_or_below_slot_bottom_is_a_located_error() {
    for y in [140.25, 150.25] {
        let mut page = m::page(
            "clipped",
            0,
            vec![m::fragment("body:0", m::text("Text."))],
            vec![],
        );
        page["slots"][1]["fragments"][0]["rect"]["y"] = json!(y);
        let error = derive_result("# Clipped\n\nText.\n", &m::measurement(vec![page])).unwrap_err();
        assert!(error
            .to_string()
            .contains("first line at or below the slot bottom"));
        assert!(
            matches!(error, layout::LayoutDerivationError::FirstLineAtOrBelowSlotBottom { location: MeasurementLocation::Fragment {ref key, ref slot, ref fragment,..},..} if key=="clipped" && slot=="body" && fragment=="body:0")
        );
    }
}

#[test]
fn pptx_every_native_item_has_the_same_sequence_start() {
    let measured = m::measurement(vec![m::page(
        "numbering",
        0,
        vec![m::fragment(
            "body:0",
            paragraphs(vec![
                m::item("One", 0, true, Some(3)),
                m::item("Two", 0, true, None),
            ]),
        )],
        vec![],
    )]);
    let derived = derive("# Numbering\n\n3. One\n4. Two\n", &measured);
    let (bytes, _) = package(&derived);
    assert_eq!(numbering_starts(&bytes, 1), [Some(3), Some(3)]);
}

#[test]
fn pptx_out_of_range_native_ordinals_are_rejected() {
    for (start, count) in [(0, 1), (32768, 1), (32767, 2)] {
        let deck = m::render(&format!(
            "# Range\n\n{start}. One\n{}",
            if count == 2 { "32768. Two\n" } else { "" }
        ));
        let mut items = vec![m::item("One", 0, true, Some(start))];
        if count == 2 {
            items.push(m::item("Two", 0, true, None));
        }
        let measured = m::measurement(vec![m::page(
            "range",
            0,
            vec![m::fragment("body:0", paragraphs(items))],
            vec![],
        )]);
        let error = validate_measurement(&deck, &measured).unwrap_err();
        assert!(
            matches!(error.location, MeasurementLocation::Fragment {ref key, ref slot,ref fragment,..} if key=="range" && slot=="body" && fragment=="body:0")
        );
    }
}

#[test]
fn pptx_first_paragraph_does_not_vote_for_space_before_and_cancels_inheritance() {
    let mut first = m::paragraph(&"First".repeat(50));
    first["spaceBeforePx"] = json!(7.0);
    let mut second = m::paragraph("Second");
    second["spaceBeforePx"] = json!(12.5);
    let measured = m::measurement(vec![m::page(
        "spacing",
        0,
        vec![m::fragment("body:0", paragraphs(vec![first, second]))],
        vec![],
    )]);
    let derived = derive("# Spacing\n\n> First\n>\n> Second\n", &measured);
    assert_eq!(
        derived.design().first_layout().placeholders()[1]
            .content
            .text_styles()
            .unwrap()
            .first()
            .space_before
            .get(),
        938
    );
    assert_eq!(
        derived.pages()[0].slots()[1]
            .paragraphs()
            .next()
            .unwrap()
            .style()
            .space_before()
            .unwrap()
            .get(),
        0
    );
    let (bytes, _) = package(&derived);
    let slide = xml(&bytes, "ppt/slides/slide1.xml");
    let doc = Document::parse(&slide).unwrap();
    let first = shape(&doc, "body")
        .descendants()
        .find(|n| n.has_tag_name("p"))
        .unwrap();
    assert!(first
        .descendants()
        .any(|n| n.has_tag_name("spcPts") && n.attribute("val") == Some("0")));
}

#[test]
fn pptx_decoration_stroke_is_inset_and_empty_properties_are_omitted() {
    let mut fragment = m::fragment("body:0", paragraphs(vec![m::item("Item", 0, false, None)]));
    fragment["decorations"] = json!([{"rect":{"x":10,"y":20,"w":100,"h":40},"fill":null,"border":{"color":m::color(1,2,3,1.0),"widthPx":2.0}}]);
    let derived = derive(
        "# Decoration\n\n- Item\n",
        &m::measurement(vec![m::page("decoration", 0, vec![fragment], vec![])]),
    );
    let (bytes, _) = package(&derived);
    let slide = xml(&bytes, "ppt/slides/slide1.xml");
    let doc = Document::parse(&slide).unwrap();
    let decoration = shape(&doc, "Decoration 2");
    let offset = decoration
        .descendants()
        .find(|n| n.has_tag_name("off"))
        .unwrap();
    assert_eq!(offset.attribute("x"), Some("104775"));
    assert_eq!(offset.attribute("y"), Some("200025"));
    let extent = decoration
        .descendants()
        .find(|n| n.has_tag_name("ext"))
        .unwrap();
    assert_eq!(extent.attribute("cx"), Some("933450"));
    assert_eq!(extent.attribute("cy"), Some("361950"));
    assert!(!slide.contains("<a:pPr lvl=\"0\"></a:pPr>"));
    assert!(!slide.contains("<p:spPr></p:spPr>"));
}

#[test]
fn pptx_fragment_gaps_use_measured_text_ends_and_independent_origins() {
    let mut first = m::fragment("body:0", m::text("First."));
    first["rect"] = json!({"x":45.25,"y":112.125,"w":300.5,"h":110.0});
    first["content"]["paragraphs"][0]["spaceBeforePx"] = json!(8.25);
    first["content"]["textEndPx"] = json!(50.5);
    let mut second = m::fragment("body:1", m::text("Second."));
    second["rect"] = json!({"x":55.25,"y":200.75,"w":500.0,"h":45.0});
    second["content"]["paragraphs"][0]["spaceBeforePx"] = json!(4.125);
    second["content"]["paragraphs"][0]["marginLeftPx"] = json!(41.0);
    second["content"]["paragraphs"][0]["marginRightPx"] = json!(65.25);
    second["content"]["paragraphs"][0]["softWrapped"] = json!(true);
    second["content"]["textEndPx"] = json!(40.0);
    let mut page = m::page("gaps", 0, vec![first, second], vec![]);
    page["slots"][1]["frame"] = json!({"x":20.5,"y":100.0,"w":600.0,"h":300.0});
    let derived = derive("# Gaps\n\nFirst.\n\nSecond.\n", &m::measurement(vec![page]));
    let style = derived.design().first_layout().placeholders()[1]
        .content
        .text_styles()
        .unwrap()
        .first();
    let ps: Vec<_> = derived.pages()[0].slots()[1].paragraphs().collect();
    // (200.75 + 4.125) - (112.125 + 50.5) = 42.25px, not rect height or fragment-local spacing.
    assert_eq!(
        ps[1]
            .style()
            .space_before()
            .unwrap_or(style.space_before)
            .get(),
        3169
    );
    assert_eq!(
        ps[1]
            .style()
            .margin_left()
            .map_or(style.indent.margin_left(), |v| v.get()),
        390525
    );
    assert_eq!(ps[1].style().margin_right().unwrap().get(), 621506);
    let (bytes, _) = package(&derived);
    let slide = xml(&bytes, "ppt/slides/slide1.xml");
    let doc = Document::parse(&slide).unwrap();
    let second = shape(&doc, "body")
        .descendants()
        .filter(|n| n.has_tag_name("p"))
        .nth(1)
        .unwrap();
    assert_eq!(
        second
            .children()
            .find(|n| n.has_tag_name("pPr"))
            .unwrap()
            .attribute("marR"),
        Some("621506")
    );
    let layout = xml(&bytes, "ppt/slideLayouts/slideLayout1.xml");
    let doc = Document::parse(&layout).unwrap();
    let level = shape(&doc, "body")
        .descendants()
        .find(|n| n.has_tag_name("lvl1pPr"))
        .unwrap();
    assert_eq!(
        level
            .children()
            .find(|n| n.has_tag_name("spcBef"))
            .unwrap()
            .children()
            .find(|n| n.has_tag_name("spcPts"))
            .unwrap()
            .attribute("val"),
        Some("3169")
    );
}

#[test]
fn pptx_background_owned_out_of_range_markers_never_synthesize_text() {
    for start in [0, 32768, 32767] {
        let mut items = vec![
            m::item("First", 1, true, (start == 32767).then_some(start)),
            m::item("Second", 1, true, None),
        ];
        for (i, item) in items.iter_mut().enumerate() {
            item["marginLeftPx"] = json!(48.0);
            if start != 32767 || i > 0 {
                item["list"]["marker"] = json!({"style":"none"});
            }
        }
        // A nested list gives nonzero lvl; the marker decision is independent of Markdown's ordinal.
        let source = format!(
            "# Background\n\n- Parent\n\n  {start}. First\n  {}. Second\n",
            start + 1
        );
        let mut ps = vec![m::item("Parent", 0, false, None)];
        ps.extend(items);
        let derived = derive(
            &source,
            &m::measurement(vec![m::page(
                "background",
                0,
                vec![m::fragment("body:0", paragraphs(ps))],
                vec![],
            )]),
        );
        let (bytes, diagnostics) = package(&derived);
        assert!(diagnostics.is_empty());
        let slide = xml(&bytes, "ppt/slides/slide1.xml");
        let layout = xml(&bytes, "ppt/slideLayouts/slideLayout1.xml");
        let doc = Document::parse(&slide).unwrap();
        let ps: Vec<_> = shape(&doc, "body")
            .descendants()
            .filter(|n| n.has_tag_name("p"))
            .collect();
        let defaults = Document::parse(&layout).unwrap();
        let level = shape(&defaults, "body")
            .descendants()
            .find(|n| n.has_tag_name("lvl2pPr"))
            .unwrap();
        for (index, p) in ps.iter().enumerate().skip(1) {
            let ppr = p.children().find(|n| n.has_tag_name("pPr")).unwrap();
            assert_eq!(ppr.attribute("lvl"), Some("1"));
            assert_eq!(
                ppr.attribute("marL").or(level.attribute("marL")),
                Some("690563")
            );
            let expected = if start == 32767 && index == 1 {
                "-233363"
            } else {
                "0"
            };
            assert_eq!(
                ppr.attribute("indent").or(level.attribute("indent")),
                Some(expected)
            );
            let bullet = ppr
                .children()
                .find(|n| n.has_tag_name("buNone") || n.has_tag_name("buAutoNum"))
                .or_else(|| {
                    level
                        .children()
                        .find(|n| n.has_tag_name("buNone") || n.has_tag_name("buAutoNum"))
                })
                .unwrap();
            if start == 32767 && index == 1 {
                assert!(bullet.has_tag_name("buAutoNum"));
                assert_eq!(bullet.attribute("startAt"), Some("32767"));
            } else {
                assert!(bullet.has_tag_name("buNone"));
            }
        }
        let text: Vec<_> = shape(&doc, "body")
            .descendants()
            .filter(|n| n.has_tag_name("t"))
            .map(|n| n.text().unwrap())
            .collect();
        assert_eq!(text, ["Parent", "First", "Second"]);
    }
}

#[test]
fn pptx_emission_notes_keep_each_logical_slide_in_either_deck_order() {
    let deep = (0..10)
        .map(|level| format!("{}- Deep\n", "    ".repeat(level)))
        .collect::<String>();
    for keys in [["one", "two"], ["two", "one"]] {
        let source = keys
            .iter()
            .map(|key| format!("# {key}\n\n{deep}\n\nBody.\n\n::: {{reveal}}\n\nLater.\n\n:::\n"))
            .collect::<Vec<_>>()
            .join("\n---\n\n");
        let source = format!("---\npublic_reveal: steps\n---\n{source}");
        let mut pages = Vec::new();
        for key in keys {
            for step in 0..=1 {
                let deep = (0..10)
                    .map(|level| m::item("Deep", level, false, None))
                    .collect();
                let mut body = vec![
                    m::fragment("body:0", paragraphs(deep)),
                    m::fragment("body:1", m::text("Body\u{b}\u{c}\u{fffe}.")),
                ];
                if step == 1 {
                    body.push(m::fragment("body:2", m::text("Later.")));
                }
                pages.push(m::page(key, step, body, vec![]));
            }
        }
        let derived = derive(&source, &m::measurement(pages));
        let (_, diagnostics) = package(&derived);
        assert_eq!(diagnostics.len(), 4);
        for key in keys {
            let notes: Vec<_> = diagnostics
                .iter()
                .filter(|d| matches!(&d.location,MeasurementLocation::Fragment{key:k,..} if k==key))
                .collect();
            assert_eq!(notes.len(), 2);
            assert!(notes
                .iter()
                .any(|d| matches!(d.kind, DiagnosticKind::ListLevelClamped { .. })));
            assert!(notes
                .iter()
                .any(|d| matches!(d.kind, DiagnosticKind::ForbiddenXmlCharacters { .. })));
        }
    }
}

#[test]
fn pptx_native_run_starts_are_repeated_when_they_differ_from_layout() {
    let dominant = "Ordinary".repeat(50);
    let source = format!("# Starts\n\n1. {dominant}\n\nBreak.\n\n3. First\n4. Second\n");
    let measured = m::measurement(vec![m::page(
        "starts",
        0,
        vec![
            m::fragment(
                "body:0",
                paragraphs(vec![m::item(&dominant, 0, true, Some(1))]),
            ),
            m::fragment("body:1", m::text("Break.")),
            m::fragment(
                "body:2",
                paragraphs(vec![
                    m::item("First", 0, true, Some(3)),
                    m::item("Second", 0, true, None),
                ]),
            ),
        ],
        vec![],
    )]);
    let derived = derive(&source, &measured);
    let (bytes, _) = package(&derived);
    let slide = xml(&bytes, "ppt/slides/slide1.xml");
    let doc = Document::parse(&slide).unwrap();
    let ps: Vec<_> = shape(&doc, "body")
        .descendants()
        .filter(|n| n.has_tag_name("p"))
        .collect();
    assert!(!ps[0]
        .descendants()
        .any(|n| n.has_tag_name("buAutoNum") || n.has_tag_name("buNone")));
    for p in &ps[2..] {
        let numbering = p
            .descendants()
            .find(|n| n.has_tag_name("buAutoNum"))
            .unwrap();
        assert_eq!(numbering.attribute("startAt"), Some("3"));
    }
}

#[test]
fn pptx_same_named_derivations_build_with_their_own_inherited_frames() {
    for (x, y) in [(20.0, 100.0), (100.0, 200.0)] {
        let mut page = m::page(
            "pair",
            0,
            vec![m::fragment("body:0", m::text("Text."))],
            vec![],
        );
        page["slots"][1]["frame"] = json!({"x":x,"y":y,"w":600.0,"h":300.0});
        page["slots"][1]["fragments"][0]["rect"] =
            json!({"x":x+20.0,"y":y+40.0,"w":580.0,"h":40.0});
        let derived = derive("# Pair\n\nText.\n", &m::measurement(vec![page]));
        let (bytes, _) = package(&derived);
        let layout = xml(&bytes, "ppt/slideLayouts/slideLayout1.xml");
        let doc = Document::parse(&layout).unwrap();
        let frame = shape(&doc, "body")
            .descendants()
            .find(|n| n.has_tag_name("off"))
            .unwrap();
        assert_eq!(
            frame.attribute("x").unwrap().parse::<i32>().unwrap(),
            (x * 9525.0) as i32
        );
        assert_eq!(
            frame.attribute("y").unwrap().parse::<i32>().unwrap(),
            ((y + 40.0) * 9525.0) as i32
        );
        let slide = xml(&bytes, "ppt/slides/slide1.xml");
        assert!(!shape(&Document::parse(&slide).unwrap(), "body")
            .descendants()
            .any(|n| n.has_tag_name("xfrm")));
    }
}

#[test]
fn pptx_empty_fragments_do_not_establish_or_reset_the_text_origin() {
    for boxless in [false, true] {
        let mut fragments = vec![
            m::fragment("body:0", paragraphs(vec![])),
            m::fragment("body:1", m::text("First.")),
            m::fragment("body:2", paragraphs(vec![])),
            m::fragment("body:3", m::text("Second.")),
        ];
        for (fragment, y) in fragments.iter_mut().zip([100, 150, 190, 230]) {
            fragment["rect"] = json!({"x":28.5,"y":y,"w":592.0,"h":50.0});
        }
        fragments[1]["content"]["paragraphs"][0]["spaceBeforePx"] = json!(5.0);
        fragments[3]["content"]["paragraphs"][0]["spaceBeforePx"] = json!(10.0);
        fragments[1]["content"]["textEndPx"] = json!(40.0);
        let mut page = m::page("empty", 0, fragments, vec![]);
        page["slots"][1]["frame"] = json!({"x":20.5,"y":80,"w":600,"h":400});
        if boxless {
            for i in [0, 2] {
                page["slots"][1]["fragments"][i]["rect"] = Value::Null;
            }
        }
        let derived = derive(
            "# Empty\n\n> \n\nFirst.\n\n> \n\nSecond.\n",
            &m::measurement(vec![page]),
        );
        let body = &derived.design().first_layout().placeholders()[1];
        assert_eq!(body.frame.y, 1476375);
        assert_eq!(body.frame.height, 3095625);
        assert_eq!(
            body.content
                .text_styles()
                .unwrap()
                .first()
                .space_before
                .get(),
            3750
        );
        let (bytes, _) = package(&derived);
        let slide = xml(&bytes, "ppt/slides/slide1.xml");
        assert_eq!(
            shape(&Document::parse(&slide).unwrap(), "body")
                .descendants()
                .filter(|n| n.has_tag_name("p"))
                .count(),
            2
        );
    }
}

#[test]
fn pptx_fragment_first_offsets_use_geometry_limits_until_the_gap_is_known() {
    for leading in [true, false] {
        let mut first = m::fragment("body:0", m::text("First."));
        first["rect"] = json!({"x":28.5,"y":0,"w":592,"h":3500});
        first["content"]["textEndPx"] = json!(if leading { 3030.31 } else { 3500.0 });
        if leading {
            first["content"]["paragraphs"][0]["spaceBeforePx"] = json!(3000.0);
        }
        let mut fragments = vec![first];
        if !leading {
            let mut second = m::fragment("body:1", m::text("Second."));
            second["rect"] = json!({"x":28.5,"y":500,"w":592,"h":4000});
            second["content"]["paragraphs"][0]["spaceBeforePx"] = json!(3012.0);
            fragments.push(second);
        }
        let mut page = m::page("offset", 0, fragments, vec![]);
        page["slots"][1]["frame"] = json!({"x":20.5,"y":0,"w":600,"h":5000});
        let source = if leading {
            "# Offset\n\nFirst.\n"
        } else {
            "# Offset\n\nFirst.\n\nSecond.\n"
        };
        let derived = derive(source, &m::measurement(vec![page]));
        let body = &derived.design().first_layout().placeholders()[1];
        assert_eq!(body.frame.y, if leading { 28575000 } else { 0 });
        assert_eq!(
            body.content
                .text_styles()
                .unwrap()
                .first()
                .space_before
                .get(),
            if leading { 0 } else { 900 }
        );
        package(&derived);
    }
}

#[test]
fn pptx_inline_title_ink_never_narrows_the_column_or_overrides_inheritance() {
    for align in ["left", "center", "right"] {
        let pages = ["first", "second"].into_iter().enumerate().map(|(i, key)| {
            let mut page = m::page(key, 0, vec![], vec![]);
            page["slots"][0]["frame"] = json!({"x":20,"y":40,"w":600,"h":100});
            let fragment = &mut page["slots"][0]["fragments"][0];
            fragment["rect"] = json!({"x": match align { "center" => 220, "right" => 420, _ => 20 },"y":40,"w":100 + i * 20,"h":30.31});
            fragment["content"]["paragraphs"][0]["align"] = json!(align);
            fragment["content"]["paragraphs"][0]["marginRightPx"] = json!(0);
            page
        }).collect();
        let derived = derive("# First\n\n---\n\n# Second\n", &m::measurement(pages));
        let title = &derived.design().first_layout().placeholders()[0];
        assert_eq!(
            title.frame,
            design::Rect {
                x: 190500,
                y: 381000,
                width: 5715000,
                height: 952500
            }
        );
        assert_eq!(
            title
                .content
                .text_styles()
                .unwrap()
                .first()
                .indent
                .margin_left(),
            0
        );
        let (bytes, _) = package(&derived);
        for i in 1..=2 {
            let slide = xml(&bytes, &format!("ppt/slides/slide{i}.xml"));
            let doc = Document::parse(&slide).unwrap();
            let title = shape(&doc, "title");
            assert!(
                !title.descendants().any(|n| n.has_tag_name("xfrm")
                    || n.has_tag_name("pPr")
                    || n.has_tag_name("rPr")),
                "{align}: {slide}"
            );
            assert!(!slide.contains("marL="));
            assert!(!slide.contains("marR="));
        }
    }
}

#[test]
fn pptx_blockquote_wrap_column_keeps_symmetric_padding() {
    let mut quote = m::paragraph("Quote.");
    quote["marginLeftPx"] = json!(32);
    quote["marginRightPx"] = json!(32);
    quote["softWrapped"] = json!(true);
    let derived = derive(
        "# Quote\n\nLong ordinary paragraph that supplies the inherited margin.\n\n> Quote.\n",
        &m::measurement(vec![m::page(
            "quote",
            0,
            vec![
                m::fragment(
                    "body:0",
                    m::text("Long ordinary paragraph that supplies the inherited margin."),
                ),
                m::fragment("body:1", paragraphs(vec![quote])),
            ],
            vec![],
        )]),
    );
    let (bytes, _) = package(&derived);
    let slide = xml(&bytes, "ppt/slides/slide1.xml");
    let doc = Document::parse(&slide).unwrap();
    let ppr = shape(&doc, "body")
        .descendants()
        .filter(|n| n.has_tag_name("p"))
        .nth(1)
        .unwrap()
        .children()
        .find(|n| n.has_tag_name("pPr"))
        .unwrap();
    assert_eq!(ppr.attribute("marL"), Some("304800"));
    assert_eq!(ppr.attribute("marR"), Some("304800"));
    assert_eq!(
        &slide[ppr.range()],
        "<a:pPr marL=\"304800\" marR=\"304800\"/>"
    );
}

#[test]
fn pptx_paragraph_columns_preserve_measured_alignment_anchors_without_detection() {
    // Body [0,1060.5]; expected margins are relative to the final shape edges.
    let emu = |px: f64| (px * 9525.0).round() as i64;
    for (align, wrapped, l, r, mar_l, mar_r, width) in [
        ("center", false, 430.375, 630.625, 0.5, 0.0, 1060.5),
        ("left", false, 430.375, 630.625, 430.375, 0.0, 1060.5),
        ("right", false, 430.375, 630.625, 0.0, 429.875, 1060.5),
        ("center", false, 100.125, 300.375, 0.0, 660.0, 1060.5),
        ("center", true, 430.375, 630.625, 430.375, 429.875, 1060.5),
        ("justify", false, 430.375, 630.625, 430.375, 0.0, 1060.5),
        ("justify", true, 430.375, 630.625, 430.375, 429.875, 1060.5),
        ("left", false, 430.375, 1200.625, 430.375, 0.0, 1200.625),
        ("right", false, 430.375, 1200.625, 0.0, 0.0, 1200.625),
        ("center", false, 430.375, 1200.625, 430.375, 0.0, 1200.625),
    ] {
        let mut page = m::page(
            "anchor",
            0,
            vec![m::fragment("body:0", m::text("Text."))],
            vec![],
        );
        page["slots"][1]["frame"] = json!({"x":70,"y":100,"w":1060.5,"h":300});
        let p = &mut page["slots"][1]["fragments"][0]["content"]["paragraphs"][0];
        p["align"] = json!(align);
        p["softWrapped"] = json!(wrapped);
        p["marginLeftPx"] = json!(l);
        p["marginRightPx"] = json!(1060.5 - r);
        let derived = derive("# Anchor\n\nText.\n", &m::measurement(vec![page]));
        let inherited = &derived.design().first_layout().placeholders()[1];
        assert_eq!(inherited.frame.x, 70 * 9525);
        assert_eq!(i64::from(inherited.frame.width), emu(width));
        let (bytes, _) = package(&derived);
        let slide = xml(&bytes, "ppt/slides/slide1.xml");
        let doc = Document::parse(&slide).unwrap();
        let p = shape(&doc, "body")
            .descendants()
            .find(|n| n.has_tag_name("p"))
            .unwrap();
        let ppr = p.children().find(|n| n.has_tag_name("pPr"));
        let left = ppr.and_then(|n| n.attribute("marL")).map_or_else(
            || {
                i64::from(
                    inherited
                        .content
                        .text_styles()
                        .unwrap()
                        .first()
                        .indent
                        .margin_left(),
                )
            },
            |v| v.parse::<i64>().unwrap(),
        );
        let right = ppr
            .and_then(|n| n.attribute("marR"))
            .map_or(0, |v| v.parse::<i64>().unwrap());
        assert_eq!(
            (left, right),
            (emu(mar_l), emu(mar_r)),
            "{align}, wrapped={wrapped}"
        );
        let actual = match align {
            "right" => i64::from(inherited.frame.x) + i64::from(inherited.frame.width) - right,
            "center" => {
                i64::from(inherited.frame.x) + (left + i64::from(inherited.frame.width) - right) / 2
            }
            _ => i64::from(inherited.frame.x) + left,
        };
        let measured = emu(70.0
            + match align {
                "right" => r,
                "center" => (l + r) / 2.0,
                _ => l,
            });
        assert!(
            (actual - measured).abs() <= 1,
            "{align}, wrapped={wrapped}: {actual} vs {measured}"
        );
    }
}

#[test]
fn pptx_unwrapped_columns_reach_a_body_edge_for_all_alignments() {
    let emu = |px: f64| (px * 9525.0).round() as i64;
    for align in ["left", "right", "center", "justify"] {
        let mut page = m::page(
            "anchor",
            0,
            vec![m::fragment("body:0", m::text("Text."))],
            vec![],
        );
        page["slots"][1]["frame"] = json!({"x":70,"y":100,"w":1060.5,"h":300});
        let p = &mut page["slots"][1]["fragments"][0]["content"]["paragraphs"][0];
        p["align"] = json!(align);
        p["softWrapped"] = json!(false);
        p["marginLeftPx"] = json!(430.375);
        p["marginRightPx"] = json!(429.875);
        let derived = derive("# Anchor\n\nText.\n", &m::measurement(vec![page]));
        let inherited = &derived.design().first_layout().placeholders()[1];
        let p = derived.pages()[0].slots()[1].paragraphs().next().unwrap();
        let left = i64::from(inherited.frame.x)
            + i64::from(
                p.style().margin_left().map_or(
                    inherited
                        .content
                        .text_styles()
                        .unwrap()
                        .first()
                        .indent
                        .margin_left(),
                    |v| v.get(),
                ),
            );
        let right = i64::from(inherited.frame.x) + i64::from(inherited.frame.width)
            - i64::from(p.style().margin_right().map_or(0, |v| v.get()));
        assert_ne!((left, right), (emu(500.375), emu(700.625)), "{align}");
        match align {
            "left" | "justify" => {
                assert_eq!(left, emu(500.375), "{align}");
                assert!(right >= emu(1130.5), "{align}");
            }
            "right" => {
                assert!((right - emu(700.625)).abs() <= 1);
                assert!(left <= emu(70.0));
            }
            "center" => {
                assert!(((left + right) / 2 - emu(600.5)).abs() <= 1);
                assert!(left <= emu(70.0) || right >= emu(1130.5));
            }
            _ => unreachable!(),
        }
    }
}

#[test]
fn pptx_centred_background_marker_keeps_its_centre_and_zero_indent() {
    let mut item = m::item("Item", 0, false, None);
    item["align"] = json!("center");
    item["marginLeftPx"] = json!(430.375);
    item["marginRightPx"] = json!(429.875);
    item["list"]["marker"] = json!({"style":"none"});
    item["list"]["hangingPx"] = json!(80.25);
    let mut page = m::page(
        "list",
        0,
        vec![m::fragment("body:0", paragraphs(vec![item]))],
        vec![],
    );
    page["slots"][1]["frame"] = json!({"x":70,"y":100,"w":1060.5,"h":300});
    let derived = derive("# List\n\n- Item\n", &m::measurement(vec![page]));
    let frame = derived.design().first_layout().placeholders()[1].frame;
    assert_eq!(frame.x, 70 * 9525);
    let (bytes, _) = package(&derived);
    let slide = xml(&bytes, "ppt/slides/slide1.xml");
    let layout = xml(&bytes, "ppt/slideLayouts/slideLayout1.xml");
    let slide = Document::parse(&slide).unwrap();
    let layout = Document::parse(&layout).unwrap();
    let ppr = shape(&slide, "body")
        .descendants()
        .find(|n| n.has_tag_name("pPr"));
    let level = shape(&layout, "body")
        .descendants()
        .find(|n| n.has_tag_name("lvl1pPr"))
        .unwrap();
    let property = |name| {
        ppr.and_then(|p| p.attribute(name))
            .or_else(|| level.attribute(name))
    };
    assert_eq!(property("algn"), Some("ctr"));
    assert_eq!(property("indent"), Some("0"));
    let left = property("marL").unwrap_or("0").parse::<i64>().unwrap();
    let right = property("marR").unwrap_or("0").parse::<i64>().unwrap();
    let centre = i64::from(frame.x) + (i64::from(frame.width) + left - right) / 2;
    assert!((centre - (600.5_f64 * 9525.0).round() as i64).abs() <= 1);
}

#[test]
fn pptx_paragraph_right_margin_is_omitted_when_it_rounds_to_zero_emu() {
    let mut page = m::page(
        "rounding",
        0,
        vec![m::fragment("body:0", m::text("Text."))],
        vec![],
    );
    let p = &mut page["slots"][1]["fragments"][0]["content"]["paragraphs"][0];
    p["softWrapped"] = json!(true);
    p["marginRightPx"] = json!(0.00001);
    let (bytes, _) = package(&derive(
        "# Rounding\n\nText.\n",
        &m::measurement(vec![page]),
    ));
    let slide = xml(&bytes, "ppt/slides/slide1.xml");
    let doc = Document::parse(&slide).unwrap();
    let p = shape(&doc, "body")
        .descendants()
        .find(|n| n.has_tag_name("p"))
        .unwrap();
    assert!(p.descendants().all(|n| n.attribute("marR").is_none()));
}

#[test]
fn pptx_columns_outside_either_slot_edge_extend_the_shape() {
    for (left, right, x, width) in [(-20, 0, 0, 620), (0, -40, 20, 640), (-20, -40, 0, 660)] {
        let pages = ["first", "second", "wide"]
            .into_iter()
            .map(|key| {
                let mut page = m::page(
                    key,
                    0,
                    vec![m::fragment("body:0", m::text("Text."))],
                    vec![],
                );
                page["slots"][1]["frame"] = json!({"x":20,"y":40,"w":600,"h":200});
                if key == "wide" {
                    let paragraph =
                        &mut page["slots"][1]["fragments"][0]["content"]["paragraphs"][0];
                    paragraph["marginLeftPx"] = json!(left);
                    paragraph["marginRightPx"] = json!(right);
                }
                page
            })
            .collect();
        let derived = derive(
            "# First\n\nText.\n\n---\n\n# Second\n\nText.\n\n---\n\n# Wide\n\nText.\n",
            &m::measurement(pages),
        );
        let layout::SlotGeometry::Override(frame) = derived.pages()[2].slots()[1].geometry() else {
            panic!("extended column needs a transform")
        };
        assert_eq!(frame.x, x * 9525);
        assert_eq!(frame.width, width * 9525);
        let p = derived.pages()[2].slots()[1].paragraphs().next().unwrap();
        assert!(p.style().margin_left().is_none());
        assert!(p.style().margin_right().is_none());
        let (bytes, _) = package(&derived);
        let slide = xml(&bytes, "ppt/slides/slide3.xml");
        assert!(shape(&Document::parse(&slide).unwrap(), "body")
            .descendants()
            .any(|n| n.has_tag_name("xfrm")));
    }
}

#[test]
fn pptx_list_after_paragraph_extends_the_shared_shape_and_both_margins() {
    let derived = derive(
        "# List\n\nBefore.\n\n- Item\n",
        &m::measurement(vec![m::page(
            "list",
            0,
            vec![
                m::fragment("body:0", m::text("Before.")),
                m::fragment("body:1", paragraphs(vec![m::item("Item", 0, false, None)])),
            ],
            vec![],
        )]),
    );
    let body = &derived.design().first_layout().placeholders()[1];
    assert_eq!(body.frame.x, -38100);
    assert_eq!(body.frame.width, 5948363);
    let inherited = body.content.text_styles().unwrap().first();
    for p in derived.pages()[0].slots()[1].paragraphs() {
        assert_eq!(
            p.style()
                .margin_left()
                .map_or(inherited.indent.margin_left(), |v| v.get()),
            233363
        );
        assert!(p.style().margin_right().is_none());
    }
    package(&derived);
}

#[test]
fn pptx_fractional_touching_fragments_share_the_text_end_tolerance() {
    for gap in [0.0, -0.006, -0.007, -1.0 / 64.0, -1.0 / 64.0 - 0.000001] {
        let mut first = m::fragment("body:0", m::text("First."));
        first["rect"] = json!({"x":20,"y":100.015625,"w":600,"h":30.03125});
        first["content"]["textEndPx"] = json!(30.03125);
        first["content"]["paragraphs"][0]["linePitchPx"] = json!(30.03125);
        let mut second = m::fragment("body:1", m::text("Second."));
        second["rect"] = json!({"x":20,"y":130.046875 + gap,"w":600,"h":30.03125});
        let mut page = m::page("fractional", 0, vec![first, second], vec![]);
        page["slots"][1]["frame"] = json!({"x":20,"y":100,"w":600,"h":200});
        let result = derive_result(
            "# Fractional\n\nFirst.\n\nSecond.\n",
            &m::measurement(vec![page]),
        );
        if gap < -1.0 / 64.0 {
            assert!(matches!(
                result,
                Err(layout::LayoutDerivationError::UnsupportedContent(
                    UnsupportedContentError {
                        content: UnsupportedContent::NonVerticalTextFlow,
                        ..
                    }
                ))
            ));
        } else {
            let derived = result.unwrap();
            let style = derived.design().first_layout().placeholders()[1]
                .content
                .text_styles()
                .unwrap()
                .first();
            assert_eq!(
                derived.pages()[0].slots()[1]
                    .paragraphs()
                    .nth(1)
                    .unwrap()
                    .style()
                    .space_before()
                    .unwrap_or(style.space_before)
                    .get(),
                0
            );
            package(&derived);
        }
    }
}

#[test]
fn pptx_shape_and_margin_arithmetic_is_converted_after_pixel_sums() {
    let mut first = m::fragment(
        "body:0",
        m::text("First paragraph supplies the inherited margins."),
    );
    first["rect"] = json!({"x":20.5,"y":100.015625,"w":600,"h":80});
    first["content"]["paragraphs"][0]["spaceBeforePx"] = json!(30.03125);
    first["content"]["paragraphs"][0]["marginLeftPx"] = json!(0.015625);
    first["content"]["paragraphs"][0]["marginRightPx"] = json!(0.015625);
    first["content"]["paragraphs"][0]["softWrapped"] = json!(true);
    let mut second = m::fragment("body:1", m::text("Second."));
    second["rect"] = json!({"x":20.5,"y":200,"w":600,"h":40});
    second["content"]["paragraphs"][0]["marginLeftPx"] = json!(-0.03125);
    second["content"]["paragraphs"][0]["marginRightPx"] = json!(-0.03125);
    second["content"]["paragraphs"][0]["softWrapped"] = json!(true);
    let mut page = m::page("sums", 0, vec![first, second], vec![]);
    page["slots"][1]["frame"] = json!({"x":20.5,"y":100.015625,"w":600,"h":200.03125});
    let derived = derive(
        "# Sums\n\nFirst paragraph supplies the inherited margins.\n\nSecond.\n",
        &m::measurement(vec![page]),
    );
    let body = &derived.design().first_layout().placeholders()[1];
    assert_eq!(body.frame.y, 1238696);
    assert_eq!(body.frame.height, 1619250);
    assert_eq!(body.frame.width, 5715595);
    assert_eq!(
        body.content
            .text_styles()
            .unwrap()
            .first()
            .indent
            .margin_left(),
        446
    );
    assert_eq!(
        derived.pages()[0].slots()[1]
            .paragraphs()
            .next()
            .unwrap()
            .style()
            .margin_right()
            .unwrap()
            .get(),
        446
    );
    package(&derived);
}

#[test]
fn pptx_frameless_empty_list_between_text_fragments_preserves_the_gap() {
    let mut first = m::fragment("body:0", m::text("First."));
    first["rect"] = json!({"x":20,"y":100,"w":600,"h":40});
    first["content"]["textEndPx"] = json!(40);
    let mut empty = m::fragment("body:1", paragraphs(vec![]));
    empty["rect"] = Value::Null;
    let mut second = m::fragment("body:2", m::text("Second."));
    second["rect"] = json!({"x":20,"y":180,"w":600,"h":40});
    let mut page = m::page("empty", 0, vec![first, empty, second], vec![]);
    page["slots"][1]["frame"] = json!({"x":20,"y":80,"w":600,"h":300});
    let derived = derive(
        "# Empty\n\nFirst.\n\n- \n\nSecond.\n",
        &m::measurement(vec![page]),
    );
    let inherited = derived.design().first_layout().placeholders()[1]
        .content
        .text_styles()
        .unwrap()
        .first();
    let ps: Vec<_> = derived.pages()[0].slots()[1].paragraphs().collect();
    assert_eq!(ps.len(), 2);
    assert_eq!(
        ps[1]
            .style()
            .space_before()
            .unwrap_or(inherited.space_before)
            .get(),
        3000
    );
    let (bytes, _) = package(&derived);
    let slide = xml(&bytes, "ppt/slides/slide1.xml");
    assert_eq!(
        shape(&Document::parse(&slide).unwrap(), "body")
            .descendants()
            .filter(|n| n.has_tag_name("p"))
            .count(),
        2
    );
}

#[test]
fn pptx_native_run_after_continuation_starts_at_its_own_ordinal() {
    let mut continued = m::item("Continued.", 0, true, None);
    continued["list"]["continuation"] = json!(true);
    let derived = derive(
        "# Count\n\n3. First\n\n   Continued.\n\n4. Second\n",
        &m::measurement(vec![m::page(
            "count",
            0,
            vec![m::fragment(
                "body:0",
                paragraphs(vec![
                    m::item("First", 0, true, Some(3)),
                    continued,
                    m::item("Second", 0, true, None),
                ]),
            )],
            vec![],
        )]),
    );
    let (bytes, _) = package(&derived);
    assert_eq!(numbering_starts(&bytes, 1), [Some(3), None, Some(4)]);
}

#[test]
fn pptx_reveal_geometry_votes_only_at_final_and_tracks_the_first_visible_fragment() {
    let source = "---\npublic_reveal: steps\n---\n# Visible\n\nFirst.\n\n::: {reveal}\n\nLater.\n\n:::\n\n---\n\n# Hidden\n\n::: {reveal}\n\nFirst.\n\n:::\n\nLater.\n";
    let mut pages = Vec::new();
    for key in ["visible", "hidden"] {
        for step in 0..=1 {
            let mut fragments = Vec::new();
            for (index, text, y) in [(0, "First.", 100), (1, "Later.", 160)] {
                if step == 0
                    && ((key == "visible" && index == 1) || (key == "hidden" && index == 0))
                {
                    continue;
                }
                let mut fragment = m::fragment(&format!("body:{index}"), m::text(text));
                fragment["rect"] = json!({"x":20,"y":y,"w":600,"h":30.31});
                fragments.push(fragment);
            }
            let mut page = m::page(key, step, fragments, vec![]);
            page["slots"][1]["frame"] = json!({"x":20,"y":80,"w":600,"h":300});
            pages.push(page);
        }
    }
    let derived = derive(source, &m::measurement(pages));
    let body = &derived.design().first_layout().placeholders()[1];
    assert_eq!(body.frame.y, 952500);
    assert_eq!(body.frame.height, 2667000);
    for i in [0, 1, 3] {
        assert_eq!(
            derived.pages()[i].slots()[1].geometry(),
            layout::SlotGeometry::Inherited
        );
    }
    let layout::SlotGeometry::Override(early) = derived.pages()[2].slots()[1].geometry() else {
        panic!("hidden first fragment changes the origin")
    };
    assert_eq!(early.y, 1524000);
    assert_eq!(early.height, 2095500);
    let (bytes, _) = package(&derived);
    for i in 1..=4 {
        let slide = xml(&bytes, &format!("ppt/slides/slide{i}.xml"));
        assert_eq!(
            shape(&Document::parse(&slide).unwrap(), "body")
                .descendants()
                .any(|n| n.has_tag_name("xfrm")),
            i == 3
        );
    }
}

#[test]
fn pptx_code_text_frame_uses_the_content_padding_and_stroke_centreline_radius() {
    for (radius, adjustment) in [(12.0, 10417), (1.0, 0)] {
        let mut code = m::fragment("code:0", m::text("code"));
        code["rect"] = json!({"x":20,"y":100,"w":600,"h":100});
        code["box"] = json!({"fill":m::color(240,240,240,1.0),"border":{"color":m::color(1,2,3,1.0),"widthPx":4.0},"radiusPx":radius,"ownership":"shape"});
        code["content"]["paragraphs"][0]["spaceBeforePx"] = json!(14);
        // slot content-left is 34; code content-left/right are 34/606.
        code["content"]["paragraphs"][0]["marginLeftPx"] = json!(0);
        code["content"]["paragraphs"][0]["marginRightPx"] = json!(0);
        let mut page = m::page("code", 0, vec![], vec![code]);
        page["slots"][2]["frame"] = json!({"x":34,"y":114,"w":572,"h":72});
        let derived = derive("# Code\n\n```\ncode\n```\n", &m::measurement(vec![page]));
        assert_eq!(
            derived.design().first_layout().placeholders()[1].frame,
            design::Rect {
                x: 323850,
                y: 1085850,
                width: 5448300,
                height: 685800
            }
        );
        let (bytes, _) = package(&derived);
        let slide = xml(&bytes, "ppt/slides/slide1.xml");
        let doc = Document::parse(&slide).unwrap();
        let box_shape = doc
            .descendants()
            .find(|n| {
                n.has_tag_name("sp")
                    && n.descendants().any(|c| {
                        c.has_tag_name("prstGeom") && c.attribute("prst") == Some("roundRect")
                    })
            })
            .unwrap();
        assert!(box_shape.descendants().any(|n| n.has_tag_name("off")
            && n.attribute("x") == Some("209550")
            && n.attribute("y") == Some("971550")));
        assert!(box_shape.descendants().any(|n| n.has_tag_name("ext")
            && n.attribute("cx") == Some("5676900")
            && n.attribute("cy") == Some("914400")));
        // Centreline short side is 96px; (12 - 4/2) / 96, rounded.
        let expected = format!("val {adjustment}");
        assert!(
            box_shape
                .descendants()
                .any(|n| n.has_tag_name("gd") && n.attribute("fmla") == Some(expected.as_str())),
            "{slide}"
        );
        let text = shape(&doc, "code");
        assert!(!text
            .descendants()
            .any(|n| n.attribute("marL").is_some() || n.attribute("marR").is_some()));
    }
}

#[test]
fn pptx_native_numbering_beyond_level_nine_retains_flattening_notes() {
    let nested = (0..11)
        .map(|level| format!("{}1. Item\n", "    ".repeat(level)))
        .collect::<String>();
    let source = format!("# Deep\n\n{nested}");
    let derived = derive(
        &source,
        &m::measurement(vec![m::page(
            "deep",
            0,
            vec![m::fragment(
                "body:0",
                paragraphs(
                    (0..11)
                        .map(|level| m::item("Item", level, true, Some(1)))
                        .collect(),
                ),
            )],
            vec![],
        )]),
    );
    let ps: Vec<_> = derived.pages()[0].slots()[1].paragraphs().collect();
    for level in [8, 9, 10] {
        assert_eq!(ps[level].level(), ListLevel::Nine);
        let list = ps[level].list().unwrap();
        assert_eq!(list.clamped(), level > 8);
    }
    let (bytes, diagnostics) = package(&derived);
    assert_eq!(
        diagnostics
            .iter()
            .filter(|d| matches!(d.kind, DiagnosticKind::ListLevelClamped { .. }))
            .count(),
        2
    );
    let slide = xml(&bytes, "ppt/slides/slide1.xml");
    assert_eq!(slide.matches("lvl=\"8\"").count(), 3);
}

#[test]
fn pptx_text_shape_extension_conversion_rejects_offset_and_extent_overflow() {
    for (left, right) in [(-300000.0, 0.0), (0.0, -500000.0)] {
        let mut page = m::page(
            "overflow",
            0,
            vec![m::fragment("body:0", m::text("Text."))],
            vec![],
        );
        let paragraph = &mut page["slots"][1]["fragments"][0]["content"]["paragraphs"][0];
        paragraph["marginLeftPx"] = json!(left);
        paragraph["marginRightPx"] = json!(right);
        let error =
            derive_result("# Overflow\n\nText.\n", &m::measurement(vec![page])).unwrap_err();
        assert!(matches!(error, layout::LayoutDerivationError::Conversion {
            location: MeasurementLocation::Fragment { ref slot, ref fragment, .. }, ..
        } if slot == "body" && fragment == "body:0"));
    }
}

#[test]
fn pptx_content_sized_title_keeps_offset_wrap_bound_and_overflow() {
    for (left, right, width) in [(200, 0, 600), (0, 0, 600), (200, -300, 900)] {
        let mut page = m::page("title", 0, vec![], vec![]);
        page["slots"][0]["frame"] = json!({"x":20,"y":40,"w":600,"h":100});
        let fragment = &mut page["slots"][0]["fragments"][0];
        fragment["rect"] = json!({"x":20+left,"y":40,"w":100,"h":30.31});
        fragment["content"]["paragraphs"][0]["marginLeftPx"] = json!(left);
        fragment["content"]["paragraphs"][0]["marginRightPx"] = json!(right);
        let derived = derive("# Title\n", &m::measurement(vec![page]));
        let title = &derived.design().first_layout().placeholders()[0];
        assert_eq!(title.frame.x, 20 * 9525);
        assert_eq!(title.frame.width, width * 9525);
        assert_eq!(
            title
                .content
                .text_styles()
                .unwrap()
                .first()
                .indent
                .margin_left(),
            left * 9525
        );
        let (bytes, _) = package(&derived);
        let slide = xml(&bytes, "ppt/slides/slide1.xml");
        let doc = Document::parse(&slide).unwrap();
        assert!(!shape(&doc, "title")
            .descendants()
            .any(|n| n.attribute("marR").is_some()));
    }
}

#[test]
fn pptx_touching_text_ends_accept_one_browser_layout_unit() {
    let mut first = m::fragment("body:0", m::text("First."));
    first["rect"] = json!({"x":20,"y":112.125,"w":600,"h":40.515625});
    first["content"]["textEndPx"] = json!(40.515625);
    let mut second = m::fragment("body:1", m::text("Second."));
    second["rect"] = json!({"x":20,"y":152.625,"w":600,"h":30.31});
    let mut page = m::page("touching", 0, vec![first, second], vec![]);
    page["slots"][1]["frame"] = json!({"x":20,"y":100,"w":600,"h":200});
    let derived = derive(
        "# Touching\n\nFirst.\n\nSecond.\n",
        &m::measurement(vec![page]),
    );
    let inherited = derived.design().first_layout().placeholders()[1]
        .content
        .text_styles()
        .unwrap()
        .first();
    let p = derived.pages()[0].slots()[1].paragraphs().nth(1).unwrap();
    assert_eq!(
        p.style()
            .space_before()
            .unwrap_or(inherited.space_before)
            .get(),
        0
    );
    package(&derived);
}

#[test]
fn pptx_letter_spacing_votes_by_characters_and_runs_override_only_differences() {
    let mut pages = Vec::new();
    for (key, spacing, text) in [("long", -0.49, "Dominant title"), ("short", 0.0, "Z")] {
        let mut page = m::page(key, 0, vec![], vec![]);
        let run = &mut page["slots"][0]["fragments"][0]["content"]["paragraphs"][0]["runs"][0];
        run["text"] = json!(text);
        run["style"]["letterSpacingPx"] = json!(spacing);
        pages.push(page);
    }
    let derived = derive("# Long\n\n---\n\n# Short\n", &m::measurement(pages));
    let (bytes, _) = package(&derived);
    let layout = xml(&bytes, "ppt/slideLayouts/slideLayout1.xml");
    let doc = Document::parse(&layout).unwrap();
    assert_eq!(
        shape(&doc, "title")
            .descendants()
            .find(|n| n.has_tag_name("defRPr"))
            .unwrap()
            .attribute("spc"),
        Some("-37")
    );
    let master = xml(&bytes, "ppt/slideMasters/slideMaster1.xml");
    let doc = Document::parse(&master).unwrap();
    assert_eq!(
        doc.descendants()
            .find(|n| n.has_tag_name("titleStyle"))
            .unwrap()
            .descendants()
            .find(|n| n.has_tag_name("defRPr"))
            .unwrap()
            .attribute("spc"),
        Some("-37")
    );
    let slide = xml(&bytes, "ppt/slides/slide1.xml");
    let doc = Document::parse(&slide).unwrap();
    assert!(!run(shape(&doc, "title"), "Dominant title")
        .children()
        .any(|n| n.has_tag_name("rPr")));
    let slide = xml(&bytes, "ppt/slides/slide2.xml");
    let doc = Document::parse(&slide).unwrap();
    let rpr = run(shape(&doc, "title"), "Z")
        .children()
        .find(|n| n.has_tag_name("rPr"))
        .unwrap();
    assert_eq!(rpr.attribute("spc"), Some("0"));
    assert_eq!(rpr.attributes().len(), 1);
}

#[test]
fn pptx_markerless_paragraphs_neither_extend_left_nor_emit_bullet_colour() {
    let mut native = m::item("Native", 0, true, Some(1));
    native["marginLeftPx"] = json!(24.5);
    native["runs"][0]["text"] = json!("Native".repeat(20));
    native["list"]["marker"]["color"] = m::color(200, 0, 0, 1.0);
    let mut continued = m::item("Continued", 0, true, None);
    continued["list"]["continuation"] = json!(true);
    continued["list"]["hangingPx"] = json!(80);
    continued["list"]["marker"]["color"] = m::color(200, 0, 0, 1.0);
    let mut none = m::item("None", 0, true, None);
    none["list"]["marker"] = json!({"style":"none"});
    none["list"]["hangingPx"] = json!(90);
    let mut page = m::page(
        "markers",
        0,
        vec![m::fragment(
            "body:0",
            paragraphs(vec![native, continued, none]),
        )],
        vec![],
    );
    page["slots"][1]["frame"] = json!({"x":20,"y":40,"w":600,"h":300});
    let derived = derive(
        "# Markers\n\n1. Native\n\n   Continued\n\n2. None\n",
        &m::measurement(vec![page]),
    );
    assert_eq!(
        derived.design().first_layout().placeholders()[1].frame.x,
        20 * 9525
    );
    let (bytes, _) = package(&derived);
    let slide = xml(&bytes, "ppt/slides/slide1.xml");
    let doc = Document::parse(&slide).unwrap();
    for p in shape(&doc, "body")
        .descendants()
        .filter(|n| n.has_tag_name("p"))
        .skip(1)
    {
        assert!(p.descendants().any(|n| n.has_tag_name("buNone")));
        assert!(!p
            .descendants()
            .any(|n| n.has_tag_name("buClrTx") || n.has_tag_name("buClr")));
    }
}

#[test]
fn pptx_frameless_only_slots_do_not_vote_and_emit_an_inherited_empty_paragraph() {
    let mut pages = Vec::new();
    for key in ["empty-one", "visible", "empty-two"] {
        let mut fragment = m::fragment(
            "body:0",
            if key == "visible" {
                m::text("Visible")
            } else {
                paragraphs(vec![])
            },
        );
        fragment["rect"] = if key == "visible" {
            json!({"x":20,"y":100,"w":600,"h":30.31})
        } else {
            Value::Null
        };
        let mut page = m::page(key, 0, vec![fragment], vec![]);
        page["slots"][1]["frame"] = json!({"x":20,"y":80,"w":600,"h":300});
        pages.push(page);
    }
    let derived = derive(
        "# Empty one\n\n- \n\n---\n\n# Visible\n\nVisible\n\n---\n\n# Empty two\n\n- \n",
        &m::measurement(pages),
    );
    let frame = derived.design().first_layout().placeholders()[1].frame;
    assert_eq!(frame.y, 100 * 9525);
    let (bytes, _) = package(&derived);
    for slide_number in [1, 3] {
        assert_eq!(
            derived.pages()[slide_number - 1].slots()[1].geometry(),
            layout::SlotGeometry::Inherited
        );
        let slide = xml(&bytes, &format!("ppt/slides/slide{slide_number}.xml"));
        let doc = Document::parse(&slide).unwrap();
        let body = shape(&doc, "body");
        assert!(!body.descendants().any(|n| n.has_tag_name("xfrm")));
        let ps: Vec<_> = body.descendants().filter(|n| n.has_tag_name("p")).collect();
        assert_eq!(ps.len(), 1);
        assert_eq!(&slide[ps[0].range()], "<a:p/>");
    }
}

#[test]
fn pptx_native_runs_break_on_same_level_markerless_paragraphs_and_ignore_deeper_ones() {
    let mut continuation = m::item("Continued", 0, true, None);
    continuation["list"]["continuation"] = json!(true);
    let mut none = m::item("Retained", 0, true, None);
    none["list"]["marker"] = json!({"style":"none"});
    let mut page = m::page(
        "runs",
        0,
        vec![m::fragment(
            "body:0",
            paragraphs(vec![
                m::item("One", 0, true, Some(1)),
                m::item("Two", 0, true, None),
                continuation,
                m::item("Three", 0, true, None),
                m::item("Nested", 1, false, None),
                m::item("Four", 0, true, None),
                none,
                m::item("Six", 0, true, Some(6)),
            ]),
        )],
        vec![],
    );
    page["slots"][1]["frame"]["h"] = json!(600);
    let derived = derive("# Runs\n\n1. One\n2. Two\n\n   Continued\n\n3. Three\n   - Nested\n4. Four\n5. Retained\n6. Six\n", &m::measurement(vec![page]));
    let (bytes, _) = package(&derived);
    assert_eq!(
        numbering_starts(&bytes, 1),
        [
            Some(1),
            Some(1),
            None,
            Some(3),
            None,
            Some(3),
            None,
            Some(6)
        ]
    );
}

#[test]
fn pptx_adjacent_identical_ordered_lists_warn_once_per_logical_slide() {
    use peitho_core::pptx::capture::DiagnosticSeverity;
    let mut pages = Vec::new();
    for step in 0..=1 {
        let mut fragments = vec![
            m::fragment(
                "body:0",
                paragraphs(vec![
                    m::item("A", 0, true, Some(1)),
                    m::item("B", 0, true, None),
                ]),
            ),
            m::fragment("body:1", paragraphs(vec![m::item("C", 0, true, Some(1))])),
        ];
        if step == 1 {
            fragments.push(m::fragment("body:2", m::text("Later")));
        }
        let mut page = m::page("adjacent", step, fragments, vec![]);
        page["slots"][1]["frame"]["h"] = json!(600);
        pages.push(page);
    }
    let derived = derive("---\npublic_reveal: steps\n---\n# Adjacent\n\n1. A\n2. B\n\n1) C\n\n::: {reveal}\n\nLater\n\n:::\n", &m::measurement(pages));
    let (bytes, diagnostics) = package(&derived);
    assert_eq!(numbering_starts(&bytes, 1), [Some(1), Some(1), Some(1)]);
    assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
    assert_eq!(diagnostics[0].severity(), DiagnosticSeverity::Warning);
    assert!(matches!(
        diagnostics[0].kind,
        DiagnosticKind::AdjacentOrderedLists
    ));
    assert!(
        matches!(&diagnostics[0].location, MeasurementLocation::Slot { key, slot, step:0 } if key=="adjacent" && slot=="body")
    );
}

#[test]
fn pptx_only_adjacent_ordered_lists_with_matching_scheme_and_start_warn() {
    for (plain, start, scheme) in [
        (true, 1, "decimal"),
        (false, 3, "decimal"),
        (false, 1, "lower-alpha"),
    ] {
        let mut fragments = vec![m::fragment(
            "body:0",
            paragraphs(vec![
                m::item("A", 0, true, Some(1)),
                m::item("B", 0, true, None),
            ]),
        )];
        if plain {
            fragments.push(m::fragment("body:1", m::text("Break.")));
        }
        let mut item = m::item("C", 0, true, Some(start));
        item["list"]["marker"]["style"] = json!(scheme);
        fragments.push(m::fragment(
            &format!("body:{}", fragments.len()),
            paragraphs(vec![item]),
        ));
        let mut page = m::page("controls", 0, fragments, vec![]);
        page["slots"][1]["frame"]["h"] = json!(600);
        let source = format!(
            "# Controls\n\n1. A\n2. B\n\n{}{start}) C\n",
            if plain { "Break.\n\n" } else { "" }
        );
        let derived = derive(&source, &m::measurement(vec![page]));
        let (bytes, diagnostics) = package(&derived);
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        let expected = if plain {
            vec![Some(1), Some(1), None, Some(start as u32)]
        } else {
            vec![Some(1), Some(1), Some(start as u32)]
        };
        assert_eq!(numbering_starts(&bytes, 1), expected);
    }
}
