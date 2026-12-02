#![allow(clippy::result_large_err)]

use peitho_core::{
    code_images::{EmbedRenderParams, EmbedRenderer, OEmbedFetcher, SvgRunner},
    domain::CodeImageCommand,
    highlight::Highlighter,
    pptx::measure::{
        validate_measurement, InvalidMeasurement, MeasuredContent, MeasurementLocation,
        PptxMeasurement,
    },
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

fn color(r: u8, g: u8, b: u8, a: f64) -> Value {
    json!({"r":r,"g":g,"b":b,"a":a})
}

fn run(text: &str) -> Value {
    json!({
        "text": text, "fontFamily": "Inter, sans-serif", "sizePx": 24.5,
        "color": color(17,34,51,1.0), "bold": false, "italic": false,
        "underline": false, "strike": false, "letterSpacingPx": 0.0,
        "baselineShift": "none", "highlight": null, "href": null, "breakBefore": 0,
    })
}

fn style() -> Value {
    let mut style = run("");
    for field in ["text", "href", "breakBefore"] {
        style.as_object_mut().unwrap().remove(field);
    }
    style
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
    serde_json::from_value(json!({"canvas": {"w": 1280, "h": 720}, "pages": pages})).unwrap()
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

fn at_fragment(
    key: &str,
    step: usize,
    slot: &str,
    id: &str,
    line: Option<usize>,
) -> MeasurementLocation {
    MeasurementLocation::Fragment {
        key: key.into(),
        step,
        slot: slot.into(),
        fragment: id.into(),
        line,
    }
}

fn at_page(key: &str, step: usize) -> MeasurementLocation {
    MeasurementLocation::Page {
        key: key.into(),
        step,
    }
}

fn at_slot(key: &str, step: usize, slot: &str) -> MeasurementLocation {
    MeasurementLocation::Slot {
        key: key.into(),
        step,
        slot: slot.into(),
    }
}

fn reject(deck: &Deck<Rendered>, m: &PptxMeasurement, location: MeasurementLocation, reason: &str) {
    let error: InvalidMeasurement = validate_measurement(deck, m).unwrap_err();
    assert_eq!(error.location, location, "{error}");
    assert!(error.message.contains(reason), "{error}");
    assert_eq!(error.to_string(), format!("{location}: {}", error.message));
}

#[test]
fn pptx_totality_rejects_missing_extra_duplicate_and_wrong_kind() {
    let deck = render(BASELINE);
    let m = baseline();
    assert!(validate_measurement(&deck, &m).is_ok());

    let mut bad = m.clone();
    bad.pages[0].slots[2].fragments.clear();
    reject(
        &deck,
        &bad,
        at_fragment("intro", 0, "code", "code:0", Some(5)),
        "missing",
    );

    let mut bad = m.clone();
    bad.pages[0].slots.push(
        serde_json::from_value(slot("unknown", vec![fragment("unknown:0", text("extra"))]))
            .unwrap(),
    );
    reject(&deck, &bad, at_slot("intro", 0, "unknown"), "unknown slot");

    let mut bad = m.clone();
    bad.pages[0].slots[2].fragments[0].id = "code:99".into();
    reject(
        &deck,
        &bad,
        at_fragment("intro", 0, "code", "code:99", None),
        "unknown fragment",
    );

    let mut bad = m.clone();
    let duplicate = bad.pages[0].slots[2].fragments[0].clone();
    bad.pages[0].slots[2].fragments.push(duplicate);
    reject(
        &deck,
        &bad,
        at_fragment("intro", 0, "code", "code:0", Some(5)),
        "duplicate fragment",
    );

    let mut bad = m.clone();
    bad.pages.push(bad.pages[0].clone());
    reject(&deck, &bad, at_page("intro", 0), "duplicate page");

    let mut bad = m.clone();
    bad.pages.swap(0, 1);
    reject(&deck, &bad, at_page("intro", 0), "page order");

    let mut bad = m.clone();
    bad.pages[0].slots[1].fragments.swap(0, 1);
    reject(
        &deck,
        &bad,
        at_fragment("intro", 0, "body", "body:0", Some(3)),
        "fragment order",
    );

    let mut bad = m.clone();
    bad.pages[0].slots.swap(1, 2);
    reject(&deck, &bad, at_slot("intro", 0, "body"), "slot order");

    let mut bad = m.clone();
    bad.pages[0].slots[2].fragments[0].content = MeasuredContent::Raster {};
    reject(
        &deck,
        &bad,
        at_fragment("intro", 0, "code", "code:0", Some(5)),
        "content kind",
    );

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
            reject(
                &deck,
                &bad,
                at_fragment("intro", 0, "code", "code:0", Some(5)),
                "finite",
            );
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
        reject(
            &deck,
            &bad,
            at_fragment("intro", 0, "code", "code:0", Some(5)),
            "size",
        );
    }
    for value in [f64::NAN, f64::INFINITY, -1.0, 0.0, 1920.0] {
        let mut bad = m.clone();
        bad.canvas.w = value;
        reject(&deck, &bad, MeasurementLocation::Deck, "canvas");
    }
    let mut bad = m.clone();
    bad.pages.pop();
    reject(&deck, &bad, at_page("closing", 0), "missing page");
    let mut bad = m.clone();
    bad.pages[1].key = "unknown".into();
    reject(&deck, &bad, at_page("unknown", 0), "unknown page");
    let mut bad = m.clone();
    bad.pages[0].step = 1;
    reject(&deck, &bad, at_page("intro", 1), "unexpected step");
    let mut bad = m.clone();
    bad.pages[0].slots.remove(2);
    reject(&deck, &bad, at_slot("intro", 0, "code"), "missing slot");
    let mut bad = m.clone();
    let duplicate = bad.pages[0].slots[1].clone();
    bad.pages[0].slots.push(duplicate);
    reject(&deck, &bad, at_slot("intro", 0, "body"), "duplicate slot");

    let mut signed = m.clone();
    signed.pages[0].slots[2].fragments[0].rect.x = -10.0;
    assert!(validate_measurement(&deck, &signed).is_ok());
    let mut bad = m.clone();
    bad.pages[0].slots[2].fragments[0].rect.w = 0.0;
    reject(
        &deck,
        &bad,
        at_fragment("intro", 0, "code", "code:0", Some(5)),
        "size",
    );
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
        error.location,
        at_fragment("steps", 0, "body", "body:1", Some(11))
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
            notes[0]["list"]["start"] = json!(1);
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
        ("", "pages"),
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
        "fill": color(255,255,255,1.0), "borders": [null, {"color": color(0,0,0,1.0), "widthPx": 1.5}, null, null], "paragraphs": [paragraph(text)]})
    };
    let table = json!({"kind": "table", "columns": [300.25, 299.75], "rows": [
        {"heightPx": 36.5, "cells": [cell("Head"), cell("Other")]},
        {"heightPx": 40.75, "cells": [cell("Cell"), cell("")]},
    ]});
    let mut quote = fragment("body:1", text("Quote."));
    quote["decorations"] = json!([{"rect": rect(), "fill": color(51,85,119,1.0), "border": null}]);
    let mut code = fragment("code:0", text("Example\nfn main() {}"));
    code["box"] = json!({"fill": color(238,238,238,1.0), "border": {"color": color(51,51,51,1.0), "widthPx": 1.25}, "radiusPx": 4.5, "ownership": "background"});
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
        fragment("image:1", json!({"kind": "raster"})),
        fragment("image:2", json!({"kind": "raster"})),
    ]);
    p["pageNumber"] = json!({"rect": rect(), "text": "1 / 1", "style": style()});
    measurement(vec![p])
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
    for (index, extension) in [(1, "svg"), (2, "webp")] {
        let mut bad = m.clone();
        bad.pages[0].slots[3].fragments[index].content = MeasuredContent::Picture {
            src: format!("assets/0123456789abcdef-converted.{extension}"),
        };
        assert!(validate_measurement(&deck, &bad)
            .unwrap_err()
            .message
            .contains("content kind"));
    }
    let mut bad = m.clone();
    bad.pages[0].slots[3].fragments[0].content = MeasuredContent::Picture {
        src: "assets/another.png".into(),
    };
    assert!(validate_measurement(&deck, &bad)
        .unwrap_err()
        .message
        .contains("resolved IR asset"));

    let value = serde_json::to_value(&m).unwrap();
    let fragment = |slot, id, line| at_fragment("rich", 0, slot, id, Some(line));
    for (path, replacement, reason, location) in [
        (
            "/pages/0/slots/0/frame/w",
            json!(-1),
            "size",
            at_slot("rich", 0, "title"),
        ),
        (
            "/pages/0/slots/1/fragments/0/content/paragraphs",
            json!([]),
            "paragraphs",
            fragment("body", "body:0", 6),
        ),
        (
            "/pages/0/slots/1/fragments/0/content/paragraphs/0/runs",
            json!([]),
            "no content",
            fragment("body", "body:0", 6),
        ),
        (
            "/pages/0/slots/1/fragments/0/content/paragraphs/0/runs/0/sizePx",
            json!(0),
            "font size",
            fragment("body", "body:0", 6),
        ),
        (
            "/pages/0/slots/1/fragments/0/content/paragraphs/0/linePitchPx",
            json!(-1),
            "line pitch",
            fragment("body", "body:0", 6),
        ),
        (
            "/pages/0/slots/1/fragments/0/content/paragraphs/0/spaceBeforePx",
            json!(-1),
            "space before",
            fragment("body", "body:0", 6),
        ),
        (
            "/pages/0/slots/1/fragments/1/decorations/0/rect/h",
            json!(-1),
            "size",
            fragment("body", "body:1", 8),
        ),
        (
            "/pages/0/slots/1/fragments/2/content/columns/0",
            json!(-1),
            "column width",
            fragment("body", "body:2", 10),
        ),
        (
            "/pages/0/slots/1/fragments/2/content/rows/0/heightPx",
            json!(-1),
            "row height",
            fragment("body", "body:2", 10),
        ),
        (
            "/pages/0/slots/1/fragments/2/content/rows/0/cells/0/padding/l",
            json!(-1),
            "padding",
            fragment("body", "body:2", 10),
        ),
        (
            "/pages/0/slots/1/fragments/2/content/rows/0/cells/0/borders/1/widthPx",
            json!(-1),
            "border width",
            fragment("body", "body:2", 10),
        ),
        (
            "/pages/0/slots/1/fragments/2/content/rows/0/cells",
            json!([]),
            "cell count",
            fragment("body", "body:2", 10),
        ),
        (
            "/pages/0/slots/1/fragments/2/content/rows",
            json!([]),
            "table dimensions",
            fragment("body", "body:2", 10),
        ),
        (
            "/pages/0/slots/2/fragments/0/box/radiusPx",
            json!(-1),
            "radius",
            fragment("code", "code:0", 18),
        ),
        (
            "/pages/0/pageNumber/rect/w",
            json!(-1),
            "size",
            MeasurementLocation::PageNumber {
                key: "rich".into(),
                step: 0,
            },
        ),
        (
            "/pages/0/pageNumber/style/sizePx",
            json!(0),
            "font size",
            MeasurementLocation::PageNumber {
                key: "rich".into(),
                step: 0,
            },
        ),
        (
            "/pages/0/pageNumber/style/highlight",
            color(0, 0, 0, 1.1),
            "alpha",
            MeasurementLocation::PageNumber {
                key: "rich".into(),
                step: 0,
            },
        ),
        (
            "/pages/0/pageNumber/text",
            json!(""),
            "page number text",
            MeasurementLocation::PageNumber {
                key: "rich".into(),
                step: 0,
            },
        ),
    ] {
        let mut bad = value.clone();
        *bad.pointer_mut(path).unwrap() = replacement;
        let bad = serde_json::from_value(bad).unwrap();
        reject(&deck, &bad, location, reason);
    }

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

