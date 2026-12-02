#![allow(clippy::result_large_err)]

use peitho_core::{
    code_images::{EmbedRenderParams, EmbedRenderer, OEmbedFetcher, SvgRunner},
    domain::CodeImageCommand,
    highlight::Highlighter,
    pptx::measure::{validate_measurement, InvalidMeasurement, MeasuredContent, PptxMeasurement},
    Audience, Deck, EditAnnotations, LayoutAssets, Rendered, ResolvedImageAsset, ResolvedImagePath,
    ThemeCss,
};
use serde_json::{json, Value};

struct NoExternal;

impl SvgRunner for NoExternal {
    fn run(&self, _: &CodeImageCommand, _: &str) -> peitho_core::Result<Vec<u8>> {
        panic!("fixture must not run an external renderer")
    }
}

impl EmbedRenderer for NoExternal {
    fn render(&self, _: &str, _: EmbedRenderParams) -> peitho_core::Result<Vec<u8>> {
        panic!("fixture must not take screenshots")
    }
}

impl OEmbedFetcher for NoExternal {
    fn fetch(&self, _: &str) -> peitho_core::Result<String> {
        panic!("fixture must not fetch oEmbed")
    }
    fn fetch_discovery_page(&self, _: &str) -> peitho_core::Result<Vec<u8>> {
        panic!("fixture must not fetch discovery pages")
    }
    fn fetch_discovered_oembed(&self, _: &str) -> peitho_core::Result<Vec<u8>> {
        panic!("fixture must not fetch discovered oEmbed")
    }
    fn fetch_thumbnail(&self, _: &str) -> peitho_core::Result<Vec<u8>> {
        panic!("fixture must not fetch thumbnails")
    }
}

// All fixtures use the actual public parse/transform/map/check/resolve/render
// pipeline. Neither the JSON oracle nor its helpers inspect retained IR.
fn render(source: &str) -> Deck<Rendered> {
    let highlighter = Highlighter::defaults();
    let temp = tempfile::tempdir().unwrap();
    let parsed = peitho_core::parse_deck_and_transform(
        source,
        peitho_core::parse_frontmatter(source).unwrap(),
        &highlighter,
        Audience::Public,
        &NoExternal,
        &NoExternal,
        &NoExternal,
        &temp.path().join("code"),
        &temp.path().join("embeds"),
    )
    .unwrap();
    let layout = peitho_core::parse_layout(
        "measurement",
        r#"<section class="slide">
<h1><slot name="title" accepts="inline" arity="1"></slot></h1>
<slot name="body" accepts="blocks" arity="0..*"></slot>
<slot name="code" accepts="code" arity="0..*"></slot>
<slot name="image" accepts="image" arity="0..*"></slot>
</section>"#,
    )
    .unwrap();
    let checked =
        peitho_core::check_deck(peitho_core::map_by_convention(parsed, &layout).unwrap()).unwrap();
    let (resolved, _) = peitho_core::resolve_image_paths(checked, |request| {
        let basename = std::path::Path::new(request.raw.as_str())
            .file_name()
            .unwrap()
            .to_str()
            .unwrap();
        let source_abs = temp.path().join(basename);
        if basename.ends_with(".svg") {
            std::fs::write(
                &source_abs,
                br#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"></svg>"#,
            )
            .unwrap();
        }
        Ok(ResolvedImageAsset {
            source_abs,
            dist_rel: ResolvedImagePath::from_hashed_asset("0123456789abcdef", basename).unwrap(),
        })
    })
    .unwrap();
    peitho_core::render_deck(
        resolved,
        &highlighter,
        ThemeCss::new(String::new()),
        EditAnnotations::Off,
        &LayoutAssets::default(),
    )
    .unwrap()
}

fn rect() -> Value {
    json!({"x": 20.5, "y": 40.25, "w": 600.0, "h": 100.0})
}

fn run(text: &str) -> Value {
    json!({
        "text": text, "fontFamily": "Inter, sans-serif", "sizePx": 24.5,
        "color": "#112233", "bold": false, "italic": false,
        "underline": false, "strike": false, "letterSpacingPx": 0.0,
        "baselineShift": "none", "highlight": null, "href": null, "breakBefore": 0,
    })
}

