//! Public reveal inputs stop at the shared sealed capture boundary. No keyx
//! helper expands pages or reconstructs content from a rendered document.

use super::*;
use crate::source_support as m;
use peitho_core::export::measured::{
    capture::PngImage,
    layout::DerivedLayouts,
    measure::{validate_measurement, ExportMeasurement},
    test_support::CapturePlanTestExt,
    ImageBytes,
};

pub const REVEAL_LAYOUT: &str = r#"<section>
<h1><slot name="title" accepts="inline" arity="1"></slot></h1>
<main><slot name="body" accepts="blocks" arity="0..*"></slot></main>
<aside><slot name="code" accepts="code" arity="0..*"></slot></aside>
</section>"#;

pub const REVEAL_CSS: &str = r#".peitho-slide {
  position: relative; width: 1280px; height: 720px; background: white;
  color: #112233; font: 24px/32px Helvetica; --peitho-emphasis-dim: 0.45;
}
h1, p, pre, code { margin: 0; font: inherit; }
h1 { position: absolute; left: 100px; top: 80px; width: 800px; }
main { position: absolute; left: 100px; top: 200px; width: 800px; }
main p + p { margin-top: 12px; }
aside { position: absolute; left: 100px; top: 400px; width: 800px; }
.code-line { display: inline-block; width: 100%; }
/* A gradient keeps this line's paint in the captured background. */
.code-line[data-emphasis-active] { background-image: linear-gradient(#ffebaf, #ffebaf); }
.peitho-slide[data-peitho-step="0"] h1,
.peitho-slide[data-peitho-step="1"] h1 { left: 40px; }
.peitho-slide[data-peitho-page-number]::after {
  content: attr(data-peitho-page-number); position: absolute;
  left: 1100px; top: 680px; width: 100px; height: 24px;
  line-height: 24px; text-align: right;
}
"#;

const SOURCE: &str = r#"---
layouts: ./reveal.html
css: ./reveal.css
page_numbers: current
public_reveal: final
---
<!-- {"key":"first"} -->
# Reveal

::: {reveal}

First.

:::

::: {reveal}

Second.

:::

<!-- Speaker first.

Speaker third. -->

---

<!-- {"key":"draft","draft":true} -->
# DRAFT_TITLE

DRAFT_BODY

<!-- DRAFT_NOTE -->

---

<!-- {"key":"private","present_only":true} -->
# PRIVATE_TITLE

PRIVATE_BODY

<!-- PRIVATE_NOTE -->

---

<!-- {"key":"skipped","skip":true} -->
# Skipped

Skipped body.

```text {1|2}
alpha()
beta()
```
"#;

pub struct RevealFixture {
    pub output: ProbeOutput,
    pub derived: DerivedLayouts,
    pub measured: ExportMeasurement,
    pub source: String,
    pub document: String,
    pub backgrounds: [Vec<u8>; 3],
}

pub fn reveal_fixture(steps: bool) -> Result<RevealFixture> {
    let source = if steps {
        SOURCE.replace("public_reveal: final", "public_reveal: steps")
    } else {
        SOURCE.to_owned()
    };
    let deck = m::render_with_layout_sources(&source, REVEAL_CSS, &[("reveal", REVEAL_LAYOUT)]);
    let workspace = tempfile::tempdir()?;
    let document = peitho_core::render_export_measure_document(
        &deck.check_stylesheet_imports(workspace.path()),
    )?;
    // Independent browser-wire fixture: measurement validation, not keyx,
    // checks the expected page positions and visible fragment identities.
    let first = if steps { 0 } else { 2 };
    let mut pages = Vec::new();
    for step in first..=2 {
        let title_x = if step == 2 { 100 } else { 40 };
        let mut body = Vec::new();
        if step >= 1 {
            body.push(fragment("body:0", "First.", 100, 200));
        }
        if step == 2 {
            body.push(fragment("body:1", "Second.", 100, 244));
        }
        pages.push(page(
            "first",
            step,
            "1",
            vec![
                slot(
                    "title",
                    vec![fragment("title:0", "Reveal", title_x, 80)],
                    title_x,
                    80,
                    32,
                ),
                slot("body", body, 100, 200, 140),
                m::slot("code", vec![]),
            ],
        ));
    }
    for step in first..=2 {
        let title_x = if step == 2 { 100 } else { 40 };
        let emphasis = if steps { step } else { 0 };
        let mut code = fragment("code:0", "alpha()\nbeta()", 100, 400);
        code["rect"]["h"] = json!(64);
        code["content"]["textEndPx"] = json!(64);
        for (index, run) in code["content"]["paragraphs"][0]["runs"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .enumerate()
        {
            run["style"]["color"]["a"] = json!(if emphasis != 0 && index + 1 != emphasis {
                0.45
            } else {
                1.0
            });
        }
        pages.push(page(
            "skipped",
            step,
            "2",
            vec![
                slot(
                    "title",
                    vec![fragment("title:0", "Skipped", title_x, 80)],
                    title_x,
                    80,
                    32,
                ),
                slot(
                    "body",
                    vec![fragment("body:0", "Skipped body.", 100, 200)],
                    100,
                    200,
                    140,
                ),
                slot("code", vec![code], 100, 400, 64),
            ],
        ));
    }
    let measured = m::measurement(pages);
    let plan = peitho_core::export::measured::test_support::capture_plan(
        validate_measurement(&deck, &measured)?,
        1.0,
    )?;
    let backgrounds = [background(0)?, background(1)?, background(2)?];
    let mut results = m::capture_results(&plan);
    for report in results.fonts.values_mut() {
        for font in &mut report.fonts {
            font.font.family = ("Helvetica").into();
            font.font.custom = false;
        }
    }
    for (id, captured) in &mut results.backgrounds {
        let emphasis = if steps && id.key == "skipped" {
            id.step
        } else {
            0
        };
        captured.png = PngImage::decode(backgrounds[emphasis].clone())?;
        captured.diagnostics.clear();
    }
    let captured = plan.complete(results)?;
    let (derived, _) = peitho_core::export::measured::test_support::derive(&captured)?;
    let images = ImageBytes::load(&captured, m::read_image_bytes)?;
    Ok(RevealFixture {
        output: text_package_from(&images)?,
        derived,
        measured,
        source,
        document,
        backgrounds,
    })
}

fn fragment(id: &str, text: &str, x: usize, y: usize) -> Value {
    let mut fragment = m::fragment(id, m::text(text));
    fragment["rect"] = json!({"x":x,"y":y,"w":800,"h":32});
    fragment["content"]["textEndPx"] = json!(32);
    let paragraph = &mut fragment["content"]["paragraphs"][0];
    paragraph["linePitchPx"] = json!(32);
    for run in paragraph["runs"].as_array_mut().unwrap() {
        run["style"] = style();
    }
    fragment
}

fn slot(name: &str, fragments: Vec<Value>, x: usize, y: usize, h: usize) -> Value {
    let mut slot = m::slot(name, fragments);
    slot["frame"] = json!({"x":x,"y":y,"w":800,"h":h});
    slot
}

fn page(key: &str, step: usize, number: &str, slots: Vec<Value>) -> Value {
    json!({"key":key,"step":step,"slots":slots,
        "rootStyle":{"style":style(),"align":"left","linePitchPx":32},
        "pageNumber":{"rect":{"x":1100,"y":680,"w":100,"h":24},
            "text":{"prefix":"","number":number,"suffix":""},"style":style(),
            "align":"right","linePitchPx":24,"softWrapped":false}})
}

fn style() -> Value {
    let mut style = m::style();
    style["fontFamily"] = json!("Helvetica");
    style["sizePx"] = json!(24);
    style
}

fn background(emphasis: usize) -> Result<Vec<u8>> {
    let mut pixels = vec![255; 1280 * 720 * 3];
    if emphasis > 0 {
        let top = 400 + (emphasis - 1) * 32;
        for y in top..top + 32 {
            for x in 100..900 {
                let offset = (y * 1280 + x) * 3;
                pixels[offset..offset + 3].copy_from_slice(if x < 103 {
                    &[217, 163, 0]
                } else {
                    &[255, 235, 175]
                });
            }
        }
    }
    let mut bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut bytes, 1280, 720);
        encoder.set_color(png::ColorType::Rgb);
        encoder.write_header()?.write_image_data(&pixels)?;
    }
    Ok(bytes)
}
