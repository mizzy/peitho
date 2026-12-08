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
fn keyx_links() -> Result<(), Box<dyn Error>> {
    use peitho_core::pptx::{
        capture::{DiagnosticKind, DiagnosticSeverity},
        links::PlainTextReason,
        measure::MeasurementLocation,
    };
    let output = fixtures::links_package()?;
    let package = KeyxPackage::read(&output.bytes)?;
    package.validate_emitted(&schema::load_pinned()?)?;
    assert_eq!(
        package.hyperlink_targets()?,
        fixtures::expected_external_urls()
    );
    for name in ["Relative", "Fragment", "Unsupported"] {
        assert_eq!(package.hyperlink_text(name)?, None);
        let style = package.effective_characters(name)?;
        assert_eq!(
            style["character_fill"]["color"]["rgba"]["red"],
            170.0 / 255.0
        );
        assert!(style.get("background_color").is_some());
    }
    let notes: Vec<_> = output
        .diagnostics
        .iter()
        .filter(|d| matches!(d.kind, DiagnosticKind::PlainTextLink { .. }))
        .collect();
    assert_eq!(notes.len(), 3);
    for (note, (href, reason)) in notes.into_iter().zip([
        ("../deck", PlainTextReason::Relative),
        ("#local", PlainTextReason::Relative),
        ("custom:target", PlainTextReason::UnsupportedScheme),
    ]) {
        assert_eq!(note.severity(), DiagnosticSeverity::Note);
        assert_eq!(
            note.kind,
            DiagnosticKind::PlainTextLink {
                href: href.into(),
                reason
            }
        );
        assert!(
            matches!(&note.location, MeasurementLocation::Fragment { key, slot, fragment, .. }
            if key == "links" && slot == "body" && fragment == "body:0")
        );
    }
    let external = package.effective_characters("Probe 0")?;
    assert_eq!(
        external["character_fill"]["color"]["rgba"]["red"],
        170.0 / 255.0
    );
    assert!(external.get("background_color").is_some());
    for name in ["Probe 0", "Mail", "List", "Later", "Code"] {
        assert_eq!(package.hyperlink_text(name)?, Some(name));
    }
    let breaks = package.paragraphs_named("link-break")?;
    assert_eq!(breaks.len(), 1);
    let contents = breaks[0]["contents"].as_array().unwrap();
    assert_eq!(contents.len(), 3);
    assert_eq!(contents[0]["hyperlink"]["run"]["string"], "before");
    assert_eq!(contents[1], json!({"run":{"string":"\u{2028}\u{2028}"}}));
    assert_eq!(contents[2]["hyperlink"]["run"]["string"], "after");
    assert_eq!(
        contents[0]["hyperlink"]["target"],
        contents[2]["hyperlink"]["target"]
    );
    assert_eq!(package.character_delta("after")?["underline"], "single");
    assert!(package
        .plain_text()?
        .contains(&"before\u{2028}\u{2028}after".to_owned()));
    let adjacent = package.paragraphs_named("link-adjacent-styles")?;
    let contents = adjacent[0]["contents"].as_array().unwrap();
    assert_eq!(contents.len(), 3);
    let (first, second) = (&contents[1]["hyperlink"], &contents[2]["hyperlink"]);
    assert_eq!(first["target"], second["target"]);
    assert_eq!(first["run"]["string"], "click here");
    assert_eq!(second["run"]["string"], " then here");
    let first_style = package.character_delta(&first["run"])?;
    assert_eq!(first_style["underline"], "single");
    assert_eq!(first_style["character_fill"]["color"]["rgba"]["blue"], 1.0);
    let second_style = package.character_delta(&second["run"])?;
    assert_eq!(second_style["bold"], true);
    assert_eq!(second_style["character_fill"]["color"]["rgba"]["red"], 1.0);
    let inherited = package.paragraphs_named("link-inherited")?;
    assert!(inherited[0]["contents"][1]["hyperlink"]["run"]
        .get("style")
        .is_none());
    assert_eq!(package.numbered_ordinals("link-numbered-item")?, [1]);
    fixtures::retain("links.keyx", &output.bytes)?;
    fixtures::retain("links.md", fixtures::links_source()?.as_bytes())?;
    Ok(())
}

#[test]
fn keyx_empty_linked_runs_preserve_style_and_counted_breaks() -> Result<(), Box<dyn Error>> {
    let schemas = schema::load_pinned()?;
    for breaks in [0, 2] {
        let output = fixtures::empty_link_package(breaks)?;
        let package = KeyxPackage::read(&output.bytes)?;
        package.validate_emitted(&schemas)?;
        let contents = package
            .main
            .pointer("/slides/0/contents/1/object/textbox/text/paragraphs/0/contents")
            .unwrap()
            .as_array()
            .unwrap();
        let empty = contents.last().unwrap();
        assert!(empty.get("hyperlink").is_none());
        assert_eq!(empty["run"]["string"], "");
        assert_eq!(
            package.character_delta(&empty["run"])?["underline"],
            "single"
        );
        if breaks > 0 {
            assert_eq!(
                contents[contents.len() - 2],
                json!({"run":{"string":"\u{2028}".repeat(breaks)}})
            );
        }
        assert_eq!(
            package.hyperlink_targets()?,
            fixtures::expected_external_urls()
        );
    }
    Ok(())
}

#[test]
fn keyx_links_reject_tables_and_malformed_absolute_urls() -> Result<(), Box<dyn Error>> {
    let error = fixtures::links_table_package().expect_err("emitted a table with cell links");
    let error = error.to_string();
    assert!(error.contains("tables (task 9)"), "{error}");
    assert!(error.contains("body:1"), "{error}");
    for cell in [false, true] {
        for href in ["http://[", "https://[", "https://example.com:invalid"] {
            let error = fixtures::invalid_link_package(href, cell)
                .expect_err("malformed URL passed the checked measurement boundary");
            assert!(
                error
                    .downcast_ref::<peitho_core::pptx::measure::InvalidMeasurement>()
                    .is_some(),
                "{error}"
            );
            let error = error.to_string();
            assert!(
                error.contains(if cell { "body:1" } else { "body:0" }),
                "{error}"
            );
        }
    }
    Ok(())
}

#[test]
fn keyx_list_plain_text_links_keep_shared_notes() -> Result<(), Box<dyn Error>> {
    use peitho_core::pptx::{
        capture::{DiagnosticKind, DiagnosticSeverity},
        links::PlainTextReason,
        measure::MeasurementLocation,
    };
    for (href, reason) in [
        ("../deck", PlainTextReason::Relative),
        ("#local", PlainTextReason::Relative),
        ("custom:target", PlainTextReason::UnsupportedScheme),
    ] {
        let output = fixtures::list_link_package(href)?;
        let package = KeyxPackage::read(&output.bytes)?;
        package.validate_emitted(&schema::load_pinned()?)?;
        assert_eq!(package.hyperlink_text("List")?, None);
        let style = package.effective_characters("List")?;
        assert_eq!(
            style["character_fill"]["color"]["rgba"]["red"],
            170.0 / 255.0
        );
        assert!(style.get("background_color").is_some());
        let notes: Vec<_> = output
            .diagnostics
            .iter()
            .filter(|d| {
                matches!(&d.location, MeasurementLocation::Fragment { key, slot, fragment, .. }
                if key == "links" && slot == "body" && fragment == "body:1")
            })
            .collect();
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].severity(), DiagnosticSeverity::Note);
        assert_eq!(
            notes[0].kind,
            DiagnosticKind::PlainTextLink {
                href: href.into(),
                reason
            }
        );
    }
    Ok(())
}