fn paragraph(text: &str) -> Value {
    json!({"align": "left", "level": 0, "list": null,
        "spaceBeforePx": 0.0, "linePitchPx": 30.31, "runs": [run(text)]})
}

fn item(text: &str, level: usize, ordered: bool, start: Option<u64>) -> Value {
    let mut result = paragraph(text);
    result["level"] = json!(level);
    result["list"] = json!({"ordered": ordered, "start": start, "continuation": false});
    result
}

fn text(text: &str) -> Value {
    json!({"kind": "text", "paragraphs": [paragraph(text)]})
}

fn fragment(id: &str, content: Value) -> Value {
    json!({"id": id, "rect": rect(), "content": content, "decorations": [],
        "box": {"fill": null, "border": null, "radiusPx": 0.0, "ownership": "shape"}})
}

fn slot(name: &str, fragments: Vec<Value>) -> Value {
    json!({"name": name, "frame": rect(), "fragments": fragments})
}

fn page(key: &str, step: usize, body: Vec<Value>, code: Vec<Value>) -> Value {
    json!({"key": key, "step": step, "pageNumber": null, "slots": [
        slot("title", vec![fragment("title:0", text(key))]),
        slot("body", body), slot("code", code), slot("image", vec![]),
    ]})
}

fn measurement(pages: Vec<Value>) -> PptxMeasurement {
    serde_json::from_value(json!({"canvas": {"w": 1280, "h": 720}, "pages": pages, "fonts": []}))
        .unwrap()
}

const BASELINE: &str =
    "# Intro\n\nBefore.\n\n```rust\nfn main() {}\n```\n\nAfter.\n\n---\n\n# Closing\n\nDone.\n";

fn baseline() -> PptxMeasurement {
    measurement(vec![
        page(
            "intro",
            0,
            vec![
                fragment("body:0", text("Before.")),
                fragment("body:1", text("After.")),
            ],
            vec![fragment("code:0", text("fn main() {}"))],
        ),
        page(
            "closing",
            0,
            vec![fragment("body:0", text("Done."))],
            vec![],
        ),
    ])
}

fn reject(
    deck: &Deck<Rendered>,
    m: &PptxMeasurement,
    key: &str,
    slot: &str,
    id: &str,
    line: usize,
    reason: &str,
) {
    let error: InvalidMeasurement = validate_measurement(deck, m).unwrap_err();
    assert_eq!(
        (&*error.key, &*error.slot, &*error.fragment, error.line),
        (key, slot, id, line),
        "{error}"
    );
    let rendered = error.to_string();
    for part in [key, slot, id, &format!("line {line}"), reason] {
        assert!(rendered.contains(part), "missing {part:?} in {rendered}");
    }
}

