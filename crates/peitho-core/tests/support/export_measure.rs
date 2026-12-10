#![allow(dead_code)]

use peitho_core::export::measured::test_support::{self, CaptureResults};
use peitho_core::{
    code_images::{EmbedRenderParams, EmbedRenderer, OEmbedFetcher, SvgRunner},
    domain::CodeImageCommand,
    export::measured::measure::ExportMeasurement,
    highlight::Highlighter,
    Audience, Deck, EditAnnotations, LayoutAssets, Rendered, ResolvedImageAsset, ResolvedImagePath,
    ThemeCss,
};
use serde_json::{json, Value};

use peitho_core::export::measured::capture::{
    BackgroundCapture, BackgroundPng, CaptureOperation, CapturePlan, ExportCaptureClip,
    ExportDecorationDiagnostic, ExportDecorationKind, FontProbeReport, FontScript, FontUsage,
    PngImage, RasterCapture, RasterPng,
};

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
pub fn render(source: &str) -> Deck<Rendered> {
    render_with_css(source, "")
}

pub fn render_with_css(source: &str, css: &str) -> Deck<Rendered> {
    render_with_layouts(source, css, &["measurement"])
}

const MEASUREMENT_LAYOUT: &str = r#"<section class="slide">
<h1><slot name="title" accepts="inline" arity="1"></slot></h1>
<slot name="body" accepts="blocks" arity="0..*"></slot>
<slot name="code" accepts="code" arity="0..*"></slot>
<slot name="image" accepts="image" arity="0..*"></slot>
</section>"#;

pub fn render_with_layouts(source: &str, css: &str, names: &[&str]) -> Deck<Rendered> {
    render_with_layout_sources(
        source,
        css,
        &names
            .iter()
            .map(|name| (*name, MEASUREMENT_LAYOUT))
            .collect::<Vec<_>>(),
    )
}

pub fn render_with_layout_sources(
    source: &str,
    css: &str,
    layouts: &[(&str, &str)],
) -> Deck<Rendered> {
    render_with_image_bytes(source, css, layouts, &[])
}

pub fn render_with_images(source: &str, images: &[(&str, &[u8])]) -> Deck<Rendered> {
    render_with_image_bytes(source, "", &[("measurement", MEASUREMENT_LAYOUT)], images)
}

pub fn render_with_image_bytes(
    source: &str,
    css: &str,
    layouts: &[(&str, &str)],
    images: &[(&str, &[u8])],
) -> Deck<Rendered> {
    render_inputs(source, css, layouts, images, &NoExternal)
}

pub fn render_with_oembed<F: OEmbedFetcher>(
    source: &str,
    layouts: &[(&str, &str)],
    fetcher: &F,
) -> Deck<Rendered> {
    render_inputs(source, "", layouts, &[], fetcher)
}

fn render_inputs<F: OEmbedFetcher>(
    source: &str,
    css: &str,
    layouts: &[(&str, &str)],
    images: &[(&str, &[u8])],
    fetcher: &F,
) -> Deck<Rendered> {
    let highlighter = Highlighter::defaults();
    let temp = tempfile::tempdir().unwrap();
    let parsed = peitho_core::parse_deck_and_transform(
        source,
        peitho_core::parse_frontmatter(source).unwrap(),
        &highlighter,
        Audience::Public,
        &NoExternal,
        &NoExternal,
        fetcher,
        &temp.path().join("code"),
        &temp.path().join("embeds"),
    )
    .unwrap();
    let layouts = layouts
        .iter()
        .map(|(name, html)| peitho_core::parse_layout(*name, html).unwrap())
        .collect();
    let checked = peitho_core::check_deck(
        peitho_core::dispatch_by_convention(parsed, &peitho_core::Layouts::new(layouts).unwrap())
            .unwrap(),
    )
    .unwrap();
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
            dist_rel: ResolvedImagePath::from_hashed_asset(
                basename,
                images
                    .iter()
                    .find(|(name, _)| *name == basename)
                    .map_or_else(
                        || fixture_image_bytes(basename),
                        |(_, bytes)| bytes.to_vec(),
                    )
                    .as_slice(),
            )
            .unwrap(),
        })
    })
    .unwrap();
    peitho_core::render_deck(
        resolved,
        &highlighter,
        ThemeCss::new(css.into()),
        EditAnnotations::Off,
        &LayoutAssets::default(),
    )
    .unwrap()
}