#[test]
fn pptx_wire_rejects_page_supplied_fonts() {
    let mut value = serde_json::to_value(baseline()).unwrap();
    value["fonts"] = json!([]);
    let error = serde_json::from_value::<PptxMeasurement>(value)
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("unknown field") && error.contains("fonts"),
        "{error}"
    );
}

#[test]
fn pptx_svg_picture_is_rejected_and_empty_table_cells_are_valid() {
    let deck = render(RICH);
    let mut m = rich();
    m.pages[0].slots[3].fragments[1].content = MeasuredContent::Picture {
        src: "assets/0123456789abcdef-converted.svg".into(),
    };
    assert!(
        validate_measurement(&deck, &m).is_err(),
        "SVG requires raster capture"
    );
    m.pages[0].slots[3].fragments[1].content = MeasuredContent::Raster {};
    if let MeasuredContent::Table { rows, .. } = &mut m.pages[0].slots[1].fragments[2].content {
        rows[1].cells[1].paragraphs.clear();
    }
    assert!(
        validate_measurement(&deck, &m).is_ok(),
        "empty cells need no measured paragraphs"
    );
}

#[test]
fn pptx_rejects_empty_href_and_unknown_alignment() {
    let deck = render(BASELINE);
    let mut value = serde_json::to_value(baseline()).unwrap();
    value["pages"][0]["slots"][0]["fragments"][0]["content"]["paragraphs"][0]["runs"][0]["href"] =
        json!("");
    let m = serde_json::from_value(value.clone()).unwrap();
    assert!(validate_measurement(&deck, &m).is_err(), "empty href");
    value["pages"][0]["slots"][0]["fragments"][0]["content"]["paragraphs"][0]["align"] =
        json!("arbitrary");
    assert!(
        serde_json::from_value::<PptxMeasurement>(value.clone()).is_err(),
        "alignment is a closed enum"
    );
    for align in ["left", "center", "right", "justify"] {
        value["pages"][0]["slots"][0]["fragments"][0]["content"]["paragraphs"][0]["align"] =
            json!(align);
        assert!(serde_json::from_value::<PptxMeasurement>(value.clone()).is_ok());
    }
}