#[test]
fn pptx_totality_rejects_missing_extra_duplicate_and_wrong_kind() {
    let deck = render(BASELINE);
    let m = baseline();
    let validated = validate_measurement(&deck, &m).unwrap();
    assert!(std::ptr::eq(validated.deck(), &deck));
    assert!(std::ptr::eq(validated.measurement(), &m));

    let mut bad = m.clone();
    bad.pages[0].slots[2].fragments.clear();
    reject(&deck, &bad, "intro", "code", "code:0", 5, "missing");

    let mut bad = m.clone();
    bad.pages[0].slots.push(
        serde_json::from_value(slot("unknown", vec![fragment("unknown:0", text("extra"))]))
            .unwrap(),
    );
    reject(
        &deck,
        &bad,
        "intro",
        "unknown",
        "unknown:0",
        1,
        "unknown slot",
    );

    let mut bad = m.clone();
    bad.pages[0].slots[2].fragments[0].id = "code:99".into();
    reject(
        &deck,
        &bad,
        "intro",
        "code",
        "code:99",
        5,
        "unknown fragment",
    );

    let mut bad = m.clone();
    let duplicate = bad.pages[0].slots[2].fragments[0].clone();
    bad.pages[0].slots[2].fragments.push(duplicate);
    reject(
        &deck,
        &bad,
        "intro",
        "code",
        "code:0",
        5,
        "duplicate fragment",
    );

    let mut bad = m.clone();
    bad.pages.push(bad.pages[0].clone());
    reject(
        &deck,
        &bad,
        "intro",
        "title",
        "title:0",
        1,
        "duplicate page",
    );

    let mut bad = m.clone();
    bad.pages.swap(0, 1);
    reject(&deck, &bad, "intro", "title", "title:0", 1, "page order");

    let mut bad = m.clone();
    bad.pages[0].slots[1].fragments.swap(0, 1);
    reject(&deck, &bad, "intro", "body", "body:0", 3, "fragment order");

    let mut bad = m.clone();
    bad.pages[0].slots.swap(1, 2);
    reject(&deck, &bad, "intro", "body", "body:0", 3, "slot order");

    let mut bad = m.clone();
    bad.pages[0].slots[2].fragments[0].content = MeasuredContent::Raster {};
    reject(&deck, &bad, "intro", "code", "code:0", 5, "content kind");

    for value in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        for coordinate in 0..4 {
            let mut bad = m.clone();
            let rect = &mut bad.pages[0].slots[2].fragments[0].rect;
            match coordinate {
                0 => rect.x = value,
                1 => rect.y = value,
                2 => rect.w = value,
                3 => rect.h = value,
                _ => unreachable!(),
            }
            reject(&deck, &bad, "intro", "code", "code:0", 5, "finite");
        }
    }
    for dimension in 0..2 {
        let mut bad = m.clone();
        let rect = &mut bad.pages[0].slots[2].fragments[0].rect;
        if dimension == 0 {
            rect.w = -1.0;
        } else {
            rect.h = -1.0;
        }
        reject(&deck, &bad, "intro", "code", "code:0", 5, "size");
    }
    for value in [f64::NAN, f64::INFINITY, -1.0, 0.0, 1920.0] {
        let mut bad = m.clone();
        bad.canvas.w = value;
        reject(&deck, &bad, "intro", "title", "title:0", 1, "canvas");
    }

    let mut bad = m.clone();
    bad.pages.pop();
    reject(
        &deck,
        &bad,
        "closing",
        "title",
        "title:0",
        13,
        "missing page",
    );
    let mut bad = m.clone();
    bad.pages[1].key = "unknown".into();
    reject(
        &deck,
        &bad,
        "unknown",
        "title",
        "title:0",
        1,
        "unknown page",
    );
    let mut bad = m.clone();
    bad.pages[0].step = 1;
    reject(
        &deck,
        &bad,
        "intro",
        "title",
        "title:0",
        1,
        "unexpected step",
    );
    let mut bad = m.clone();
    bad.pages[0].slots.remove(2);
    reject(&deck, &bad, "intro", "code", "code:0", 5, "missing slot");
    let mut bad = m.clone();
    let duplicate = bad.pages[0].slots[1].clone();
    bad.pages[0].slots.push(duplicate);
    reject(&deck, &bad, "intro", "body", "body:0", 3, "duplicate slot");

    // Signed offsets are legal; invisible extents cannot stand in for content.
    let mut signed = m.clone();
    signed.pages[0].slots[2].fragments[0].rect.x = -10.0;
    assert!(validate_measurement(&deck, &signed).is_ok());
    let mut bad = m.clone();
    bad.pages[0].slots[2].fragments[0].rect.w = 0.0;
    reject(&deck, &bad, "intro", "code", "code:0", 5, "size");

    assert_list_and_footnote_visibility();
}

const STEPS: &str = r#"---
public_reveal: steps
resolution: 1920x1080
---
# Steps

Always[^a].

::: {reveal}

- First[^b].
  - Nested.
- Second[^c].

Later.

:::

[^a]: Always note.
[^b]: First note.
[^c]: Second note.
"#;

