//! Numbering regressions authored only from package JSON.

use serde_json::{json, Value};

use super::{KeyxPackage, Result};

fn number_label(kind: &str) -> Value {
    json!({"number":{"number_format":{"kind":kind,"format":"decimal","upper":false}}})
}

fn add_list_preset(package: &mut KeyxPackage, id: &str, label: Value) {
    let levels: Vec<_> = (0..3)
        .map(|_| json!({"label":label,"label_indent":0.0,"text_indent":1.0}))
        .collect();
    package.presets.as_array_mut().unwrap().push(json!({
        "identifier":id,"properties":{"levels":levels}
    }));
}

fn add_list_presets(package: &mut KeyxPackage) {
    for (id, label) in [
        ("checker-numbered", number_label("numeric")),
        ("checker-same-numbered", number_label("numeric")),
        ("checker-roman", number_label("roman")),
        ("checker-bullet", json!({"string":{"string":"•"}})),
        ("checker-unlabelled", json!("none")),
    ] {
        add_list_preset(package, id, label);
    }
    package.presets.as_array_mut().unwrap().push(json!({
        "identifier":"checker-inherited","parent_identifier":"checker-numbered","properties":{}
    }));
}

fn paragraph(preset: Option<&str>, level: u8, start: Option<u32>) -> Value {
    let mut paragraph = json!({"contents":[{"run":{"string":"Item"}}]});
    if let Some(preset) = preset {
        paragraph["list_style"] = json!({"preset_identifier":preset});
        paragraph["list_level"] = json!(level);
    }
    if let Some(start) = start {
        paragraph["list_start"] = json!(start);
    }
    paragraph
}

#[test]
fn keyx_checker_models_numbering_count_on_and_resets_from_wire() -> Result<()> {
    let mut package = KeyxPackage::read(&crate::fixtures::lists_package()?.bytes)?;
    add_list_presets(&mut package);
    let number = |level, start| paragraph(Some("checker-numbered"), level, start);
    let bullet = |level| paragraph(Some("checker-bullet"), level, None);
    let unlabelled = |level| paragraph(Some("checker-unlabelled"), level, None);
    let bare = || paragraph(None, 0, None);
    for (name, paragraphs, expected) in [
        (
            "flat",
            vec![number(0, Some(1)), number(0, None)],
            vec![1, 2],
        ),
        (
            "restart",
            vec![
                number(0, Some(3)),
                number(0, None),
                number(0, Some(1)),
                number(0, None),
            ],
            vec![3, 4, 1, 2],
        ),
        // Measured 2026-12-10: even entirely bare paragraphs preserve level 0.
        (
            "bare paragraphs",
            vec![number(0, Some(1)), bare(), bare(), number(0, None)],
            vec![1, 2],
        ),
        (
            "deeper bullets",
            vec![number(0, Some(1)), bullet(1), bullet(1), number(0, None)],
            vec![1, 2],
        ),
        (
            "deeper numbering",
            vec![number(0, Some(1)), number(1, Some(7)), number(0, None)],
            vec![1, 7, 2],
        ),
        (
            "same-level unlabelled",
            vec![number(1, Some(3)), unlabelled(1), number(1, None)],
            vec![3, 4],
        ),
        (
            "explicit after bullet",
            vec![
                number(0, Some(1)),
                bullet(0),
                number(0, Some(2)),
                number(0, None),
            ],
            vec![1, 2, 3],
        ),
        (
            "inherited levels",
            vec![
                paragraph(Some("checker-inherited"), 0, Some(1)),
                paragraph(Some("checker-inherited"), 0, None),
            ],
            vec![1, 2],
        ),
    ] {
        assert_eq!(
            package.numbered_ordinals_in(&paragraphs)?,
            expected,
            "{name}"
        );
    }
    for (name, paragraphs, offending) in [
        ("first item", vec![number(0, None)], 0),
        (
            "first deeper item",
            vec![number(0, Some(1)), number(1, None)],
            1,
        ),
        (
            "same-level bullet",
            vec![number(0, Some(1)), bullet(0), number(0, None)],
            2,
        ),
        (
            "shallower bullet",
            vec![number(2, Some(1)), bullet(1), number(2, None)],
            2,
        ),
        (
            "shallower numbering",
            vec![number(1, Some(1)), number(0, Some(1)), number(1, None)],
            2,
        ),
        (
            "shallower unlabelled",
            vec![number(1, Some(1)), unlabelled(0), number(1, None)],
            2,
        ),
        (
            "bare clears deeper",
            vec![number(1, Some(1)), unlabelled(1), bare(), number(1, None)],
            3,
        ),
        (
            "same properties, different preset",
            vec![
                number(0, Some(1)),
                paragraph(Some("checker-same-numbered"), 0, None),
            ],
            1,
        ),
        (
            "changed scheme",
            vec![
                number(0, Some(1)),
                paragraph(Some("checker-roman"), 0, None),
            ],
            1,
        ),
        (
            "ordinal overflow",
            vec![number(0, Some(u32::MAX)), number(0, None)],
            1,
        ),
    ] {
        let error = package
            .numbered_ordinals_in(&paragraphs)
            .expect_err("checker accepted indeterminate numbering")
            .to_string();
        assert!(
            error.contains(&format!("main.json#/paragraphs/{offending}")),
            "{name}: {error}"
        );
        assert!(error.contains("list_start"), "{name}: {error}");
    }
    Ok(())
}