#[test]
fn pptx_page_and_deck_errors_do_not_invent_fragment_sources() {
    let deck = render(BASELINE);
    let mut m = baseline();
    m.canvas.w = -1.0;
    let error = validate_measurement(&deck, &m).unwrap_err().to_string();
    assert!(
        !error.contains("slot") && !error.contains("fragment") && !error.contains("line"),
        "{error}"
    );
    let mut m = baseline();
    m.pages[1].key = "unknown".into();
    let error = validate_measurement(&deck, &m).unwrap_err().to_string();
    assert!(error.contains("unknown"));
    assert!(
        !error.contains("slot") && !error.contains("fragment") && !error.contains("line"),
        "{error}"
    );
}

#[test]
fn pptx_page_number_style_contains_only_run_style_fields() {
    let mut value = serde_json::to_value(rich()).unwrap();
    let style = value["pages"][0]["pageNumber"]["style"]
        .as_object_mut()
        .unwrap();
    for field in ["text", "href", "breakBefore"] {
        style.remove(field);
    }
    assert!(serde_json::from_value::<PptxMeasurement>(value.clone()).is_ok());
    for field in ["text", "href", "breakBefore"] {
        let mut bad = value.clone();
        bad["pages"][0]["pageNumber"]["style"][field] = json!("");
        assert!(
            serde_json::from_value::<PptxMeasurement>(bad).is_err(),
            "page-number style must not carry {field}"
        );
    }
}

