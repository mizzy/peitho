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
fn keyx_rejects_text_owned_by_later_tasks() -> Result<(), Box<dyn Error>> {
    use peitho_core::keyx::test_support::ProbeError;
    for (kind, task) in [
        ("list", "task 7"),
        ("link", "task 8"),
        ("underline", "task 6"),
        ("strike", "task 6"),
        ("baseline", "task 6"),
        ("highlight", "task 6"),
        ("code", "task 6"),
        ("box", "task 6"),
        ("decoration", "task 6"),
        ("bullet-color", "task 7"),
        ("font-pair", "Issue #867"),
    ] {
        let result = fixtures::unsupported_text_package(kind);
        let error = match result {
            Ok(_) => panic!("silently emitted unsupported {kind}"),
            Err(error) => error,
        };
        let probe = error
            .downcast_ref::<ProbeError>()
            .ok_or_else(|| format!("{kind}: {error}"))?;
        assert!(
            matches!(probe, ProbeError::UnsupportedContent { .. }),
            "{kind}: {error}"
        );
        assert!(error.to_string().contains(task), "{kind}: {error}");
        if kind == "bullet-color" {
            assert!(error.to_string().contains("bullet colors"), "{error}");
        }
    }
    Ok(())
}

#[test]
fn keyx_audits_nonemitted_and_picture_fragments() -> Result<(), Box<dyn Error>> {
    for (kind, fragment, property) in [
        ("empty-code", "code:0", "code boxes"),
        ("picture-decoration", "image:0", "decorations"),
        ("picture-box", "image:0", "box style"),
    ] {
        let error = fixtures::unsupported_text_package(kind)
            .map(|_| ())
            .expect_err("lost fragment paint or code");
        assert!(error.to_string().contains(fragment), "{kind}: {error}");
        assert!(error.to_string().contains(property), "{kind}: {error}");
    }
    Ok(())
}

#[test]
fn keyx_box_audit_matches_shape_paint_ownership() -> Result<(), Box<dyn Error>> {
    for kind in ["unpainted-radius", "background-paint"] {
        fixtures::unsupported_text_package(kind)?;
    }
    for kind in ["box", "box-border"] {
        let error = fixtures::unsupported_text_package(kind)
            .map(|_| ())
            .expect_err("lost shape paint");
        assert!(error.to_string().contains("box style"), "{kind}: {error}");
    }
    Ok(())
}

#[test]
fn keyx_rejects_run_separators_at_emission() -> Result<(), Box<dyn Error>> {
    for kind in ["run-newline", "run-form-feed", "run-next-line"] {
        let error = fixtures::unsupported_text_package(kind)
            .map(|_| ())
            .expect_err("emitted an unsupported separator in run text");
        assert!(error.to_string().contains("run text"), "{kind}: {error}");
    }
    Ok(())
}

#[test]
fn keyx_checker_enforces_measured_text_invariants() -> Result<(), Box<dyn Error>> {
    let bytes = fixtures::minimal_title_package()?;
    for (path, value) in [
        (
            "/slides/0/contents/0/object/textbox/geometry/height_valid",
            json!(true),
        ),
        (
            "/slides/0/contents/0/object/textbox/geometry/width_valid",
            json!(false),
        ),
        (
            "/slides/0/contents/0/object/textbox/geometry",
            serde_json::Value::Null,
        ),
        (
            "/slides/0/contents/0/object/textbox/text/paragraphs/0/style",
            json!({"space_before":18.0}),
        ),
        (
            "/slides/0/contents/0/object/textbox/layout_properties",
            json!({"vertical_alignment":"center"}),
        ),
        (
            "/slides/0/contents/0/object/textbox/layout_properties",
            json!({"shrink_to_fit":true}),
        ),
        (
            "/slides/0/contents/0/object/textbox/layout_properties",
            json!({"padding":{"left":12.0}}),
        ),
    ] {
        let mut package = KeyxPackage::read(&bytes)?;
        let (parent, field) = path.rsplit_once('/').unwrap();
        package.main.pointer_mut(parent).unwrap()[field] = value;
        package.assert_probe_references_resolve()?;
        assert!(
            package.assert_all_references_resolve().is_err(),
            "accepted {path}"
        );
    }
    // A registered paragraph preset from another slot still breaks inheritance.
    // Exercise every slide, including the three whose run styles are inherited.
    let bytes = fixtures::text_geometry_package()?.bytes;
    for index in 0..4 {
        let mut package = KeyxPackage::read(&bytes)?;
        let body = package.text_placeholder(&package.main["slides"][index], "body")?;
        let body_style = package.preset_properties(body["preset_identifier"].as_str().unwrap())?;
        let foreign = body_style["paragraph_properties"]["preset_identifier"].clone();
        package.main["slides"][index]["contents"][0]["object"]["textbox"]["text"]["paragraphs"]
            [0]["style"] = json!({"preset_identifier":foreign});
        package.assert_probe_references_resolve()?;
        assert!(
            package.assert_all_references_resolve().is_err(),
            "slide {index}"
        );
    }
    Ok(())
}

