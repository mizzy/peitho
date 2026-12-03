#![allow(dead_code)]

use peitho_core::{
    code_images::{EmbedRenderParams, EmbedRenderer, OEmbedFetcher, SvgRunner},
    domain::CodeImageCommand,
    highlight::Highlighter,
    pptx::measure::PptxMeasurement,
    Audience, Deck, EditAnnotations, LayoutAssets, Rendered, ResolvedImageAsset, ResolvedImagePath,
    ThemeCss,
};
use serde_json::{json, Value};

use peitho_core::pptx::capture::{
    BackgroundPng, CaptureOperation, CapturePlan, CaptureResults, FontProbeReport, FontScript,
    FontUsage, PngImage, PptxCaptureClip, PptxDecorationDiagnostic, PptxDecorationKind, RasterPng,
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

pub fn render_with_layouts(source: &str, css: &str, names: &[&str]) -> Deck<Rendered> {
    render_with_layout_sources(
        source,
        css,
        &names
            .iter()
            .map(|name| {
                (
                    *name,
                    r#"<section class="slide">
<h1><slot name="title" accepts="inline" arity="1"></slot></h1>
<slot name="body" accepts="blocks" arity="0..*"></slot>
<slot name="code" accepts="code" arity="0..*"></slot>
<slot name="image" accepts="image" arity="0..*"></slot>
</section>"#,
                )
            })
            .collect::<Vec<_>>(),
    )
}

pub fn render_with_layout_sources(
    source: &str,
    css: &str,
    layouts: &[(&str, &str)],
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
        &NoExternal,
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
            dist_rel: ResolvedImagePath::from_hashed_asset("0123456789abcdef", basename).unwrap(),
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

pub fn measurement(mut pages: Vec<Value>) -> PptxMeasurement {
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

pub const BASELINE: &str =
    "# Intro\n\nBefore.\n\n```rust\nfn main() {}\n```\n\nAfter.\n\n---\n\n# Closing\n\nDone.\n";

pub fn baseline() -> PptxMeasurement {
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

pub fn capture_results(plan: &CapturePlan<'_>) -> CaptureResults {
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
                            font: peitho_core::pptx::measure::ResolvedFont {
                                family: peitho_core::pptx::design::Typeface::new(name).unwrap(),
                                custom: probe.id.script == FontScript::Latin,
                            },
                            glyph_count: 12,
                        }],
                    },
                );
            }
            CaptureOperation::Raster(raster) => {
                results.rasters.insert(
                    raster.id.clone(),
                    RasterPng {
                        clip: PptxCaptureClip {
                            x: 16.0,
                            y: 32.0,
                            width: 620.0,
                            height: 120.0,
                        },
                        png: capture_png(620, 120, true),
                    },
                );
            }
            CaptureOperation::Background(background) => {
                results.backgrounds.insert(
                    background.id.clone(),
                    BackgroundPng {
                        clip: PptxCaptureClip {
                            x: 0.0,
                            y: 0.0,
                            width: 1280.0,
                            height: 720.0,
                        },
                        png: capture_png(1280, 720, false),
                        diagnostics: vec![PptxDecorationDiagnostic {
                            key: background.id.key.clone(),
                            step: background.id.step,
                            slot: Some("body".into()),
                            fragment: Some("body:0".into()),
                            kind: PptxDecorationKind::Gradient,
                            detail: None,
                        }],
                    },
                );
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

pub fn rich() -> PptxMeasurement {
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
            json!({"kind": "picture", "src": "assets/0123456789abcdef-native.png"})
        ),
        fragment("image:1", json!({"kind": "raster"})),
        fragment("image:2", json!({"kind": "raster"})),
    ]);
    p["pageNumber"] = json!({"rect": rect(), "text": "1 / 1", "style": style(), "align":"right", "linePitchPx":23.25});
    measurement(vec![p])
}