#[test]
fn pptx_validated_pairing_keeps_page_slot_and_ir_order() {
    let deck = render(STEPS);
    let m = measurement((0..=3).map(step_page).collect());
    let validated = validate_measurement(&deck, &m).unwrap();
    assert_eq!(validated.canvas(), m.canvas);
    let body_indices: [&[usize]; 4] = [&[0, 3], &[0, 1, 3], &[0, 1, 3], &[0, 1, 2, 3]];
    for (step, page) in validated.pages().enumerate() {
        assert!(std::ptr::eq(page.slide(), &deck.slides()[0]));
        assert_eq!(page.step(), step);
        assert!(page.page_number().is_none());
        assert_eq!(
            page.slots()
                .map(|slot| slot.measured().name.as_str())
                .collect::<Vec<_>>(),
            ["title", "body", "code", "image"]
        );
        for (slot_index, slot) in page.slots().enumerate() {
            assert!(std::ptr::eq(
                slot.measured(),
                &m.pages[step].slots[slot_index]
            ));
        }
        let body = page.slots().nth(1).unwrap();
        let source = deck.slides()[0]
            .slots()
            .get_by_str("body")
            .unwrap()
            .fragments();
        assert_eq!(body.fragments().len(), body_indices[step].len());
        for (position, fragment) in body.fragments().enumerate() {
            assert!(std::ptr::eq(
                fragment.source(),
                &source[body_indices[step][position]]
            ));
            assert!(std::ptr::eq(
                fragment.measured(),
                &m.pages[step].slots[1].fragments[position]
            ));
        }
        assert_eq!(page.slots().nth(2).unwrap().fragments().len(), 0);
        assert_eq!(page.slots().nth(3).unwrap().fragments().len(), 0);
    }
}

fn font(css: &str, family: &str) -> peitho_core::pptx::measure::FontResolution {
    use peitho_core::pptx::measure::{FontResolution, ResolvedFont};
    FontResolution {
        css_family: css.into(),
        latin: ResolvedFont {
            family: family.into(),
            custom: true,
        },
        east_asian: Some(ResolvedFont {
            family: "CJK Font".into(),
            custom: false,
        }),
    }
}