pub fn rect() -> Value {
    json!({"x": 20.5, "y": 40.25, "w": 600.0, "h": 100.0})
}

pub fn color(r: u8, g: u8, b: u8, a: f64) -> Value {
    json!({"r":r,"g":g,"b":b,"a":a})
}

pub fn run(text: &str) -> Value {
    json!({"text": text, "style": style(), "href": null, "breakBefore": 0})
}

pub fn style() -> Value {
    json!({
        "fontFamily": "Inter, sans-serif", "sizePx": 24.5,
        "color": color(17,34,51,1.0), "bold": false, "italic": false,
        "underline": false, "strike": false, "letterSpacingPx": 0.0,
        "baselineShift": "none", "highlight": null,
    })
}

pub fn root_style() -> Value {
    json!({"style": style(), "align":"left", "linePitchPx":30.31})
}

pub fn paragraph(text: &str) -> Value {
    let runs: Vec<_> = text
        .split('\n')
        .enumerate()
        .map(|(i, text)| {
            let mut r = run(text);
            r["breakBefore"] = json!(usize::from(i > 0));
            r
        })
        .collect();
    json!({"align": "left","softWrapped":false, "level": 0, "list": null, "marginLeftPx": 0.0,"marginRightPx":0,
        "spaceBeforePx": 0.0, "linePitchPx": 30.31, "runs": runs})
}

pub fn item(text: &str, level: usize, ordered: bool, start: Option<u64>) -> Value {
    let mut result = paragraph(text);
    result["level"] = json!(level);
    result["list"] = json!({"marker":{"style": if ordered { "decimal" } else { "disc" }, "color":color(17,34,51,1.0)}, "start": start, "continuation": false, "hangingPx": 24.5});
    result
}

pub fn text(text: &str) -> Value {
    json!({"kind": "text", "paragraphs": [paragraph(text)]})
}

fn fragment_rect() -> Value {
    json!({"x":28.5,"y":52.25,"w":592.0,"h":100.0})
}

fn text_end(content: &Value) -> f64 {
    content["paragraphs"]
        .as_array()
        .map_or(30.31, |paragraphs| {
            paragraphs
                .iter()
                .map(|p| {
                    p["spaceBeforePx"].as_f64().unwrap()
                        + p["linePitchPx"].as_f64().unwrap()
                            * (1.0
                                + p["runs"]
                                    .as_array()
                                    .unwrap()
                                    .iter()
                                    .map(|r| r["breakBefore"].as_u64().unwrap() as f64)
                                    .sum::<f64>())
                })
                .sum()
        })
}

pub fn fragment(id: &str, content: Value) -> Value {
    json!({"id": id, "rect": fragment_rect(), "content": content, "decorations": [],
        "box": {"fill": null, "border": null, "radiusPx": 0.0, "ownership": "shape"}})
}

pub fn slot(name: &str, mut fragments: Vec<Value>) -> Value {
    let mut next_y = 52.25;
    for fragment in &mut fragments {
        if fragment["rect"].is_null() {
            continue;
        }
        let end = text_end(&fragment["content"]);
        if fragment["rect"] == fragment_rect() {
            fragment["rect"]["y"] = json!(next_y);
            fragment["rect"]["h"] = json!(end.max(1.0));
        }
        next_y = fragment["rect"]["y"].as_f64().unwrap() + end + 12.0;
    }
    let frame = if fragments.is_empty() {
        Value::Null
    } else {
        rect()
    };
    json!({"name": name, "frame": frame, "fragments": fragments})
}

pub fn page(key: &str, step: usize, body: Vec<Value>, code: Vec<Value>) -> Value {
    json!({"key": key, "step": step, "pageNumber": null, "rootStyle":root_style(), "slots": [
        slot("title", vec![fragment("title:0", text(key))]),
        slot("body", body), slot("code", code), slot("image", vec![]),
    ]})
}