fn assert_missing_start(package: &KeyxPackage, schemas: &crate::schema::Schemas, at: &str) {
    for result in [
        package.assert_all_references_resolve(),
        package.validate_emitted(schemas),
    ] {
        let error = result
            .expect_err("package gate accepted indeterminate numbering")
            .to_string();
        assert!(error.contains(&format!("main.json#{at}")), "{error}");
        assert!(error.contains("list_start"), "{error}");
    }
}

#[test]
fn keyx_checker_checks_numbering_in_each_slide_and_layout_textbox() -> Result<()> {
    let mut package = KeyxPackage::read(&crate::fixtures::lists_package()?.bytes)?;
    let schemas = crate::schema::load_pinned()?;
    let layout_id = &package.layout_named("flat")?["identifier"];
    let slide = package.main["slides"]
        .as_array()
        .unwrap()
        .iter()
        .position(|slide| &slide["layout"] == layout_id)
        .unwrap();
    let layout = package.main["theme"]["slide_layouts"]
        .as_array()
        .unwrap()
        .iter()
        .position(|layout| &layout["identifier"] == layout_id)
        .unwrap();
    let first = package.main["slides"][slide]["contents"][0].clone();
    let mut second = first.clone();
    second["source_kind"] = json!("user");
    second.as_object_mut().unwrap().remove("placeholder_info");
    second["object"]["textbox"]["text"]["paragraphs"][0]["list_start"] = json!(4);
    let original = package.main.clone();
    for owner in [
        format!("/slides/{slide}"),
        format!("/theme/slide_layouts/{layout}"),
    ] {
        package.main = original.clone();
        package.main.pointer_mut(&owner).unwrap()["contents"] = json!([first, second]);
        package.validate_emitted(&schemas)?;
        let at = format!("{owner}/contents/1/object/textbox/text/paragraphs/0");
        package
            .main
            .pointer_mut(&at)
            .unwrap()
            .as_object_mut()
            .unwrap()
            .remove("list_start");
        assert_missing_start(&package, &schemas, &at);
    }
    Ok(())
}

#[test]
fn keyx_checker_checks_numbering_in_each_slide_and_layout_cell() -> Result<()> {
    let mut package = KeyxPackage::read(&crate::fixtures::tables_package()?.bytes)?;
    let schemas = crate::schema::load_pinned()?;
    add_list_preset(&mut package, "checker-numbered", number_label("numeric"));
    let mut object = package.main["slides"][0]["contents"][0].clone();
    for (column, seed, expected) in [(0, 1, [1, 2]), (1, 3, [3, 4])] {
        let cell = &mut object["object"]["table"]["content"][0]["cells"][column];
        let paragraphs: Vec<_> = [Some(seed), None]
            .into_iter()
            .map(|start| {
                let mut p = paragraph(Some("checker-numbered"), 0, start);
                p["style"] = cell["text_properties"].clone();
                p
            })
            .collect();
        assert_eq!(package.numbered_ordinals_in(&paragraphs)?, expected);
        cell["unformatted_value"]["rich_text"]["paragraphs"] = json!(paragraphs);
        cell["value"] = json!("Item\nItem");
    }
    let original = package.main.clone();
    for owner in ["/slides/0", "/theme/slide_layouts/0"] {
        package.main = original.clone();
        let contents = package.main.pointer_mut(owner).unwrap()["contents"]
            .as_array_mut()
            .unwrap();
        let index = contents.len();
        contents.push(object.clone());
        package.validate_emitted(&schemas)?;
        let at = format!("{owner}/contents/{index}/object/table/content/0/cells/1/unformatted_value/rich_text/paragraphs/0");
        package
            .main
            .pointer_mut(&at)
            .unwrap()
            .as_object_mut()
            .unwrap()
            .remove("list_start");
        assert_missing_start(&package, &schemas, &at);
    }
    Ok(())
}