#[test]
fn pptx_exporter_fonts_are_an_exact_set_and_bind_to_each_run() {
    let deck = render(RICH);
    let mut value = serde_json::to_value(rich()).unwrap();
    value["pages"][0]["slots"][0]["fragments"][0]["content"]["paragraphs"][0]["runs"][0]
        ["fontFamily"] = json!("Title, serif");
    value["pages"][0]["slots"][1]["fragments"][2]["content"]["rows"][0]["cells"][0]["paragraphs"]
        [0]["runs"][0]["fontFamily"] = json!("Table, sans-serif");
    value["pages"][0]["pageNumber"]["style"]["fontFamily"] = json!("Number, monospace");
    let m = serde_json::from_value(value).unwrap();
    let families = [
        "Title, serif",
        "Inter, sans-serif",
        "Table, sans-serif",
        "Number, monospace",
    ];
    let validated = validate_measurement(&deck, &m).unwrap();
    assert_eq!(validated.used_font_families().collect::<Vec<_>>(), families);
    let fonts: Vec<_> = families
        .iter()
        .map(|css| font(css, &format!("Resolved {css}")))
        .collect();

    let mut reversed = fonts.clone();
    reversed.reverse();
    let resolved = validated.with_fonts(reversed).unwrap();
    assert_eq!(resolved.canvas(), m.canvas);
    let page = resolved.pages().next().unwrap();
    assert!(std::ptr::eq(page.slide(), &deck.slides()[0]));
    assert_eq!(page.slots().len(), 4);
    let title = page.slots().next().unwrap().fragments().next().unwrap();
    use peitho_core::pptx::measure::FontResolvedContent;
    let FontResolvedContent::Text(text) = title.content() else {
        panic!("text pairing");
    };
    let title_run = text.paragraphs().next().unwrap().runs().next().unwrap();
    assert_eq!(title_run.measured().font_family, families[0]);
    assert_eq!(title_run.font(), &fonts[0]);
    let table = page.slots().nth(1).unwrap().fragments().nth(2).unwrap();
    let FontResolvedContent::Table(table) = table.content() else {
        panic!("table pairing");
    };
    let paragraph = table
        .rows()
        .next()
        .unwrap()
        .cells()
        .next()
        .unwrap()
        .paragraphs()
        .next()
        .unwrap();
    let table_run = paragraph.runs().next().unwrap();
    assert_eq!(table_run.font(), &fonts[2]);
    assert!(std::ptr::eq(
        &paragraph.measured().runs[0],
        table_run.measured()
    ));
    assert_eq!(page.page_number().unwrap().font(), &fonts[3]);
    assert!(std::ptr::eq(
        page.page_number().unwrap().measured(),
        m.pages[0].page_number.as_ref().unwrap()
    ));

    let mut missing = fonts.clone();
    missing.remove(2);
    let mut extra = fonts.clone();
    extra.push(font("Unused, serif", "Unused"));
    let mut duplicate = fonts.clone();
    duplicate.push(fonts[0].clone());
    for (bad, reason) in [
        (missing, "missing font"),
        (extra, "extra font"),
        (duplicate, "duplicate font"),
    ] {
        let error = validate_measurement(&deck, &m)
            .unwrap()
            .with_fonts(bad)
            .unwrap_err();
        assert!(error.message.contains(reason), "{error}");
    }
    for family in ["", " ", "+mn-lt", "bad\u{000b}font"] {
        for east_asian in [false, true] {
            let mut bad = fonts.clone();
            if east_asian {
                bad[0].east_asian.as_mut().unwrap().family = family.into();
            } else {
                bad[0].latin.family = family.into();
            }
            assert!(
                validate_measurement(&deck, &m)
                    .unwrap()
                    .with_fonts(bad)
                    .is_err(),
                "family {family:?}"
            );
        }
    }
}

#[test]
fn pptx_rejects_invalid_steps_page_numbers_lists_and_content_kinds() {
    let deck = render(STEPS);
    let mut m = measurement((0..=3).map(step_page).collect());
    m.pages[3].step = 4;
    assert!(validate_measurement(&deck, &m)
        .unwrap_err()
        .message
        .contains("unexpected step"));
    let deck = render(&STEPS.replace("public_reveal: steps", "public_reveal: final"));
    let mut m = measurement(vec![step_page(3)]);
    m.pages[0].step = 0;
    assert!(validate_measurement(&deck, &m)
        .unwrap_err()
        .message
        .contains("unexpected step"));

    for source in [
        BASELINE.to_string(),
        format!("---\npage_numbers: current\n---\n<!-- {{\"page_number\":false}} -->\n{BASELINE}"),
    ] {
        let deck = render(&source);
        let mut m = baseline();
        m.pages[0].page_number = rich().pages[0].page_number.clone();
        assert!(validate_measurement(&deck, &m)
            .unwrap_err()
            .message
            .contains("disabled"));
    }

    let deck = render(RICH);
    let mut value = serde_json::to_value(rich()).unwrap();
    value["pages"][0]["slots"][1]["fragments"][1]["decorations"][0]["fill"] = Value::Null;
    let m = serde_json::from_value(value).unwrap();
    assert!(validate_measurement(&deck, &m)
        .unwrap_err()
        .message
        .contains("neither fill nor border"));
    for marker in [
        json!({"ordered":false,"start":1,"continuation":false}),
        json!({"ordered":true,"start":1,"continuation":true}),
    ] {
        let mut value = serde_json::to_value(rich()).unwrap();
        value["pages"][0]["slots"][1]["fragments"][0]["content"]["paragraphs"][0]["list"] = marker;
        let m = serde_json::from_value(value).unwrap();
        assert!(validate_measurement(&deck, &m)
            .unwrap_err()
            .message
            .contains("list start"));
    }
    let mut m = rich();
    let table = m.pages[0].slots[1].fragments[2].content.clone();
    m.pages[0].slots[1].fragments[2].content = m.pages[0].slots[1].fragments[0].content.clone();
    assert!(validate_measurement(&deck, &m)
        .unwrap_err()
        .message
        .contains("content kind"));
    m = rich();
    m.pages[0].slots[1].fragments[0].content = table;
    assert!(validate_measurement(&deck, &m)
        .unwrap_err()
        .message
        .contains("content kind"));

    let deck = render(&format!("---\naspect_ratio: '4:3'\n---\n{BASELINE}"));
    let mut m = baseline();
    m.canvas.w = 960.0;
    assert!(validate_measurement(&deck, &m).is_ok());
    m.canvas.w = 1280.0;
    assert!(validate_measurement(&deck, &m)
        .unwrap_err()
        .message
        .contains("canvas"));
}

