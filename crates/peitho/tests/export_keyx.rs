use std::{error::Error, io::Cursor};

use serde_json::json;
use sha2::{Digest, Sha256};
use zip::{CompressionMethod, DateTime, ZipArchive};

#[path = "util/keyx_fixtures.rs"]
mod fixtures;
#[path = "util/keyx_package.rs"]
mod keyx_package;
#[path = "util/keyx_schema.rs"]
mod schema;
#[allow(clippy::result_large_err)]
#[path = "../../peitho-core/tests/support/pptx_measure.rs"]
mod source_support;

use keyx_package::KeyxPackage;

#[test]
fn keyx_layout_binding() -> Result<(), Box<dyn Error>> {
    use keyx_package::PlaceholderKind::{DefinedBody, DefinedTitle, Tagged};
    use peitho_core::pptx::capture::DiagnosticKind;

    let images = fixtures::layout_binding_images()?;
    let output = fixtures::layout_binding_package_from(&images)?;
    let package = KeyxPackage::read(&output.bytes)?;
    assert_eq!(
        package.placeholder_kinds("ordered")?,
        [DefinedTitle, DefinedBody, Tagged("image"), Tagged("alpha")]
    );
    // An image before the first text slot must not consume the body role.
    assert_eq!(
        package.placeholder_kinds("untitled")?,
        [Tagged("image"), DefinedBody, Tagged("alpha")]
    );
    assert_eq!(
        package.placeholder_kinds("clash")?,
        [DefinedBody, Tagged("body")]
    );
    assert_eq!(
        package.data_entries_with_bytes(&source_support::fixture_image_bytes("native.png")),
        1
    );
    assert_eq!(
        package.slide_layout_ids()?,
        package.expected_layout_bindings(&["ordered", "untitled", "ordered", "twin", "clash"])?
    );
    package.assert_all_references_resolve()?;
    assert_eq!((package.layout_count(), package.slide_count()), (4, 5));

    let ordered = package.layout_named("ordered")?;
    let twin = package.layout_named("twin")?;
    assert_ne!(ordered["identifier"], twin["identifier"]);
    assert_eq!(ordered["background"], twin["background"]);
    assert!(ordered["background"].is_object());
    assert!(package.main["theme"]["slide_layouts"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|layout| layout["contents"].as_array().unwrap())
        .all(|object| object["placeholder_info"]["tagged"] != "unused"));
    let unfilled: Vec<_> = output
        .diagnostics
        .iter()
        .filter_map(|diagnostic| match &diagnostic.kind {
            DiagnosticKind::UnfilledSlot { layout, slot } => Some((layout.as_str(), slot.as_str())),
            _ => None,
        })
        .collect();
    assert_eq!(
        unfilled,
        [
            ("ordered", "unused"),
            ("untitled", "unused"),
            ("twin", "unused")
        ]
    );

    let first = package.main["slides"][0]["contents"].as_array().unwrap();
    // zeta has two columns: only its first text group inherits. The image
    // slot contains two pictures: only its first picture inherits.
    let sources: Vec<_> = first
        .iter()
        .map(|object| object["source_kind"].as_str().unwrap())
        .collect();
    assert_eq!(
        sources,
        [
            "placeholder",
            "placeholder",
            "user",
            "placeholder",
            "user",
            "placeholder"
        ]
    );
    for (slide_index, expected_title) in [(0, "First"), (2, "Again"), (3, "Twin")] {
        assert_eq!(
            package.main["slides"][slide_index]["contents"][0]["object"]["textbox"]["text"]
                ["paragraphs"][0]["contents"][0]["run"]["string"],
            expected_title
        );
    }
    assert_eq!(output.bytes, fixtures::layout_binding_package()?.bytes);
    // Independently read PowerPoint's transforms from the very same sealed
    // capture, checking layout order and both inherited and free geometry.
    let pptx = peitho_core::pptx::build(&images)?;
    assert_eq!(output.diagnostics, pptx.diagnostics);
    let mut zip = ZipArchive::new(Cursor::new(pptx.bytes))?;
    for (part, keyx) in (0..4)
        .map(|index| {
            (
                format!("ppt/slideLayouts/slideLayout{}.xml", index + 1),
                &package.main["theme"]["slide_layouts"][index],
            )
        })
        .chain((0..5).map(|index| {
            (
                format!("ppt/slides/slide{}.xml", index + 1),
                &package.main["slides"][index],
            )
        }))
    {
        let mut xml = String::new();
        std::io::Read::read_to_string(&mut zip.by_name(&part)?, &mut xml)?;
        let doc = roxmltree::Document::parse(&xml)?;
        let pptx_shapes: Vec<_> = doc
            .descendants()
            .filter(|node| matches!(node.tag_name().name(), "sp" | "pic"))
            .collect();
        let objects = keyx["contents"].as_array().unwrap();
        assert_eq!(
            pptx_shapes.len(),
            objects.len(),
            "{part}: same group partition"
        );
        for (pptx_shape, object) in pptx_shapes.into_iter().zip(objects) {
            if let Some(transform) = pptx_shape
                .descendants()
                .find(|node| node.has_tag_name("xfrm"))
            {
                let off = transform
                    .children()
                    .find(|node| node.has_tag_name("off"))
                    .unwrap();
                let ext = transform
                    .children()
                    .find(|node| node.has_tag_name("ext"))
                    .unwrap();
                let value = |node: roxmltree::Node<'_, '_>, field: &str| -> f64 {
                    node.attribute(field).unwrap().parse::<f64>().unwrap() / 12700.0
                };
                let kind = if object["object"].get("image").is_some() {
                    "image"
                } else {
                    "textbox"
                };
                assert_eq!(
                    object["object"][kind]["geometry"],
                    json!({
                        "position": {"x":value(off, "x"), "y":value(off, "y")},
                        "size": {"width":value(ext, "cx"), "height":value(ext, "cy")},
                    }),
                    "{part}: same checked EMU geometry"
                );
            }
        }
    }
    fixtures::retain("layouts.keyx", &output.bytes)?;
    Ok(())
}