pub fn measurement(mut pages: Vec<Value>) -> ExportMeasurement {
    // Ordinary rendering deletes only IR-empty slots, not reveal-hidden ones.
    // A slot filled on any step of this logical slide therefore keeps its
    // layout frame on every step, including pages with no visible fragments.
    let retained: std::collections::BTreeSet<_> = pages
        .iter()
        .flat_map(|page| {
            page["slots"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|slot| !slot["fragments"].as_array().unwrap().is_empty())
                .map(|slot| {
                    (
                        page["key"].as_str().unwrap().to_owned(),
                        slot["name"].as_str().unwrap().to_owned(),
                    )
                })
        })
        .collect();
    for page in &mut pages {
        let key = page["key"].as_str().unwrap().to_owned();
        for slot in page["slots"].as_array_mut().unwrap() {
            for fragment in slot["fragments"].as_array_mut().unwrap() {
                let boxless = fragment["rect"].is_null();
                let content = &mut fragment["content"];
                if content["kind"] == "text" && content.get("textEndPx").is_none() {
                    content["textEndPx"] = json!(if boxless { 0.0 } else { text_end(content) });
                }
            }
            if slot["frame"].is_null()
                && retained.contains(&(key.clone(), slot["name"].as_str().unwrap().to_owned()))
            {
                slot["frame"] = rect();
            }
        }
    }
    serde_json::from_value(json!({"canvas": {"w": 1280, "h": 720}, "pages": pages})).unwrap()
}

pub fn reveal_only_body(body: &str, content: Value) -> (Deck<Rendered>, ExportMeasurement) {
    let deck = render(&format!(
        "---\npublic_reveal: steps\n---\n# Reveal\n\n::: {{reveal}}\n\n{body}\n\n:::\n"
    ));
    let measured = measurement(vec![
        page("reveal", 0, vec![], vec![]),
        page("reveal", 1, vec![fragment("body:0", content)], vec![]),
    ]);
    (deck, measured)
}

pub const BASELINE: &str =
    "# Intro\n\nBefore.\n\n```rust\nfn main() {}\n```\n\nAfter.\n\n---\n\n# Closing\n\nDone.\n";

pub const CODE_BOX_SOURCE: &str = "# Code\n\n```\ncode\n```\n";

pub fn code_box_measurement(
    radius: f64,
    border_width: Option<f64>,
    descendant: bool,
) -> ExportMeasurement {
    let mut code = fragment("code:0", text("code"));
    code["rect"] = json!({"x":20,"y":100,"w":600,"h":100});
    let fill = color(240, 240, 240, 1.0);
    let border = border_width.map(|width| json!({"color":color(1,2,3,0.5),"widthPx":width}));
    if descendant {
        code["decorations"] =
            json!([{"rect":code["rect"],"fill":fill,"border":border,"radiusPx":radius}]);
    } else {
        code["box"] = json!({"fill":fill,"border":border,"radiusPx":radius,"ownership":"shape"});
    }
    code["content"]["paragraphs"][0]["spaceBeforePx"] = json!(14);
    let mut page = page("code", 0, vec![], vec![code]);
    page["slots"][2]["frame"] = json!({"x":34,"y":114,"w":572,"h":72});
    measurement(vec![page])
}

pub const CODE_BOX_CASES: &[(f64, Option<f64>)] = &[
    (0.0, Some(4.0)),
    (0.0, None),
    (1.0, Some(4.0)),
    (12.0, Some(4.0)),
    (12.0, Some(1.25)),
    (12.0, None),
    (1000.0, Some(4.0)),
    (0.00001, Some(4.0)),
];

pub fn code_box_pairs() -> (String, ExportMeasurement) {
    let mut source = Vec::new();
    let mut pages = Vec::new();
    for (index, &(radius, border)) in CODE_BOX_CASES.iter().enumerate() {
        let mut page =
            serde_json::to_value(&code_box_measurement(radius, border, false).pages[0]).unwrap();
        let key = format!("code-{index}");
        page["key"] = json!(key);
        let code = &mut page["slots"][2]["fragments"][0];
        code["decorations"] = json!([{"rect":code["rect"],"fill":code["box"]["fill"],
            "border":code["box"]["border"],"radiusPx":radius}]);
        source.push(format!("<!-- {{\"key\":\"{key}\"}} -->\n{CODE_BOX_SOURCE}"));
        pages.push(page);
    }
    (source.join("\n---\n\n"), measurement(pages))
}