#[test]
fn pptx_list_paragraphs_cannot_smuggle_future_items() {
    let source =
        "---\npublic_reveal: steps\n---\n# List\n\n::: {reveal}\n\n- First.\n- Future.\n\n:::\n";
    let deck = render(source);
    let m = measurement(vec![
        page("list", 0, vec![], vec![]),
        page(
            "list",
            1,
            vec![fragment(
                "body:0",
                json!({"kind":"text", "paragraphs":[item("First.", 0, false, None)]}),
            )],
            vec![],
        ),
        page(
            "list",
            2,
            vec![fragment(
                "body:0",
                json!({"kind":"text", "paragraphs":[item("First.", 0, false, None),item("Future.", 0, false, None)]}),
            )],
            vec![],
        ),
    ]);
    assert!(validate_measurement(&deck, &m).is_ok());
    for continuation in [false, true] {
        let mut value = serde_json::to_value(&m).unwrap();
        let mut extra = paragraph("Future.");
        if continuation {
            extra["list"] = json!({"ordered":false,"start":null,"continuation":true});
        }
        value["pages"][1]["slots"][1]["fragments"][0]["content"]["paragraphs"]
            .as_array_mut()
            .unwrap()
            .push(extra);
        let bad = serde_json::from_value(value).unwrap();
        assert!(
            validate_measurement(&deck, &bad).is_err(),
            "future content with continuation={continuation}"
        );
    }
    let mut bad = serde_json::to_value(&m).unwrap();
    bad["pages"][1]["slots"][1]["fragments"][0]["content"]["paragraphs"][0]["list"]
        ["continuation"] = json!(true);
    assert!(validate_measurement(&deck, &serde_json::from_value(bad).unwrap()).is_err());
}

#[test]
fn pptx_list_markers_follow_the_ir_and_ordered_starts_are_required() {
    let deck = render(BASELINE);
    let mut value = serde_json::to_value(baseline()).unwrap();
    value["pages"][0]["slots"][0]["fragments"][0]["content"]["paragraphs"][0]["list"] =
        json!({"ordered":false,"start":null,"continuation":false});
    assert!(validate_measurement(&deck, &serde_json::from_value(value).unwrap()).is_err());

    let deck = render("# List\n\n7. First.\n8. Second.\n");
    let m = measurement(vec![page(
        "list",
        0,
        vec![fragment(
            "body:0",
            json!({"kind":"text", "paragraphs":[item("First.",0,true,None),item("Second.",0,true,None)]}),
        )],
        vec![],
    )]);
    assert!(
        validate_measurement(&deck, &m).is_err(),
        "ordered first item must report its start"
    );

    let deck = render("# List\n\n- First.\n");
    let mut p = item("", 0, false, None);
    p["runs"] = json!([]);
    let m = measurement(vec![page(
        "list",
        0,
        vec![fragment("body:0", json!({"kind":"text", "paragraphs":[p]}))],
        vec![],
    )]);
    assert!(
        validate_measurement(&deck, &m).is_err(),
        "a list marker is not text content"
    );
}

#[test]
fn pptx_wire_color_is_rgba() {
    let mut value = serde_json::to_value(baseline()).unwrap();
    value["pages"][0]["slots"][0]["fragments"][0]["content"]["paragraphs"][0]["runs"][0]["color"] =
        json!({"r":17,"g":34,"b":51,"a":0.5});
    assert!(
        serde_json::from_value::<PptxMeasurement>(value).is_ok(),
        "sRGB plus alpha is the wire color"
    );
}

#[test]
fn pptx_alignment_is_resolved_to_physical_directions() {
    for align in ["start", "end"] {
        let mut value = serde_json::to_value(baseline()).unwrap();
        value["pages"][0]["slots"][0]["fragments"][0]["content"]["paragraphs"][0]["align"] =
            json!(align);
        assert!(
            serde_json::from_value::<PptxMeasurement>(value).is_err(),
            "unresolved {align}"
        );
    }
}