#[test]
fn keyx_task8_link_probes() -> Result<(), Box<dyn Error>> {
    let original_bytes = fixtures::task7_text_probe_package()?;
    assert_eq!(
        Sha256::digest(&original_bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>(),
        "25a20e407af1e59faa6c321654f577e70e5b2a21fb8f6fbe89195b55b4534625"
    );
    let original = KeyxPackage::read(&original_bytes)?;
    let bytes = fixtures::text_probe_package()?;
    let package = KeyxPackage::read(&bytes)?;
    package.validate_probe(&schema::load_pinned()?)?;
    assert_eq!(package.slide_count(), 90);
    assert_eq!(
        &package.main["slides"].as_array().unwrap()[..83],
        original.main["slides"].as_array().unwrap()
    );
    assert_eq!(
        &package.main["theme"]["slide_layouts"].as_array().unwrap()[..83],
        original.main["theme"]["slide_layouts"].as_array().unwrap()
    );
    assert_eq!(
        &package.presets.as_array().unwrap()[..original.presets.as_array().unwrap().len()],
        original.presets.as_array().unwrap()
    );
    assert_eq!(package.manifest, original.manifest);
    for (index, (name, href)) in fixtures::LINK_PROBES.into_iter().enumerate() {
        let slide = &package.main["slides"][83 + index];
        assert_eq!(slide["layout"], package.layout_named(name)?["identifier"]);
        let objects = slide["contents"].as_array().unwrap();
        assert_eq!(objects.len(), 1);
        let textbox = &objects[0]["object"]["textbox"];
        assert_eq!(textbox["geometry"]["position"]["x"], 54.0);
        let box_style =
            package.preset_properties(textbox["preset_identifier"].as_str().unwrap())?;
        let paragraph_style = package.preset_properties(
            box_style["paragraph_properties"]["preset_identifier"]
                .as_str()
                .unwrap(),
        )?;
        assert_eq!(
            paragraph_style["character_properties"]["font_name"],
            "Helvetica"
        );
        assert_eq!(paragraph_style["character_properties"]["font_size"], 24.0);
        let paragraphs = textbox["text"]["paragraphs"].as_array().unwrap();
        assert_eq!(paragraphs.len(), 1);
        let paragraph = &paragraphs[0];
        assert!(paragraph.to_string().contains(name));
        let contents = paragraph["contents"].as_array().unwrap();
        assert_eq!(contents.len(), if index == 5 { 3 } else { 2 });
        for field in &contents[1..] {
            assert_eq!(
                field["hyperlink"]["target"]["url"],
                if index == 4 {
                    fixtures::ENCODED_UNICODE_URL
                } else {
                    href
                }
            );
        }
        match index {
            0 | 5 => {
                let delta = package.character_delta(&contents[1]["hyperlink"]["run"])?;
                assert_eq!(delta["underline"], "single");
                assert_eq!(delta["character_fill"]["color"]["rgba"]["blue"], 1.0);
            }
            1 => assert!(contents[1]["hyperlink"]["run"].get("style").is_none()),
            6 => {
                assert_eq!(
                    package.list_label(paragraph)?,
                    keyx_package::ListLabel::Number
                );
                assert_eq!(paragraph["list_start"], 1);
            }
            _ => {}
        }
    }
    fixtures::retain("text-probe.keyx", &bytes)?;
    Ok(())
}

#[test]
fn keyx_checker_enforces_hyperlink_invariants() -> Result<(), Box<dyn Error>> {
    let mut package = KeyxPackage::read(&fixtures::links_package()?.bytes)?;
    package.assert_all_references_resolve()?;
    let original = package.main.clone();
    let field = "/slides/0/contents/1/object/textbox/text/paragraphs/0/contents/0/hyperlink";
    for (property, value, message) in [
        ("target", json!({}), "url"),
        ("target", json!({"url":null}), "url"),
        ("target", json!({"url":"../deck"}), "absolute"),
        ("target", json!({"url":"#local"}), "absolute"),
        ("target", json!({"url":"https://["}), "absolute"),
        ("target", json!({"url":"javascript:alert(1)"}), "scheme"),
        ("target", json!({"url":"file:///deck"}), "scheme"),
        ("target", json!({"url":"ftp://example.com/"}), "scheme"),
        (
            "target",
            json!({"url":"https://example.com/","file":"deck"}),
            "target",
        ),
        ("run", json!(null), "run"),
        ("run", json!([]), "run"),
        ("run", json!({}), "string"),
        ("run", json!({"string":42}), "string"),
        ("run", json!({"string":""}), "empty"),
        ("run", json!({"string":"before\u{2028}after"}), "U+2028"),
        ("extra", json!(true), "only target and run"),
        (
            "run",
            json!({"string":"Text.","style":{"preset_identifier":"missing-link-style"}}),
            "preset",
        ),
    ] {
        package.main = original.clone();
        package.main.pointer_mut(field).unwrap()[property] = value;
        let error = package
            .assert_all_references_resolve()
            .expect_err("checker accepted an invalid hyperlink")
            .to_string();
        assert!(error.contains(message), "{property}: {error}");
    }
    for property in ["target", "run"] {
        package.main = original.clone();
        package
            .main
            .pointer_mut(field)
            .unwrap()
            .as_object_mut()
            .unwrap()
            .remove(property);
        let error = package
            .assert_all_references_resolve()
            .expect_err("checker accepted an incomplete hyperlink")
            .to_string();
        assert!(error.contains(property), "{error}");
    }
    Ok(())
}

#[test]
fn keyx_schema_checks_hyperlink_fields() -> Result<(), Box<dyn Error>> {
    let mut package = KeyxPackage::read(&fixtures::links_package()?.bytes)?;
    let schemas = schema::load_pinned()?;
    schemas.validate(&package)?;
    let field = "/slides/0/contents/1/object/textbox/text/paragraphs/0/contents/0/hyperlink";
    let original = package.main.clone();
    for (property, value) in [
        ("target", json!({})),
        ("target", json!({"url":42})),
        ("run", json!({})),
        ("run", json!({"string":42})),
    ] {
        package.main = original.clone();
        package.main.pointer_mut(field).unwrap()[property] = value;
        let error = schemas
            .validate(&package)
            .expect_err("schema accepted a malformed hyperlink field")
            .to_string();
        assert!(error.contains("main.json#"), "{error}");
        assert!(error.contains(".schema.json#"), "{error}");
    }
    package.main = original;
    let run = &package.paragraphs_named("link-http-styled")?[0]["contents"][1]["hyperlink"]["run"];
    let id = run["style"]["preset_identifier"].as_str().unwrap();
    let index = package
        .presets
        .as_array()
        .unwrap()
        .iter()
        .position(|p| p["identifier"] == id)
        .unwrap();
    package.presets[index]["properties"]["underline"] = json!("invalid");
    let error = schemas
        .validate(&package)
        .expect_err("schema skipped the hyperlink run's character preset")
        .to_string();
    assert!(
        error.contains(&format!("presets.json#/{index}/properties")),
        "{error}"
    );
    assert!(error.contains("CharacterProperties"), "{error}");
    Ok(())
}

#[test]
fn keyx_lists() -> Result<(), Box<dyn Error>> {
    use keyx_package::ListLabel::{Bullet, NoLabel, Number};
    use peitho_core::pptx::capture::DiagnosticKind;
    let output = fixtures::lists_package()?;
    let package = KeyxPackage::read(&output.bytes)?;
    package.validate_emitted(&schema::load_pinned()?)?;
    assert_eq!(package.numbered_ordinals("sequence")?, [3, 4, 5, 7, 8]);
    assert_eq!(package.numbered_ordinals("nested")?, [3, 7, 4]);
    assert_eq!(package.list_levels("nested")?, [0, 1, 0]);
    assert_eq!(package.numbered_ordinals("interrupted")?, [1, 2, 1, 2]);
    assert_eq!(package.numbered_ordinals("continuation")?, [3, 4]);
    assert_eq!(package.numbered_ordinals("nested-plain")?, [3, 7, 4]);
    assert_eq!(package.numbered_ordinals("adjacent")?, [1, 2, 1, 2]);
    assert_eq!(package.numbered_ordinals("schemes")?, [1, 2, 3, 4, 5, 6, 7]);
    assert_eq!(
        package.list_levels("clamped")?,
        [0, 1, 2, 3, 4, 5, 6, 7, 8, 8, 8]
    );
    assert_eq!(package.numbered_ordinals("clamped")?, [1; 11]);
    assert_eq!(
        package.list_levels("clamped-return")?,
        [0, 1, 2, 3, 4, 5, 6, 7, 8, 8, 8, 8, 8]
    );
    assert_eq!(
        package.numbered_ordinals("clamped-return")?,
        [1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 2, 2]
    );
    assert_eq!(package.numbered_ordinals("containers")?, [1, 2, 1, 2]);
    assert_eq!(package.text_group_count("containers")?, 2);
    assert_eq!(
        package.numbered_ordinals("sibling-nested")?,
        [1, 1, 2, 2, 1]
    );
    assert_eq!(package.list_levels("sibling-nested")?, [0, 1, 1, 0, 1]);
    assert_eq!(package.text_group_count("sibling-nested")?, 1);
    let begins_plain = package.paragraphs_named("begins-plain")?;
    assert_eq!(package.list_label(begins_plain[0])?, NoLabel);
    let ended = package.paragraphs_named("ended")?;
    assert_eq!(package.list_label(ended.last().unwrap())?, NoLabel);
    assert_eq!(package.last_paragraph_list_label()?, Bullet);
    assert_eq!(
        output
            .diagnostics
            .iter()
            .filter(|d| matches!(d.kind, DiagnosticKind::ListLevelClamped { .. }))
            .count(),
        4
    );
    assert!(!output
        .diagnostics
        .iter()
        .any(|d| matches!(d.kind, DiagnosticKind::AdjacentOrderedLists)));

    let bullets = package.paragraphs_named("bullets")?;
    assert_eq!(package.list_label(bullets[0])?, Bullet);
    assert_eq!(package.list_label(bullets[3])?, NoLabel);
    let red = &package.list_properties(bullets[0])?["font_color"]["rgba"];
    assert_eq!(red["red"], 1.0);
    assert_eq!(red["green"], 0.0);
    assert_eq!(red["blue"], 0.0);
    let black = package.effective_characters(
        "Red label with black text and enough words to dominate the inherited paragraph style",
    )?;
    assert_eq!(black["character_fill"]["color"]["rgba"]["red"], 0.0);
    assert_eq!(
        package.list_properties(bullets[1])?["font_color"]["rgba"]["red"],
        0.0
    );
    assert_eq!(
        package.list_properties(bullets[1])?["font_color"]["rgba"]["blue"],
        0.0
    );
    assert_eq!(
        package.list_level_properties(bullets[0])?["label"]["string"]["string"],
        "•"
    );
    assert_eq!(
        package.list_level_properties(bullets[1])?["label"]["string"]["string"],
        "◦"
    );
    assert_eq!(
        package.list_level_properties(bullets[5])?["label"]["string"]["string"],
        "▪"
    );
    for index in [0, 1, 2, 4, 5] {
        assert_eq!(
            package.list_level_properties(bullets[index])?["text_indent"],
            1.0
        );
    }
    let paragraph_style = package.preset_properties(
        bullets[4]["style"]["preset_identifier"]
            .as_str()
            .ok_or("missing small-run paragraph preset")?,
    )?;
    assert_eq!(paragraph_style["character_properties"]["font_size"], 24.0);
    let small = package.effective_characters("Small first run")?;
    assert_eq!(small["font_size"], 18.0);
    assert_eq!(small["character_fill"]["color"]["rgba"]["blue"], 1.0);
    assert_eq!(
        package.list_properties(bullets[4])?["font_color"]["rgba"]["blue"],
        1.0
    );
    assert!(package
        .list_properties(bullets[3])?
        .get("font_color")
        .is_none());
    let indents = package.list_level_properties(bullets[2])?;
    assert_eq!(indents["label_indent"], 18.0);
    assert_eq!(indents["text_indent"], 1.0);
    let markerless = package.list_level_properties(bullets[3])?;
    assert_eq!(markerless["label_indent"], 0.0);
    assert_eq!(markerless["text_indent"], 0.0);
    let continuation = package.paragraphs_named("continuation")?;
    assert_eq!(package.list_label(continuation[1])?, NoLabel);
    assert!(continuation[1].get("list_start").is_none());
    assert_eq!(package.list_label(continuation[2])?, Number);
    let interrupted = package.paragraphs_named("interrupted")?;
    assert_eq!(package.list_label(interrupted[2])?, NoLabel);
    assert_eq!(package.list_label(interrupted[5])?, NoLabel);
    let root = package.paragraphs_named("root-ended")?;
    assert_eq!(package.text_group_count("root-ended")?, 2);
    assert_eq!(package.numbered_ordinals("root-ended")?, [1, 1, 2]);
    let root_layout = &package.layout_named("root-ended")?["identifier"];
    let root_slide = package.main["slides"]
        .as_array()
        .unwrap()
        .iter()
        .find(|slide| &slide["layout"] == root_layout)
        .unwrap();
    let root_object = &root_slide["contents"][1];
    assert_eq!(root_object["source_kind"], "user");
    assert!(root_object.get("placeholder_info").is_none());
    let root_plain = root.last().unwrap();
    assert_eq!(
        root_plain["contents"][0]["run"]["string"],
        "After root list."
    );
    assert!(root_plain["list_style"]["preset_identifier"].is_string());
    assert_eq!(package.list_label(root_plain)?, NoLabel);
    assert!(root_plain.get("list_start").is_none());
    for (paragraph, count) in root[1..].iter().zip([1, 2, 1, 1]) {
        assert_eq!(
            package.list_properties(paragraph)?["levels"]
                .as_array()
                .unwrap()
                .len(),
            count
        );
    }
    fixtures::retain("lists.keyx", &output.bytes)?;
    fixtures::retain("lists.md", fixtures::lists_source().as_bytes())?;
    Ok(())
}

#[test]
fn keyx_checker_enforces_list_invariants() -> Result<(), Box<dyn Error>> {
    let mut package = KeyxPackage::read(&fixtures::lists_package()?.bytes)?;
    package.assert_all_references_resolve()?;
    let original = package.main.clone();
    let paragraph = "/slides/0/contents/0/object/textbox/text/paragraphs/0";
    let textbox_id =
        package.main["slides"][0]["contents"][0]["object"]["textbox"]["preset_identifier"].clone();
    for (field, value, message) in [
        (
            "list_style",
            json!({"preset_identifier":"missing-list"}),
            "preset",
        ),
        (
            "list_style",
            json!({"preset_identifier":textbox_id}),
            "list-style preset",
        ),
        (
            "list_style",
            json!({"levels":[{"label":"none","label_indent":0.0,"text_indent":0.0}]}),
            "list-style preset",
        ),
        ("list_level", json!(9), "list_level"),
        ("list_level", json!(-1), "list_level"),
        ("list_level", json!(1.5), "list_level"),
        ("list_start", json!(1), "numbered label"),
    ] {
        package.main = original.clone();
        package.main.pointer_mut(paragraph).unwrap()[field] = value;
        let error = package
            .assert_all_references_resolve()
            .expect_err("checker accepted an invalid list")
            .to_string();
        assert!(error.contains(message), "{field}: {error}");
    }
    for field in ["list_style", "list_level"] {
        package.main = original.clone();
        package
            .main
            .pointer_mut(paragraph)
            .unwrap()
            .as_object_mut()
            .unwrap()
            .remove(field);
        let error = package
            .assert_all_references_resolve()
            .expect_err("checker accepted incomplete list formatting")
            .to_string();
        assert!(error.contains(field), "{field}: {error}");
    }
    package.main = original.clone();
    let list_id = original.pointer(paragraph).unwrap()["list_style"]["preset_identifier"]
        .as_str()
        .unwrap();
    let index = package
        .presets
        .as_array()
        .unwrap()
        .iter()
        .position(|p| p["identifier"] == list_id)
        .unwrap();
    let presets = package.presets.clone();
    package.presets[index]["properties"]["levels"] = json!([]);
    let error = package
        .assert_all_references_resolve()
        .expect_err("checker accepted a list level outside its style")
        .to_string();
    assert!(error.contains("levels"), "{error}");
    package.presets = presets;
    let numbered = "/slides/1/contents/0/object/textbox/text/paragraphs/0";
    for value in [json!(0), json!(-1), json!(4294967296_u64), json!(1.5)] {
        package.main = original.clone();
        package.main.pointer_mut(numbered).unwrap()["list_start"] = value;
        let error = package
            .assert_all_references_resolve()
            .expect_err("checker accepted an invalid ordinal")
            .to_string();
        assert!(error.contains("list_start"), "{error}");
    }
    package.main = original.clone();
    package
        .main
        .pointer_mut(numbered)
        .unwrap()
        .as_object_mut()
        .unwrap()
        .remove("list_start");
    let error = package
        .assert_all_references_resolve()
        .expect_err("checker accepted an implicit ordinal")
        .to_string();
    assert!(error.contains("list_start"), "{error}");
    package.main = original.clone();
    package.main.pointer_mut(paragraph).unwrap()["style"]["left_indent"] = json!(24.0);
    let error = package
        .assert_all_references_resolve()
        .expect_err("checker accepted duplicate list and paragraph indents")
        .to_string();
    assert!(error.contains("paragraph indents"), "{error}");
    package.main = original;
    let layout_id = package.layout_named("root-ended")?["identifier"].clone();
    let slide = package.main["slides"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|slide| slide["layout"] == layout_id)
        .unwrap();
    let plain = slide["contents"][1]["object"]["textbox"]["text"]["paragraphs"]
        .as_array_mut()
        .unwrap()
        .last_mut()
        .unwrap()
        .as_object_mut()
        .unwrap();
    for field in ["list_style", "list_level", "list_start"] {
        plain.remove(field);
    }
    let error = package
        .assert_all_references_resolve()
        .expect_err("checker accepted an implicit list terminator")
        .to_string();
    assert!(
        error.contains("paragraph after a list must explicitly select a list-style preset"),
        "{error}"
    );
    Ok(())
}

#[test]
fn keyx_list_placement_preserves_paragraphs_with_an_unrepresentable_unused_default(
) -> Result<(), Box<dyn Error>> {
    let output = fixtures::lists_package()?;
    let package = KeyxPackage::read(&output.bytes)?;
    package.validate_emitted(&schema::load_pinned()?)?;
    let paragraphs = package.paragraphs_named("list-placement")?;
    assert_eq!(paragraphs.len(), 5);
    for (paragraph, (text, level, label_indent, text_indent)) in paragraphs.iter().zip([
        ("Parent", 0, 0.0, 1.0),
        ("Child", 1, 0.0, 1.0),
        ("Child", 1, 12.0, 0.5),
        ("Child", 1, 0.0, 2.0),
        ("Child", 1, 48.0, 2.0),
    ]) {
        assert_eq!(paragraph["contents"][0]["run"]["string"], text);
        assert_eq!(paragraph["list_level"], level);
        assert_eq!(
            package.list_level_properties(paragraph)?,
            &json!({"label":{"string":{"string":"•"}},"label_indent":label_indent,"text_indent":text_indent})
        );
        assert!(paragraph.get("list_start").is_none());
    }
    assert_eq!(
        package.list_properties(paragraphs[0])?["levels"][1],
        json!({"label":"none","label_indent":0.0,"text_indent":0.0})
    );
    for paragraph in &paragraphs[1..] {
        assert_eq!(
            package.list_properties(paragraph)?["levels"][0],
            json!({"label":{"string":{"string":"•"}},"label_indent":0.0,"text_indent":1.0})
        );
    }
    let layout_id = &package.layout_named("list-placement")?["identifier"];
    assert_eq!(
        &package.main["slides"].as_array().unwrap().last().unwrap()["layout"],
        layout_id
    );
    Ok(())
}

#[test]
fn keyx_schema_checks_list_preset_properties() -> Result<(), Box<dyn Error>> {
    let mut package = KeyxPackage::read(&fixtures::lists_package()?.bytes)?;
    let schemas = schema::load_pinned()?;
    schemas.validate(&package)?;
    let paragraph = "/slides/0/contents/0/object/textbox/text/paragraphs/0";
    let id = package.main.pointer(paragraph).unwrap()["list_style"]["preset_identifier"].clone();
    let list_index = package
        .presets
        .as_array()
        .unwrap()
        .iter()
        .position(|p| p["identifier"] == id)
        .unwrap();
    let original = package.presets.clone();
    for (path, value) in [
        ("/properties/levels/0/label", json!("unknown")),
        ("/properties/levels/0/label/string/string", json!(42)),
        ("/properties/levels/0/label_indent", json!(-1)),
        ("/properties/levels/0/text_indent", json!("points")),
        ("/properties/font_color", json!("red")),
    ] {
        package.presets = original.clone();
        *package.presets[list_index].pointer_mut(path).unwrap() = value;
        let error = schemas
            .validate(&package)
            .expect_err("schema accepted a malformed list preset")
            .to_string();
        assert!(
            error.contains(&format!("presets.json#/{list_index}/properties")),
            "{error}"
        );
        assert!(error.contains(".schema.json#"), "{error}");
    }
    package.presets = original;
    let box_id =
        package.main["slides"][0]["contents"][0]["object"]["textbox"]["preset_identifier"].clone();
    package.main.pointer_mut(paragraph).unwrap()["list_style"]["preset_identifier"] = box_id;
    let error = schemas
        .validate(&package)
        .expect_err("schema accepted mixed list and textbox preset use")
        .to_string();
    assert!(error.contains("more than one kind"), "{error}");
    Ok(())
}

#[test]
fn keyx_task7_list_probes() -> Result<(), Box<dyn Error>> {
    let bytes = fixtures::task7_text_probe_package()?;
    let package = KeyxPackage::read(&bytes)?;
    let original = KeyxPackage::read(&fixtures::task6_text_probe_package()?)?;
    assert_eq!(
        &package.main["slides"].as_array().unwrap()[..69],
        original.main["slides"].as_array().unwrap()
    );
    assert_eq!(
        &package.main["theme"]["slide_layouts"].as_array().unwrap()[..69],
        original.main["theme"]["slide_layouts"].as_array().unwrap()
    );
    assert_eq!(
        &package.presets.as_array().unwrap()[..original.presets.as_array().unwrap().len()],
        original.presets.as_array().unwrap()
    );
    assert_eq!(package.manifest, original.manifest);
    let names = [
        "list-bullet-basic",
        "list-bullet-indents",
        "list-with-left-indent",
        "list-number-starts",
        "list-number-no-start",
        "list-interrupted",
        "list-nested",
        "list-label-colour",
        "list-none-marker",
        "list-first-line-space",
    ];
    assert_eq!(package.slide_count(), 83);
    for (index, name) in names.into_iter().enumerate() {
        let slide = &package.main["slides"][69 + index];
        assert_eq!(slide["layout"], package.layout_named(name)?["identifier"]);
        let objects = slide["contents"].as_array().unwrap();
        assert_eq!(objects.len(), if index == 5 { 2 } else { 1 });
        for object in objects {
            let textbox = &object["object"]["textbox"];
            assert!(textbox.is_object());
            assert!(textbox["text"].to_string().contains(name));
            let preset =
                package.preset_properties(textbox["preset_identifier"].as_str().unwrap())?;
            let properties = package.preset_properties(
                preset["paragraph_properties"]["preset_identifier"]
                    .as_str()
                    .unwrap(),
            )?;
            assert_eq!(properties["character_properties"]["font_name"], "Helvetica");
            assert_eq!(properties["character_properties"]["font_size"], 24.0);
            assert_eq!(
                properties["line_spacing"],
                json!({"kind":"exact","value":30.0})
            );
            assert_eq!(textbox["geometry"]["position"]["y"], 96.0);
            assert_eq!(
                textbox["geometry"]["size"]["width"],
                if index == 5 { 426.0 } else { 852.0 }
            );
        }
    }
    let starts = package.paragraphs_named("list-number-starts")?;
    assert_eq!(
        starts
            .iter()
            .map(|p| p["list_start"].as_u64().unwrap())
            .collect::<Vec<_>>(),
        [3, 4, 5, 1, 7, 8]
    );
    assert_eq!(
        package.list_levels("list-number-starts")?,
        [0, 0, 0, 1, 0, 0]
    );
    assert!(package
        .paragraphs_named("list-number-no-start")?
        .iter()
        .all(|p| p.get("list_start").is_none()));
    assert_eq!(package.list_levels("list-nested")?, [0, 1, 2, 1, 0]);
    for (name, label_indent) in [
        ("list-bullet-basic", 0.0),
        ("list-bullet-indents", 18.0),
        ("list-with-left-indent", 18.0),
    ] {
        let items = package.paragraphs_named(name)?;
        assert_eq!(items.len(), 3);
        for paragraph in items {
            let properties = package.list_level_properties(paragraph)?;
            assert_eq!(properties["label_indent"], label_indent);
            assert_eq!(properties["text_indent"], 1.0);
        }
    }
    let added_indents = &package.main["slides"][71]["contents"][0]["object"]["textbox"];
    let box_properties =
        package.preset_properties(added_indents["preset_identifier"].as_str().unwrap())?;
    let paragraph_properties = package.preset_properties(
        box_properties["paragraph_properties"]["preset_identifier"]
            .as_str()
            .unwrap(),
    )?;
    assert_eq!(paragraph_properties["left_indent"], 42.0);
    assert_eq!(paragraph_properties["first_line_indent"], 18.0);
    for paragraph in package.paragraphs_named("list-with-left-indent")? {
        assert!(paragraph["style"].get("left_indent").is_none());
        assert!(paragraph["style"].get("first_line_indent").is_none());
    }
    let interrupted = package.paragraphs_named("list-interrupted")?;
    assert_eq!(interrupted.len(), 10);
    assert_eq!(
        interrupted[..5]
            .iter()
            .filter_map(|p| p["list_start"].as_u64())
            .collect::<Vec<_>>(),
        [1, 2, 1, 2]
    );
    assert!(interrupted[5..]
        .iter()
        .all(|p| p.get("list_start").is_none()));
    for index in [2, 7] {
        assert_eq!(
            package.list_label(interrupted[index])?,
            keyx_package::ListLabel::NoLabel
        );
    }
    for paragraph in package.paragraphs_named("list-label-colour")? {
        assert_eq!(
            package.list_properties(paragraph)?["font_color"],
            json!({"rgba":{"color_space":"srgb","red":1.0,"green":0.0,"blue":0.0,"alpha":1.0}})
        );
    }
    let markerless = package.paragraphs_named("list-none-marker")?;
    assert_eq!(markerless[0]["list_level"], 1);
    assert_eq!(
        package.list_label(markerless[0])?,
        keyx_package::ListLabel::NoLabel
    );
    assert_eq!(markerless[0]["style"]["left_indent"], 48.0);
    assert_eq!(markerless[0]["style"]["first_line_indent"], 48.0);
    let spacing = package.paragraphs_named("list-first-line-space")?;
    assert!(spacing[0].get("list_style").is_none());
    assert!(spacing[1..]
        .iter()
        .all(|p| p["style"]["space_before"] == 18.0));
    for (index, (name, paragraph_size, runs)) in [
        ("list-paragraph-size-48", 48.0, vec![("Probe A", None)]),
        ("list-run-size-48", 24.0, vec![("Probe B", Some(48.0))]),
        (
            "list-mixed-run-sizes",
            24.0,
            vec![("Pro", Some(12.0)), ("be C", Some(48.0))],
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let slide = &package.main["slides"][79 + index];
        assert_eq!(slide["layout"], package.layout_named(name)?["identifier"]);
        let objects = slide["contents"].as_array().unwrap();
        assert_eq!(objects.len(), 1);
        let textbox = &objects[0]["object"]["textbox"];
        assert_eq!(textbox["geometry"]["position"]["x"], 54.0);
        assert_eq!(
            textbox["geometry"]["position"],
            package.main["slides"][69]["contents"][0]["object"]["textbox"]["geometry"]["position"]
        );
        let paragraphs = package.paragraphs_named(name)?;
        assert_eq!(paragraphs.len(), 1);
        let paragraph = paragraphs[0];
        let properties =
            package.preset_properties(paragraph["style"]["preset_identifier"].as_str().unwrap())?;
        assert_eq!(properties["character_properties"]["font_name"], "Helvetica");
        assert_eq!(
            properties["character_properties"]["font_size"],
            paragraph_size
        );
        assert_eq!(
            package.list_label(paragraph)?,
            keyx_package::ListLabel::Bullet
        );
        assert_eq!(paragraph["list_level"], 0);
        let level = package.list_level_properties(paragraph)?;
        assert_eq!(level["label_indent"], 0.0);
        assert_eq!(level["text_indent"], 1.0);
        let contents = paragraph["contents"].as_array().unwrap();
        assert_eq!(contents.len(), runs.len());
        for (content, (text, size)) in contents.iter().zip(runs) {
            let run = &content["run"];
            assert_eq!(run["string"], text);
            if let Some(size) = size {
                let delta = package
                    .preset_properties(run["style"]["preset_identifier"].as_str().unwrap())?;
                assert_eq!(delta, &json!({"font_size":size}));
            } else {
                assert!(run.get("style").is_none());
            }
            assert_eq!(
                package.effective_characters(text)?["font_size"],
                size.unwrap_or(paragraph_size)
            );
        }
    }
    let slide = &package.main["slides"][82];
    assert_eq!(
        slide["layout"],
        package.layout_named("list-decimal-paren-right")?["identifier"]
    );
    assert_eq!(slide["contents"].as_array().unwrap().len(), 1);
    let textbox = &slide["contents"][0]["object"]["textbox"];
    assert_eq!(
        textbox["geometry"],
        package.main["slides"][69]["contents"][0]["object"]["textbox"]["geometry"]
    );
    let paragraphs = package.paragraphs_named("list-decimal-paren-right")?;
    assert_eq!(paragraphs.len(), 3);
    assert_eq!(
        package.numbered_ordinals("list-decimal-paren-right")?,
        [1, 2, 3]
    );
    for paragraph in paragraphs {
        let properties =
            package.preset_properties(paragraph["style"]["preset_identifier"].as_str().unwrap())?;
        assert_eq!(properties["character_properties"]["font_name"], "Helvetica");
        assert_eq!(properties["character_properties"]["font_size"], 24.0);
        assert_eq!(
            package.list_level_properties(paragraph)?["label"]["number"]["number_format"],
            json!({"kind":"numeric","format":"paren","upper":false})
        );
    }
    package.validate_probe(&schema::load_pinned()?)?;
    fixtures::retain("text-probe.keyx", &bytes)?;
    Ok(())
}

#[test]
fn keyx_breaks_before_styled_text_are_unstyled() -> Result<(), Box<dyn Error>> {
    for kind in ["break-highlight", "break-underline", "break-strike"] {
        let bytes = fixtures::unsupported_text_package(kind)?.bytes;
        let package = KeyxPackage::read(&bytes)?;
        package.assert_all_references_resolve()?;
        let textbox = package.text_placeholder(&package.main["slides"][0], "body")?;
        let contents = textbox["text"]["paragraphs"][0]["contents"]
            .as_array()
            .unwrap();
        assert_eq!(
            contents.len(),
            3,
            "{kind}: breaks must not carry the following style"
        );
        assert_eq!(contents[0], json!({"run":{"string":"first"}}));
        assert_eq!(contents[1], json!({"run":{"string":"\u{2028}"}}));
        assert_eq!(contents[2]["run"]["string"], "second");
        assert!(contents[2]["run"]["style"]["preset_identifier"].is_string());
    }
    Ok(())
}

#[test]
fn keyx_checker_enforces_paint_shape_invariants() -> Result<(), Box<dyn Error>> {
    let bytes = fixtures::text_differences_package()?.bytes;
    let mut accepted = Vec::new();
    for case in [
        "missing-geometry",
        "null-geometry",
        "missing-stroke",
        "null-stroke",
        "preset",
        "text",
        "placeholder",
        "placeholder-info-only",
        "placeholder-info-no-source",
        "order",
    ] {
        let mut package = KeyxPackage::read(&bytes)?;
        let preset = package.main["slides"][1]["contents"][2]["object"]["textbox"]
            ["preset_identifier"]
            .clone();
        let shape = &mut package.main["slides"][1]["contents"][0]["object"]["shape"];
        match case {
            "missing-geometry" => {
                shape.as_object_mut().unwrap().remove("geometry");
            }
            "null-geometry" => shape["geometry"] = serde_json::Value::Null,
            "missing-stroke" => {
                shape.as_object_mut().unwrap().remove("stroke");
            }
            "null-stroke" => shape["stroke"] = serde_json::Value::Null,
            "preset" => shape["preset_identifier"] = preset,
            "text" => shape["text"] = json!({"paragraphs":[]}),
            "placeholder" => {
                let contents = package.main["slides"][1]["contents"]
                    .as_array_mut()
                    .unwrap();
                contents[0]["placeholder_info"] = contents[2]["placeholder_info"].clone();
                contents[0]["source_kind"] = json!("placeholder");
                contents[2]["source_kind"] = json!("user");
                contents[2]
                    .as_object_mut()
                    .unwrap()
                    .remove("placeholder_info");
            }
            "placeholder-info-only" | "placeholder-info-no-source" => {
                let mut object = package.main["slides"][1]["contents"][0].clone();
                object["placeholder_info"] = json!({"tagged":"paint"});
                if case == "placeholder-info-no-source" {
                    object.as_object_mut().unwrap().remove("source_kind");
                }
                package.main["theme"]["slide_layouts"][1]["contents"]
                    .as_array_mut()
                    .unwrap()
                    .insert(0, object);
            }
            "order" => package.main["slides"][1]["contents"]
                .as_array_mut()
                .unwrap()
                .swap(0, 2),
            _ => unreachable!("paint shape corruption"),
        }
        package.assert_probe_references_resolve()?;
        if package.assert_all_references_resolve().is_ok() {
            accepted.push(case);
        }
    }
    assert!(
        accepted.is_empty(),
        "accepted invalid paint shapes: {accepted:?}"
    );
    Ok(())
}

#[test]
fn keyx_checker_rejects_character_preset_parents() -> Result<(), Box<dyn Error>> {
    let bytes = fixtures::text_differences_package()?.bytes;
    let schemas = schema::load_pinned()?;
    let mut package = KeyxPackage::read(&bytes)?;
    let id = package.run_named("bold-off")?["style"]["preset_identifier"].clone();
    let parent = package.run_named("italic")?["style"]["preset_identifier"].clone();
    let preset = package
        .presets
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|p| p["identifier"] == id)
        .unwrap();
    preset["parent_identifier"] = parent;
    package.assert_probe_references_resolve()?;
    let error = package
        .assert_all_references_resolve()
        .expect_err("accepted a parented character delta");
    assert!(error.to_string().contains("parent_identifier"), "{error}");
    for parent in [json!("not-a-registered-preset"), serde_json::Value::Null] {
        let mut package = KeyxPackage::read(&bytes)?;
        let preset = package
            .presets
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|p| p["identifier"] == id)
            .unwrap();
        preset["parent_identifier"] = parent;
        let error = package
            .validate_emitted(&schemas)
            .expect_err("character parents must be rejected before schema traversal");
        assert!(
            error
                .to_string()
                .contains("must not have parent_identifier"),
            "followed a character parent before rejecting it: {error}"
        );
    }
    Ok(())
}