pub fn baseline() -> ExportMeasurement {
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

pub fn capture_png(width: u32, height: u32, rgba: bool) -> PngImage {
    capture_png_color(width, height, rgba, [17, 34, 51, 255])
}

pub fn capture_png_color(width: u32, height: u32, rgba: bool, color: [u8; 4]) -> PngImage {
    let mut bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut bytes, width, height);
        encoder.set_color(if rgba {
            png::ColorType::Rgba
        } else {
            png::ColorType::Rgb
        });
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap();
        writer
            .write_image_data(&color[..if rgba { 4 } else { 3 }].repeat((width * height) as usize))
            .unwrap();
    }
    PngImage::decode(bytes).unwrap()
}

pub fn raster_clip() -> ExportCaptureClip {
    ExportCaptureClip {
        x: 16.0,
        y: 32.0,
        width: 620.0,
        height: 120.0,
    }
}

pub fn raster_preparation(
    id: &peitho_core::export::measured::capture::ExportRasterIdentity,
    clip: ExportCaptureClip,
) -> peitho_core::export::measured::capture::ExportRasterPreparation {
    peitho_core::export::measured::capture::ExportRasterPreparation {
        key: id.key.clone(),
        step: id.step,
        fragment: id.fragment.clone(),
        clip,
        rect: clip,
        overflow: vec![],
        trim: false,
    }
}

pub fn raster_png(
    id: &peitho_core::export::measured::capture::ExportRasterIdentity,
    clip: ExportCaptureClip,
    png: PngImage,
) -> RasterPng {
    RasterPng::from_capture(&raster_preparation(id, clip), png.bytes().to_vec()).unwrap()
}

pub fn capture_results(plan: &CapturePlan<'_>) -> CaptureResults {
    capture_results_with(
        plan,
        |raster| raster_png(&raster.id, raster_clip(), capture_png(620, 120, true)),
        |background| BackgroundPng {
            clip: ExportCaptureClip {
                x: 0.0,
                y: 0.0,
                width: 1280.0,
                height: 720.0,
            },
            png: capture_png(1280, 720, false),
            diagnostics: vec![ExportDecorationDiagnostic {
                key: background.id.key.clone(),
                step: background.id.step,
                slot: Some("body".into()),
                fragment: Some("body:0".into()),
                kind: ExportDecorationKind::Gradient,
                detail: None,
            }],
        },
    )
}

pub fn capture_results_with(
    plan: &CapturePlan<'_>,
    mut raster_png: impl FnMut(&RasterCapture) -> RasterPng,
    mut background_png: impl FnMut(&BackgroundCapture) -> BackgroundPng,
) -> CaptureResults {
    let mut results = CaptureResults::default();
    for operation in plan.operations() {
        match operation {
            CaptureOperation::Probe(probe) => {
                let name = match probe.id.script {
                    FontScript::Latin => "Actual custom fallback",
                    FontScript::EastAsian => "Actual Japanese",
                };
                results.fonts.insert(
                    probe.id.clone(),
                    FontProbeReport {
                        fonts: vec![FontUsage {
                            font: peitho_core::export::measured::measure::ResolvedFont {
                                family: peitho_core::export::measured::design::Typeface::new(name)
                                    .unwrap(),
                                custom: probe.id.script == FontScript::Latin,
                            },
                            glyph_count: 12,
                        }],
                    },
                );
            }
            CaptureOperation::Raster(raster) => {
                results
                    .rasters
                    .insert(raster.id.clone(), raster_png(raster));
            }
            CaptureOperation::Background(background) => {
                results
                    .backgrounds
                    .insert(background.id.clone(), background_png(background));
            }
        }
    }
    results
}

pub const RICH: &str = r#"---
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