#[test]
fn pptx_content_pairing_preserves_empty_structure_and_picture_policy() {
    use peitho_core::pptx::{
        measure::{FontResolvedContent, ValidatedContent},
        package::MediaKind,
    };
    let source = RICH
        .replace("fn main() {}\n```", "fn main() {}\n\n```")
        .replace("| Cell |       |", "|      |       |");
    let deck = render(&source);
    let mut value = serde_json::to_value(rich()).unwrap();
    value["pages"][0]["slots"][1]["fragments"][2]["content"]["rows"][1]["cells"][1]["paragraphs"] =
        json!([]);
    value["pages"][0]["slots"][1]["fragments"][2]["content"]["rows"][1]["cells"][0]["paragraphs"] =
        json!([]);
    let mut empty = paragraph("");
    empty["runs"] = json!([]);
    value["pages"][0]["slots"][2]["fragments"][0]["content"]["paragraphs"]
        .as_array_mut()
        .unwrap()
        .push(empty);
    let m = serde_json::from_value(value).unwrap();
    let paired = validate_measurement(&deck, &m).unwrap();
    let page = paired.pages().next().unwrap();
    let body = page.slots().nth(1).unwrap();
    let ValidatedContent::Table { columns, rows } = body.fragments().nth(2).unwrap().content()
    else {
        panic!("validated table")
    };
    assert_eq!(*columns, [300.25, 299.75]);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[1].cells().len(), 2);
    assert!(rows[1].cells().all(|cell| cell.paragraphs().len() == 0));
    assert_eq!(rows[1].cells().nth(1).unwrap().paragraphs().len(), 0);
    let ValidatedContent::Text { paragraphs } = page
        .slots()
        .nth(2)
        .unwrap()
        .fragments()
        .next()
        .unwrap()
        .content()
    else {
        panic!("validated code text")
    };
    assert_eq!(paragraphs.len(), 2);
    assert_eq!(paragraphs[1].runs().len(), 0);
    let images = page.slots().nth(3).unwrap();
    let ValidatedContent::Picture { src, kind } = images.fragments().next().unwrap().content()
    else {
        panic!("validated native picture")
    };
    assert_eq!(src.as_str(), "assets/0123456789abcdef-native.png");
    assert_eq!(*kind, MediaKind::Png);
    assert!(matches!(
        images.fragments().nth(1).unwrap().content(),
        ValidatedContent::Raster
    ));

    let resolved = paired
        .with_fonts(vec![font("Inter, sans-serif", "Inter")])
        .unwrap();
    let page = resolved.pages().next().unwrap();
    let table_fragment = page.slots().nth(1).unwrap().fragments().nth(2).unwrap();
    let FontResolvedContent::Table(table) = table_fragment.content() else {
        panic!("resolved table")
    };
    assert_eq!(table.columns(), [300.25, 299.75]);
    assert_eq!(table.rows().len(), 2);
    let row = table.rows().nth(1).unwrap();
    assert_eq!(row.measured().height_px, 40.75);
    assert_eq!(row.cells().nth(1).unwrap().paragraphs().len(), 0);
    let first_cell = table.rows().next().unwrap().cells().next().unwrap();
    let first_paragraph = first_cell.paragraphs().next().unwrap();
    assert_eq!(
        first_paragraph.runs().next().unwrap().font().latin.family,
        "Inter"
    );
    assert_eq!(first_paragraph.measured().runs[0].text, "Head");
    let code = page.slots().nth(2).unwrap().fragments().next().unwrap();
    let FontResolvedContent::Text(text) = code.content() else {
        panic!("resolved code text")
    };
    assert_eq!(text.paragraphs().len(), 2);
    assert_eq!(text.paragraphs().nth(1).unwrap().runs().len(), 0);
    let image = page.slots().nth(3).unwrap().fragments().next().unwrap();
    let FontResolvedContent::Picture { src, kind } = image.content() else {
        panic!("resolved native picture")
    };
    assert_eq!(src.as_str(), "assets/0123456789abcdef-native.png");
    assert_eq!(kind, MediaKind::Png);
    assert!(matches!(
        page.slots()
            .nth(3)
            .unwrap()
            .fragments()
            .nth(1)
            .unwrap()
            .content(),
        FontResolvedContent::Raster
    ));
}

