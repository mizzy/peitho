use std::{
    env, fs,
    io::{Cursor, Read, Write},
    path::{Path, PathBuf},
};

use peitho_core::keyx::test_support::{
    FramePt, Package, ParagraphStyle, ProbeOutput, RgbColor, SizePt, TextLayout,
};
use serde_json::{json, Value};
use zip::{write::SimpleFileOptions, ZipArchive, ZipWriter};

use crate::keyx_package::KeyxPackage;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub fn minimal_title_package() -> Result<Vec<u8>> {
    Ok(Package::build(SizePt::new(960.0, 540.0)?, |mut p| {
        let paragraph = p.add_paragraph_preset(ParagraphStyle::new(
            "Helvetica-Bold",
            42.0,
            true,
            RgbColor::new(0.09, 0.09, 0.09)?,
        )?);
        let textbox = p.add_textbox_preset(paragraph, TextLayout::new(0.0, false)?);
        let layout = p.add_layout("minimal")?;
        let title =
            p.add_title_placeholder(layout, textbox, FramePt::new(54.0, 48.0, 852.0, 44.0)?)?;
        p.add_slide(layout).fill_text(title, "Title")?;
        p.finish()
    })?)
}

pub fn completed_packages() -> Result<Vec<Vec<u8>>> {
    Ok(vec![
        minimal_title_package()?,
        layout_binding_package()?.bytes,
    ])
}

pub fn layout_binding_package() -> Result<ProbeOutput> {
    let images = layout_binding_images()?;
    layout_binding_package_from(&images)
}

pub fn layout_binding_package_from(images: &peitho_core::pptx::ImageBytes) -> Result<ProbeOutput> {
    let placeholder = peitho_core::pptx::design::PngBytes::new(
        crate::source_support::fixture_image_bytes("native.png"),
    )?;
    Ok(peitho_core::keyx::test_support::layout_probe(
        images,
        &placeholder,
    )?)
}