#[test]
fn keyx_schema_warm_cache() -> Result<(), Box<dyn Error>> {
    schema::load_pinned()?;
    Ok(())
}

#[test]
fn keyx_schema_emitted_packages() -> Result<(), Box<dyn Error>> {
    let schemas = schema::load_pinned()?;
    for bytes in fixtures::completed_packages()? {
        schemas.validate(&KeyxPackage::read(&bytes)?)?;
    }
    let bytes = fixtures::minimal_title_package()?;
    let mut invalid_manifest = KeyxPackage::read(&bytes)?;
    invalid_manifest.manifest["package_version"] = json!("invalid");
    let mut invalid_preset = KeyxPackage::read(&bytes)?;
    invalid_preset.presets[1]
        .as_object_mut()
        .unwrap()
        .remove("identifier");
    for (package, instance_pointer, schema_pointer) in [
        (
            fixtures::missing_required_field_package()?,
            "main.json#/slide_size",
            "Size.schema.json#/required",
        ),
        (
            fixtures::invalid_enum_package()?,
            "main.json#/slides/0/contents/0/source_kind",
            "SlideObject.SourceKind.schema.json#/oneOf",
        ),
        (
            invalid_manifest,
            "manifest.json#/package_version",
            "Manifest.schema.json#/properties/package_version/pattern",
        ),
        (
            invalid_preset,
            "presets.json#/1",
            "Preset.schema.json#/required",
        ),
    ] {
        let error = schemas.validate(&package).unwrap_err().to_string();
        assert!(error.contains(&format!("{instance_pointer}: ")), "{error}");
        assert!(error.contains(schema_pointer), "{error}");
    }

    for (index, preset) in KeyxPackage::read(&bytes)?
        .presets
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
    {
        let mut package = KeyxPackage::read(&bytes)?;
        let (field, schema_pointer) = if preset["properties"].get("stroke").is_some() {
            (
                "stroke",
                "Stylesheet.ShapeStyle.ShapeProperties.schema.json#/properties/stroke/oneOf",
            )
        } else {
            (
                "alignment",
                "ParagraphProperties.schema.json#/properties/alignment/oneOf",
            )
        };
        package.presets[index]["properties"][field] = json!(42);
        let error = schemas.validate(&package).unwrap_err().to_string();
        assert!(
            error.contains(&format!("presets.json#/{index}/properties/{field}: ")),
            "{error}"
        );
        assert!(error.contains(schema_pointer), "{error}");
    }

    let mut orphan = KeyxPackage::read(&bytes)?;
    orphan
        .presets
        .as_array_mut()
        .unwrap()
        .push(json!({"identifier": "unused", "properties": {}}));
    let error = schemas.validate(&orphan).unwrap_err().to_string();
    assert!(error.contains("presets.json#/2"), "{error}");
    assert!(error.contains("never referenced"), "{error}");

    let mut unknown_site = KeyxPackage::read(&bytes)?;
    unknown_site.main["preset_identifier"] = unknown_site.presets[0]["identifier"].clone();
    let error = schemas.validate(&unknown_site).unwrap_err().to_string();
    assert!(error.contains("main.json#/preset_identifier"), "{error}");
    assert!(error.contains("unsupported reference site"), "{error}");

    let mut nested_unknown_site = KeyxPackage::read(&bytes)?;
    nested_unknown_site.presets[0]["properties"]["unknown/site"] =
        json!({"preset_identifier": nested_unknown_site.presets[1]["identifier"]});
    let error = schemas
        .validate(&nested_unknown_site)
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("presets.json#/0/properties/unknown~1site/preset_identifier"),
        "{error}"
    );
    assert!(error.contains("unsupported reference site"), "{error}");

    let mut parent_chain = KeyxPackage::read(&bytes)?;
    let paragraph_index = parent_chain
        .presets
        .as_array()
        .unwrap()
        .iter()
        .position(|p| p["properties"].get("character_properties").is_some())
        .unwrap();
    parent_chain.presets[paragraph_index]["parent_identifier"] = json!("parent");
    parent_chain
        .presets
        .as_array_mut()
        .unwrap()
        .push(json!({"identifier": "parent", "properties": {}}));
    schemas.validate(&parent_chain)?;
    parent_chain.presets[2]["properties"]["alignment"] = json!(42);
    let error = schemas.validate(&parent_chain).unwrap_err().to_string();
    assert!(
        error.contains("presets.json#/2/properties/alignment"),
        "{error}"
    );
    assert!(
        error.contains("ParagraphProperties.schema.json#/properties/alignment/oneOf"),
        "{error}"
    );

    let textbox_index = KeyxPackage::read(&bytes)?
        .presets
        .as_array()
        .unwrap()
        .iter()
        .position(|p| p["properties"].get("stroke").is_some())
        .unwrap();
    let mut regressions = Vec::new();
    let mut reject =
        |package: &KeyxPackage, pointer: &str, message: &str| match schemas.validate(package) {
            Ok(()) => regressions.push(format!("{pointer}: unexpectedly accepted")),
            Err(error) => {
                let error = error.to_string();
                if !error.contains(pointer) || !error.contains(message) {
                    regressions.push(format!("{pointer}: missing diagnostic {message:?}"));
                }
            }
        };
    let mut preset_sibling = KeyxPackage::read(&bytes)?;
    preset_sibling.presets[0]["extra"] =
        json!({"preset_identifier": preset_sibling.presets[0]["identifier"]});
    reject(
        &preset_sibling,
        "presets.json#/0/extra/preset_identifier",
        "unsupported reference site",
    );
    let mut manifest_reference = KeyxPackage::read(&bytes)?;
    manifest_reference.manifest["extra"] =
        json!({"preset_identifier": manifest_reference.presets[0]["identifier"]});
    reject(
        &manifest_reference,
        "manifest.json#/extra/preset_identifier",
        "unsupported reference site",
    );
    for site in [
        "/slides/0/contents/0/object/textbox/text/paragraphs/0",
        "/slides/0/contents/0/object/textbox/text/paragraphs/0/contents/0/run",
    ] {
        let mut unsupported = KeyxPackage::read(&bytes)?;
        let id = unsupported.presets[paragraph_index]["identifier"].clone();
        unsupported.main.pointer_mut(site).unwrap()["preset_identifier"] = id;
        reject(
            &unsupported,
            &format!("main.json#{site}/preset_identifier"),
            "unsupported reference site",
        );
    }
    for field in ["following_style", "list_style"] {
        let mut unsupported = KeyxPackage::read(&bytes)?;
        unsupported.presets[paragraph_index]["properties"][field] =
            unsupported.presets[paragraph_index]["identifier"].clone();
        reject(
            &unsupported,
            &format!("presets.json#/{paragraph_index}/properties/{field}"),
            "unsupported reference site",
        );
    }

    let mut multiple_kinds = KeyxPackage::read(&bytes)?;
    multiple_kinds.main["slides"][0]["contents"][0]["object"]["textbox"]["text"]["paragraphs"][0]
        ["style"] =
        json!({"preset_identifier": multiple_kinds.presets[textbox_index]["identifier"]});
    reject(
        &multiple_kinds,
        &format!("presets.json#/{textbox_index}"),
        "used as more than one kind",
    );

    let mut deep_enum = KeyxPackage::read(&bytes)?;
    let leaf =
        "/slides/0/contents/0/object/textbox/text/paragraphs/0/contents/0/run/style/underline";
    deep_enum.main["slides"][0]["contents"][0]["object"]["textbox"]["text"]["paragraphs"][0]
        ["contents"][0]["run"]["style"] = json!({"underline": "invalid"});
    let text = "large-instance-🦀".repeat(200);
    deep_enum.main["slides"][0]["contents"][0]["object"]["textbox"]["text"]["paragraphs"][0]
        ["contents"][0]["run"]["string"] = json!(text);
    let error = schemas.validate(&deep_enum).unwrap_err().to_string();
    if !error.lines().any(|line| {
        line.starts_with(&format!("main.json#{leaf}: "))
            && line.contains("CharacterProperties.UnderlineType.schema.json#")
    }) {
        regressions.push("nested union error lost its leaf instance/schema pointers".to_owned());
    }
    if error.contains(&text) {
        regressions.push("union error dumped the whole large instance".to_owned());
    }
    assert!(regressions.is_empty(), "{}", regressions.join("\n"));
    Ok(())
}