pub fn rich() -> ExportMeasurement {
    let cell = |text: &str| {
        json!({"rect": rect(), "padding": {"l": 1.25, "t": 2.5, "r": 3.75, "b": 4.0},
        "fill": color(255,255,255,1.0), "borders": [null, {"color": color(0,0,0,1.0), "widthPx": 1.5}, null, null], "paragraphs": [paragraph(text)]})
    };
    let table = json!({"kind": "table", "columns": [300.25, 299.75], "rows": [
        {"heightPx": 36.5, "cells": [cell("Head"), cell("Other")]},
        {"heightPx": 40.75, "cells": [cell("Cell"), cell("")]},
    ]});
    let mut quote = fragment("body:1", text("Quote."));
    quote["decorations"] =
        json!([{"radiusPx":0,"rect": rect(), "fill": color(51,85,119,1.0), "border": null}]);
    let mut code = fragment(
        "code:0",
        json!({"kind":"text", "paragraphs":[paragraph("Example"),paragraph("fn main() {}")]}),
    );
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
            json!({"kind": "picture", "crop":null, "cornerRadius":{"px":0}, "opacity": 1.0, "src": image_src("native.png")})
        ),
        fragment("image:1", json!({"kind": "raster"})),
        fragment("image:2", json!({"kind": "raster"})),
    ]);
    p["pageNumber"] = json!({"rect": rect(), "text": {"prefix":"", "number":"1", "suffix":" / 1"}, "style": style(), "align":"right", "softWrapped":false,"linePitchPx":23.25});
    p["slots"][1]["fragments"][2]["rect"]["w"] = json!(600.0);
    p["slots"][1]["fragments"][2]["rect"]["h"] = json!(77.25);
    // Cells use their own measured row/column boxes, not the table's box.
    let table_rect = p["slots"][1]["fragments"][2]["rect"].clone();
    let mut y = table_rect["y"].as_f64().unwrap();
    for row in p["slots"][1]["fragments"][2]["content"]["rows"]
        .as_array_mut()
        .unwrap()
    {
        let h = row["heightPx"].as_f64().unwrap();
        let mut x = table_rect["x"].as_f64().unwrap();
        for (cell, w) in row["cells"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .zip([300.25, 299.75])
        {
            cell["rect"] = json!({"x":x,"y":y,"w":w,"h":h});
            x += w;
        }
        y += h;
    }
    measurement(vec![p])
}

pub const MIXED: &str = "# Mixed\n\nBefore.\n\n| Head | Other |\n| ---- | ----- |\n| Cell |       |\n\nBetween.\n\n```math\nx^2\n```\n\nAfter.\n\n```\nfirst code\n```\n\n```\nsecond code\n```\n\n![PNG](native.png)\n\n![JPEG](native.jpg)\n\n![GIF](native.gif)\n\n![SVG](converted.svg)\n\n![WebP](converted.webp)\n\n![Again](same.png)\n";

pub fn mixed() -> ExportMeasurement {
    let cell = |value: &str, x: f64, y: f64, h: f64, align: &str, top: f64| {
        let mut p = paragraph(value);
        p["align"] = json!(align);
        p["spaceBeforePx"] = json!(top);
        p["marginLeftPx"] = json!(0.5);
        p["marginRightPx"] = json!(0.5);
        p["runs"][0]["style"]["color"] = color(90, 80, 70, 0.123456);
        p["runs"][0]["style"]["highlight"] = color(200, 100, 50, 0.333333);
        json!({"rect":{"x":x,"y":y,"w":300.25,"h":h},
            "padding":{"l":1.25,"t":2.5,"r":3.75,"b":4.125},
            "fill":color(250,240,230,0.333333),
            "borders":[
                if x == 20.125 { json!({"widthPx":0.5,"color":color(1,2,3,1.0)}) } else { Value::Null },
                if y == 120.375 { json!({"widthPx":1.0,"color":color(10,11,12,1.0)}) } else { Value::Null },
                if x == 320.375 { json!({"widthPx":0.75,"color":color(7,8,9,1.0)}) } else { Value::Null },
                {"widthPx":1.25,"color":color(4,5,6,0.5)}],
            "paragraphs":if value.is_empty() { vec![] } else { vec![p] }})
    };
    let table = json!({"kind":"table","columns":[300.25,300.25],"rows":[
        {"heightPx":36.5,"cells":[cell("Head",20.125,120.375,36.5,"left",0.5),cell("Other",320.375,120.375,36.5,"center",5.25)]},
        {"heightPx":40.75,"cells":[cell("Cell",20.125,156.875,40.75,"right",0.5),cell("",320.375,156.875,40.75,"left",0.0)]}
    ]});
    let mut body = vec![
        fragment("body:0", text("Before.")),
        fragment("body:1", table),
        fragment("body:2", text("Between.")),
        fragment("body:3", json!({"kind":"raster"})),
        fragment("body:4", text("After.")),
    ];
    for (f, y) in body.iter_mut().zip([60.25, 120.375, 220.25, 270.0, 400.5]) {
        f["rect"] =
            json!({"x":20.125,"y":y,"w":600.5,"h":if f["id"] == "body:1" {77.25} else {30.5}});
    }
    let mut codes = vec![
        fragment("code:0", text("first code")),
        fragment("code:1", text("second code")),
    ];
    for (f, y) in codes.iter_mut().zip([80.25, 160.75]) {
        f["rect"] = json!({"x":700.125,"y":y,"w":500.25,"h":60.5});
        f["box"] = json!({"fill":color(230,240,250,1.0),"border":{"widthPx":1.25,"color":color(1,2,3,1.0)},"radiusPx":4.5,"ownership":"shape"});
    }
    let mut p = page("mixed", 0, body, codes);
    p["slots"][1]["frame"] = json!({"x":20.125,"y":50,"w":600.5,"h":600});
    p["slots"][2]["frame"] = json!({"x":700.125,"y":50,"w":500.25,"h":600});
    p["slots"][3]["frame"] = json!({"x":30.125,"y":450.25,"w":100.5,"h":50.25});
    p["slots"][3]["fragments"] = json!(["native.png","native.jpg","native.gif","converted.svg","converted.webp","same.png"].iter().enumerate().map(|(i,name)| {
        let content = if i == 3 || i == 4 {json!({"kind":"raster"})} else {json!({"kind":"picture","crop":null,"cornerRadius":{"px":0},"opacity":0.333333,"src":image_src(name)})};
        let mut f = fragment(&format!("image:{i}"),content);
        f["rect"] = json!({"x":30.125 + i as f64 * 110.5,"y":450.25,"w":100.5,"h":50.25});
        f
    }).collect::<Vec<_>>());
    measurement(vec![p])
}