#[test]
fn keyx_text_fixtures_have_light_backgrounds() -> Result<(), Box<dyn Error>> {
    let white = source_support::capture_png_color(1280, 720, false, [255, 255, 255, 255]);
    for bytes in [
        fixtures::text_differences_package()?.bytes,
        fixtures::text_geometry_package()?.bytes,
    ] {
        let package = KeyxPackage::read(&bytes)?;
        assert_eq!(
            package.data_entries_with_bytes(white.bytes()),
            1,
            "dark text needs a light slide background"
        );
    }
    Ok(())
}

#[test]
fn keyx_text_differences() -> Result<(), Box<dyn Error>> {
    let output = fixtures::text_differences_package()?;
    let package = KeyxPackage::read(&output.bytes)?;
    package.validate_emitted(&schema::load_pinned()?)?;
    assert_eq!(package.plain_text()?, fixtures::expected_text());
    assert_eq!(package.character_delta("bold-off")?, json!({"bold":false}));
    assert_eq!(package.character_delta("italic")?, json!({"italic":true}));
    assert_eq!(
        package.character_delta("strike")?,
        json!({"strikethrough":"single"})
    );
    assert_eq!(
        package.character_delta("underline")?,
        json!({"underline":"single"})
    );
    assert_eq!(
        package.character_delta("super")?,
        json!({"baseline_shift":7.2})
    );
    assert_eq!(
        package.character_delta("sub")?,
        json!({"baseline_shift":-6.0})
    );
    assert_eq!(
        package.character_delta("inline-code")?,
        json!({"background_color":{"rgba":{
        "color_space":"srgb","red":1.0,"green":224.0/255.0,"blue":128.0/255.0,"alpha":0.5}}})
    );
    assert!(package
        .run_named("Inherited bold text. ")?
        .get("style")
        .is_none());
    assert_eq!(
        package.run_named("bold-off")?["style"],
        package.run_named("bold-again")?["style"]
    );
    assert_eq!(package.text_group_count("mixed")?, 3);
    // Both checked size and spacing change proportionally: their Keynote
    // tracking ratio is inherited. Baseline shift uses the effective 36 pt.
    assert_eq!(
        package.character_delta("large-super")?,
        json!({"font_size":36.0,"baseline_shift":10.8})
    );
    let base = package.effective_characters("Inherited bold text. ")?;
    assert_eq!(
        base,
        json!({"font_name":"Helvetica","font_size":24.0,"bold":true,"italic":false,
        "tracking":1.0/24.0,"character_fill":{"color":{"rgba":{"color_space":"srgb","red":17.0/255.0,"green":34.0/255.0,"blue":51.0/255.0,"alpha":1.0}}}})
    );
    for (name, key, value) in [
        ("bold-off", "bold", json!(false)),
        ("italic", "italic", json!(true)),
        ("strike", "strikethrough", json!("single")),
        ("underline", "underline", json!("single")),
        ("super", "baseline_shift", json!(7.2)),
        ("sub", "baseline_shift", json!(-6.0)),
    ] {
        let mut expected = base.clone();
        expected[key] = value;
        assert_eq!(package.effective_characters(name)?, expected, "{name}");
    }
    let keyword = package.effective_characters("    let")?;
    assert_eq!(keyword["font_name"], "Courier");
    assert_eq!(keyword["font_size"], 18.0);
    assert_eq!(
        keyword["character_fill"]["color"]["rgba"]["red"],
        190.0 / 255.0
    );
    let free = package.run_named("    second-code  \tend")?;
    assert_eq!(
        package.character_delta(free)?,
        json!({"font_name":"Courier","font_size":18.0})
    );
    assert_eq!(
        package.effective_characters("    second-code  \tend")?["bold"],
        false
    );
    let raw = std::str::from_utf8(package.main_json_bytes())?;
    assert!(raw.contains("\\u0001"));
    assert!(raw.contains("\\t"));
    assert!(!raw.contains('\u{0001}'));
    let objects = package.main["slides"][1]["contents"].as_array().unwrap();
    assert_eq!(objects.len(), 5);
    assert!(objects[..2]
        .iter()
        .all(|o| o["object"].get("shape").is_some()));
    assert!(objects[2..]
        .iter()
        .all(|o| o["object"].get("textbox").is_some()));
    let shape = &objects[0]["object"]["shape"];
    // Frames are already inset to the stroke centre by sealed derivation.
    assert_eq!(
        shape["geometry"],
        json!({"position":{"x":31.5,"y":121.5},"size":{"width":447.0,"height":162.0}})
    );
    assert_eq!(shape["stroke"]["line"]["width"], 3.0);
    assert_eq!(shape["stroke"]["line"]["color"]["rgba"]["alpha"], 0.5);
    assert_eq!(shape["fill"]["color"]["rgba"]["alpha"], 0.75);
    assert!(shape["path"]["bezier"]["path"]
        .as_str()
        .unwrap()
        .contains('A'));
    assert_eq!(objects[1]["object"]["shape"]["stroke"], "empty");
    assert_eq!(output.bytes, fixtures::text_differences_package()?.bytes);
    fixtures::retain("text.keyx", &output.bytes)?;
    Ok(())
}