#[test]
fn keyx_broken_probe_packages() -> Result<(), Box<dyn Error>> {
    let schemas = schema::load_pinned()?;
    for (name, bytes) in fixtures::broken_probe_packages()? {
        let package = KeyxPackage::read(&bytes)?;
        let (pointer, message) = match name {
            "broken-preset.keyx" => (
                "main.json#/slides/0/contents/0/object/textbox/preset_identifier",
                "missing preset target",
            ),
            "broken-layout.keyx" => ("main.json#/slides/0/layout", "missing layout target"),
            "broken-resource.keyx" => (
                "main.json#/slides/0/background/standard/image/resource/indirect/filename",
                "missing resource target",
            ),
            "broken-style.keyx" => {
                package.assert_all_references_resolve()?;
                let error = schemas.validate(&package).unwrap_err().to_string();
                assert!(
                    error.contains("main.json#/slides/0/contents/0/object/textbox/text/paragraphs/0/contents/0/run/style/underline: "),
                    "{name}: {error}"
                );
                assert!(
                    error.contains("CharacterProperties.UnderlineType.schema.json#"),
                    "{name}: {error}"
                );
                continue;
            }
            _ => panic!("unexpected broken probe {name}"),
        };
        let error = package
            .assert_all_references_resolve()
            .unwrap_err()
            .to_string();
        assert!(error.contains(&format!("{pointer}: ")), "{name}: {error}");
        assert!(error.contains(message), "{name}: {error}");
    }
    Ok(())
}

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