fn step_page(step: usize) -> Value {
    let mut body = vec![fragment("body:0", text("Always1."))];
    if step >= 1 {
        let mut items = vec![
            item("First2.", 0, false, None),
            item("Nested.", 1, false, None),
        ];
        if step >= 2 {
            items.push(item("Second3.", 0, false, None));
        }
        body.push(fragment(
            "body:1",
            json!({"kind": "text", "paragraphs": items}),
        ));
    }
    if step >= 3 {
        body.push(fragment("body:2", text("Later.")));
    }
    let mut notes = vec![item("Always note.", 0, true, Some(1))];
    if step >= 1 {
        notes.push(item("First note.", 0, true, None));
    }
    if step >= 2 {
        notes.push(item("Second note.", 0, true, None));
    }
    body.push(fragment(
        "body:3",
        json!({"kind": "text", "paragraphs": notes}),
    ));
    page("steps", step, body, vec![])
}

fn assert_list_and_footnote_visibility() {
    let deck = render(STEPS);
    let m = measurement((0..=3).map(step_page).collect());
    assert!(validate_measurement(&deck, &m).is_ok());

    // Future list and whole-fragment content must not appear early.
    let mut bad = m.clone();
    bad.pages[0].slots[1]
        .fragments
        .insert(1, m.pages[1].slots[1].fragments[1].clone());
    let error = validate_measurement(&deck, &bad).unwrap_err();
    assert_eq!(
        (&*error.key, &*error.slot, &*error.fragment, error.line),
        ("steps", "body", "body:1", 11)
    );
    let mut bad = m.clone();
    bad.pages[1].slots[1].fragments[1] = m.pages[2].slots[1].fragments[1].clone();
    assert!(validate_measurement(&deck, &bad)
        .unwrap_err()
        .message
        .contains("visible list items"));
    let mut bad = m.clone();
    bad.pages[0].slots[1].fragments[1] = m.pages[1].slots[1].fragments[2].clone();
    assert!(validate_measurement(&deck, &bad)
        .unwrap_err()
        .message
        .contains("visible footnotes"));

    // An all-revealed footnote wrapper is absent until its first reference.
    let delayed = STEPS
        .replace("Always[^a].", "Always.")
        .replace("[^a]: Always note.\n", "");
    let deck = render(&delayed);
    let mut delayed_pages: Vec<Value> = (0..=3).map(step_page).collect();
    for (step, page) in delayed_pages.iter_mut().enumerate() {
        let fragments = page["slots"][1]["fragments"].as_array_mut().unwrap();
        if step == 0 {
            fragments.pop();
        } else {
            let notes = fragments.last_mut().unwrap()["content"]["paragraphs"]
                .as_array_mut()
                .unwrap();
            notes.remove(0);
        }
    }
    assert!(validate_measurement(&deck, &measurement(delayed_pages)).is_ok());

    let final_deck = render(&STEPS.replace("public_reveal: steps", "public_reveal: final"));
    assert!(validate_measurement(&final_deck, &measurement(vec![step_page(3)])).is_ok());

    // Emphasis contributes page positions, but never hides the code fragment.
    let emphasis =
        "---\npublic_reveal: steps\n---\n# Emphasis\n\n```rust {1|2}\nfirst();\nsecond();\n```\n";
    let deck = render(emphasis);
    let pages = (0..=2)
        .map(|step| {
            page(
                "emphasis",
                step,
                vec![],
                vec![fragment("code:0", text("first();\nsecond();"))],
            )
        })
        .collect();
    assert!(validate_measurement(&deck, &measurement(pages)).is_ok());
    let deck = render(&emphasis.replace("public_reveal: steps", "public_reveal: final"));
    assert!(validate_measurement(
        &deck,
        &measurement(vec![page(
            "emphasis",
            2,
            vec![],
            vec![fragment("code:0", text("first();\nsecond();"))]
        )])
    )
    .is_ok());
}