/// Fixture byte reader; selection and deduplication belong to core.
pub fn image_bytes(
    derived: &peitho_core::export::measured::layout::DerivedLayouts,
) -> peitho_core::export::measured::ImageBytes {
    test_support::load_images(derived, read_image_bytes).unwrap()
}

pub fn fixture_image_bytes(name: &str) -> Vec<u8> {
    match std::path::Path::new(name).extension().and_then(|ext| ext.to_str()) {
        Some("jpg" | "jpeg") => include_bytes!("../fixtures/youtube-thumbnail.jpg").to_vec(),
        Some("gif") => b"GIF89a\x01\x00\x01\x00\x80\x00\x00\x00\x00\x00\xff\xff\xff,\x00\x00\x00\x00\x01\x00\x01\x00\x00\x02\x02D\x01\x00;".to_vec(),
        Some("svg") => br#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"></svg>"#.to_vec(),
        _ => capture_png(2, 2, true).bytes().to_vec(),
    }
}

pub fn image_src(name: &str) -> String {
    ResolvedImagePath::from_hashed_asset(name, &fixture_image_bytes(name))
        .unwrap()
        .as_str()
        .to_owned()
}

pub fn read_image_bytes(src: &ResolvedImagePath) -> std::io::Result<Vec<u8>> {
    for name in ["native.png", "same.png", "native.jpg", "native.gif"] {
        if src.as_str() == image_src(name) {
            return Ok(fixture_image_bytes(name));
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::NotFound,
        src.as_str(),
    ))
}

pub const URL_PROBES: [(&str, &str); 11] = [
    (
        "https://example.com/a[1]?q=[x]",
        "https://example.com/a%5B1%5D?q=%5Bx%5D",
    ),
    ("https://example.com/%zz", "https://example.com/%25zz"),
    ("https://example.com/#a#b", "https://example.com/#a%23b"),
    ("https://[::1]:8080/a[1]", "https://[::1]:8080/a%5B1%5D"),
    (
        "https://us%er@example.com/a",
        "https://us%25er@example.com/a",
    ),
    ("https://u:p%@example.com/a", "https://u:p%25@example.com/a"),
    (
        "https://user%41@example.com/a",
        "https://user%41@example.com/a",
    ),
    ("https://u%az@example.com/a", "https://u%25az@example.com/a"),
    ("https://u%@example.com/a", "https://u%25@example.com/a"),
    ("https://example.com/%az", "https://example.com/%25az"),
    ("https://example.com/a%", "https://example.com/a%25"),
];