#[test]
fn keyx_checker_enforces_sparse_character_presets() -> Result<(), Box<dyn Error>> {
    let bytes = fixtures::minimal_title_package()?;
    let run_path = "/slides/0/contents/0/object/textbox/text/paragraphs/0/contents/0/run";
    for (style, properties) in [
        (json!({"bold":true}), json!({"bold":true})),
        (
            json!({"preset_identifier":"character","bold":true}),
            json!({"bold":true}),
        ),
        (json!({"preset_identifier":"character"}), json!({})),
        (
            json!({"preset_identifier":"character"}),
            json!({"alignment":"left"}),
        ),
    ] {
        let mut package = KeyxPackage::read(&bytes)?;
        package.main.pointer_mut(run_path).unwrap()["style"] = style;
        package
            .presets
            .as_array_mut()
            .unwrap()
            .push(json!({"identifier":"character","properties":properties}));
        package.assert_probe_references_resolve()?;
        assert!(
            package.assert_all_references_resolve().is_err(),
            "accepted inline or invalid character style"
        );
    }
    let bytes = fixtures::text_differences_package()?.bytes;
    let mut package = KeyxPackage::read(&bytes)?;
    let preset = package
        .preset(
            package.run_named("bold-off")?["style"]["preset_identifier"]
                .as_str()
                .unwrap(),
        )?
        .clone();
    let mut duplicate = preset;
    duplicate["identifier"] = json!("duplicate-character");
    package.presets.as_array_mut().unwrap().push(duplicate);
    assert!(
        package.assert_all_references_resolve().is_err(),
        "accepted duplicate character delta"
    );
    Ok(())
}