#[test]
fn keyx_checker_rejects_run_separators() -> Result<(), Box<dyn Error>> {
    let bytes = fixtures::minimal_title_package()?;
    for owner in ["/theme/slide_layouts/0", "/slides/0"] {
        let path =
            format!("{owner}/contents/0/object/textbox/text/paragraphs/0/contents/0/run/string");
        for separator in ['\n', '\r', '\u{000B}', '\u{000C}', '\u{0085}', '\u{2029}'] {
            let mut package = KeyxPackage::read(&bytes)?;
            *package.main.pointer_mut(&path).unwrap() = json!(format!("first{separator}second"));
            package.assert_probe_references_resolve()?;
            let error = package
                .assert_all_references_resolve()
                .expect_err("accepted a paragraph break in a run");
            assert!(error.to_string().contains(&path), "{error}");
        }
        let mut package = KeyxPackage::read(&bytes)?;
        *package.main.pointer_mut(&path).unwrap() = json!("first\u{2028}second");
        package.assert_all_references_resolve()?;
    }
    Ok(())
}

#[test]
fn keyx_presets_and_text_geometry() -> Result<(), Box<dyn Error>> {
    let output = fixtures::text_geometry_package()?;
    let package = KeyxPackage::read(&output.bytes)?;
    for slide in package.main["slides"].as_array().unwrap() {
        let tagged = package.text_placeholder(slide, "tagged")?;
        let continuation = tagged["text"]["paragraphs"][0]["contents"][1]["run"]["string"]
            .as_str()
            .ok_or("hard line break lost its run")?;
        assert_eq!(continuation, "\u{2028}first line displacement.");
        assert!(!continuation.contains('\n'));
    }
    package.assert_all_references_resolve()?;
    assert_eq!((package.layout_count(), package.slide_count()), (1, 4));
    let layout = package.layout_named("text-geometry")?;
    let mut slot_presets = std::collections::BTreeSet::new();
    for slot in ["title", "body", "tagged"] {
        let textbox = package.text_placeholder(layout, slot)?;
        let box_id = textbox["preset_identifier"].as_str().unwrap();
        assert!(slot_presets.insert(box_id));
        let box_style = package.preset_properties(box_id)?;
        let paragraph_id = box_style["paragraph_properties"]["preset_identifier"]
            .as_str()
            .unwrap();
        assert!(slot_presets.insert(paragraph_id));
        assert!(package.preset_properties(paragraph_id)?["character_properties"].is_object());
        assert_eq!(
            box_style["layout_properties"],
            json!({
                "padding": {"left":0.0,"top":0.0,"right":0.0,"bottom":0.0},
                "vertical_alignment":"top", "shrink_to_fit":false
            })
        );
        for slide in package.main["slides"].as_array().unwrap() {
            assert_eq!(
                package.text_placeholder(slide, slot)?["preset_identifier"],
                box_id
            );
            if let Some(geometry) = match slot {
                "body" => Some(json!({"position":{"x":30.0,"y":156.0},
                    "size":{"width":840.0,"height":129.0},
                    "width_valid":true,"height_valid":false})),
                "tagged" => Some(json!({"position":{"x":30.0,"y":312.0},
                    "size":{"width":840.0,"height":138.0},
                    "width_valid":true,"height_valid":false})),
                _ => None,
            } {
                assert_eq!(
                    package.text_placeholder(slide, slot)?["geometry"],
                    geometry,
                    "{slot}"
                );
            }
        }
        // Inherited text must keep following edits to its layout's preset.
        for slide in &package.main["slides"].as_array().unwrap()[..3] {
            for paragraph in package.text_placeholder(slide, slot)?["text"]["paragraphs"]
                .as_array()
                .unwrap()
            {
                for constituent in paragraph["contents"].as_array().unwrap() {
                    assert!(
                        constituent["run"].get("style").is_none(),
                        "{slot}: {constituent}"
                    );
                }
            }
        }
    }
    let title = package.text_placeholder(layout, "title")?;
    // First-line y is fragment y (56 px) plus its measured 8 px space-before.
    // Derivation has already done that work: do not apply another inset.
    assert_eq!(title["geometry"]["position"], json!({"x":30.0,"y":48.0}));
    let title_box = package.preset_properties(title["preset_identifier"].as_str().unwrap())?;
    let title_style = package.preset_properties(
        title_box["paragraph_properties"]["preset_identifier"]
            .as_str()
            .unwrap(),
    )?;
    assert_eq!(title_style["alignment"], "center");
    assert_eq!(
        title_style["line_spacing"],
        json!({"kind":"exact","value":48.0})
    );
    assert_eq!(title_style["left_indent"], 24.0);
    assert_eq!(
        title_style["character_properties"]["font_name"],
        "Helvetica"
    );
    assert_eq!(title_style["character_properties"]["font_size"], 42.0);
    assert_eq!(title_style["character_properties"]["bold"], true);
    assert_eq!(title_style["character_properties"]["italic"], true);
    assert_eq!(title_style["character_properties"]["tracking"], 1.0 / 42.0);
    assert_eq!(
        title_style["character_properties"]["character_fill"]["color"]["rgba"],
        json!({
            "color_space":"srgb", "red":17.0/255.0,"green":34.0/255.0,"blue":51.0/255.0,"alpha":0.5
        })
    );
    let body = package.text_placeholder(&package.main["slides"][0], "body")?;
    let body_box = package.preset_properties(body["preset_identifier"].as_str().unwrap())?;
    let body_style = package.preset_properties(
        body_box["paragraph_properties"]["preset_identifier"]
            .as_str()
            .unwrap(),
    )?;
    assert_eq!(body_style["alignment"], "right");
    assert_eq!(
        body_style["character_properties"]["font_name"],
        "Hiragino Sans"
    );
    assert!(body_style.get("right_indent").is_none()); // Carried per paragraph.
    assert_eq!(body["text"]["paragraphs"][0]["style"]["right_indent"], 12.0);
    assert_eq!(body["text"]["paragraphs"][0]["style"]["space_before"], 0.0);
    assert_eq!(body_style["space_before"], 9.0);
    let tagged = package.text_placeholder(&package.main["slides"][0], "tagged")?;
    let tagged_box = package.preset_properties(tagged["preset_identifier"].as_str().unwrap())?;
    let tagged_id = tagged_box["paragraph_properties"]["preset_identifier"]
        .as_str()
        .unwrap();
    let tagged_style = package.preset_properties(tagged_id)?;
    // Keynote's first_line_indent replaces left_indent. The derived first_line
    // is an offset, so the emitter adds the checked left margin exactly once.
    assert_eq!(tagged_style["left_indent"], 18.0);
    assert_eq!(tagged_style["first_line_indent"], 48.0);

    let keyed = &package.main["slides"][3];
    let keyed_title = package.text_placeholder(keyed, "title")?;
    // Measurement 1: a paragraph style without its preset replaces the box's
    // paragraph defaults in Keynote, even when it only changes line spacing.
    assert_eq!(
        keyed_title["text"]["paragraphs"][0]["style"]["preset_identifier"],
        title_box["paragraph_properties"]["preset_identifier"]
    );
    assert_eq!(
        keyed_title["text"]["paragraphs"][0]["style"],
        json!({
            "preset_identifier":title_box["paragraph_properties"]["preset_identifier"],
            "line_spacing":{"kind":"exact","value":24.0}
        })
    );
    let delta = &keyed_title["text"]["paragraphs"][0]["contents"][0]["run"]["style"];
    assert_eq!(
        delta,
        &json!({"font_name":"Hiragino Sans", "font_size":30.0,"bold":false,"italic":false,"tracking":0.0,
            "character_fill":{"color":{"rgba":{"color_space":"srgb","red":1.0,"green":128.0/255.0,"blue":0.0,"alpha":0.25}}}})
    );
    assert_eq!(
        keyed_title["text"]["paragraphs"][0]["style"]["line_spacing"],
        json!({"kind":"exact","value":24.0})
    );
    let keyed_tagged = package.text_placeholder(keyed, "tagged")?;
    assert_eq!(
        keyed_tagged["text"]["paragraphs"][0]["style"]["first_line_indent"],
        0.0
    );
    assert_eq!(
        keyed_tagged["text"]["paragraphs"][0]["style"]["left_indent"],
        0.0
    );
    assert_eq!(
        keyed_tagged["text"]["paragraphs"][0]["contents"][0]["run"]["style"],
        json!({"font_size":30.0,"tracking":1.0/30.0})
    );
    let keyed_body = package.text_placeholder(keyed, "body")?;
    assert_eq!(
        keyed_body["text"]["paragraphs"][1]["contents"][0]["run"]["style"],
        json!({"bold":false})
    );
    assert_eq!(
        keyed_body["text"]["paragraphs"][1]["style"]["space_before"],
        0.0
    );
    assert_eq!(output.bytes, fixtures::text_geometry_package()?.bytes);
    fixtures::retain("text-geometry.keyx", &output.bytes)?;
    fixtures::retain("text-probe.keyx", &fixtures::text_probe_package()?)?;
    Ok(())
}