pub fn links_numbers_notes_source(steps: bool) -> String {
    let probes = URL_PROBES
        .iter()
        .enumerate()
        .map(|(i, (href, _))| format!("[Probe {i}](<{href}>)"))
        .collect::<Vec<_>>()
        .join("  \n");
    format!("---\npage_numbers: current_of_total\npublic_reveal: {}\n---\n# Links\n\n{probes}  \n[Mail](mailto:speaker@example.com)  \n[Relative](../deck)  \n[Fragment](#local)  \n[Unsupported](custom:target)  \n[Duplicate](<https://example.com/a[1]?q=[x]>)\n\n| Link |\n| ---- |\n| [Cell](https://example.com/cell) |\n\n- [List](tel:+1234)\n\n::: {{reveal}}\n\n[Later](https://example.com/later)\n\n:::\n\n```\nCode\n```\n\n<!-- First <&> note\n\nSecond note -->\n\n---\n\n<!-- {{\"page_number\":false}} -->\n# Hidden\n\nNo number.\n\n<!-- Hidden notes -->\n\n---\n\n# Last\n\nNo notes.\n", if steps {"steps"} else {"final"})
}

pub fn links_numbers_notes(steps: bool) -> ExportMeasurement {
    let linked = |text: &str, href: &str| {
        let mut r = run(text);
        r["href"] = json!(href);
        r["style"]["color"] = color(170, 20, 50, 1.0);
        r["style"]["highlight"] = color(250, 240, 20, 1.0);
        r
    };
    let mut p = paragraph("");
    p["runs"] = json!(URL_PROBES
        .iter()
        .enumerate()
        .map(|(i, (href, _))| linked(&format!("Probe {i}"), href))
        .chain([
            linked("Mail", "mailto:speaker@example.com"),
            linked("Relative", "../deck"),
            linked("Fragment", "#local"),
            linked("Unsupported", "custom:target"),
            linked("Duplicate", URL_PROBES[0].0),
        ])
        .collect::<Vec<_>>());
    for (index, run) in p["runs"].as_array_mut().unwrap().iter_mut().enumerate() {
        run["breakBefore"] = json!(usize::from(index > 0));
    }
    let mut cell = paragraph("");
    cell["runs"] = json!([linked("Cell", "https://example.com/cell")]);
    let table = json!({"kind":"table", "columns":[400.0], "rows":[
        {"heightPx":40.0,"cells":[{"rect":{"x":40,"y":420,"w":400,"h":40},"padding":{"l":0,"t":0,"r":0,"b":0},"fill":null,"borders":[null,null,null,null],"paragraphs":[paragraph("Link")]}]},
        {"heightPx":40.0,"cells":[{"rect":{"x":40,"y":460,"w":400,"h":40},"padding":{"l":0,"t":0,"r":0,"b":0},"fill":null,"borders":[null,null,null,null],"paragraphs":[cell]}]},
    ]});
    let mut table = fragment("body:1", table);
    table["rect"] = json!({"x":40,"y":420,"w":400,"h":80});
    let mut list = item("List", 0, false, None);
    list["runs"] = json!([linked("List", "tel:+1234")]);
    let mut list = fragment("body:2", json!({"kind":"text","paragraphs":[list]}));
    list["rect"] = json!({"x":40,"y":530,"w":600,"h":40});
    let mut later = paragraph("");
    later["runs"] = json!([linked("Later", "https://example.com/later")]);
    let mut later = fragment("body:3", json!({"kind":"text","paragraphs":[later]}));
    later["rect"] = json!({"x":40,"y":580,"w":600,"h":40});
    let mut code = paragraph("Code");
    // Measured runs take the same checked hyperlink path even in code.
    code["runs"] = json!([linked("Code", "https://example.com/code")]);
    let mut pages = Vec::new();
    for step in if steps { vec![0, 1] } else { vec![1] } {
        let mut body = vec![
            fragment("body:0", json!({"kind":"text","paragraphs":[p.clone()]})),
            table.clone(),
            list.clone(),
        ];
        if step == 1 {
            body.push(later.clone());
        }
        let mut page = page(
            "links",
            step,
            body,
            vec![fragment(
                "code:0",
                json!({"kind":"text","paragraphs":[code.clone()]}),
            )],
        );
        page["slots"][1]["frame"] = json!({"x":40,"y":100,"w":680,"h":520});
        page["slots"][1]["fragments"][0]["rect"] = json!({"x":40,"y":100,"w":680,"h":272.79});
        page["slots"][2]["frame"] = json!({"x":800,"y":100,"w":400,"h":100});
        page["slots"][2]["fragments"][0]["rect"] = json!({"x":800,"y":100,"w":400,"h":30.31});
        page["pageNumber"] = json!({"rect":{"x":1100.5,"y":680.25,"w":100.25,"h":23.25},"text":{"prefix":"","number":"1","suffix":" / 3"},"style":style(),"align":"right","softWrapped":false,"linePitchPx":23.25});
        pages.push(page);
    }
    pages.push(page(
        "hidden",
        0,
        vec![fragment("body:0", text("No number."))],
        vec![],
    ));
    let mut last = page(
        "last",
        0,
        vec![fragment("body:0", text("No notes."))],
        vec![],
    );
    last["pageNumber"] = json!({"rect":{"x":1090.25,"y":670.5,"w":110.5,"h":25},"text":{"prefix":"","number":"3","suffix":" / 3"},"style":style(),"align":"center","softWrapped":false,"linePitchPx":24.25});
    last["pageNumber"]["style"]["sizePx"] = json!(25.5);
    pages.push(last);
    for page in &mut pages {
        page["slots"][0]["frame"] = json!({"x":40,"y":20,"w":1160,"h":50});
        page["slots"][0]["fragments"][0]["rect"] = json!({"x":40,"y":20,"w":1160,"h":30.31});
        if page["key"] != "links" {
            page["slots"][1]["frame"] = json!({"x":40,"y":100,"w":1160,"h":300});
            page["slots"][1]["fragments"][0]["rect"] = json!({"x":40,"y":100,"w":1160,"h":30.31});
        }
    }
    measurement(pages)
}