#[test]
fn keyx_schema_checks_character_preset_properties() -> Result<(), Box<dyn Error>> {
    let bytes = fixtures::text_differences_package()?.bytes;
    let schemas = schema::load_pinned()?;
    for (run, property, bad) in [
        ("bold-off", "bold", json!("false")),
        ("strike", "strikethrough", json!(true)),
        ("underline", "underline", json!("bogus")),
        ("super", "baseline_shift", json!("7.2")),
        ("inline-code", "background_color", json!(42)),
    ] {
        let mut package = KeyxPackage::read(&bytes)?;
        let id = package.run_named(run)?["style"]["preset_identifier"].clone();
        let index = package
            .presets
            .as_array()
            .unwrap()
            .iter()
            .position(|p| p["identifier"] == id)
            .unwrap();
        package.presets[index]["properties"][property] = bad;
        let error = schemas.validate(&package).unwrap_err().to_string();
        assert!(
            error.contains(&format!("presets.json#/{index}/properties/{property}: ")),
            "{error}"
        );
        assert!(error.contains("CharacterProperties"), "{error}");
    }
    Ok(())
}

#[test]
fn keyx_rejects_text_owned_by_later_tasks() -> Result<(), Box<dyn Error>> {
    use peitho_core::keyx::test_support::ProbeError;
    let error = fixtures::unsupported_text_package("font-pair")
        .expect_err("silently emitted distinct Latin/East Asian font families");
    let probe = error
        .downcast_ref::<ProbeError>()
        .ok_or_else(|| error.to_string())?;
    assert!(
        matches!(probe, ProbeError::UnsupportedContent { .. }),
        "{error}"
    );
    assert!(error.to_string().contains("Issue #867"), "{error}");
    Ok(())
}

