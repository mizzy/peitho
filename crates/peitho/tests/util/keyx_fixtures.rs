use std::{
    env, fs,
    path::{Path, PathBuf},
};

use peitho_core::keyx::test_support::{
    FramePt, Package, ParagraphStyle, RgbColor, SizePt, TextLayout,
};
use serde_json::json;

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
    Ok(vec![minimal_title_package()?])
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