pub fn inline_slot_raster_fixture() -> (peitho_core::Deck<peitho_core::Rendered>, ExportMeasurement)
{
    let source = "<!-- {\"key\":\"shared\"} -->\n::: {slot=title}\n\n# First\n\n## Second\n\n:::\n";
    let deck = render_with_layout_sources(
        source,
        "",
        &[(
            "measurement",
            r#"<section><h1><slot name="title" accepts="inline" arity="1..*"></slot></h1></section>"#,
        )],
    );
    let mut value = json!({"key":"shared","step":0,"rootStyle":root_style(),"pageNumber":null,
        "slots":[slot("title",vec![fragment("title:0",json!({"kind":"slotRaster"})),fragment("title:1",json!({"kind":"slotRaster"}))])]});
    value["slots"][0]["raster"] = json!({"rect":rect(),
        "reasons":[{"fragment":"title:1","reason":{"kind":"inlineMidLineWrap"}}]});
    for fragment in value["slots"][0]["fragments"].as_array_mut().unwrap() {
        fragment["rect"] = serde_json::Value::Null;
    }
    let measured = measurement(vec![value]);
    (deck, measured)
}

pub fn fragment_fallback_fixture() -> (peitho_core::Deck<peitho_core::Rendered>, ExportMeasurement)
{
    let source = "---\npublic_reveal: steps\n---\n# Fallbacks\n\nBefore.\n\nMarker.\n\nAfter.\n\n```\nHidden code\n```\n\n::: {reveal}\n\nLater.\n\n:::\n";
    let mut pages = Vec::new();
    for step in 0..=1 {
        let mut body = vec![
            fragment("body:0", text("Before.")),
            fragment(
                "body:1",
                json!({"kind":"raster","reason":{"kind":"fragment","reason":{"kind":"embeddedElement","tag":"svg"}}}),
            ),
            fragment("body:2", text("After.")),
        ];
        if step == 1 {
            body.push(fragment("body:3", text("Later.")));
        }
        let mut hidden = fragment("code:0", json!({"kind":"hidden"}));
        hidden["rect"] = serde_json::Value::Null;
        let mut page = page("fallbacks", step, body, vec![hidden]);
        page["slots"][2]["frame"] = json!({"x":900,"y":500,"w":200,"h":100});
        pages.push(page);
    }
    (render(source), measurement(pages))
}