#[test]
fn keyx_accounts_for_empty_text_and_rejects_pictures() -> Result<(), Box<dyn Error>> {
    fixtures::unsupported_text_package("empty-code")?;
    for kind in ["picture-decoration", "picture-box"] {
        let error = fixtures::unsupported_text_package(kind)
            .map(|_| ())
            .expect_err("lost fragment paint or code");
        assert!(error.to_string().contains("image:0"), "{kind}: {error}");
        assert!(error.to_string().contains("task 10"), "{kind}: {error}");
    }
    Ok(())
}

#[test]
fn keyx_mixed_slots_reject_later_task_content() -> Result<(), Box<dyn Error>> {
    for (kind, task) in [("table", "task 9"), ("raster", "task 10")] {
        let error =
            fixtures::later_text_content_package(kind).expect_err("emitted later-task content");
        assert!(error.to_string().contains(task), "{kind}: {error}");
        assert!(error.to_string().contains("body:"), "{kind}: {error}");
    }
    Ok(())
}

#[test]
fn keyx_text_probe_names_later_page_tasks() -> Result<(), Box<dyn Error>> {
    for (kind, task) in [("notes", "task 12"), ("numbers", "task 13")] {
        let error =
            fixtures::later_text_content_package(kind).expect_err("emitted later page properties");
        assert!(error.to_string().contains(task), "{kind}: {error}");
    }
    Ok(())
}

