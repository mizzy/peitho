#![allow(clippy::result_large_err)]

use peitho_core::export::measured::test_support::PlannedCaptureTestExt;
use peitho_core::export::measured::test_support::{self, CapturePlanTestExt};

#[path = "support/export_measure.rs"]
mod m;
#[path = "support/pptx_package.rs"]
mod support;

use std::io::{Cursor, Read, Write};

use peitho_core::{
    export::measured::{
        capture::{CaptureDiagnostic, DiagnosticKind},
        design::{self, ListLevel},
        layout::{self, DerivedLayouts},
        measure::{validate_measurement, ExportMeasurement, MeasurementLocation},
    },
    pptx::build,
};
use roxmltree::{Document, Node};
use serde_json::{json, Value};

fn derive(source: &str, measured: &ExportMeasurement) -> DerivedLayouts {
    let deck = m::render(source);
    let plan = peitho_core::export::measured::test_support::capture_plan(
        validate_measurement(&deck, measured).unwrap(),
        1.0,
    )
    .unwrap();
    let mut captures = m::capture_results(&plan);
    for (probe, report) in &mut captures.fonts {
        if ["Osaka", "Osaka-Mono"].contains(&probe.css_family.as_str()) {
            report.fonts[0].font.family = (&probe.css_family).into();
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
    test_support::derive(&plan.complete(captures).unwrap())
        .unwrap()
        .0
}

fn package(derived: &DerivedLayouts) -> (Vec<u8>, Vec<CaptureDiagnostic>) {
    let output = build(&m::image_bytes(derived)).unwrap();
    let result = (
        output.bytes,
        output
            .diagnostics
            .into_iter()
            .filter(|d| {
                matches!(
                    d.kind,
                    DiagnosticKind::AdjacentOrderedLists
                        | DiagnosticKind::ListLevelClamped { .. }
                        | DiagnosticKind::ForbiddenXmlCharacters { .. }
                )
            })
            .collect::<Vec<_>>(),
    );
    support::assert_package_valid(&result.0).unwrap();
    if let Some(directory) = std::env::var_os("PPTX_ARTIFACT_DIR") {
        let directory = std::path::PathBuf::from(directory);
        std::fs::create_dir_all(&directory).unwrap();
        let name = format!("slide-{}.pptx", derived.pages()[0].page().key);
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

#[test]
fn pptx_first_line_indent_votes_once_and_slides_override_the_modal_layout_indent() {
    let mut pages: Vec<_> = ["one", "two", "three", "four"]
        .into_iter()
        .map(|key| m::page(key, 0, vec![], vec![]))
        .collect();
    for (page, indent) in pages.iter_mut().zip([40.125, 40.12500001, 12.25, 0.0]) {
        let p = &mut page["slots"][0]["fragments"][0]["content"]["paragraphs"][0];
        if indent != 0.0 {
            p["displacement"] = json!({"kind":"firstLineIndent", "px":indent});
        }
        p["softWrapped"] = json!(true);
    }
    let derived = derive(
        "# One\n\n---\n\n# Two\n\n---\n\n# Three\n\n---\n\n# Four\n",
        &m::measurement(pages),
    );
    let (bytes, _) = package(&derived);
    let layout = xml(&bytes, "ppt/slideLayouts/slideLayout1.xml");
    let doc = Document::parse(&layout).unwrap();
    let level = shape(&doc, "title")
        .descendants()
        .find(|n| n.has_tag_name("lvl1pPr"))
        .unwrap();
    assert_eq!(level.attribute("indent"), Some("382191"));
    assert_eq!(level.attribute("marL"), Some("0"));
    for index in 1..=4 {
        let slide = xml(&bytes, &format!("ppt/slides/slide{index}.xml"));
        let doc = Document::parse(&slide).unwrap();
        let ppr = shape(&doc, "title")
            .descendants()
            .find(|n| n.has_tag_name("pPr"));
        assert_eq!(
            ppr.and_then(|n| n.attribute("indent")),
            match index {
                3 => Some("116681"),
                4 => Some("0"),
                _ => None,
            }
        );
    }
}

#[test]
fn pptx_absent_displacement_keeps_the_existing_package_byte_pin() {
    use sha2::{Digest, Sha256};
    let derived = derive(m::BASELINE, &m::baseline());
    let (bytes, _) = package(&derived);
    let hash: String = Sha256::digest(&bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    assert_eq!(
        hash,
        "fd03e014dae98a0f9cfbee80cbf267c2a7cb0279747bf84ce9a845f841b056c6"
    );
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
    quote["decorations"] = json!([{"radiusPx":0,"rect":{"x":20.125,"y":70.375,"w":2.25,"h":30.5},"fill":m::color(5,6,7,0.25),"border":null}]);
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
    assert_eq!(
        body.descendants()
            .filter(|n| n.has_tag_name("hlinkClick"))
            .count(),
        1
    );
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
fn pptx_mixed_slot_keeps_every_group_and_editable_table() {
    let edge_frame = |rect: peitho_core::export::measured::measure::Rect| {
        let emu = |px| design::EmuOffset::from_px(px).unwrap().get();
        design::Rect {
            x: emu(rect.x),
            y: emu(rect.y),
            width: emu(rect.x + rect.w).abs_diff(emu(rect.x)),
            height: emu(rect.y + rect.h).abs_diff(emu(rect.y)),
        }
    };
    let measured = m::mixed();
    let derived = derive(m::MIXED, &measured);
    for (slot, wire) in derived.pages()[0]
        .slots()
        .iter()
        .zip(&measured.pages[0].slots)
    {
        let accounted: Vec<_> = slot
            .groups()
            .iter()
            .flat_map(|group| {
                group
                    .text_fragments()
                    .iter()
                    .map(|f| f.id())
                    .chain(group.content_fragment().into_iter().map(|f| f.id()))
            })
            .collect();
        assert_eq!(
            accounted,
            wire.fragments
                .iter()
                .map(|f| f.id.as_str())
                .collect::<Vec<_>>()
        );
        for fragment in slot.content_fragments() {
            let wire = wire
                .fragments
                .iter()
                .find(|f| f.id == fragment.id())
                .unwrap();
            let layout::ContentOverrides::Table { frame, table } = fragment.content() else {
                continue;
            };
            assert_eq!(*frame, edge_frame(wire.rect.unwrap()));
            let peitho_core::export::measured::measure::MeasuredContent::Table { rows, .. } =
                &wire.content
            else {
                unreachable!()
            };
            for (row, measured_row) in table.rows().iter().zip(rows) {
                for (cell, measured_cell) in row.cells().iter().zip(&measured_row.cells) {
                    assert_eq!(cell.frame(), edge_frame(measured_cell.rect));
                    for paragraph in cell.paragraphs() {
                        assert_eq!(paragraph.style().space_before().map_or(0, |v| v.get()), 0);
                    }
                }
            }
        }
    }
    let (bytes, _) = package(&derived);
    let slide = xml(&bytes, "ppt/slides/slide1.xml");
    let doc = Document::parse(&slide).unwrap();
    let tree = doc
        .descendants()
        .find(|n| n.has_tag_name("spTree"))
        .unwrap();
    let shapes: Vec<_> = tree.children().filter(|n| n.is_element()).skip(2).collect();
    let first_body = shapes
        .iter()
        .find(|shape| {
            shape
                .descendants()
                .any(|node| node.has_tag_name("t") && node.text() == Some("Before."))
        })
        .unwrap();
    let transform = first_body
        .children()
        .find(|n| n.has_tag_name("spPr"))
        .unwrap()
        .children()
        .find(|n| n.has_tag_name("xfrm"))
        .expect("mixed placeholder owns its transform");
    let layout::SlotGeometry::Override(group_frame) = derived.pages()[0].slots()[1].geometry()
    else {
        panic!("mixed group frame")
    };
    assert_eq!(
        transform
            .children()
            .find(|n| n.has_tag_name("ext"))
            .unwrap()
            .attribute("cy")
            .unwrap()
            .parse::<u32>()
            .unwrap(),
        group_frame.height
    );
    assert_eq!(
        shapes
            .iter()
            .map(|n| n.tag_name().name())
            .collect::<Vec<_>>(),
        [
            "sp",
            "sp",
            "sp",
            "sp",
            "graphicFrame",
            "sp",
            "pic",
            "sp",
            "sp",
            "sp",
            "pic",
            "pic",
            "pic",
            "pic",
            "pic",
            "pic"
        ]
    );
    let text: Vec<_> = shapes
        .iter()
        .filter(|n| n.descendants().any(|t| t.has_tag_name("t")))
        .map(|n| {
            n.descendants()
                .filter(|t| t.has_tag_name("t"))
                .filter_map(|n| n.text())
                .collect::<String>()
        })
        .collect();
    assert_eq!(
        text,
        [
            "mixed",
            "Before.",
            "HeadOtherCell",
            "Between.",
            "After.",
            "first code",
            "second code"
        ]
    );
    let table = shapes
        .iter()
        .find(|n| n.has_tag_name("graphicFrame"))
        .unwrap();
    assert_eq!(
        table
            .descendants()
            .filter(|n| n.has_tag_name("gridCol"))
            .map(|n| n.attribute("w").unwrap())
            .collect::<Vec<_>>(),
        ["2859881", "2859881"]
    );
    assert_eq!(
        table
            .descendants()
            .filter(|n| n.has_tag_name("tr"))
            .map(|n| n.attribute("h").unwrap())
            .collect::<Vec<_>>(),
        ["347662", "388144"]
    );
    let cells: Vec<_> = table
        .descendants()
        .filter(|n| n.has_tag_name("tc"))
        .collect();
    assert_eq!(cells.len(), 4);
    for cell in &cells {
        assert_eq!(
            cell.children()
                .filter(|n| n.is_element())
                .map(|n| n.tag_name().name())
                .collect::<Vec<_>>(),
            ["txBody", "tcPr"]
        );
        let pr = cell.children().find(|n| n.has_tag_name("tcPr")).unwrap();
        assert_eq!(pr.attribute("anchor"), Some("t"));
        assert_eq!(pr.attribute("marL"), Some("11906"));
        assert_eq!(pr.attribute("marR"), Some("35719"));
        assert_eq!(pr.attribute("marB"), Some("39291"));
    }
    assert!(slide.contains("marT=\"73819\"")); // padding + the middle cell's first-line offset
    assert!(slide.contains("<a:p/>"));
    assert!(slide.contains("<a:alpha val=\"33333\"/>"));
    assert!(slide.contains("<a:alphaModFix amt=\"33333\"/>"));
    assert!(!slide.contains("xml:space"));
    assert_eq!(shapes.iter().filter(|n| n.has_tag_name("pic")).count(), 7);
    assert_eq!(
        shapes
            .iter()
            .filter(|n| n
                .descendants()
                .any(|p| p.has_tag_name("cNvSpPr") && p.attribute("txBox") == Some("1")))
            .count(),
        3
    );
    assert_eq!(bytes, package(&derived).0);
    let pictures: Vec<_> = shapes.iter().filter(|n| n.has_tag_name("pic")).collect();
    let media = |index: usize| {
        pictures[index]
            .descendants()
            .find(|n| n.has_tag_name("blip"))
            .unwrap()
            .attribute((
                "http://schemas.openxmlformats.org/officeDocument/2006/relationships",
                "embed",
            ))
            .unwrap()
    };
    assert_eq!(
        media(1),
        media(6),
        "identical native bytes share one media relationship"
    );
    let rels = xml(&bytes, "ppt/slides/_rels/slide1.xml.rels");
    let rels = Document::parse(&rels).unwrap();
    let mut archive = zip::ZipArchive::new(Cursor::new(&bytes)).unwrap();
    for (index, name, extension) in [
        (1, "native.png", "png"),
        (2, "native.jpg", "jpeg"),
        (3, "native.gif", "gif"),
    ] {
        let target = rels
            .descendants()
            .find(|n| n.attribute("Id") == Some(media(index)))
            .unwrap()
            .attribute("Target")
            .unwrap();
        assert!(target.ends_with(extension), "{target}");
        let mut stored = Vec::new();
        archive
            .by_name(&format!("ppt/{}", target.strip_prefix("../").unwrap()))
            .unwrap()
            .read_to_end(&mut stored)
            .unwrap();
        match name {
            "native.png" => assert_eq!(stored,m::capture_png(2,2,true).bytes()),
            "native.jpg" => assert_eq!(stored,include_bytes!("fixtures/youtube-thumbnail.jpg")),
            "native.gif" => assert_eq!(stored,b"GIF89a\x01\x00\x01\x00\x80\x00\x00\x00\x00\x00\xff\xff\xff,\x00\x00\x00\x00\x01\x00\x01\x00\x00\x02\x02D\x01\x00;"),
            _ => unreachable!(),
        }
    }
}

#[test]
fn pptx_empty_table_cell_emits_one_empty_paragraph() {
    // The page can report a single zero-run/empty-run paragraph in an empty
    // cell, as well as no paragraphs. Both are the same editable empty cell.
    let derived = derive(m::RICH, &m::rich());
    let (bytes, _) = package(&derived);
    let slide = xml(&bytes, "ppt/slides/slide1.xml");
    let doc = Document::parse(&slide).unwrap();
    let empty = doc.descendants().rfind(|n| n.has_tag_name("tc")).unwrap();
    let paragraphs: Vec<_> = empty
        .descendants()
        .filter(|n| n.has_tag_name("p"))
        .collect();
    assert_eq!(paragraphs.len(), 1);
    assert_eq!(&slide[paragraphs[0].range()], "<a:p/>");
}

#[test]
fn pptx_padding_only_empty_rows_and_columns_keep_the_table_frame() {
    use peitho_core::export::measured::measure::MeasuredContent;
    for empty_row in [true, false] {
        let mut measured = m::mixed();
        let fragment = &mut measured.pages[0].slots[1].fragments[1];
        let MeasuredContent::Table { columns, rows } = &mut fragment.content else {
            panic!("table fixture")
        };
        let source = if empty_row {
            for cell in &mut rows[1].cells {
                cell.paragraphs.clear();
                cell.rect.h = cell.padding.t + cell.padding.b;
            }
            rows[1].height_px = 6.625;
            fragment.rect.as_mut().unwrap().h = 43.125;
            m::MIXED.replace("| Cell |       |", "|      |       |")
        } else {
            columns[1] = 5.0;
            for row in rows {
                row.cells[1].paragraphs.clear();
                row.cells[1].rect.w = 5.0;
            }
            fragment.rect.as_mut().unwrap().w = 305.25;
            m::MIXED.replace("| Head | Other |", "| Head |       |")
        };
        let derived = derive(&source, &measured);
        let (bytes, _) = package(&derived);
        let slide = xml(&bytes, "ppt/slides/slide1.xml");
        let doc = Document::parse(&slide).unwrap();
        let table = doc
            .descendants()
            .find(|n| n.has_tag_name("graphicFrame"))
            .unwrap();
        let ext = table.descendants().find(|n| n.has_tag_name("ext")).unwrap();
        for (tag, attr, extent) in [("gridCol", "w", "cx"), ("tr", "h", "cy")] {
            let sum: i64 = table
                .descendants()
                .filter(|n| n.has_tag_name(tag))
                .map(|n| n.attribute(attr).unwrap().parse::<i64>().unwrap())
                .sum();
            assert_eq!(sum, ext.attribute(extent).unwrap().parse::<i64>().unwrap());
        }
    }
}

#[test]
fn pptx_table_grid_and_frame_share_rounded_edges() {
    use peitho_core::export::measured::measure::MeasuredContent;
    for (x, y) in [(0.0, 0.0), (20.125, 120.375), (-0.125, -0.125)] {
        let mut measured = m::mixed();
        let fragment = &mut measured.pages[0].slots[1].fragments[1];
        let MeasuredContent::Table { columns, rows } = &mut fragment.content else {
            panic!("table fixture")
        };
        *columns = vec![285.25, 285.25];
        fragment.rect = Some(peitho_core::export::measured::measure::Rect {
            x,
            y,
            w: 570.5,
            h: 72.5,
        });
        for (r, row) in rows.iter_mut().enumerate() {
            row.height_px = 36.25;
            for (c, cell) in row.cells.iter_mut().enumerate() {
                cell.rect = peitho_core::export::measured::measure::Rect {
                    x: x + c as f64 * 285.25,
                    y: y + r as f64 * 36.25,
                    w: 285.25,
                    h: 36.25,
                };
            }
        }
        let derived = derive(m::MIXED, &measured);
        let (bytes, _) = package(&derived);
        let slide = xml(&bytes, "ppt/slides/slide1.xml");
        let doc = Document::parse(&slide).unwrap();
        let table = doc
            .descendants()
            .find(|n| n.has_tag_name("graphicFrame"))
            .unwrap();
        let ext = table.descendants().find(|n| n.has_tag_name("ext")).unwrap();
        for (tag, attr, extent, origin, span) in [
            ("gridCol", "w", "cx", x, 285.25),
            ("tr", "h", "cy", y, 36.25),
        ] {
            let emu = |px| design::EmuOffset::from_px(px).unwrap().get();
            let edges: Vec<_> = (0..=2).map(|i| emu(origin + f64::from(i) * span)).collect();
            let expected: Vec<_> = edges
                .windows(2)
                .map(|e| i64::from(e[1]) - i64::from(e[0]))
                .collect();
            let actual: Vec<_> = table
                .descendants()
                .filter(|n| n.has_tag_name(tag))
                .map(|n| n.attribute(attr).unwrap().parse::<i64>().unwrap())
                .collect();
            assert_eq!(actual, expected, "{tag} at {origin}");
            assert_eq!(
                actual.iter().sum::<i64>(),
                ext.attribute(extent).unwrap().parse::<i64>().unwrap()
            );
        }
    }
}

#[test]
fn pptx_cell_margins_use_the_positioned_text_frame_on_every_side() {
    let mut measured = m::mixed();
    let peitho_core::export::measured::measure::MeasuredContent::Table { rows, .. } =
        &mut measured.pages[0].slots[1].fragments[1].content
    else {
        panic!("table")
    };
    let p = &mut rows[0].cells[0].paragraphs[0];
    p.margin_left_px = -0.5;
    p.margin_right_px = -0.25;
    p.soft_wrapped = true;
    let derived = derive(m::MIXED, &measured);
    let (bytes, _) = package(&derived);
    let slide = xml(&bytes, "ppt/slides/slide1.xml");
    let doc = Document::parse(&slide).unwrap();
    let pr = doc.descendants().find(|n| n.has_tag_name("tcPr")).unwrap();
    assert_eq!(pr.attribute("marL"), Some("7144")); // (1.25 - 0.5) px
    assert_eq!(pr.attribute("marR"), Some("33338")); // (3.75 - 0.25) px
}

#[test]
fn pptx_only_the_first_image_in_a_slot_inherits_the_picture_placeholder() {
    let derived = derive(m::MIXED, &m::mixed());
    let (bytes, _) = package(&derived);
    let slide = xml(&bytes, "ppt/slides/slide1.xml");
    let doc = Document::parse(&slide).unwrap();
    let images: Vec<_> = doc
        .descendants()
        .filter(|n| n.has_tag_name("pic"))
        .filter(|n| {
            n.descendants()
                .any(|p| p.has_tag_name("cNvPr") && p.attribute("descr") != Some(""))
        })
        .collect();
    assert_eq!(images.len(), 6);
    assert!(images[0].descendants().any(|n| n.has_tag_name("ph")));
    for image in &images[1..] {
        assert!(
            !image.descendants().any(|n| n.has_tag_name("ph")),
            "later image owns its frame"
        );
        assert!(image.descendants().any(|n| n.has_tag_name("xfrm")));
    }
}

#[test]
fn pptx_cell_borders_keep_four_distinct_sides() {
    // All four sides are outer edges of a single cell, so no shared edge can
    // disguise a left/right or top/bottom mapping error.
    let source = m::MIXED.replace(
        "| Head | Other |\n| ---- | ----- |\n| Cell |       |",
        "| Head |\n| ---- |",
    );
    let mut measured = m::mixed();
    let peitho_core::export::measured::measure::MeasuredContent::Table { columns, rows } =
        &mut measured.pages[0].slots[1].fragments[1].content
    else {
        panic!("table")
    };
    let borders = [
        rows[0].cells[0].borders[0].clone(),
        rows[0].cells[0].borders[1].clone(),
        rows[0].cells[1].borders[2].clone(),
        rows[0].cells[0].borders[3].clone(),
    ];
    columns.truncate(1);
    rows.truncate(1);
    rows[0].cells.truncate(1);
    rows[0].cells[0].borders = borders;
    let frame = measured.pages[0].slots[1].fragments[1]
        .rect
        .as_mut()
        .unwrap();
    frame.w = 300.25;
    frame.h = 36.5;
    let derived = derive(&source, &measured);
    let (bytes, _) = package(&derived);
    let slide = xml(&bytes, "ppt/slides/slide1.xml");
    let doc = Document::parse(&slide).unwrap();
    let pr = doc.descendants().find(|n| n.has_tag_name("tcPr")).unwrap();
    for (tag, width, color) in [
        ("lnL", 4763, "010203"),
        ("lnR", 7144, "070809"),
        ("lnT", 9525, "0A0B0C"),
        ("lnB", 11906, "040506"),
    ] {
        let border = pr.children().find(|n| n.has_tag_name(tag)).unwrap();
        assert_eq!(
            border.attribute("w").unwrap().parse::<i64>().unwrap(),
            width
        );
        assert_eq!(
            border
                .descendants()
                .find(|n| n.has_tag_name("srgbClr"))
                .unwrap()
                .attribute("val"),
            Some(color)
        );
    }
}

#[test]
fn pptx_shared_cell_edges_emit_the_same_resolved_line_on_both_sides() {
    for (horizontal, reversed, both) in [
        (true, false, false),
        (true, true, false),
        (true, false, true),
        (false, false, false),
        (false, true, false),
        (false, false, true),
    ] {
        let mut measured = m::mixed();
        let peitho_core::export::measured::measure::MeasuredContent::Table { rows, .. } =
            &mut measured.pages[0].slots[1].fragments[1].content
        else {
            panic!("table")
        };
        let mut line = rows[0].cells[0].borders[0].clone().unwrap();
        line.color.a = 0.5;
        for row in rows.iter_mut() {
            for cell in &mut row.cells {
                cell.borders = [None, None, None, None];
            }
        }
        let side = if horizontal { 2 } else { 3 };
        let opposite = if horizontal { 0 } else { 1 };
        if !reversed || both {
            rows[0].cells[0].borders[side] = Some(line.clone());
        }
        if reversed || both {
            rows[usize::from(!horizontal)].cells[usize::from(horizontal)].borders[opposite] =
                Some(line);
        }
        let derived = derive(m::MIXED, &measured);
        let (bytes, _) = package(&derived);
        let slide = xml(&bytes, "ppt/slides/slide1.xml");
        let doc = Document::parse(&slide).unwrap();
        let cells: Vec<_> = doc
            .descendants()
            .filter(|n| n.has_tag_name("tcPr"))
            .collect();
        let first = cells[0]
            .children()
            .find(|n| n.has_tag_name(if horizontal { "lnR" } else { "lnB" }))
            .unwrap();
        let second = cells[if horizontal { 1 } else { 2 }]
            .children()
            .find(|n| n.has_tag_name(if horizontal { "lnL" } else { "lnT" }))
            .unwrap();
        let signature = |line: roxmltree::Node<'_, '_>| {
            (
                line.attribute("w").map(str::to_owned),
                line.descendants()
                    .find(|n| n.has_tag_name("srgbClr"))
                    .and_then(|n| n.attribute("val"))
                    .map(str::to_owned),
                line.descendants()
                    .find(|n| n.has_tag_name("alpha"))
                    .and_then(|n| n.attribute("val"))
                    .map(str::to_owned),
            )
        };
        assert_eq!(
            signature(first),
            signature(second),
            "horizontal={horizontal}, reversed={reversed}, both={both}"
        );
        assert_eq!(signature(first).0.as_deref(), Some("4763"));
        assert_eq!(signature(first).1.as_deref(), Some("010203"));
        assert_eq!(signature(first).2.as_deref(), Some("50000"));
    }
}

#[test]
fn pptx_table_cell_padding_uses_its_wire_body_origin() {
    let mut measured = m::mixed();
    let peitho_core::export::measured::measure::MeasuredContent::Table { rows, .. } =
        &mut measured.pages[0].slots[1].fragments[1].content
    else {
        unreachable!()
    };
    // A cell's wire margins and first-line offset are relative to its own
    // padding-inset body, regardless of where that cell sits in the table.
    for row in rows {
        for cell in &mut row.cells {
            cell.rect.x += 0.375;
            cell.rect.y += 0.625;
        }
    }
    let frame = measured.pages[0].slots[1].fragments[1]
        .rect
        .as_mut()
        .unwrap();
    frame.x += 0.375;
    frame.y += 0.625;
    let derived = derive(m::MIXED, &measured);
    let layout::ContentOverrides::Table { table, .. } = derived.pages()[0].slots()[1]
        .content_fragments()
        .next()
        .unwrap()
        .content()
    else {
        unreachable!()
    };
    let cell = &table.rows()[0].cells()[0];
    assert_eq!(
        cell.padding()[0].get(),
        design::CellMargin::from_px(1.25).unwrap().get()
    );
    assert_eq!(
        cell.padding()[1].get(),
        design::CellMargin::from_px(3.0).unwrap().get()
    );
    assert_eq!(
        cell.padding()[2].get(),
        design::CellMargin::from_px(3.75).unwrap().get()
    );
    assert_eq!(
        cell.padding()[3].get(),
        design::CellMargin::from_px(4.125).unwrap().get()
    );
    package(&derived);
}

#[test]
fn pptx_later_groups_and_cells_use_master_defaults_and_never_vote_into_the_placeholder() {
    let mut measured = m::mixed();
    for index in [0, 2, 4] {
        let paragraph = match &mut measured.pages[0].slots[1].fragments[index].content {
            peitho_core::export::measured::measure::MeasuredContent::Text {
                paragraphs, ..
            } => &mut paragraphs[0],
            _ => unreachable!(),
        };
        paragraph.align = peitho_core::export::measured::measure::TextAlign::Center;
        paragraph.runs[0].style.size_px = 40.25;
        paragraph.runs[0].style.bold = true;
        paragraph.runs[0].style.letter_spacing_px = 0.125;
    }
    let derived = derive(m::MIXED, &measured);
    let style = derived
        .design()
        .first_layout()
        .placeholders()
        .iter()
        .find(|p| p.name.as_str() == "body")
        .unwrap()
        .content
        .text_styles()
        .unwrap()
        .first();
    assert_eq!(style.font_size.get(), 3019);
    let (bytes, _) = package(&derived);
    let slide = xml(&bytes, "ppt/slides/slide1.xml");
    let doc = Document::parse(&slide).unwrap();
    let before = run(shape(&doc, "body"), "Before.");
    assert!(!before.descendants().any(|n| n.has_tag_name("rPr")));
    for text in ["Between.", "After."] {
        let box_shape = doc
            .descendants()
            .find(|n| {
                n.has_tag_name("sp")
                    && n.descendants()
                        .any(|t| t.has_tag_name("t") && t.text() == Some(text))
            })
            .unwrap();
        assert!(!box_shape.descendants().any(|n| n.has_tag_name("ph")));
        assert!(box_shape
            .descendants()
            .any(|n| n.has_tag_name("pPr") && n.attribute("algn") == Some("ctr")));
        let properties = run(box_shape, text)
            .children()
            .find(|n| n.has_tag_name("rPr"))
            .unwrap();
        assert_eq!(properties.attribute("sz"), Some("3019"));
        assert_eq!(properties.attribute("b"), Some("1"));
        assert_eq!(properties.attribute("spc"), Some("9"));
        assert!(
            !properties.descendants().any(|n| n.has_tag_name("latin")),
            "unchanged master font is inherited"
        );
    }
    assert_eq!(
        doc.descendants()
            .rfind(|n| n.has_tag_name("tc"))
            .unwrap()
            .children()
            .find(|n| n.has_tag_name("txBody"))
            .unwrap()
            .children()
            .filter(|n| n.has_tag_name("p"))
            .count(),
        1
    );
}

#[test]
fn pptx_converted_image_slots_require_every_planned_capture_and_report_notes() {
    use peitho_core::export::measured::capture::CaptureOperation;
    let deck = m::render(m::MIXED);
    let measured = m::mixed();
    for missing in ["image:3", "image:4"] {
        let plan = peitho_core::export::measured::test_support::capture_plan(
            validate_measurement(&deck, &measured).unwrap(),
            1.0,
        )
        .unwrap();
        assert_eq!(
            plan.operations()
                .filter_map(|op| match op {
                    CaptureOperation::Raster(r) => Some(r.id.fragment.as_str()),
                    _ => None,
                })
                .collect::<Vec<_>>(),
            ["body:3", "image:3", "image:4"]
        );
        let mut results = m::capture_results(&plan);
        let id = results
            .rasters
            .keys()
            .find(|id| id.fragment == missing)
            .unwrap()
            .clone();
        results.rasters.remove(&id);
        let error = plan.complete(results).unwrap_err();
        assert!(
            matches!(error.location,MeasurementLocation::Fragment {ref slot,ref fragment,line:Some(_),..} if slot=="image" && fragment==missing)
        );
        assert!(error.message.contains("missing raster PNG"));
    }
    let plan = peitho_core::export::measured::test_support::capture_plan(
        validate_measurement(&deck, &measured).unwrap(),
        1.0,
    )
    .unwrap();
    let results = m::capture_results(&plan);
    let captured = plan.complete(results).unwrap();
    let notes: Vec<_> = captured
        .diagnostics()
        .iter()
        .filter(|d| matches!(d.kind, DiagnosticKind::RasterizedFragment { .. }))
        .collect();
    assert_eq!(notes.len(), 3);
    assert!(notes
        .iter()
        .all(|d| d.severity() == peitho_core::export::measured::capture::DiagnosticSeverity::Note));
    let derived = test_support::derive(&captured).unwrap().0;
    package(&derived);
}

#[test]
fn pptx_picture_placeholder_comparison_includes_height_after_conversion() {
    let source = "# One\n\n![Alt & quoted](native.png)\n\n---\n\n# Two\n\n![Alt](native.png)\n\n---\n\n# Three\n\n![Alt](native.png)\n";
    let pages = ["one", "two", "three"]
        .into_iter()
        .zip([50.25, 50.250001, 51.25])
        .map(|(key, height)| {
            let mut page = m::page(key, 0, vec![], vec![]);
            let mut image = m::fragment(
                "image:0",
                json!({"kind":"picture","crop":null,"cornerRadius":{"px":0},"src":m::image_src("native.png"),"opacity":1.0}),
            );
            image["rect"] = json!({"x":30.125,"y":450.25,"w":100.5,"h":height});
            page["slots"][3]["frame"] = image["rect"].clone();
            page["slots"][3]["fragments"] = json!([image]);
            page
        })
        .collect();
    let derived = derive(source, &m::measurement(pages));
    let (bytes, _) = package(&derived);
    for index in 1..=3 {
        let slide = xml(&bytes, &format!("ppt/slides/slide{index}.xml"));
        let doc = Document::parse(&slide).unwrap();
        let pic = doc.descendants().find(|n| n.has_tag_name("pic")).unwrap();
        assert_eq!(
            pic.descendants().any(|n| n.has_tag_name("xfrm")),
            index == 3
        );
        assert!(pic
            .descendants()
            .any(|n| n.has_tag_name("ph") && n.attribute("type") == Some("pic")));
        if index == 1 {
            assert!(pic
                .descendants()
                .any(|n| n.attribute("descr") == Some("Alt & quoted")));
        }
    }
}

#[test]
fn pptx_slide_emits_every_previously_refused_content_variant() {
    let derived = derive(m::RICH, &m::rich());
    let (bytes, _) = package(&derived);
    let slide = xml(&bytes, "ppt/slides/slide1.xml");
    let doc = Document::parse(&slide).unwrap();
    assert_eq!(
        doc.descendants().filter(|n| n.has_tag_name("tbl")).count(),
        1
    );
    assert_eq!(
        doc.descendants().filter(|n| n.has_tag_name("pic")).count(),
        4
    );
    assert_eq!(
        doc.descendants().filter(|n| n.has_tag_name("tc")).count(),
        4
    );
    for text in [
        "Text with code and link.",
        "Quote.",
        "Example",
        "fn main() {}",
        "Cell",
    ] {
        assert!(
            doc.descendants()
                .any(|n| n.has_tag_name("t") && n.text() == Some(text)),
            "{text}"
        );
    }
    let picture = doc
        .descendants()
        .find(|n| {
            n.has_tag_name("pic") && n.descendants().any(|p| p.attribute("descr") == Some("PNG"))
        })
        .unwrap();
    assert!(picture.descendants().any(|n| n.has_tag_name("ph")
        && n.attribute("type") == Some("pic")
        && n.attribute("idx") == Some("3")));
}

#[test]
fn pptx_package_pairs_each_page_with_its_derived_layout() {
    let source =
        "<!-- {\"layout\":\"a\"} -->\n# One\n\n---\n\n<!-- {\"layout\":\"b\"} -->\n# Two\n";
    let deck = m::render_with_layouts(source, "", &["a", "b"]);
    let measured = m::measurement(vec![
        m::page("one", 0, vec![], vec![]),
        m::page("two", 0, vec![], vec![]),
    ]);
    let plan = peitho_core::export::measured::test_support::capture_plan(
        validate_measurement(&deck, &measured).unwrap(),
        1.0,
    )
    .unwrap();
    let mut results = m::capture_results(&plan);
    for background in results.backgrounds.values_mut() {
        background.diagnostics.clear();
    }
    let capture = plan.complete(results).unwrap();
    let derived = test_support::derive(&capture).unwrap().0;
    let output = build(&m::image_bytes(&derived)).unwrap();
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
    measured: &ExportMeasurement,
) -> Result<DerivedLayouts, layout::LayoutDerivationError> {
    let deck = m::render(source);
    let plan = peitho_core::export::measured::test_support::capture_plan(
        validate_measurement(&deck, measured).unwrap(),
        1.0,
    )
    .unwrap();
    let mut captures = m::capture_results(&plan);
    for background in captures.backgrounds.values_mut() {
        background.diagnostics.clear();
    }
    test_support::derive(&plan.complete(captures).unwrap()).map(|(derived, _)| derived)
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
fn pptx_overlapping_fragments_become_independent_text_shapes() {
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
    page["slots"][1]["fragments"][1]["content"]["paragraphs"][0]["marginLeftPx"] = json!(300);
    let derived = derive(
        "# Columns\n\nFirst.\n\nSecond.\n",
        &m::measurement(vec![page]),
    );
    assert!(matches!(
        derived.pages()[0].slots()[1].groups(),
        [
            layout::SlotGroup::Placeholder { .. },
            layout::SlotGroup::TextBox { .. }
        ]
    ));
    let (bytes, _) = package(&derived);
    let slide = xml(&bytes, "ppt/slides/slide1.xml");
    let doc = Document::parse(&slide).unwrap();
    let boxes: Vec<_> = doc
        .descendants()
        .filter(|n| {
            n.has_tag_name("sp")
                && n.descendants().any(|n| {
                    n.has_tag_name("t") && [Some("First."), Some("Second.")].contains(&n.text())
                })
        })
        .collect();
    assert_eq!(boxes.len(), 2);
    assert!(boxes[0].descendants().any(|n| n.has_tag_name("ph")));
    assert!(!boxes[1].descendants().any(|n| n.has_tag_name("ph")));
    assert!(boxes[1]
        .descendants()
        .any(|n| n.attribute("txBox") == Some("1")));
    assert_eq!(
        derived.design().first_layout().placeholders()[1].frame.y,
        952500
    );
    assert_eq!(
        derived.design().first_layout().placeholders()[1]
            .frame
            .height,
        288703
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
fn pptx_rounded_decorations_match_root_box_shape_bytes() {
    let (source, measured) = m::code_box_pairs();
    let (bytes, _) = package(&derive(&source, &measured));
    for (index, &(radius, border)) in m::CODE_BOX_CASES.iter().enumerate() {
        let slide = xml(&bytes, &format!("ppt/slides/slide{}.xml", index + 1));
        let doc = Document::parse(&slide).unwrap();
        let shapes: Vec<_> = doc
            .descendants()
            .filter(|node| {
                node.has_tag_name("sp")
                    && node.descendants().any(|n| {
                        n.has_tag_name("cNvPr")
                            && n.attribute("name")
                                .is_some_and(|name| name.starts_with("Decoration "))
                    })
            })
            .collect();
        assert_eq!(shapes.len(), 2);
        let properties = |shape: Node<'_, '_>| {
            let node = shape.children().find(|n| n.has_tag_name("spPr")).unwrap();
            &slide[node.range()]
        };
        assert_eq!(
            properties(shapes[0]),
            properties(shapes[1]),
            "radius={radius}, border={border:?}"
        );
    }
}

#[test]
fn pptx_decoration_stroke_is_inset_and_empty_properties_are_omitted() {
    let mut fragment = m::fragment("body:0", paragraphs(vec![m::item("Item", 0, false, None)]));
    fragment["decorations"] = json!([{"radiusPx":0,"rect":{"x":10,"y":20,"w":100,"h":40},"fill":null,"border":{"color":m::color(1,2,3,1.0),"widthPx":2.0}}]);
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
fn pptx_alignment_shift_uses_the_single_column_definition_and_preserves_its_anchor() {
    for (align, shift) in [("center", 20.125), ("center", -20.125), ("right", -40.25)] {
        let mut page = m::page(
            "anchor",
            0,
            vec![m::fragment("body:0", m::text("Text."))],
            vec![],
        );
        let p = &mut page["slots"][1]["fragments"][0]["content"]["paragraphs"][0];
        p["align"] = json!(align);
        p["marginLeftPx"] = json!(30);
        p["marginRightPx"] = json!(20);
        p["displacement"] = json!({"kind":"alignmentShift", "px":shift, "lineWidthPx":100});
        p["softWrapped"] = json!(false);
        let shifted = derive("# Anchor\n\nText.\n", &m::measurement(vec![page.clone()]));
        // The wire keeps the measured column. Its resulting DrawingML must
        // equal one measured anchor inset in the existing column derivation.
        let p = &mut page["slots"][1]["fragments"][0]["content"]["paragraphs"][0];
        p.as_object_mut().unwrap().remove("displacement");
        if align == "center" && shift > 0.0 {
            p["marginLeftPx"] = json!(30.0 + 2.0 * shift);
        } else {
            p["marginRightPx"] = json!(
                20.0 - if align == "center" {
                    2.0 * shift
                } else {
                    shift
                }
            );
        }
        let expected = derive("# Anchor\n\nText.\n", &m::measurement(vec![page]));
        assert_eq!(
            package(&shifted).0,
            package(&expected).0,
            "{align}: {shift}"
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
            let derived = result.unwrap();
            let (bytes, _) = package(&derived);
            let slide = xml(&bytes, "ppt/slides/slide1.xml");
            assert_eq!(slide.matches("txBox=\"1\"").count(), 1);
            assert_eq!(derived.pages()[0].slots()[1].groups().len(), 2);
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
    use peitho_core::export::measured::capture::DiagnosticSeverity;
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

#[test]
fn pptx_picture_crop_and_inner_radius_emit_checked_drawingml_units() {
    let mut value = serde_json::to_value(m::mixed()).unwrap();
    value["pages"][0]["slots"][3]["fragments"][0]["content"]["crop"] =
        json!({"l":0.125,"t":0.0,"r":0.375,"b":0.0});
    value["pages"][0]["slots"][3]["fragments"][0]["content"]["cornerRadius"] = json!({"px":10.05});
    let measured = serde_json::from_value(value).unwrap();
    let derived = derive(m::MIXED, &measured);
    let (bytes, _) = package(&derived);
    let slide = xml(&bytes, "ppt/slides/slide1.xml");
    let doc = Document::parse(&slide).unwrap();
    let pictures: Vec<_> = doc
        .descendants()
        .filter(|n| n.has_tag_name("pic"))
        .collect();
    let native = pictures[1];
    let crop = native
        .descendants()
        .find(|n| n.has_tag_name("srcRect"))
        .unwrap();
    for (side, value) in [("l", "12500"), ("t", "0"), ("r", "37500"), ("b", "0")] {
        assert_eq!(crop.attribute(side), Some(value));
    }
    assert!(native
        .descendants()
        .any(|n| n.has_tag_name("prstGeom") && n.attribute("prst") == Some("roundRect")));
    assert!(native.descendants().any(|n| n.has_tag_name("gd")
        && n.attribute("name") == Some("adj")
        && n.attribute("fmla") == Some("val 20000")));
    assert!(pictures[2..]
        .iter()
        .all(|pic| !pic.descendants().any(|n| n.has_tag_name("srcRect"))));
}

#[test]
fn pptx_text_groups_own_only_text_fragments() {
    let derived = derive(m::MIXED, &m::mixed());
    for group in derived.pages()[0].slots()[1].groups() {
        if let layout::SlotGroup::Placeholder { fragments }
        | layout::SlotGroup::TextBox { fragments, .. }
        | layout::SlotGroup::EmptyText { fragments } = group
        {
            for fragment in fragments {
                let _: &[layout::ParagraphOverrides] = fragment.content().paragraphs();
            }
        }
    }
}

#[test]
fn pptx_picture_placement_distinguishes_free_geometry_from_inheritance() {
    let derived = derive(m::MIXED, &m::mixed());
    assert_eq!(
        derived.pages()[0].slots()[3].geometry(),
        layout::SlotGeometry::Content
    );
    let pictures: Vec<_> = derived.pages()[0].slots()[3]
        .content_fragments()
        .filter_map(|fragment| match fragment.content() {
            layout::ContentOverrides::Picture { picture, .. } => Some(picture),
            _ => None,
        })
        .collect();
    assert!(matches!(
        pictures[0],
        layout::PicturePlacement::Placeholder { .. }
    ));
    assert!(matches!(pictures[1], layout::PicturePlacement::Free { .. }));
}

#[test]
fn pptx_cell_text_that_leaves_the_cell_has_a_located_margin_error() {
    let mut measured = m::mixed();
    let peitho_core::export::measured::measure::MeasuredContent::Table { rows, .. } =
        &mut measured.pages[0].slots[1].fragments[1].content
    else {
        panic!("table")
    };
    rows[0].cells[0].paragraphs[0].margin_left_px = -10.0;
    let deck = m::render(m::MIXED);
    let plan = peitho_core::export::measured::test_support::capture_plan(
        validate_measurement(&deck, &measured).unwrap(),
        1.0,
    )
    .unwrap();
    let results = m::capture_results(&plan);
    let captured = plan.complete(results).unwrap();
    let error = test_support::derive(&captured).unwrap_err();
    assert!(
        matches!(error, layout::LayoutDerivationError::Conversion { location: MeasurementLocation::Fragment { ref fragment, .. }, .. } if fragment == "body:1")
    );
    assert!(error.to_string().contains("cell margin"), "{error}");
}

#[test]
fn pptx_two_image_slot_votes_only_its_first_captured_picture() {
    let source = "# Two\n\n![Captured](converted.webp)\n\n![Native](native.png)\n";
    let mut page = m::page("two", 0, vec![], vec![]);
    page["slots"][3] = m::slot(
        "image",
        vec![
            m::fragment("image:0", json!({"kind":"raster"})),
            m::fragment(
                "image:1",
                json!({"kind":"picture","src":m::image_src("native.png"),"opacity":1.0,"crop":null,"cornerRadius":{"px":0}}),
            ),
        ],
    );
    page["slots"][3]["frame"] = json!({"x":0,"y":0,"w":1200,"h":700});
    page["slots"][3]["fragments"][1]["rect"] = json!({"x":800,"y":400,"w":100,"h":80});
    let measured = m::measurement(vec![page]);
    let derived = derive(source, &measured);
    let placeholder = derived
        .design()
        .first_layout()
        .placeholders()
        .iter()
        .find(|p| p.name.as_str() == "image")
        .unwrap();
    assert_eq!(
        placeholder.frame,
        design::Rect {
            x: 152400,
            y: 304800,
            width: 5905500,
            height: 1143000
        }
    );
    let (bytes, _) = package(&derived);
    let slide = xml(&bytes, "ppt/slides/slide1.xml");
    let doc = Document::parse(&slide).unwrap();
    let pictures: Vec<_> = doc
        .descendants()
        .filter(|n| n.has_tag_name("pic"))
        .collect();
    assert_eq!(pictures.len(), 2);
    assert!(pictures[0].descendants().any(|n| n.has_tag_name("ph")));
    assert!(!pictures[0].descendants().any(|n| n.has_tag_name("xfrm")));
    assert!(!pictures[1].descendants().any(|n| n.has_tag_name("ph")));
    assert!(pictures[1]
        .descendants()
        .any(|n| n.has_tag_name("off") && n.attribute("x") == Some("7620000")));
}

#[test]
fn pptx_crop_that_rounds_away_the_source_is_a_located_conversion_error() {
    let mut measured = m::mixed();
    let peitho_core::export::measured::measure::MeasuredContent::Picture { crop, .. } =
        &mut measured.pages[0].slots[3].fragments[0].content
    else {
        panic!("picture")
    };
    *crop = Some(peitho_core::export::measured::measure::MeasuredSourceCrop {
        l: 0.499999,
        t: 0.0,
        r: 0.499999,
        b: 0.0,
    });
    let deck = m::render(m::MIXED);
    let plan = peitho_core::export::measured::test_support::capture_plan(
        validate_measurement(&deck, &measured).unwrap(),
        1.0,
    )
    .unwrap();
    let results = m::capture_results(&plan);
    let error = test_support::derive(&plan.complete(results).unwrap()).unwrap_err();
    assert!(
        matches!(error,layout::LayoutDerivationError::Conversion { location:MeasurementLocation::Fragment { ref fragment,.. },.. } if fragment == "image:0")
    );
    assert!(
        error
            .to_string()
            .contains("source crop must leave a positive image after conversion"),
        "{error}"
    );
}

#[test]
fn pptx_image_set_reads_only_derived_native_fragments_and_deduplicates_sources() {
    let source = m::MIXED.replace("same.png", "native.png");
    let mut measured = m::mixed();
    if let peitho_core::export::measured::measure::MeasuredContent::Picture { src, .. } =
        &mut measured.pages[0].slots[3].fragments[5].content
    {
        *src = m::image_src("native.png");
    }
    measured.pages[0].slots[3].fragments[1].content =
        peitho_core::export::measured::measure::MeasuredContent::Raster {
            reason: Some(peitho_core::export::measured::measure::RasterReason::Fragment(
                peitho_core::export::measured::measure::FragmentRasterReason::UnsupportedPicturePainting,
            )),
        };
    let derived = derive(&source, &measured);
    let mut reads = Vec::new();
    let images = test_support::load_images(&derived, |src| {
        reads.push(src.as_str().to_owned());
        Ok(if src.as_str().ends_with("native.gif") {
            b"GIF89a".to_vec()
        } else {
            m::capture_png(2, 2, true).bytes().to_vec()
        })
    })
    .unwrap();
    assert_eq!(
        reads,
        [m::image_src("native.png"), m::image_src("native.gif")]
    );
    support::assert_package_valid(&build(&images).unwrap().bytes).unwrap();
}

#[test]
fn pptx_image_set_attaches_the_native_fragment_to_read_and_magic_errors() {
    use peitho_core::export::measured::InvalidImageBytes;
    let derived = derive(m::MIXED, &m::mixed());
    let error = test_support::load_images(&derived, |_| {
        Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "missing fixture",
        ))
    })
    .unwrap_err();
    assert!(
        matches!(&error, InvalidImageBytes::Read { location: MeasurementLocation::Fragment { key, slot, fragment, line: Some(_), .. }, .. } if key == "mixed" && slot == "image" && fragment == "image:0")
    );
    assert!(error.to_string().contains("missing fixture"), "{error}");
    for (name, fragment) in [
        ("native.png", "image:0"),
        ("native.jpg", "image:1"),
        ("native.gif", "image:2"),
    ] {
        let error = test_support::load_images(&derived, |src| {
            if src.as_str().ends_with(name) {
                Ok(b"bad magic".to_vec())
            } else {
                m::read_image_bytes(src)
            }
        })
        .unwrap_err();
        assert!(
            matches!(&error, InvalidImageBytes::UnsupportedSignature { location: MeasurementLocation::Fragment { key, slot, fragment: id, line: Some(_), .. }, .. } if key == "mixed" && slot == "image" && id == fragment),
            "{error}"
        );
        let message = error.to_string();
        assert!(message.contains("convert the file"), "{message}");
        assert!(message.contains("real extension"), "{message}");
        assert!(message.contains("captured as an image"), "{message}");
    }
}

#[test]
fn pptx_native_image_bytes_determine_media_names_and_content_types() {
    let derived = derive(m::MIXED, &m::mixed());
    for (extension, content_type, bytes) in [
        (
            "png",
            "image/png",
            m::capture_png(2, 2, true).bytes().to_vec(),
        ),
        (
            "jpeg",
            "image/jpeg",
            include_bytes!("fixtures/youtube-thumbnail.jpg").to_vec(),
        ),
        ("gif", "image/gif", b"GIF87a\x01\x00\x01\x00".to_vec()),
        ("gif", "image/gif", b"GIF89a\x01\x00\x01\x00".to_vec()),
    ] {
        let images = test_support::load_images(&derived, |_| Ok(bytes.clone()))
            .expect("a native signature may differ from the source extension");
        let output = build(&images).unwrap();
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(&output.bytes)).unwrap();
        let names: Vec<_> = zip
            .file_names()
            .filter(|name| {
                name.starts_with("ppt/media/") && name.ends_with(&format!(".{extension}"))
            })
            .map(str::to_owned)
            .collect();
        let mut found = false;
        for name in names {
            let mut packaged = Vec::new();
            std::io::Read::read_to_end(&mut zip.by_name(&name).unwrap(), &mut packaged).unwrap();
            found |= packaged == bytes;
        }
        assert!(
            found,
            "detected {extension} part must retain the supplied bytes"
        );
        let types = xml(&output.bytes, "[Content_Types].xml");
        assert!(
            types.contains(&format!(
                "Extension=\"{extension}\" ContentType=\"{content_type}\""
            )),
            "{types}"
        );
    }
}

#[test]
fn pptx_picture_corner_over_range_remains_a_located_conversion_error() {
    let mut measured = m::mixed();
    let image = &mut measured.pages[0].slots[3].fragments[0];
    image.rect = Some(peitho_core::export::measured::measure::Rect {
        x: 0.0,
        y: 0.0,
        w: 9.0,
        h: 9.0,
    });
    let peitho_core::export::measured::measure::MeasuredContent::Picture { corner_radius, .. } =
        &mut image.content
    else {
        panic!("picture")
    };
    corner_radius.px = 4.6;
    let error = derive_result(m::MIXED, &measured).unwrap_err();
    assert!(
        matches!(&error, layout::LayoutDerivationError::Conversion { location: MeasurementLocation::Fragment { key, fragment, line: Some(_), .. }, .. } if key == "mixed" && fragment == "image:0"),
        "{error}"
    );
    assert!(error.to_string().contains("half the short side"), "{error}");
}

const HYPERLINK_COLOUR: &str = "<a:extLst><a:ext uri=\"{A12FA001-AC4F-418D-AE19-62706E023703}\"><ahyp:hlinkClr xmlns:ahyp=\"http://schemas.microsoft.com/office/drawing/2018/hyperlinkcolor\" val=\"tx\"/></a:ext></a:extLst>";

fn assert_hyperlink_colour(xml: &str) {
    let doc = Document::parse(xml).unwrap();
    let links: Vec<_> = doc
        .descendants()
        .filter(|n| n.has_tag_name("hlinkClick"))
        .collect();
    assert!(!links.is_empty());
    for link in links {
        assert!(xml[link.range()].contains(HYPERLINK_COLOUR));
    }
}

#[test]
fn pptx_raw_inline_html_href_is_encoded_at_the_relationship_boundary() {
    let mut content = m::text("Link");
    content["paragraphs"][0]["runs"][0]["href"] = json!("https://x/?a|b");
    let measured = m::measurement(vec![m::page(
        "links",
        0,
        vec![m::fragment("body:0", content)],
        vec![],
    )]);
    // Layout HTML bypasses Markdown's destination escaping. Its raw ancestor
    // anchor supplies the href measured on the body text.
    let deck = m::render_with_layout_sources(
        "# Links\n\nLink\n",
        "",
        &[(
            "measurement",
            r#"<section>
<h1><slot name="title" accepts="inline" arity="1"></slot></h1>
<a href="https://x/?a|b"><slot name="body" accepts="blocks" arity="0..*"></slot></a>
<slot name="code" accepts="code" arity="0..*"></slot>
<slot name="image" accepts="image" arity="0..*"></slot>
</section>"#,
        )],
    );
    let output = tempfile::tempdir().unwrap();
    assert!(peitho_core::render_export_measure_document(
        &deck.check_stylesheet_imports(output.path())
    )
    .unwrap()
    .contains("href=\"https://x/?a|b\""));
    let plan = peitho_core::export::measured::test_support::capture_plan(
        validate_measurement(&deck, &measured).unwrap(),
        1.0,
    )
    .unwrap();
    let results = m::capture_results(&plan);
    let captured = plan.complete(results).unwrap();
    let derived = test_support::derive(&captured).unwrap().0;
    let (bytes, _) = package(&derived);
    let relationships = xml(&bytes, "ppt/slides/_rels/slide1.xml.rels");
    let rels = Document::parse(&relationships).unwrap();
    assert!(rels
        .descendants()
        .any(|node| node.attribute("Target") == Some("https://x/?a%7Cb")));
    support::assert_package_valid(&bytes).unwrap();
}

#[test]
fn pptx_links_numbers_and_notes_are_wired() {
    const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    for steps in [false, true] {
        let derived = derive(
            &m::links_numbers_notes_source(steps),
            &m::links_numbers_notes(steps),
        );
        let (bytes, _) = package(&derived);
        if let Some(directory) = std::env::var_os("PPTX_ARTIFACT_DIR") {
            let name = if steps {
                "links-numbers-notes-steps.pptx"
            } else {
                "links-numbers-notes-final.pptx"
            };
            std::fs::write(std::path::PathBuf::from(directory).join(name), &bytes).unwrap();
        }
        let slide = xml(&bytes, "ppt/slides/slide1.xml");
        assert_hyperlink_colour(&slide);
        let relationships = xml(&bytes, "ppt/slides/_rels/slide1.xml.rels");
        let rels = Document::parse(&relationships).unwrap();
        let targets: Vec<_> = rels
            .descendants()
            .filter(|n| n.attribute("Type") == Some(&format!("{R}/hyperlink")))
            .map(|n| {
                assert_eq!(n.attribute("TargetMode"), Some("External"));
                n.attribute("Target").unwrap()
            })
            .collect();
        for (_, encoded) in m::URL_PROBES {
            assert_eq!(targets.iter().filter(|&&t| t == encoded).count(), 1);
        }
        for target in [
            "mailto:speaker@example.com",
            "https://example.com/cell",
            "tel:+1234",
            "https://example.com/code",
        ] {
            assert!(targets.contains(&target));
        }
        assert!(targets
            .iter()
            .all(|t| !["../deck", "#local", "custom:target"].contains(t)));
        let doc = Document::parse(&slide).unwrap();
        for text in ["Relative", "Fragment", "Unsupported"] {
            let plain = run(shape(&doc, "body"), text);
            assert!(!plain.descendants().any(|n| n.has_tag_name("hlinkClick")));
        }
        let links: Vec<_> = doc
            .descendants()
            .filter(|n| n.has_tag_name("hlinkClick"))
            .collect();
        assert_eq!(
            links[0].attribute((R, "id")),
            links[m::URL_PROBES.len() + 1].attribute((R, "id"))
        );
        for link in &links {
            assert!(!link.attribute((R, "id")).unwrap().is_empty());
        }
        let count = if steps { 4 } else { 3 };
        for physical in 1..=count {
            let slide = xml(&bytes, &format!("ppt/slides/slide{physical}.xml"));
            let doc = Document::parse(&slide).unwrap();
            if physical == count - 1 {
                assert!(!doc
                    .descendants()
                    .any(|n| n.has_tag_name("ph") && n.attribute("type") == Some("sldNum")));
                continue;
            }
            let number = shape(&doc, "Slide number");
            assert_eq!(number.descendants().any(|n| n.has_tag_name("fld")), !steps);
            let text: String = number
                .descendants()
                .filter(|n| n.has_tag_name("t"))
                .filter_map(|n| n.text())
                .collect();
            assert_eq!(text, if physical == count { "3 / 3" } else { "1 / 3" });
            for field in number.descendants().filter(|n| n.has_tag_name("fld")) {
                let id = field.attribute("id").unwrap();
                assert_eq!(id.len(), 38);
                assert!(id.starts_with('{') && id.ends_with('}'));
                for (i, c) in id[1..37].chars().enumerate() {
                    assert!(if [8, 13, 18, 23].contains(&i) {
                        c == '-'
                    } else {
                        c.is_ascii_digit() || ('A'..='F').contains(&c)
                    });
                }
                assert_eq!(field.attribute("type"), Some("slidenum"));
                assert_eq!(
                    field
                        .children()
                        .filter(Node::is_element)
                        .map(|n| n.tag_name().name())
                        .collect::<Vec<_>>(),
                    ["rPr", "pPr", "t"]
                );
            }
            if physical == 1 {
                assert!(!number.descendants().any(|n| n.has_tag_name("xfrm")));
                assert!(!number
                    .descendants()
                    .any(|n| n.has_tag_name("lnSpc") || n.attribute("sz").is_some()));
            } else if physical == count {
                assert!(number
                    .descendants()
                    .any(|n| n.attribute("x") == Some("10384631")));
                assert!(number
                    .descendants()
                    .any(|n| n.attribute("sz") == Some("1913")));
                assert!(number
                    .descendants()
                    .any(|n| n.attribute("algn") == Some("ctr")));
            }
            assert!(!slide.contains("xml:space") && !slide.contains("mc:Ignorable"));
        }
        for note in 1..count {
            let notes = xml(&bytes, &format!("ppt/notesSlides/notesSlide{note}.xml"));
            let doc = Document::parse(&notes).unwrap();
            let body = shape(&doc, "Notes body");
            let p: Vec<_> = body.descendants().filter(|n| n.has_tag_name("p")).collect();
            if note < count - 1 {
                assert_eq!(p.len(), 3);
                assert_eq!(
                    p[0].descendants()
                        .find(|n| n.has_tag_name("t"))
                        .unwrap()
                        .text(),
                    Some("First <&> note")
                );
                assert!(!p[1].children().any(|n| n.is_element()));
                assert_eq!(
                    p[2].descendants()
                        .find(|n| n.has_tag_name("t"))
                        .unwrap()
                        .text(),
                    Some("Second note")
                );
            } else {
                assert!(notes.contains("Hidden notes"));
            }
            assert!(body.descendants().any(|n| n.has_tag_name("ph")
                && n.attribute("type") == Some("body")
                && n.attribute("idx") == Some("1")));
            let rels = xml(
                &bytes,
                &format!("ppt/notesSlides/_rels/notesSlide{note}.xml.rels"),
            );
            assert!(rels.contains("../notesMasters/notesMaster1.xml"));
            assert!(rels.contains(&format!("../slides/slide{note}.xml")));
        }
        let mut zip = zip::ZipArchive::new(Cursor::new(&bytes)).unwrap();
        assert!(zip
            .by_name(&format!("ppt/notesSlides/notesSlide{count}.xml"))
            .is_err());
        let output = build(&m::image_bytes(&derived)).unwrap();
        assert_eq!(bytes, output.bytes);
    }
}

#[test]
fn pptx_hyperlink_colour_assertion_detects_lax_extension_mutations() {
    let derived = derive(
        &m::links_numbers_notes_source(false),
        &m::links_numbers_notes(false),
    );
    let (bytes, _) = package(&derived);
    let slide = xml(&bytes, "ppt/slides/slide1.xml");
    assert_hyperlink_colour(&slide);
    for (from, to) in [
        ("2018/hyperlinkcolor", "2018/wrong"),
        ("ahyp:hlinkClr", "ahyp:wrong"),
        ("val=\"tx\"", "val=\"wrong\""),
        (
            "A12FA001-AC4F-418D-AE19-62706E023703",
            "A12FA001-AC4F-418D-AE19-62706E023704",
        ),
    ] {
        let changed = slide.replace(from, to);
        let mutated = replace_part(&bytes, "ppt/slides/slide1.xml", &changed);
        support::assert_package_valid(&mutated).unwrap();
        assert!(std::panic::catch_unwind(|| assert_hyperlink_colour(&changed)).is_err());
    }
}

#[test]
fn pptx_hyperlinks_require_nonempty_resolving_ids() {
    let derived = derive(
        &m::links_numbers_notes_source(false),
        &m::links_numbers_notes(false),
    );
    let (bytes, _) = package(&derived);
    let slide = xml(&bytes, "ppt/slides/slide1.xml");
    let doc = Document::parse(&slide).unwrap();
    let link = doc
        .descendants()
        .find(|n| n.has_tag_name("hlinkClick"))
        .unwrap();
    let attr = link.attributes().find(|a| a.name() == "id").unwrap();
    for replacement in ["", "r:id=\"\"", "r:id=\"missing\""] {
        let range = attr.range();
        let changed = format!(
            "{}{}{}",
            &slide[..range.start],
            replacement,
            &slide[range.end..]
        );
        let invalid = replace_part(&bytes, "ppt/slides/slide1.xml", &changed);
        assert!(support::assert_package_structure(&invalid).is_err());
        if replacement.is_empty() {
            support::assert_package_xsd(&invalid).unwrap();
        }
    }
}

#[test]
fn pptx_steps_without_copies_keep_number_fields_and_absent_measurements_stay_absent() {
    let source = "---\npublic_reveal: steps\npage_numbers: current\n---\n# One\n\n---\n\n# Two\n";
    let mut one = m::page("one", 0, vec![], vec![]);
    one["pageNumber"] = json!({"rect":m::rect(),"text":{"prefix":"","number":"1","suffix":""},"style":m::style(),"align":"right","softWrapped":false,"linePitchPx":23.25});
    let measured = m::measurement(vec![one, m::page("two", 0, vec![], vec![])]);
    let deck = m::render(source);
    let plan = peitho_core::export::measured::test_support::capture_plan(
        validate_measurement(&deck, &measured).unwrap(),
        1.0,
    )
    .unwrap();
    let mut captures = m::capture_results(&plan);
    for background in captures.backgrounds.values_mut() {
        background.diagnostics.clear();
    }
    assert!(plan
        .complete(captures)
        .unwrap()
        .diagnostics()
        .iter()
        .any(|d| matches!(d.kind, DiagnosticKind::MissingPageNumber { .. })));
    let derived = derive(source, &measured);
    let (bytes, _) = package(&derived);
    assert!(xml(&bytes, "ppt/slides/slide1.xml").contains("type=\"slidenum\""));
    assert!(!xml(&bytes, "ppt/slides/slide2.xml").contains("type=\"sldNum\""));
}

#[test]
fn pptx_notes_are_bound_to_their_own_derivation_and_logical_slide() {
    for notes in ["First derivation", "Second derivation"] {
        let source =
            format!("# Same\n\n<!-- {notes} -->\n\n---\n\n# Other\n\n<!-- Other notes -->\n");
        let measured = m::measurement(vec![
            m::page("same", 0, vec![], vec![]),
            m::page("other", 0, vec![], vec![]),
        ]);
        let derived = derive(&source, &measured);
        let (bytes, _) = package(&derived);
        assert!(xml(&bytes, "ppt/notesSlides/notesSlide1.xml").contains(notes));
        assert!(xml(&bytes, "ppt/notesSlides/notesSlide2.xml").contains("Other notes"));
    }
}

#[test]
fn pptx_character_removals_cover_body_code_cells_and_notes_once_per_logical_fragment_across_step_copies(
) {
    let source = "---\npublic_reveal: steps\n---\n# Characters\n\nBody.\n\n| Head |\n| ---- |\n| Cell |\n\n```\nCode\n```\n\n::: {reveal}\n\nLater.\n\n:::\n\n<!-- Note\u{b}\u{c}\u{fffe}\u{ffff} <&> -->\n";
    let bad = "bad\u{b}\u{c}\u{fffe}\u{ffff} <&>\t";
    let mut measured = m::links_numbers_notes(true);
    measured.pages.truncate(2);
    for page in &mut measured.pages {
        page.key = "characters".into();
        page.page_number = None;
        page.slots[1].fragments.retain(|f| f.id != "body:2");
        for fragment in &mut page.slots[1].fragments {
            if fragment.id == "body:3" {
                fragment.id = "body:2".into();
            }
        }
        for slot in &mut page.slots {
            for fragment in &mut slot.fragments {
                use peitho_core::export::measured::measure::MeasuredContent;
                match &mut fragment.content {
                    MeasuredContent::Text { paragraphs, .. } => {
                        for p in paragraphs {
                            for r in &mut p.runs {
                                r.text = bad.into();
                                r.href = None;
                            }
                        }
                    }
                    MeasuredContent::Table { rows, .. } => {
                        for row in rows {
                            for cell in &mut row.cells {
                                for p in &mut cell.paragraphs {
                                    for r in &mut p.runs {
                                        r.text = bad.into();
                                        r.href = None;
                                    }
                                }
                            }
                        }
                    }
                    other => panic!("unexpected {other:?}"),
                }
            }
        }
    }
    let derived = derive(source, &measured);
    let (bytes, diagnostics) = package(&derived);
    let removals: Vec<_> = diagnostics
        .iter()
        .filter(|d| matches!(d.kind, DiagnosticKind::ForbiddenXmlCharacters { .. }))
        .collect();
    assert_eq!(removals.len(), 6, "{removals:?}");
    for d in &removals {
        assert_eq!(
            d.kind,
            DiagnosticKind::ForbiddenXmlCharacters {
                characters: vec!['\u{b}', '\u{c}', '\u{fffe}', '\u{ffff}']
            }
        );
        assert!(
            matches!(&d.location,MeasurementLocation::Fragment{key,..}|MeasurementLocation::NotesBody{key,..} if key=="characters")
        );
    }
    assert!(removals
        .iter()
        .any(|d| d.location.to_string() == "slide 'characters' step 0, speaker notes"));
    let notes = xml(&bytes, "ppt/notesSlides/notesSlide1.xml");
    assert!(notes.contains("Note &lt;&amp;&gt;"));
    assert_eq!(notes, xml(&bytes, "ppt/notesSlides/notesSlide2.xml"));
}

#[test]
fn pptx_page_numbers_use_logical_literals_throughout_files_with_step_copies() {
    let derived = derive(
        &m::links_numbers_notes_source(true),
        &m::links_numbers_notes(true),
    );
    let (bytes, _) = package(&derived);
    for (physical, expected) in [(1, "1 / 3"), (2, "1 / 3"), (4, "3 / 3")] {
        let slide = xml(&bytes, &format!("ppt/slides/slide{physical}.xml"));
        let doc = Document::parse(&slide).unwrap();
        let number = shape(&doc, "Slide number");
        assert!(!number.descendants().any(|n| n.has_tag_name("fld")));
        assert_eq!(
            number
                .descendants()
                .filter(|n| n.has_tag_name("t"))
                .filter_map(|n| n.text())
                .collect::<String>(),
            expected
        );
    }
}

#[test]
fn pptx_page_number_modes_preserve_the_same_prefix_logical_number_and_suffix() {
    for steps in [false, true] {
        let mut measured = m::links_numbers_notes(steps);
        for page in &mut measured.pages {
            if let Some(number) = &mut page.page_number {
                number.text.prefix = "Day 1 · ".into();
                number.text.suffix = " / 3 (1)".into();
            }
        }
        let derived = derive(&m::links_numbers_notes_source(steps), &measured);
        let (bytes, _) = package(&derived);
        for (index, page) in measured.pages.iter().enumerate() {
            let Some(expected) = &page.page_number else {
                continue;
            };
            let slide = xml(&bytes, &format!("ppt/slides/slide{}.xml", index + 1));
            let doc = Document::parse(&slide).unwrap();
            let number = shape(&doc, "Slide number");
            assert_eq!(
                number
                    .descendants()
                    .filter(|n| n.has_tag_name("t"))
                    .filter_map(|n| n.text())
                    .collect::<String>(),
                format!("Day 1 · {} / 3 (1)", expected.text.number)
            );
            assert_eq!(number.descendants().any(|n| n.has_tag_name("fld")), !steps);
        }
    }
}

#[test]
fn pptx_page_number_wrap_is_emitted_on_slide_and_layout() {
    let source = "---\npage_numbers: current\n---\n# One\n";
    for (soft_wrapped, expected) in [(false, "none"), (true, "square")] {
        let mut page = m::page("one", 0, vec![], vec![]);
        page["pageNumber"] = json!({"rect":m::rect(),"text":{"prefix":"","number":"1","suffix":""},
            "style":m::style(),"align":"right","linePitchPx":23.25,"softWrapped":soft_wrapped});
        let measured = m::measurement(vec![page]);
        let (bytes, _) = package(&derive(source, &measured));
        for part in ["ppt/slides/slide1.xml", "ppt/slideLayouts/slideLayout1.xml"] {
            let xml = xml(&bytes, part);
            let document = Document::parse(&xml).unwrap();
            let number = shape(&document, "Slide number");
            let body = number
                .descendants()
                .find(|node| node.has_tag_name("bodyPr"))
                .unwrap();
            assert_eq!(
                body.attribute("wrap"),
                Some(expected),
                "{part}, softWrapped={soft_wrapped}"
            );
            for other in document
                .descendants()
                .filter(|node| node.has_tag_name("bodyPr") && *node != body)
            {
                assert_eq!(other.attribute("wrap"), Some("square"), "{part}");
            }
        }
    }
}

#[test]
fn pptx_page_number_fields_preserve_the_measured_prefix_and_total_suffix() {
    let source = "---\npage_numbers: current_of_total\n---\n# One\n";
    let mut p = m::page("one", 0, vec![], vec![]);
    p["pageNumber"] = json!({"rect":m::rect(),"text":{"prefix":"Day 1 · ","number":"1","suffix":" / 1"},"style":m::style(),"align":"right","softWrapped":false,"linePitchPx":23.25});
    let measured = m::measurement(vec![p]);
    let derived = derive(source, &measured);
    let (bytes, _) = package(&derived);
    let slide = xml(&bytes, "ppt/slides/slide1.xml");
    let doc = Document::parse(&slide).unwrap();
    let number = shape(&doc, "Slide number");
    let field = number
        .descendants()
        .find(|n| n.has_tag_name("fld"))
        .unwrap();
    assert_eq!(
        field
            .descendants()
            .find(|n| n.has_tag_name("t"))
            .unwrap()
            .text(),
        Some("1")
    );
    assert_eq!(
        number
            .descendants()
            .filter(|n| n.has_tag_name("t"))
            .filter_map(|n| n.text())
            .collect::<Vec<_>>(),
        ["Day 1 · ", "1", " / 1"]
    );
}

#[test]
fn pptx_page_number_measurement_number_must_equal_its_logical_number() {
    let deck = m::render("---\npage_numbers: current\n---\n# One\n");
    for number in ["", "2", "11", "01", "1 / 3"] {
        let mut p = m::page("one", 0, vec![], vec![]);
        p["pageNumber"] = json!({"rect":m::rect(),"text":{"prefix":"Day 1 · ","number":number,"suffix":" / 1"},"style":m::style(),"align":"right","softWrapped":false,"linePitchPx":23.25});
        let measured = m::measurement(vec![p]);
        let error = validate_measurement(&deck, &measured).unwrap_err();
        assert!(matches!(
            error.location,
            MeasurementLocation::PageNumber { .. }
        ));
        assert!(error.message.contains("logical page number"), "{error}");
    }
}

#[test]
fn pptx_styled_runs_of_one_link_share_one_relationship() {
    const HREF: &str = "https://example.com/styled";
    const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    let mut bold = m::run("a");
    bold["href"] = json!(HREF);
    bold["style"]["bold"] = json!(true);
    let mut normal = m::run(" b");
    normal["href"] = json!(HREF);
    let mut paragraph = m::paragraph("");
    paragraph["runs"] = json!([bold, normal]);
    let measured = m::measurement(vec![m::page(
        "links",
        0,
        vec![m::fragment(
            "body:0",
            json!({"kind":"text","paragraphs":[paragraph]}),
        )],
        vec![],
    )]);
    let derived = derive(
        "# Links\n\n[**a** b](https://example.com/styled)\n",
        &measured,
    );
    let (bytes, _) = package(&derived);
    let slide = xml(&bytes, "ppt/slides/slide1.xml");
    let doc = Document::parse(&slide).unwrap();
    let links: Vec<_> = shape(&doc, "body")
        .descendants()
        .filter(|node| node.has_tag_name("hlinkClick"))
        .collect();
    assert_eq!(links.len(), 2);
    let id = links[0].attribute((R, "id")).unwrap();
    assert_eq!(links[1].attribute((R, "id")), Some(id));
    assert_eq!(
        run(shape(&doc, "body"), "a")
            .descendants()
            .find(|node| node.has_tag_name("rPr"))
            .unwrap()
            .attribute("b"),
        Some("1")
    );
    assert_eq!(
        run(shape(&doc, "body"), " b")
            .descendants()
            .find(|node| node.has_tag_name("rPr"))
            .unwrap()
            .attribute("b")
            .unwrap_or("0"),
        "0"
    );
    let relationships = xml(&bytes, "ppt/slides/_rels/slide1.xml.rels");
    let doc = Document::parse(&relationships).unwrap();
    let relationships: Vec<_> = doc
        .descendants()
        .filter(|node| node.attribute("Type") == Some(&format!("{R}/hyperlink")))
        .collect();
    assert_eq!(relationships.len(), 1);
    assert_eq!(relationships[0].attribute("Id"), Some(id));
    assert_eq!(relationships[0].attribute("Target"), Some(HREF));
    assert_eq!(relationships[0].attribute("TargetMode"), Some("External"));
}

#[test]
fn pptx_plain_links_are_reported_once_per_logical_fragment() {
    let deck = m::render(&m::links_numbers_notes_source(true));
    let measured = m::links_numbers_notes(true);
    let plan = peitho_core::export::measured::test_support::capture_plan(
        validate_measurement(&deck, &measured).unwrap(),
        1.0,
    )
    .unwrap();
    let results = m::capture_results(&plan);
    let captured = plan.complete(results).unwrap();
    let links: Vec<_> = captured
        .diagnostics()
        .iter()
        .filter(|d| matches!(d.kind, DiagnosticKind::PlainTextLink { .. }))
        .collect();
    assert_eq!(links.len(), 3, "{links:?}");
    for link in links {
        assert!(
            matches!(&link.location,MeasurementLocation::Fragment{key,step:0,slot,fragment,..} if key=="links" && slot=="body" && fragment=="body:0")
        );
        assert_eq!(
            link.severity(),
            peitho_core::export::measured::capture::DiagnosticSeverity::Note
        );
    }
}

#[test]
fn pptx_alt_text_uses_the_shared_character_removal_sink() {
    let source = m::MIXED.replace("![PNG]", "![Alt\u{b}\u{c}\u{fffe}\u{ffff} <&>]");
    let derived = derive(&source, &m::mixed());
    let (bytes, diagnostics) = package(&derived);
    let note = diagnostics.iter().find(|d|matches!(&d.location,MeasurementLocation::Fragment{slot,fragment,..} if slot=="image" && fragment=="image:0")).unwrap();
    assert_eq!(
        note.kind,
        DiagnosticKind::ForbiddenXmlCharacters {
            characters: vec!['\u{b}', '\u{c}', '\u{fffe}', '\u{ffff}']
        }
    );
    assert!(xml(&bytes, "ppt/slides/slide1.xml").contains("descr=\"Alt &lt;&amp;&gt;\""));
}

#[test]
fn pptx_exports_without_links_numbers_or_notes_keep_existing_fixture_bytes() {
    use sha2::{Digest, Sha256};
    // Captured from the pre-Task-15 implementation in an isolated HEAD archive.
    for (source, measured, expected) in [
        (
            m::BASELINE,
            m::baseline(),
            "fd03e014dae98a0f9cfbee80cbf267c2a7cb0279747bf84ce9a845f841b056c6",
        ),
        (
            m::MIXED,
            m::mixed(),
            "ecd4619e4bda8dd6ba6c49278ace83e6047963d7ffcbcdfa9bbd0bcb7840271d",
        ),
    ] {
        let derived = derive(source, &measured);
        let (bytes, _) = package(&derived);
        let hash: String = Sha256::digest(&bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        assert_eq!(hash, expected);
    }
}

#[test]
fn pptx_page_number_inheritance_compares_once_converted_geometry_and_style() {
    let source = "---\npage_numbers: current\n---\n# One\n\n---\n\n# Two\n";
    let mut pages = Vec::new();
    for (index, key) in ["one", "two"].into_iter().enumerate() {
        let mut p = m::page(key, 0, vec![], vec![]);
        p["pageNumber"] = json!({"rect":m::rect(),"text":{"prefix":"","number":(index+1).to_string(),"suffix":""},"style":m::style(),"align":"right","softWrapped":false,"linePitchPx":23.25});
        if index == 1 {
            p["pageNumber"]["rect"]["x"] = json!(20.500001);
            p["pageNumber"]["rect"]["y"] = json!(40.250001);
            p["pageNumber"]["rect"]["w"] = json!(600.000001);
            p["pageNumber"]["style"]["sizePx"] = json!(24.500001);
        }
        pages.push(p);
    }
    let derived = derive(source, &m::measurement(pages));
    let (bytes, _) = package(&derived);
    for physical in 1..=2 {
        let slide = xml(&bytes, &format!("ppt/slides/slide{physical}.xml"));
        let doc = Document::parse(&slide).unwrap();
        let number = shape(&doc, "Slide number");
        assert!(!number.descendants().any(|n| n.has_tag_name("xfrm")));
        let properties = number
            .descendants()
            .find(|n| n.has_tag_name("rPr"))
            .unwrap();
        assert_eq!(properties.attributes().len(), 0);
        assert!(!properties.children().any(|n| n.is_element()));
        assert!(!number.descendants().any(|n| n.has_tag_name("lnSpc")));
    }
}

#[test]
fn pptx_step_copies_without_numbers_still_force_literals_on_other_slides() {
    let source = m::links_numbers_notes_source(true).replacen(
        "# Links",
        "<!-- {\"page_number\":false} -->\n# Links",
        1,
    );
    let mut measured = m::links_numbers_notes(true);
    for page in &mut measured.pages[..2] {
        page.page_number = None;
    }
    let derived = derive(&source, &measured);
    let (bytes, _) = package(&derived);
    let slide = xml(&bytes, "ppt/slides/slide4.xml");
    let doc = Document::parse(&slide).unwrap();
    let number = shape(&doc, "Slide number");
    assert!(!number.descendants().any(|n| n.has_tag_name("fld")));
    assert_eq!(
        number
            .descendants()
            .filter(|n| n.has_tag_name("t"))
            .filter_map(|n| n.text())
            .collect::<String>(),
        "3 / 3"
    );
}