#[test]
fn pptx_measurement_serde_is_closed_and_never_defaults_fields() {
    let value = serde_json::to_value(baseline()).unwrap();
    assert_eq!(
        serde_json::from_value::<PptxMeasurement>(value.clone()).unwrap(),
        baseline()
    );
    for path in [
        "/canvas",
        "/pages/0",
        "/pages/0/slots/0",
        "/pages/0/slots/0/frame",
        "/pages/0/slots/0/fragments/0",
        "/pages/0/slots/0/fragments/0/box",
        "/pages/0/slots/0/fragments/0/content",
        "/pages/0/slots/0/fragments/0/content/paragraphs/0",
        "/pages/0/slots/0/fragments/0/content/paragraphs/0/runs/0",
    ] {
        let mut bad = value.clone();
        bad.pointer_mut(path)
            .unwrap()
            .as_object_mut()
            .unwrap()
            .insert("unexpected".into(), json!(true));
        assert!(
            serde_json::from_value::<PptxMeasurement>(bad).is_err(),
            "unknown field at {path}"
        );
    }
    for (path, field) in [
        ("", "fonts"),
        ("/pages/0", "pageNumber"),
        ("/pages/0/slots/0/fragments/0/box", "fill"),
        ("/pages/0/slots/0/fragments/0/content/paragraphs/0", "list"),
        (
            "/pages/0/slots/0/fragments/0/content/paragraphs/0/runs/0",
            "href",
        ),
    ] {
        let mut bad = value.clone();
        bad.pointer_mut(path)
            .unwrap()
            .as_object_mut()
            .unwrap()
            .remove(field);
        assert!(
            serde_json::from_value::<PptxMeasurement>(bad).is_err(),
            "missing field {path}/{field}"
        );
    }

    // The raw contract retains values that later OOXML conversion must handle.
    // In particular, starts and nesting must not be clamped during measurement.
    for start in [0, 32768] {
        let mut value = value.clone();
        let paragraph =
            &mut value["pages"][0]["slots"][0]["fragments"][0]["content"]["paragraphs"][0];
        paragraph["level"] = json!(9);
        paragraph["list"] = json!({"ordered": true, "start": start, "continuation": false});
        paragraph["runs"][0]["breakBefore"] = json!(3);
        paragraph["runs"][0]["baselineShift"] = json!("super");
        let decoded: PptxMeasurement = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(serde_json::to_value(decoded).unwrap(), value);
    }
}

#[test]
fn pptx_totality_accepts_empty_code_and_blank_code_lines() {
    for body in ["", "\n"] {
        let source = format!("# Empty\n\n```\n{body}```\n");
        let deck = render(&source);
        let m = measurement(vec![page(
            "empty",
            0,
            vec![],
            vec![fragment("code:0", text(""))],
        )]);
        assert!(
            validate_measurement(&deck, &m).is_ok(),
            "blank code {body:?}"
        );
    }
}

const RICH: &str = r#"---
page_numbers: current_of_total
---
# Rich

