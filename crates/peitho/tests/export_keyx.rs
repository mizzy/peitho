use std::{error::Error, io::Cursor};

use serde_json::json;
use sha2::{Digest, Sha256};
use zip::{CompressionMethod, DateTime, ZipArchive};

#[path = "util/keyx_fixtures.rs"]
mod fixtures;
#[path = "util/keyx_package.rs"]
mod keyx_package;
#[allow(clippy::result_large_err)]
#[path = "../../peitho-core/tests/support/pptx_measure.rs"]
mod source_support;

use keyx_package::KeyxPackage;

#[test]
fn keyx_minimal_package() -> Result<(), Box<dyn Error>> {
    let bytes = fixtures::minimal_title_package()?;
    let package = KeyxPackage::read(&bytes)?;
    package.assert_all_references_resolve()?;
    assert_eq!((package.layout_count(), package.slide_count()), (1, 1));
    assert_eq!(bytes, fixtures::minimal_title_package()?);
    assert_eq!(
        Sha256::digest(&bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>(),
        "980d208722def42eea3cc154b41de5ad2e30cb0e05165cf952fe98b24d3098b9"
    );

    let mut archive = ZipArchive::new(Cursor::new(&bytes))?;
    let names: Vec<_> = (0..archive.len())
        .map(|i| {
            let entry = archive.by_index(i).unwrap();
            assert_eq!(entry.compression(), CompressionMethod::Deflated);
            assert_eq!(entry.last_modified(), Some(DateTime::default()));
            assert_eq!(entry.unix_mode().unwrap() & 0o777, 0o644);
            entry.name().to_owned()
        })
        .collect();
    assert_eq!(names, ["main.json", "manifest.json", "presets.json"]);
    assert_eq!(package.manifest, json!({"package_version": "1.0"}));
    assert_eq!(
        package.main["slide_size"],
        json!({"width": 960.0, "height": 540.0})
    );

    let layout = &package.main["theme"]["slide_layouts"][0];
    let slide = &package.main["slides"][0];
    assert_eq!(layout["name"], "minimal");
    assert_eq!(slide["layout"], layout["identifier"]);
    for owner in [layout, slide] {
        let contents = owner["contents"].as_array().unwrap();
        assert_eq!(contents.len(), 1);
        let title = &contents[0];
        assert_eq!(title["source_kind"], "placeholder");
        assert_eq!(
            title["placeholder_info"],
            json!({"defined": {"kind": "title"}})
        );
        let textbox = &title["object"]["textbox"];
        assert_eq!(
            textbox["geometry"],
            json!({
                "position": {"x": 54.0, "y": 48.0},
                "size": {"width": 852.0, "height": 44.0}
            })
        );
        assert_eq!(
            textbox["text"]["paragraphs"][0]["contents"],
            json!([
                {"run": {"string": "Title"}}
            ])
        );
    }
    let layout_box = &layout["contents"][0]["object"]["textbox"];
    let slide_box = &slide["contents"][0]["object"]["textbox"];
    assert_eq!(
        slide_box["preset_identifier"],
        layout_box["preset_identifier"]
    );
    assert!(slide.get("background").is_none());
    assert!(slide.get("note").is_none());

    let presets = package.presets.as_array().unwrap();
    assert_eq!(presets.len(), 2);
    let textbox_style = presets
        .iter()
        .find(|p| p["identifier"] == slide_box["preset_identifier"])
        .unwrap();
    assert_eq!(textbox_style["properties"]["stroke"], "empty");
    assert_eq!(textbox_style["properties"].get("fill"), Some(&json!(null)));
    assert_eq!(
        textbox_style["properties"]["layout_properties"],
        json!({
            "padding": {"left": 0.0, "top": 0.0, "right": 0.0, "bottom": 0.0},
            "vertical_alignment": "top", "shrink_to_fit": false
        })
    );
    let paragraph_id = &textbox_style["properties"]["paragraph_properties"]["preset_identifier"];
    let paragraph = presets
        .iter()
        .find(|p| &p["identifier"] == paragraph_id)
        .unwrap();
    assert_eq!(
        paragraph["properties"]["character_properties"]["font_size"],
        42.0
    );
    assert_eq!(
        paragraph["properties"]["character_properties"]["font_name"],
        "Helvetica-Bold"
    );
    fixtures::retain("minimal.keyx", &bytes)?;
    fixtures::retain_minimal_source()?;
    Ok(())
}

#[test]
fn keyx_retained_minimal_source_builds_with_core() {
    let deck = source_support::render_with_layout_sources(
        fixtures::MINIMAL_DECK,
        fixtures::MINIMAL_CSS,
        &[("minimal", fixtures::MINIMAL_LAYOUT)],
    );
    assert_eq!(deck.slide_count(), 1);
    assert!(deck.slides()[0].html().contains(">Title<"));
}