#[test]
fn keyx_paint_rejects_inexpressible_properties_and_audits_empty_text() -> Result<(), Box<dyn Error>>
{
    for (kind, property) in [
        ("box-thin", "box border width"),
        ("box-wide", "box border width"),
        ("decoration-thin", "decoration border width"),
    ] {
        let error =
            fixtures::unsupported_text_package(kind).expect_err("approximated inexpressible paint");
        assert!(error.to_string().contains(property), "{kind}: {error}");
        assert!(
            matches!(
                error.downcast_ref::<peitho_core::keyx::test_support::ProbeError>(),
                Some(peitho_core::keyx::test_support::ProbeError::UnsupportedContent { .. })
            ),
            "{kind}: {error}"
        );
    }
    // Sealed validation already forbids paint on a rectless fragment. Keep
    // that gate, and account for valid, positionless empty text explicitly.
    for kind in ["empty-box", "empty-decoration"] {
        let error = fixtures::unsupported_text_package(kind).expect_err("lost rectless paint");
        assert!(
            error
                .to_string()
                .contains("fragment without a rect must not carry box paint or decorations"),
            "{kind}: {error}"
        );
    }
    let output = fixtures::unsupported_text_package("empty-code")?;
    let package = KeyxPackage::read(&output.bytes)?;
    package.validate_emitted(&schema::load_pinned()?)?;
    assert_eq!(
        package.main["slides"][0]["contents"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(package.plain_text()?, ["test", "Before."]);
    Ok(())
}

#[test]
fn keyx_box_audit_matches_shape_paint_ownership() -> Result<(), Box<dyn Error>> {
    for kind in ["unpainted-radius", "background-paint"] {
        let output = fixtures::unsupported_text_package(kind)?;
        let package = KeyxPackage::read(&output.bytes)?;
        assert!(
            package.main["slides"][0]["contents"]
                .as_array()
                .unwrap()
                .iter()
                .all(|o| o["object"].get("shape").is_none()),
            "{kind}: duplicated captured paint"
        );
    }
    for kind in ["box", "box-border", "decoration"] {
        let output = fixtures::unsupported_text_package(kind)?;
        let package = KeyxPackage::read(&output.bytes)?;
        let shape = &package.main["slides"][0]["contents"][0]["object"]["shape"];
        assert!(shape.is_object(), "{kind}");
        assert!(
            shape.get("path").is_none(),
            "{kind}: rectangle acquired a radius"
        );
        if kind == "box-border" {
            assert!(shape.get("fill").is_none());
        } else {
            assert_eq!(shape["stroke"], "empty");
        }
    }
    for kind in [
        "box",
        "box-border",
        "decoration",
        "underline",
        "strike",
        "baseline",
        "highlight",
        "code",
    ] {
        fixtures::unsupported_text_package(kind)?;
    }
    Ok(())
}

#[test]
fn keyx_rejects_run_separators_at_emission() -> Result<(), Box<dyn Error>> {
    for kind in [
        "run-newline",
        "run-form-feed",
        "run-next-line",
        "run-line-separator",
        "run-line-separator-plain",
    ] {
        let error = fixtures::unsupported_text_package(kind)
            .map(|_| ())
            .expect_err("emitted an unsupported separator in run text");
        assert!(error.to_string().contains("run text"), "{kind}: {error}");
    }
    Ok(())
}

#[test]
fn keyx_checker_rejects_styled_line_separators() -> Result<(), Box<dyn Error>> {
    let bytes = fixtures::text_differences_package()?.bytes;
    let mut package = KeyxPackage::read(&bytes)?;
    let run = &mut package.main["slides"][0]["contents"][0]["object"]["textbox"]["text"]
        ["paragraphs"][0]["contents"][1]["run"];
    assert!(run["style"]["preset_identifier"].is_string());
    run["string"] = json!("styled\u{2028}text");
    package.assert_probe_references_resolve()?;
    let error = package
        .assert_all_references_resolve()
        .expect_err("accepted U+2028 in a styled run");
    assert!(error.to_string().contains("U+2028"), "{error}");
    Ok(())
}

#[test]
fn keyx_task6_package_hashes_are_stable() -> Result<(), Box<dyn Error>> {
    for (bytes, expected) in [
        (
            fixtures::text_differences_package()?.bytes,
            "8ab2880a00a96b8e2706cea94c63013e1212fc3ef5f360434486aea413a7c386",
        ),
        (
            fixtures::task6_text_probe_package()?,
            "f89af46d5d5dc12309df2883293c5325018c4ff16d87319df3ce435d55cd8669",
        ),
    ] {
        assert_eq!(
            Sha256::digest(bytes)
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>(),
            expected
        );
    }
    Ok(())
}

#[test]
fn keyx_deck_reuses_its_root_text_preset() -> Result<(), Box<dyn Error>> {
    let bytes = fixtures::root_preset_reuse_package()?.bytes;
    let package = KeyxPackage::read(&bytes)?;
    package.validate_emitted(&schema::load_pinned()?)?;
    let ids = package.main["slides"]
        .as_array()
        .unwrap()
        .iter()
        .map(|slide| {
            let free = slide["contents"]
                .as_array()
                .unwrap()
                .iter()
                .find(|o| o["source_kind"] == "user")
                .unwrap();
            free["object"]["textbox"]["preset_identifier"].clone()
        })
        .collect::<Vec<_>>();
    assert_eq!(ids.len(), 2);
    assert_eq!(ids[0], ids[1]);
    assert_eq!(
        package.presets.as_array().unwrap().len(),
        4,
        "one slot preset pair and one shared root preset pair"
    );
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
        assert_eq!(
            tagged["text"]["paragraphs"][0]["contents"][1],
            json!({"run":{"string":"\u{2028}"}})
        );
        let continuation = tagged["text"]["paragraphs"][0]["contents"][2]["run"]["string"]
            .as_str()
            .ok_or("hard line break lost its run")?;
        assert_eq!(continuation, "first line displacement.");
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
    let delta =
        package.character_delta(&keyed_title["text"]["paragraphs"][0]["contents"][0]["run"])?;
    assert_eq!(
        delta,
        json!({"font_name":"Hiragino Sans", "font_size":30.0,"bold":false,"italic":false,"tracking":0.0,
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
        package.character_delta(&keyed_tagged["text"]["paragraphs"][0]["contents"][0]["run"])?,
        json!({"font_size":30.0,"tracking":1.0/30.0})
    );
    let keyed_body = package.text_placeholder(keyed, "body")?;
    assert_eq!(
        package.character_delta(&keyed_body["text"]["paragraphs"][1]["contents"][0]["run"])?,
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
    let mut task5_main = package.main.clone();
    task5_main["slides"].as_array_mut().unwrap().truncate(54);
    task5_main["theme"]["slide_layouts"]
        .as_array_mut()
        .unwrap()
        .truncate(54);
    let task5 = json!({"main":task5_main,"presets":&package.presets.as_array().unwrap()[..108],"manifest":package.manifest});
    assert_eq!(
        Sha256::digest(serde_json::to_vec(&task5)?)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>(),
        "9d2f04652e7636d4ba86c87e67cc74427dd02e90198eaf913bf610d07f0e3330"
    );
    let mut task6_main = package.main.clone();
    task6_main["slides"].as_array_mut().unwrap().truncate(64);
    task6_main["theme"]["slide_layouts"]
        .as_array_mut()
        .unwrap()
        .truncate(64);
    let task6 = json!({"main":task6_main,"presets":&package.presets.as_array().unwrap()[..115],"manifest":package.manifest});
    assert_eq!(
        Sha256::digest(serde_json::to_vec(&task6)?)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>(),
        "852f8b7cd4d4e42e7e27a6aa3366339e86f5bc453dea02387d2efd87b1bcc20f"
    );
    assert_eq!((package.layout_count(), package.slide_count()), (90, 90));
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
fn keyx_task6_text_property_probes() -> Result<(), Box<dyn Error>> {
    let bytes = fixtures::text_probe_package()?;
    let package = KeyxPackage::read(&bytes)?;
    package.validate_probe(&schema::load_pinned()?)?;
    let names = [
        "char-preset-bold",
        "char-preset-parented",
        "strike",
        "underline",
        "superscript",
        "subscript",
        "highlight",
        "code-whitespace",
        "code-box",
        "control-chars",
    ];
    for (index, name) in names.into_iter().enumerate() {
        let slide = &package.main["slides"][54 + index];
        assert_eq!(slide["layout"], package.layout_named(name)?["identifier"]);
        let contents = slide["contents"].as_array().unwrap();
        assert_eq!(contents.len(), if name == "code-box" { 2 } else { 1 });
        let textbox = contents
            .iter()
            .find_map(|o| o["object"].get("textbox"))
            .unwrap();
        let preset = package.preset_properties(textbox["preset_identifier"].as_str().unwrap())?;
        let paragraph = package.preset_properties(
            preset["paragraph_properties"]["preset_identifier"]
                .as_str()
                .unwrap(),
        )?;
        assert_eq!(paragraph["character_properties"]["font_name"], "Helvetica");
        assert_eq!(paragraph["character_properties"]["font_size"], 24.0);
        assert!(textbox["text"].to_string().contains(name));
    }
    let slide_runs = |index: usize| {
        &package.main["slides"][index]["contents"][0]["object"]["textbox"]["text"]["paragraphs"][0]
            ["contents"]
    };
    assert_eq!(
        package.character_delta(&slide_runs(54)[1]["run"])?,
        json!({"bold":true})
    );
    assert_eq!(
        package.character_delta(&slide_runs(55)[1]["run"])?,
        slide_runs(55)[3]["run"]["style"]
    );
    assert_eq!(
        package.character_delta(&slide_runs(56)[1]["run"])?,
        json!({"strikethrough":"single"})
    );
    assert_eq!(
        package.character_delta(&slide_runs(57)[1]["run"])?,
        json!({"underline":"single"})
    );
    assert_eq!(
        package.character_delta(&slide_runs(58)[1]["run"])?,
        json!({"baseline_shift":7.2})
    );
    assert_eq!(
        package.character_delta(&slide_runs(59)[1]["run"])?,
        json!({"baseline_shift":-6.0})
    );
    assert!(package
        .character_delta(&slide_runs(60)[1]["run"])?
        .get("background_color")
        .is_some());
    assert_eq!(
        slide_runs(61)[1]["run"]["string"],
        "    a  b\tc\u{2028}\u{2028}    a  b\tc"
    );
    assert_eq!(slide_runs(63)[1]["run"]["string"], "a\u{0001}b\u{007f}c\td");
    assert!(package.main["slides"][62]["contents"][0]["object"]
        .get("shape")
        .is_some());
    fixtures::retain("text-probe.keyx", &bytes)?;
    Ok(())
}

#[test]
fn keyx_round1_measurement_probes() -> Result<(), Box<dyn Error>> {
    let bytes = fixtures::text_probe_package()?;
    let package = KeyxPackage::read(&bytes)?;
    package.validate_probe(&schema::load_pinned()?)?;
    let names = [
        "shape-border-only",
        "shape-border-alpha0",
        "shape-fill-no-stroke",
        "break-before-highlight",
        "break-before-underline",
    ];
    for (offset, name) in names.into_iter().enumerate() {
        let slide = &package.main["slides"][64 + offset];
        let layout = package.layout_named(name)?;
        assert_eq!(slide["layout"], layout["identifier"]);
        assert!(
            layout.get("background").is_none(),
            "measure on the default background"
        );
        let contents = slide["contents"].as_array().unwrap();
        let textbox = contents
            .iter()
            .find_map(|o| o["object"].get("textbox"))
            .unwrap();
        let box_style =
            package.preset_properties(textbox["preset_identifier"].as_str().unwrap())?;
        let style = package.preset_properties(
            box_style["paragraph_properties"]["preset_identifier"]
                .as_str()
                .unwrap(),
        )?;
        assert_eq!(style["character_properties"]["font_name"], "Helvetica");
        assert_eq!(style["character_properties"]["font_size"], 24.0);
        assert!(textbox["text"].to_string().contains(name));
        if offset < 3 {
            assert_eq!(contents.len(), 2);
            let shape = &contents[0]["object"]["shape"];
            assert!(shape.get("preset_identifier").is_none());
            assert!(shape.get("shadow").is_none());
            let right = shape["geometry"]["position"]["x"].as_f64().unwrap()
                + shape["geometry"]["size"]["width"].as_f64().unwrap();
            assert!(
                textbox["geometry"]["position"]["x"].as_f64().unwrap() > right,
                "label must sit beside the shape"
            );
            if offset == 0 {
                assert!(shape.get("fill").is_none());
                assert!(shape["stroke"]["line"].is_object());
            }
            if offset == 1 {
                assert_eq!(shape["fill"]["color"]["rgba"]["alpha"], 0.0);
                assert!(shape["stroke"]["line"].is_object());
            }
            if offset == 2 {
                assert!(shape["fill"].is_object());
                assert_eq!(shape["stroke"], "empty");
            }
        } else {
            assert_eq!(contents.len(), 1);
            let paragraphs = textbox["text"]["paragraphs"].as_array().unwrap();
            let current = &paragraphs[1]["contents"];
            let old = &paragraphs[2]["contents"];
            assert_eq!(current.as_array().unwrap().len(), 3);
            assert_eq!(current[0], json!({"run":{"string":"first"}}));
            assert_eq!(current[1], json!({"run":{"string":"\u{2028}"}}));
            assert_eq!(current[2]["run"]["string"], "second");
            assert_eq!(old[0], json!({"run":{"string":"first"}}));
            assert_eq!(old[1]["run"]["string"], "\u{2028}second");
            assert_eq!(old[1]["run"]["style"], current[2]["run"]["style"]);
            let delta = package.character_delta(&current[2]["run"])?;
            if offset == 3 {
                assert!(delta["background_color"].is_object());
            } else {
                assert_eq!(delta, json!({"underline":"single"}));
            }
        }
    }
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
        p.add_slide(layout)?.fill_text(title, "Parent schema")?;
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
                package.assert_probe_references_resolve()?;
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