#[test]
fn pptx_list_continuations_retain_their_ir_owner() {
    let source = "# Lists\n\n- First.\n\n  More.\n\n  - Nested.\n\n  After child.\n\n- Second.\n\n> Quote.\n>\n> - Quoted.\n>\n>   Continued.\n";
    let deck = render(source);
    let continuation = |text, level| {
        let mut p = item(text, level, false, None);
        p["list"]["continuation"] = json!(true);
        p
    };
    let m = measurement(vec![page(
        "lists",
        0,
        vec![
            fragment(
                "body:0",
                json!({"kind":"text","paragraphs":[
            item("First.",0,false,None), continuation("More.",0), item("Nested.",1,false,None),
            continuation("After child.",0), item("Second.",0,false,None)]}),
            ),
            fragment(
                "body:1",
                json!({"kind":"text","paragraphs":[paragraph("Quote."),item("Quoted.",0,false,None),continuation("Continued.",0)]}),
            ),
        ],
        vec![],
    )]);
    assert!(validate_measurement(&deck, &m).is_ok());
    let mut bad = serde_json::to_value(&m).unwrap();
    bad["pages"][0]["slots"][1]["fragments"][0]["content"]["paragraphs"][3]["level"] = json!(1);
    assert!(
        validate_measurement(&deck, &serde_json::from_value(bad).unwrap()).is_err(),
        "continuation belongs to the parent item"
    );

    let deck = render("# Ordered\n\n7. First.\n8. Second.\n");
    let m = measurement(vec![page(
        "ordered",
        0,
        vec![fragment(
            "body:0",
            json!({"kind":"text","paragraphs":[item("First.",0,true,Some(7)),item("Second.",0,true,None)]}),
        )],
        vec![],
    )]);
    assert!(validate_measurement(&deck, &m).is_ok());
    let mut bad = serde_json::to_value(&m).unwrap();
    bad["pages"][0]["slots"][1]["fragments"][0]["content"]["paragraphs"][1]["list"]["start"] =
        json!(8);
    assert!(
        validate_measurement(&deck, &serde_json::from_value(bad).unwrap()).is_err(),
        "later ordered items carry null start"
    );
}

#[test]
fn pptx_measured_colors_validate_every_site_without_css_parsing() {
    let deck = render(RICH);
    let mut value = serde_json::to_value(rich()).unwrap();
    value["pages"][0]["slots"][0]["fragments"][0]["content"]["paragraphs"][0]["runs"][0]
        ["highlight"] = color(1, 2, 3, 0.5);
    value["pages"][0]["slots"][1]["fragments"][1]["decorations"][0]["border"] =
        json!({"color":color(4,5,6,0.5),"widthPx":1.0});
    value["pages"][0]["pageNumber"]["style"]["highlight"] = color(7, 8, 9, 0.5);
    let sites = [
        "/pages/0/slots/0/fragments/0/content/paragraphs/0/runs/0/color",
        "/pages/0/slots/0/fragments/0/content/paragraphs/0/runs/0/highlight",
        "/pages/0/slots/2/fragments/0/box/fill",
        "/pages/0/slots/2/fragments/0/box/border/color",
        "/pages/0/slots/1/fragments/1/decorations/0/fill",
        "/pages/0/slots/1/fragments/1/decorations/0/border/color",
        "/pages/0/slots/1/fragments/2/content/rows/0/cells/0/fill",
        "/pages/0/slots/1/fragments/2/content/rows/0/cells/0/borders/1/color",
        "/pages/0/slots/1/fragments/2/content/rows/0/cells/0/paragraphs/0/runs/0/color",
        "/pages/0/pageNumber/style/color",
        "/pages/0/pageNumber/style/highlight",
    ];
    for site in sites {
        for alpha in [0.0, 0.5, 1.0] {
            let mut good = value.clone();
            *good.pointer_mut(site).unwrap() = color(0, 128, 255, alpha);
            assert!(
                validate_measurement(&deck, &serde_json::from_value(good).unwrap()).is_ok(),
                "valid alpha at {site}"
            );
        }
        for alpha in [-0.01, 1.01] {
            let mut bad = value.clone();
            *bad.pointer_mut(site).unwrap() = color(0, 128, 255, alpha);
            let error =
                validate_measurement(&deck, &serde_json::from_value(bad).unwrap()).unwrap_err();
            assert!(error.message.contains("color alpha"), "{site}: {error}");
        }
        for channel in ["r", "g", "b"] {
            for invalid in [json!(-1), json!(256), json!(1.5)] {
                let mut bad = value.clone();
                bad.pointer_mut(site).unwrap()[channel] = invalid;
                assert!(
                    serde_json::from_value::<PptxMeasurement>(bad).is_err(),
                    "8-bit {channel} at {site}"
                );
            }
        }
        let mut bad = value.clone();
        *bad.pointer_mut(site).unwrap() = json!("#123456");
        assert!(
            serde_json::from_value::<PptxMeasurement>(bad).is_err(),
            "CSS string at {site}"
        );
    }
    for alpha in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let mut bad = rich();
        if let MeasuredContent::Text { paragraphs } =
            &mut bad.pages[0].slots[1].fragments[0].content
        {
            paragraphs[0].runs[0].color.a = alpha;
        }
        assert!(validate_measurement(&deck, &bad)
            .unwrap_err()
            .message
            .contains("color alpha"));
        let mut bad = rich();
        bad.pages[0].page_number.as_mut().unwrap().style.color.a = alpha;
        assert!(validate_measurement(&deck, &bad)
            .unwrap_err()
            .message
            .contains("color alpha"));
    }
}