pub fn layout_binding_images() -> Result<peitho_core::pptx::ImageBytes> {
    use crate::source_support as m;
    use peitho_core::pptx::{
        capture::CapturePlan, design::Typeface, measure::validate_measurement,
        test_support::CapturePlanTestExt, ImageBytes,
    };

    let ordered = r#"<section>
<slot name="title" accepts="inline" arity="1"></slot>
<slot name="zeta" accepts="blocks" arity="1..*"></slot>
<slot name="image" accepts="image" arity="1..*"></slot>
<slot name="alpha" accepts="blocks" arity="1..*"></slot>
<slot name="unused" accepts="blocks" arity="0..*"></slot>
</section>"#;
    let untitled = r#"<section>
<slot name="image" accepts="image" arity="1..*"></slot>
<slot name="zeta" accepts="blocks" arity="1..*"></slot>
<slot name="alpha" accepts="blocks" arity="1..*"></slot>
<slot name="unused" accepts="blocks" arity="0..*"></slot>
</section>"#;
    let clash = r#"<section>
<slot name="zeta" accepts="blocks" arity="1..*"></slot>
<slot name="body" accepts="blocks" arity="1..*"></slot>
</section>"#;
    let mut source = String::new();
    let mut pages = Vec::new();
    for (index, (layout, key, title)) in [
        ("ordered", "first", Some("First")),
        ("untitled", "without-title", None),
        ("ordered", "again", Some("Again")),
        ("twin", "twin", Some("Twin")),
        ("clash", "clash", None),
    ]
    .into_iter()
    .enumerate()
    {
        if index > 0 {
            source.push_str("\n---\n\n");
        }
        source.push_str(&format!(
            "<!-- {{\"layout\":\"{layout}\",\"key\":\"{key}\"}} -->\n"
        ));
        if let Some(title) = title {
            source.push_str(&format!("# {title}\n\n"));
        }
        source.push_str(if layout == "clash" {
            "::: {slot=zeta}\n\nZeta.\n\n:::\n\n::: {slot=body}\n\nBody.\n\n:::\n"
        } else {
            "::: {slot=zeta}\n\nBefore.\n\nAfter.\n\n:::\n\n![First image](native.png)\n\n![Second image](same.png)\n\n::: {slot=alpha}\n\nAlpha.\n\n:::\n"
        });
        let picture = |id: &str, name: &str, x: f64, y: f64| {
            let mut f = m::fragment(
                id,
                json!({"kind":"picture", "src":m::image_src(name),
                "crop":null, "cornerRadius":{"px":0}, "opacity":1.0}),
            );
            f["rect"] = json!({"x":x,"y":y,"w":120,"h":60});
            f
        };
        let text_slot = |name: &str, text: &str, x: f64, y: f64| {
            let mut f = m::fragment(&format!("{name}:0"), m::text(text));
            f["rect"] = json!({"x":x,"y":y,"w":600,"h":40});
            let mut slot = m::slot(name, vec![f]);
            slot["frame"] = json!({"x":x,"y":y,"w":600,"h":100});
            slot
        };
        if layout == "clash" {
            let slots = vec![
                text_slot("zeta", "Zeta.", 40.0, 160.0),
                text_slot("body", "Body.", 40.0, 460.0),
            ];
            pages.push(json!({"key":key,"step":0,"rootStyle":m::root_style(),"pageNumber":null,"slots":slots}));
            continue;
        }
        let mut zeta = text_slot("zeta", "Before.", 40.0, 160.0);
        zeta["fragments"][0]["rect"]["w"] = json!(250);
        let mut after = m::fragment("zeta:1", m::text("After."));
        after["rect"] = json!({"x":360,"y":160,"w":250,"h":40});
        after["content"]["paragraphs"][0]["marginLeftPx"] = json!(320);
        zeta["fragments"].as_array_mut().unwrap().push(after);
        zeta["frame"]["h"] = json!(220);
        let image = m::slot(
            "image",
            vec![
                picture("image:0", "native.png", 700.0, 160.0),
                picture("image:1", "same.png", 860.0, 160.0),
            ],
        );
        let alpha = text_slot("alpha", "Alpha.", 40.0, 460.0);
        let unused = m::slot("unused", vec![]);
        let mut slots = if let Some(title) = title {
            vec![
                text_slot("title", title, 40.0, 40.0),
                zeta,
                image,
                alpha,
                unused,
            ]
        } else {
            vec![image, zeta, alpha, unused]
        };
        if index == 2 {
            // A keyed title and first-image placement differ from the modal
            // layout; the handles must survive these per-page transforms.
            for rect in ["frame", "fragments/0/rect"] {
                let rect = slots[0].pointer_mut(&format!("/{rect}")).unwrap();
                rect["x"] = json!(56);
                rect["y"] = json!(80);
            }
            slots[2]["fragments"][0]["rect"]["x"] = json!(716);
            slots[2]["fragments"][0]["rect"]["y"] = json!(200);
        }
        pages.push(
            json!({"key":key,"step":0,"rootStyle":m::root_style(),"pageNumber":null,"slots":slots}),
        );
    }
    let deck = m::render_with_layout_sources(
        &source,
        "",
        &[
            ("ordered", ordered),
            ("untitled", untitled),
            ("twin", ordered),
            ("clash", clash),
        ],
    );
    let measured = m::measurement(pages);
    let plan = CapturePlan::new(validate_measurement(&deck, &measured)?, 1.0)?;
    let mut results = m::capture_results(&plan);
    for report in results.fonts.values_mut() {
        for font in &mut report.fonts {
            font.font.family = Typeface::new("Helvetica")?;
            font.font.custom = false;
        }
    }
    for background in results.backgrounds.values_mut() {
        background.diagnostics.clear();
    }
    let captured = plan.complete(results)?;
    Ok(ImageBytes::load(&captured, m::read_image_bytes)?)
}

// Deliberately bypass the emitter's typed handles. These are the four JSON
// mutations measured in Keynote 16 on 2026-12-08, not valid export fixtures.
pub fn broken_probe_packages() -> Result<Vec<(&'static str, Vec<u8>)>> {
    let valid = minimal_title_package()?;
    retain("minimal.keyx", &valid)?;
    retain_minimal_source()?;
    let mutations = [
        (
            "broken-preset.keyx",
            "/slides/0/contents/0/object/textbox/preset_identifier",
            json!("no-such-preset"),
        ),
        (
            "broken-layout.keyx",
            "/slides/0/layout",
            json!("no-such-layout"),
        ),
        (
            "broken-resource.keyx",
            "/slides/0/background",
            json!({"standard": {"image": {
                "resource": {"indirect": {"filename": "missing.png"}},
                "technique": "stretch"
            }}}),
        ),
        (
            "broken-style.keyx",
            "/slides/0/contents/0/object/textbox/text/paragraphs/0/contents/0/run/style",
            json!({"underline": "wavy-bogus"}),
        ),
    ];
    mutations
        .into_iter()
        .map(|(name, pointer, value)| {
            let bytes = edit_main_json(&valid, |main| {
                let (parent, field) = pointer.rsplit_once('/').unwrap();
                let object = main
                    .pointer_mut(parent)
                    .and_then(Value::as_object_mut)
                    .ok_or_else(|| format!("probe mutation parent missing: main.json#{parent}"))?;
                object.insert(field.to_owned(), value);
                Ok(())
            })?;
            retain(name, &bytes)?;
            Ok((name, bytes))
        })
        .collect()
}