Text with `code` and [link](https://example.com).

> Quote.

| Head | Other |
| ---- | ----- |
| Cell |       |

```math
x^2
```

```rust title="Example"
fn main() {}
```

![PNG](native.png)

![SVG](converted.svg)

![WebP](converted.webp)
"#;

fn rich() -> PptxMeasurement {
    let cell = |text: &str| {
        json!({"rect": rect(), "padding": {"l": 1.25, "t": 2.5, "r": 3.75, "b": 4.0},
        "fill": "#ffffff", "borders": [null, {"color": "#000000", "widthPx": 1.5}, null, null], "paragraphs": [paragraph(text)]})
    };
    let table = json!({"kind": "table", "columns": [300.25, 299.75], "rows": [
        {"heightPx": 36.5, "cells": [cell("Head"), cell("Other")]},
        {"heightPx": 40.75, "cells": [cell("Cell"), cell("")]},
    ]});
    let mut quote = fragment("body:1", text("Quote."));
    quote["decorations"] = json!([{"rect": rect(), "fill": "#335577", "border": null}]);
    let mut code = fragment("code:0", text("Example\nfn main() {}"));
    code["box"] = json!({"fill": "#eeeeee", "border": {"color": "#333333", "widthPx": 1.25}, "radiusPx": 4.5, "ownership": "background"});
    let mut p = page(
        "rich",
        0,
        vec![
            fragment("body:0", text("Text with code and link.")),
            quote,
            fragment("body:2", table),
            fragment("body:3", json!({"kind": "raster"})),
        ],
        vec![code],
    );
    p["slots"][3]["fragments"] = json!([
        fragment(
            "image:0",
            json!({"kind": "picture", "src": "assets/0123456789abcdef-native.png"})
        ),
        fragment(
            "image:1",
            json!({"kind": "picture", "src": "assets/0123456789abcdef-converted.svg"})
        ),
        fragment("image:2", json!({"kind": "raster"})),
    ]);
    p["pageNumber"] = json!({"rect": rect(), "text": "1 / 1", "style": run("1 / 1")});
    let mut m = measurement(vec![p]);
    m.fonts = serde_json::from_value(
        json!([{"cssFamily": "Inter, sans-serif", "latin": {"family": "Inter", "custom": true},
        "eastAsian": {"family": "Noto Sans CJK JP", "custom": false}}]),
    )
    .unwrap();
    m
}

#[test]
fn pptx_totality_validates_tables_picture_sources_and_nested_payloads() {
    let deck = render(RICH);
    let m = rich();
    assert!(validate_measurement(&deck, &m).is_ok());

    let mut bad = m.clone();
    bad.pages[0].slots[3].fragments[0].content = MeasuredContent::Raster {};
    assert!(validate_measurement(&deck, &bad)
        .unwrap_err()
        .message
        .contains("content kind"));
    let mut converted = m.clone();
    converted.pages[0].slots[3].fragments[1].content = MeasuredContent::Raster {};
    assert!(validate_measurement(&deck, &converted).is_ok());
    let mut bad = m.clone();
    bad.pages[0].slots[3].fragments[0].content = MeasuredContent::Picture {
        src: "assets/another.png".into(),
    };
    assert!(validate_measurement(&deck, &bad)
        .unwrap_err()
        .message
        .contains("resolved IR asset"));

    let value = serde_json::to_value(&m).unwrap();
    for (path, replacement, reason, slot, id) in [
        (
            "/pages/0/slots/0/frame/w",
            json!(-1),
            "size",
            "title",
            "title:0",
        ),
        (
            "/pages/0/slots/1/fragments/0/content/paragraphs",
            json!([]),
            "paragraphs",
            "body",
            "body:0",
        ),
        (
            "/pages/0/slots/1/fragments/0/content/paragraphs/0/runs",
            json!([]),
            "no content",
            "body",
            "body:0",
        ),
        (
            "/pages/0/slots/1/fragments/0/content/paragraphs/0/runs/0/sizePx",
            json!(0),
            "font size",
            "body",
            "body:0",
        ),
        (
            "/pages/0/slots/1/fragments/0/content/paragraphs/0/linePitchPx",
            json!(-1),
            "line pitch",
            "body",
            "body:0",
        ),
        (
            "/pages/0/slots/1/fragments/0/content/paragraphs/0/spaceBeforePx",
            json!(-1),
            "space before",
            "body",
            "body:0",
        ),
        (
            "/pages/0/slots/1/fragments/1/decorations/0/rect/h",
            json!(-1),
            "size",
            "body",
            "body:1",
        ),
        (
            "/pages/0/slots/1/fragments/2/content/columns/0",
            json!(-1),
            "column width",
            "body",
            "body:2",
        ),
        (
            "/pages/0/slots/1/fragments/2/content/rows/0/heightPx",
            json!(-1),
            "row height",
            "body",
            "body:2",
        ),
        (
            "/pages/0/slots/1/fragments/2/content/rows/0/cells/0/padding/l",
            json!(-1),
            "padding",
            "body",
            "body:2",
        ),
        (
            "/pages/0/slots/1/fragments/2/content/rows/0/cells/0/borders/1/widthPx",
            json!(-1),
            "border width",
            "body",
            "body:2",
        ),
        (
            "/pages/0/slots/1/fragments/2/content/rows/0/cells",
            json!([]),
            "cell count",
            "body",
            "body:2",
        ),
        (
            "/pages/0/slots/1/fragments/2/content/rows",
            json!([]),
            "table dimensions",
            "body",
            "body:2",
        ),
        (
            "/pages/0/slots/1/fragments/2/content/rows/0/cells/0/paragraphs",
            json!([]),
            "paragraphs",
            "body",
            "body:2",
        ),
        (
            "/pages/0/slots/2/fragments/0/box/radiusPx",
            json!(-1),
            "radius",
            "code",
            "code:0",
        ),
        (
            "/pages/0/pageNumber/rect/w",
            json!(-1),
            "size",
            "<pageNumber>",
            "<pageNumber>",
        ),
        (
            "/fonts/0/latin/family",
            json!(""),
            "resolved font",
            "title",
            "title:0",
        ),
    ] {
        let mut bad = value.clone();
        *bad.pointer_mut(path).unwrap() = replacement;
        let bad = serde_json::from_value(bad).unwrap();
        let error = validate_measurement(&deck, &bad).unwrap_err();
        assert_eq!(
            (&*error.key, &*error.slot, &*error.fragment),
            ("rich", slot, id),
            "{path}: {error}"
        );
        assert!(error.line > 0);
        assert!(error.message.contains(reason), "{path}: {error}");
    }

    let mut bad = m.clone();
    bad.fonts.push(m.fonts[0].clone());
    assert!(validate_measurement(&deck, &bad)
        .unwrap_err()
        .message
        .contains("duplicate font"));
    let mut bad = m.clone();
    if let MeasuredContent::Text { paragraphs } = &mut bad.pages[0].slots[1].fragments[0].content {
        paragraphs[0].runs[0].letter_spacing_px = f64::NAN;
    }
    assert!(validate_measurement(&deck, &bad)
        .unwrap_err()
        .message
        .contains("finite"));
}

#[test]
fn pptx_measurement_rejects_unknown_or_missing_fields_in_every_supporting_type() {
    fn objects(value: &Value, path: &str, paths: &mut Vec<String>) {
        match value {
            Value::Object(map) => {
                paths.push(path.into());
                for (key, value) in map {
                    objects(value, &format!("{path}/{key}"), paths);
                }
            }
            Value::Array(values) => {
                for (index, value) in values.iter().enumerate() {
                    objects(value, &format!("{path}/{index}"), paths);
                }
            }
            _ => {}
        }
    }
    for m in [rich(), measurement((0..=3).map(step_page).collect())] {
        let value = serde_json::to_value(m).unwrap();
        let mut paths = Vec::new();
        objects(&value, "", &mut paths);
        for path in paths {
            let mut bad = value.clone();
            bad.pointer_mut(&path)
                .unwrap()
                .as_object_mut()
                .unwrap()
                .insert("unexpected".into(), json!(true));
            assert!(
                serde_json::from_value::<PptxMeasurement>(bad).is_err(),
                "unknown field at {path}"
            );
            for key in value.pointer(&path).unwrap().as_object().unwrap().keys() {
                let mut bad = value.clone();
                bad.pointer_mut(&path)
                    .unwrap()
                    .as_object_mut()
                    .unwrap()
                    .remove(key);
                assert!(
                    serde_json::from_value::<PptxMeasurement>(bad).is_err(),
                    "missing field {path}/{key}"
                );
            }
        }
    }
}

#[test]
fn pptx_totality_uses_public_filtering_and_keeps_skipped_slides() {
    let source = format!("{BASELINE}\n---\n<!-- {{\"draft\":true}} -->\n# Draft\n\n---\n<!-- {{\"present_only\":true}} -->\n# Live\n\n---\n<!-- {{\"skip\":true}} -->\n# Skipped\n");
    let deck = render(&source);
    let mut m = baseline();
    m.pages
        .extend(measurement(vec![page("skipped", 0, vec![], vec![])]).pages);
    assert!(validate_measurement(&deck, &m).is_ok());
    for key in ["draft", "live"] {
        let mut bad = m.clone();
        bad.pages
            .extend(measurement(vec![page(key, 0, vec![], vec![])]).pages);
        assert!(validate_measurement(&deck, &bad)
            .unwrap_err()
            .message
            .contains("unknown page"));
    }
    m.pages.pop();
    assert!(validate_measurement(&deck, &m)
        .unwrap_err()
        .message
        .contains("missing page"));
}