#[test]
fn keyx_text_property_probe() -> Result<(), Box<dyn Error>> {
    let bytes = fixtures::text_probe_package()?;
    let package = KeyxPackage::read(&bytes)?;
    package.assert_probe_references_resolve()?;
    // Freeze every original object and preset, including the measured broken
    // paragraph-style control. New Measurement 1 probes are append-only.
    let mut original_main = package.main.clone();
    original_main["slides"].as_array_mut().unwrap().truncate(22);
    original_main["theme"]["slide_layouts"]
        .as_array_mut()
        .unwrap()
        .truncate(22);
    let original = json!({"main":original_main,"presets":&package.presets.as_array().unwrap()[..44],"manifest":package.manifest});
    assert_eq!(
        Sha256::digest(serde_json::to_vec(&original)?)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>(),
        "c83917dca2566db5c7bcffd49eb2237a92bdacee044f6cd6666c4e9317de30d2"
    );
    assert_eq!((package.layout_count(), package.slide_count()), (54, 54));
    let mut texts = std::collections::BTreeSet::new();
    for (index, name) in [
        "baseline",
        "padding-left-12",
        "padding-top-12",
        "padding-right-12",
        "padding-bottom-12",
        "vertical-center",
        "vertical-bottom",
        "shrink-on",
        "space-before-18",
        "space-before-second-18",
        "line-pitch-48",
        "wrapped-width-240",
        "too-small-shrink-off",
        "too-small-shrink-on",
        "helvetica-regular",
        "helvetica-bold",
        "helvetica-italic",
        "helvetica-bold-italic",
        "hiragino-regular",
        "hiragino-bold",
        "hiragino-italic",
        "hiragino-bold-italic",
    ]
    .into_iter()
    .enumerate()
    {
        let layout = package.layout_named(name)?;
        let textbox = package.text_placeholder(&package.main["slides"][index], "title")?;
        assert_eq!(
            textbox["preset_identifier"],
            package.text_placeholder(layout, "title")?["preset_identifier"]
        );
        assert_eq!(
            package.text_placeholder(layout, "title")?["text"]["paragraphs"][0]["contents"][0]
                ["run"]["string"],
            name
        );
        let box_style =
            package.preset_properties(textbox["preset_identifier"].as_str().unwrap())?;
        let style = package.preset_properties(
            box_style["paragraph_properties"]["preset_identifier"]
                .as_str()
                .unwrap(),
        )?;
        let properties = &box_style["layout_properties"];
        let mut padding = json!({"left":0.0,"top":0.0,"right":0.0,"bottom":0.0});
        for edge in ["left", "top", "right", "bottom"] {
            if name == format!("padding-{edge}-12") {
                padding[edge] = json!(12.0);
            }
        }
        assert_eq!(properties["padding"], padding, "{name}");
        assert_eq!(
            properties["vertical_alignment"],
            match name {
                "vertical-center" => "center",
                "vertical-bottom" => "bottom",
                _ => "top",
            }
        );
        assert_eq!(
            properties["shrink_to_fit"],
            matches!(name, "shrink-on" | "too-small-shrink-on")
        );
        assert_eq!(
            style["space_before"],
            if name == "space-before-18" { 18.0 } else { 0.0 }
        );
        assert_eq!(
            style["line_spacing"],
            json!({"kind":"exact","value":if name == "line-pitch-48" {48.0} else {30.0}})
        );
        let characters = &style["character_properties"];
        assert_eq!(
            characters["font_name"],
            if name.starts_with("hiragino-") {
                "Hiragino Sans"
            } else {
                "Helvetica"
            }
        );
        assert_eq!(characters["font_size"], 24.0);
        assert_eq!(
            characters["bold"],
            name.ends_with("-bold") || name.ends_with("-bold-italic")
        );
        assert_eq!(characters["italic"], name.ends_with("-italic"));
        assert_eq!(characters["tracking"], 0.0);
        let size = &textbox["geometry"]["size"];
        assert_eq!(
            size["width"],
            if name == "wrapped-width-240" {
                240.0
            } else {
                852.0
            }
        );
        assert_eq!(
            size["height"],
            if name.starts_with("too-small-") {
                24.0
            } else {
                240.0
            }
        );
        assert_eq!(textbox["geometry"]["position"], json!({"x":54.0,"y":96.0}));
        let paragraphs = textbox["text"]["paragraphs"].as_array().unwrap();
        assert_eq!(paragraphs.len(), 2);
        let label = paragraphs[0]["contents"][0]["run"]["string"]
            .as_str()
            .unwrap();
        assert_eq!(
            label,
            format!("{name}\nAgjp WXYZ 0123456789 / 日本語 あいうえお 漢字")
        );
        assert_eq!(
            paragraphs[1]["contents"][0]["run"]["string"],
            "Second paragraph: Agjp WXYZ 0123456789 / 日本語 あいうえお 漢字"
        );
        assert!(texts.insert(label));
        for paragraph in paragraphs {
            assert!(paragraph["contents"][0]["run"].get("style").is_none());
        }
        if name == "space-before-second-18" {
            assert_eq!(paragraphs[1]["style"], json!({"space_before":18.0}));
        }
    }
    let frame = |width: f64, height: f64, validity: Option<(bool, bool)>| {
        let mut geometry =
            json!({"position":{"x":54.0,"y":96.0},"size":{"width":width,"height":height}});
        if let Some((width_valid, height_valid)) = validity {
            geometry["width_valid"] = json!(width_valid);
            geometry["height_valid"] = json!(height_valid);
        }
        geometry
    };
    let small_invalid = frame(852.0, 24.0, Some((true, false)));
    let small_valid = frame(852.0, 24.0, Some((true, true)));
    let fixed_box = |width| {
        let mut geometry = frame(width, 240.0, None);
        geometry["height_valid"] = json!(true);
        geometry
    };
    for (offset, (name, layout_geometry, slide_geometry, vertical, padding, relative)) in [
        (
            "small-height-invalid",
            Some(frame(852.0, 240.0, Some((true, true)))),
            Some(small_invalid.clone()),
            "top",
            [0.0; 4],
            None,
        ),
        (
            "small-height-invalid-layout-too",
            Some(small_invalid.clone()),
            Some(small_invalid.clone()),
            "top",
            [0.0; 4],
            None,
        ),
        (
            "small-height-invalid-center",
            Some(small_invalid.clone()),
            Some(small_invalid.clone()),
            "center",
            [0.0; 4],
            None,
        ),
        (
            "small-height-invalid-bottom",
            Some(small_invalid.clone()),
            Some(small_invalid.clone()),
            "bottom",
            [0.0; 4],
            None,
        ),
        (
            "small-user-height-invalid",
            None,
            Some(small_invalid.clone()),
            "top",
            [0.0; 4],
            None,
        ),
        (
            "inherit-geometry",
            Some(small_valid),
            None,
            "top",
            [0.0; 4],
            None,
        ),
        (
            "inherit-geometry-layout-invalid",
            Some(small_invalid),
            None,
            "top",
            [0.0; 4],
            None,
        ),
        (
            "width-invalid",
            Some(frame(240.0, 240.0, Some((false, true)))),
            Some(frame(240.0, 240.0, Some((false, true)))),
            "top",
            [0.0; 4],
            None,
        ),
        (
            "padding-right-12-wrapped",
            Some(fixed_box(240.0)),
            Some(fixed_box(240.0)),
            "top",
            [0.0, 0.0, 12.0, 0.0],
            None,
        ),
        (
            "padding-bottom-12-bottom",
            Some(fixed_box(852.0)),
            Some(fixed_box(852.0)),
            "bottom",
            [0.0, 0.0, 0.0, 12.0],
            None,
        ),
        (
            "para-override-with-preset",
            Some(fixed_box(852.0)),
            Some(fixed_box(852.0)),
            "top",
            [0.0; 4],
            None,
        ),
        (
            "relative-line-spacing-1",
            Some(fixed_box(852.0)),
            Some(fixed_box(852.0)),
            "top",
            [0.0; 4],
            Some(1.0),
        ),
        (
            "relative-line-spacing-1.25",
            Some(fixed_box(852.0)),
            Some(fixed_box(852.0)),
            "top",
            [0.0; 4],
            Some(1.25),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let layout = &package.main["theme"]["slide_layouts"][22 + offset];
        let slide = &package.main["slides"][22 + offset];
        assert_eq!(layout["name"], name);
        let object = &slide["contents"][0];
        let textbox = &object["object"]["textbox"];
        assert_eq!(textbox.get("geometry"), slide_geometry.as_ref(), "{name}");
        if let Some(geometry) = layout_geometry {
            let layout_box = package.text_placeholder(layout, "title")?;
            assert_eq!(layout_box["geometry"], geometry, "{name}");
            assert_eq!(
                layout_box["preset_identifier"],
                textbox["preset_identifier"]
            );
            assert_eq!(object["source_kind"], "placeholder");
        } else {
            assert!(layout["contents"].as_array().unwrap().is_empty());
            assert_eq!(object["source_kind"], "user");
            assert!(object.get("placeholder_info").is_none());
        }
        let box_style =
            package.preset_properties(textbox["preset_identifier"].as_str().unwrap())?;
        let paragraph_id = box_style["paragraph_properties"]["preset_identifier"]
            .as_str()
            .unwrap();
        let paragraph_style = package.preset_properties(paragraph_id)?;
        let [left, top, right, bottom] = padding;
        assert_eq!(
            box_style["layout_properties"],
            json!({"padding":{"left":left,"top":top,"right":right,"bottom":bottom},"vertical_alignment":vertical,"shrink_to_fit":false}),
            "{name}"
        );
        assert_eq!(
            paragraph_style["line_spacing"],
            if let Some(value) = relative {
                json!({"kind":"relative","value":value})
            } else {
                json!({"kind":"exact","value":30.0})
            },
            "{name}"
        );
        assert_eq!(paragraph_style["character_properties"]["font_size"], 24.0);
        assert_eq!(
            paragraph_style["character_properties"]["font_name"],
            "Helvetica"
        );
        assert_eq!(paragraph_style["space_before"], 0.0);
        let paragraphs = textbox["text"]["paragraphs"].as_array().unwrap();
        assert_eq!(paragraphs.len(), 3, "{name}");
        for (paragraph, expected) in paragraphs.iter().zip([
            name,
            "Agjp WXYZ 0123456789 / 日本語 あいうえお 漢字",
            "Second paragraph: Agjp WXYZ 0123456789 / 日本語 あいうえお 漢字",
        ]) {
            assert_eq!(
                paragraph["contents"][0]["run"]["string"], expected,
                "{name}"
            );
            assert!(paragraph["contents"][0]["run"].get("style").is_none());
        }
        if name == "para-override-with-preset" {
            assert_eq!(
                paragraphs[1]["style"],
                json!({"preset_identifier":paragraph_id,"space_before":18.0})
            );
        }
    }
    for (offset, (name, family, bold, italic)) in [
        ("family-times-new-roman", "Times New Roman", false, false),
        (
            "family-times-new-roman-bold",
            "Times New Roman",
            true,
            false,
        ),
        (
            "family-times-new-roman-italic",
            "Times New Roman",
            false,
            true,
        ),
        ("family-courier-new-bold", "Courier New", true, false),
        (
            "family-hiragino-mincho-bold",
            "Hiragino Mincho ProN",
            true,
            false,
        ),
        ("family-missing", "Peitho Missing Family", false, false),
    ]
    .into_iter()
    .enumerate()
    {
        let layout = &package.main["theme"]["slide_layouts"][35 + offset];
        assert_eq!(layout["name"], name);
        let textbox = &package.main["slides"][35 + offset]["contents"][0]["object"]["textbox"];
        let box_style =
            package.preset_properties(textbox["preset_identifier"].as_str().unwrap())?;
        let style = package.preset_properties(
            box_style["paragraph_properties"]["preset_identifier"]
                .as_str()
                .unwrap(),
        )?;
        assert_eq!(style["character_properties"]["font_name"], family);
        assert_eq!(style["character_properties"]["bold"], bold);
        assert_eq!(style["character_properties"]["italic"], italic);
        assert!(
            textbox["text"].to_string().contains("Latin")
                || textbox["text"].to_string().contains("Agjp")
        );
        assert!(textbox["text"].to_string().contains("日本語"));
    }
    for (offset, name) in [
        "run-newline",
        "run-sparse-bold",
        "run-sparse-size",
        "run-sparse-font",
        "mixed-script-helvetica",
        "list-free-hanging",
        "run-line-separator",
        "run-vertical-tab",
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(
            package.main["theme"]["slide_layouts"][41 + offset]["name"],
            name
        );
        let textbox = &package.main["slides"][41 + offset]["contents"][0]["object"]["textbox"];
        let paragraphs = &textbox["text"]["paragraphs"];
        let box_style =
            package.preset_properties(textbox["preset_identifier"].as_str().unwrap())?;
        let paragraph_id = &box_style["paragraph_properties"]["preset_identifier"];
        let style = package.preset_properties(paragraph_id.as_str().unwrap())?;
        match name {
            "run-newline" | "run-line-separator" | "run-vertical-tab" => {
                let first = match name {
                    "run-line-separator" => "first line\u{2028}second line",
                    "run-vertical-tab" => "first line\u{000B}second line",
                    _ => "first line\nsecond line",
                };
                assert_eq!(style["space_before"], 18.0);
                assert_eq!(
                    textbox["geometry"],
                    package.main["slides"][41]["contents"][0]["object"]["textbox"]["geometry"]
                );
                assert_eq!(
                    paragraphs,
                    &json!([
                        {"contents":[{"run":{"string":first}}]},
                        {"contents":[{"run":{"string":"third paragraph"}}]},
                    ])
                );
            }
            "run-sparse-bold" | "run-sparse-size" => {
                let delta = if name == "run-sparse-bold" {
                    json!({"bold":true})
                } else {
                    json!({"font_size":36.0})
                };
                assert_eq!(
                    paragraphs[0]["contents"],
                    json!([
                        {"run":{"string":"plain "}}, {"run":{"string":"bold","style":delta}}, {"run":{"string":" plain"}}
                    ])
                );
            }
            "run-sparse-font" => assert_eq!(
                paragraphs[0]["contents"],
                json!([
                    {"run":{"string":"Latin "}}, {"run":{"string":"日本語","style":{"font_name":"Hiragino Mincho ProN"}}}
                ])
            ),
            "mixed-script-helvetica" => assert_eq!(
                paragraphs[0]["contents"],
                json!([{"run":{"string":"Latin 日本語 Latin"}}])
            ),
            "list-free-hanging" => {
                assert_eq!(textbox["geometry"]["size"]["width"], 240.0);
                assert_eq!(
                    paragraphs[0]["style"],
                    json!({"preset_identifier":paragraph_id,"left_indent":18.0,"first_line_indent":6.0})
                );
                assert!(
                    paragraphs[0]["contents"][0]["run"]["string"]
                        .as_str()
                        .unwrap()
                        .len()
                        > 120
                );
            }
            _ => unreachable!(),
        }
    }
    for (offset, (name, alignment)) in [
        ("tracking-0.1", "left"),
        ("right-indent-100", "left"),
        ("align-center", "center"),
        ("align-right", "right"),
        ("align-justified", "justified"),
    ]
    .into_iter()
    .enumerate()
    {
        let index = 49 + offset;
        assert_eq!(package.main["theme"]["slide_layouts"][index]["name"], name);
        let textbox = &package.main["slides"][index]["contents"][0]["object"]["textbox"];
        assert_eq!(
            textbox["geometry"],
            package.main["slides"][0]["contents"][0]["object"]["textbox"]["geometry"]
        );
        let box_style =
            package.preset_properties(textbox["preset_identifier"].as_str().unwrap())?;
        let paragraph = package.preset_properties(
            box_style["paragraph_properties"]["preset_identifier"]
                .as_str()
                .unwrap(),
        )?;
        assert_eq!(paragraph["alignment"], alignment);
        let paragraphs = textbox["text"]["paragraphs"].as_array().unwrap();
        if name == "tracking-0.1" {
            assert_eq!(paragraph["character_properties"]["tracking"], 0.1);
            assert_eq!(
                paragraphs,
                &vec![
                    json!({"contents":[{"run":{"string":"Tracking AAAAAAAAAA"}}]}),
                    json!({"contents":[{"run":{"string":"Tracking AAAAAAAAAA","style":{"tracking":0.0}}}]})
                ]
            );
        } else {
            let wrapping = if matches!(name, "align-center" | "align-right") {
                assert_eq!(paragraphs.len(), 2);
                assert_eq!(
                    paragraphs[0]["contents"][0]["run"]["string"],
                    format!("{name}: short line")
                );
                &paragraphs[1]
            } else {
                assert_eq!(paragraphs.len(), 1);
                &paragraphs[0]
            };
            let run = &wrapping["contents"][0]["run"];
            let string = run["string"].as_str().unwrap();
            assert!(string.starts_with(name));
            assert!(
                string.len() > 330,
                "{name}: needs at least three lines of text"
            );
            assert!(run.get("style").is_none());
            if name == "right-indent-100" {
                assert_eq!(paragraph["right_indent"], 100.0);
            }
        }
    }
    assert_eq!(bytes, fixtures::text_probe_package()?);
    fixtures::retain("text-probe.keyx", &bytes)?;
    Ok(())
}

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
                let mut expected_geometry = json!({
                    "position": {"x":value(off, "x"), "y":value(off, "y")},
                    "size": {"width":value(ext, "cx"), "height":value(ext, "cy")},
                });
                if kind == "textbox" {
                    expected_geometry["width_valid"] = json!(true);
                    expected_geometry["height_valid"] = json!(false);
                }
                assert_eq!(
                    object["object"][kind]["geometry"], expected_geometry,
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
        KeyxPackage::read(&bytes)?.validate_emitted(&schemas)?;
    }
    KeyxPackage::read(&fixtures::text_probe_package()?)?.validate_probe(&schemas)?;
    // Paragraph.style adopts ParagraphProperties, the same schema site already
    // used by textbox defaults. The sparse level preset and its parent must
    // both be checked through that adoption, including nested character fields.
    // Normal paragraphs cannot have a higher derived level. Exercise the
    // parent schema separately now that task 5 rejects source lists.
    use peitho_core::keyx::test_support::{
        FramePt, Package, ParagraphStyle, RgbColor, SizePt, TextLayout,
    };
    let level_bytes = Package::build(SizePt::new(960.0, 540.0)?, |mut p| {
        let base = p.add_paragraph_preset(ParagraphStyle::new(
            "Helvetica",
            24.0,
            false,
            RgbColor::new(0.0, 0.0, 0.0)?,
        )?);
        let child = p.add_paragraph_preset_with_parent(base, ParagraphStyle::default());
        let textbox = p.add_textbox_preset(child, TextLayout::new(0.0, false)?);
        let layout = p.add_layout("schema-parent")?;
        let title =
            p.add_title_placeholder(layout, textbox, FramePt::new(54.0, 48.0, 852.0, 44.0)?)?;
        p.add_slide(layout).fill_text(title, "Parent schema")?;
        p.finish()
    })?;
    let level_package = KeyxPackage::read(&level_bytes)?;
    level_package.validate_emitted(&schemas)?;
    let child = level_package
        .presets
        .as_array()
        .unwrap()
        .iter()
        .position(|p| p.get("parent_identifier").is_some())
        .unwrap();
    let parent_id = level_package.presets[child]["parent_identifier"]
        .as_str()
        .unwrap();
    let parent = level_package
        .presets
        .as_array()
        .unwrap()
        .iter()
        .position(|p| p["identifier"] == parent_id)
        .unwrap();
    for index in [child, parent] {
        let mut invalid = KeyxPackage::read(&level_bytes)?;
        invalid.presets[index]["properties"]["character_properties"]["font_size"] =
            json!("invalid");
        let error = schemas.validate(&invalid).unwrap_err().to_string();
        assert!(
            error.contains(&format!(
                "presets.json#/{index}/properties/character_properties/font_size: "
            )),
            "{error}"
        );
        assert!(
            error.contains("CharacterProperties.schema.json#/properties/font_size/oneOf"),
            "{error}"
        );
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
        "7f841436ce4e1a54ab07daae5a9f330c3e211005ecd26ac61d8e75b7221a7c25"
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
                "size": {"width": 852.0, "height": 44.0},
                "width_valid": true, "height_valid": false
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