fn edit_main_json(bytes: &[u8], edit: impl FnOnce(&mut Value) -> Result<()>) -> Result<Vec<u8>> {
    let mut archive = ZipArchive::new(Cursor::new(bytes))?;
    let mut main: Value = serde_json::from_reader(archive.by_name("main.json")?)?;
    edit(&mut main)?;
    let mut output = ZipWriter::new(Cursor::new(Vec::new()));
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index)?;
        let options = SimpleFileOptions::default()
            .compression_method(entry.compression())
            .last_modified_time(entry.last_modified().unwrap_or_default())
            .unix_permissions(entry.unix_mode().unwrap_or(0o644));
        if entry.is_dir() {
            output.add_directory(entry.name(), options)?;
        } else {
            output.start_file(entry.name(), options)?;
            if entry.name() == "main.json" {
                serde_json::to_writer(&mut output, &main)?;
            } else {
                let mut content = Vec::new();
                entry.read_to_end(&mut content)?;
                output.write_all(&content)?;
            }
        }
    }
    Ok(output.finish()?.into_inner())
}

pub fn invalid_enum_package() -> Result<KeyxPackage> {
    let mut package = KeyxPackage::read(&minimal_title_package()?)?;
    package.main["slides"][0]["contents"][0]["source_kind"] = json!("invalid");
    Ok(package)
}

pub fn missing_required_field_package() -> Result<KeyxPackage> {
    let mut package = KeyxPackage::read(&minimal_title_package()?)?;
    package.main["slide_size"]
        .as_object_mut()
        .unwrap()
        .remove("width");
    Ok(package)
}

fn artifact_dir() -> Option<PathBuf> {
    env::var_os("KEYX_ARTIFACT_DIR").map(|directory| {
        let directory = PathBuf::from(directory);
        if directory.is_absolute() {
            directory
        } else {
            // Cargo starts this test in crates/peitho. Documented artifact
            // paths are relative to the workspace, regardless of that cwd.
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .ancestors()
                .nth(2)
                .expect("the Peitho crate is inside the workspace")
                .join(directory)
        }
    })
}

pub fn retain(name: &str, bytes: &[u8]) -> Result<()> {
    if let Some(directory) = artifact_dir() {
        fs::create_dir_all(&directory)?;
        fs::write(directory.join(name), bytes)?;
    }
    Ok(())
}

// 1 CSS px = 0.75 pt at export. The 1280x720 canvas and these CSS
// coordinates become the 960x540 pt package and its (54,48,852,44) frame.
pub const MINIMAL_DECK: &str = "---\naspect_ratio: 16:9\nresolution: 1280x720\n---\n\n# Title\n";
pub const MINIMAL_LAYOUT: &str = r#"<section class="minimal">
  <h1><slot name="title" accepts="inline" arity="1"></slot></h1>
</section>
"#;
pub const MINIMAL_CSS: &str = r#".peitho-slide {
  position: relative;
  box-sizing: border-box;
  width: var(--peitho-canvas-width, 1280px);
  height: var(--peitho-canvas-height, 720px);
  overflow: hidden;
  background: white;
  color: rgb(9% 9% 9%);
  font-family: "Helvetica";
}
.minimal h1 {
  position: absolute;
  box-sizing: border-box;
  left: 72px;
  top: 64px;
  width: 1136px;
  height: calc(176px / 3);
  margin: 0;
  padding: 0;
  font-size: 56px;
  font-weight: 700;
  line-height: calc(176px / 3);
  text-align: left;
}
"#;

pub fn retain_minimal_source() -> Result<()> {
    if let Some(directory) = artifact_dir() {
        let source = directory.join("minimal-source");
        fs::create_dir_all(source.join("layouts"))?;
        fs::create_dir_all(source.join("css"))?;
        fs::write(source.join("deck.md"), MINIMAL_DECK)?;
        fs::write(source.join("layouts/minimal.html"), MINIMAL_LAYOUT)?;
        fs::write(source.join("css/minimal.css"), MINIMAL_CSS)?;
    }
    Ok(())
}
