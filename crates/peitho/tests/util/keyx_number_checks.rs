//! Independent checks of predefined numbers and their untagged literal fallbacks.

use super::*;

pub(super) fn is_number(object: &Value) -> bool {
    object["placeholder_info"]["defined"]["kind"] == "slide_number"
}

pub(super) fn same_placeholder(left: &Value, right: &Value) -> bool {
    // Visibility is a per-slide value, never part of placeholder identity.
    if left["defined"]["kind"] == "slide_number" && right["defined"]["kind"] == "slide_number" {
        true
    } else {
        left == right
    }
}

fn fields(value: &Value, at: &str, allowed: &[&str]) -> Result<()> {
    let object = value
        .as_object()
        .ok_or_else(|| error(at, "number object required"))?;
    for key in object.keys() {
        if !allowed.contains(&key.as_str()) {
            return Err(error(&pointer(at, key), "unexpected number field"));
        }
    }
    Ok(())
}

fn number_text(
    package: &KeyxPackage,
    textbox: &Value,
    at: &str,
    automatic: bool,
    expected_east_asian: Option<&str>,
) -> Result<String> {
    fields(textbox, at, &["geometry", "preset_identifier", "text"])?;
    let geometry = &textbox["geometry"];
    fields(
        geometry,
        &pointer(at, "geometry"),
        &["position", "size", "width_valid", "height_valid"],
    )?;
    for (owner, keys) in [("position", ["x", "y"]), ("size", ["width", "height"])] {
        let path = format!("{at}/geometry/{owner}");
        fields(&geometry[owner], &path, &keys)?;
        for key in keys {
            if !geometry[owner][key]
                .as_f64()
                .is_some_and(|v| v.is_finite() && (owner != "size" || v > 0.0))
            {
                return Err(error(
                    &pointer(&path, key),
                    "finite measured number geometry required",
                ));
            }
        }
    }
    if geometry["width_valid"].as_bool().is_none() || geometry["height_valid"] != false {
        return Err(error(
            &pointer(at, "geometry"),
            "number requires explicit wrap width and natural height",
        ));
    }
    let text = &textbox["text"];
    let path = pointer(at, "text");
    fields(text, &path, &["paragraphs"])?;
    let paragraphs = text["paragraphs"]
        .as_array()
        .filter(|p| !p.is_empty() && (!automatic || p.len() == 1))
        .ok_or_else(|| {
            error(
                &path,
                "number requires measured paragraphs; automatic requires one",
            )
        })?;
    let mut strings = Vec::new();
    let mut common_characters = None;
    for (index, paragraph) in paragraphs.iter().enumerate() {
        let path = format!("{path}/paragraphs/{index}");
        fields(paragraph, &path, &["contents", "style"])?;
        let parts = paragraph["contents"]
            .as_array()
            .filter(|p| !p.is_empty())
            .ok_or_else(|| {
                error(
                    &path,
                    "number requires exact literal runs, never a number field",
                )
            })?;
        if paragraph.get("style") != paragraphs[0].get("style") {
            return Err(error(
                &path,
                "every literal number paragraph requires the same number style",
            ));
        }
        if automatic && paragraph.get("style").is_some() {
            return Err(error(
                &path,
                "automatic number style must come from its textbox preset",
            ));
        }
        let mut text = String::new();
        for (index, part) in parts.iter().enumerate() {
            let path = format!("{path}/contents/{index}");
            fields(part, &path, &["run"])?;
            let run = &part["run"];
            fields(run, &pointer(&path, "run"), &["string", "style"])?;
            let string = run["string"]
                .as_str()
                .ok_or_else(|| error(&path, "number run requires its exact measured string"))?;
            // Script stretches can change only the family. All other run
            // properties must stay identical across the measured number.
            let mut characters = package.character_delta(run)?;
            let font_name = characters
                .as_object_mut()
                .ok_or("number character properties required")?
                .remove("font_name");
            // The script fixtures author only 頁 in automatic suffixes. Keep
            // this expectation independent of the exporter's classifier and
            // check the exact family, including selector/joiner continuations.
            if automatic && characters.as_object().is_none_or(|p| !p.is_empty()) {
                return Err(error(
                    &path,
                    "automatic number style must come from its textbox preset",
                ));
            }
            if automatic
                && font_name.is_some_and(|font| {
                    expected_east_asian.is_none()
                        || font.as_str() != expected_east_asian
                        || string.is_empty()
                        || !string.chars().all(|c| {
                            matches!(c, '頁' | '\u{fe00}'..='\u{fe0f}' | '\u{e0100}'..='\u{e01ef}' | '\u{200c}' | '\u{200d}')
                        })
                })
            {
                return Err(error(
                    &path,
                    "automatic number font requires an East Asian/neutral run and its expected East Asian family",
                ));
            }
            if common_characters
                .as_ref()
                .is_some_and(|common| common != &characters)
            {
                return Err(error(
                    &path,
                    "every literal number paragraph requires the same number style",
                ));
            }
            common_characters = Some(characters);
            text.push_str(string);
        }
        strings.push(text);
    }
    Ok(strings.join("\n"))
}

fn number_placeholder<'a>(
    package: &KeyxPackage,
    object: &'a Value,
    at: &str,
    expected_east_asian: Option<&str>,
) -> Result<&'a Value> {
    fields(object, at, &["source_kind", "object", "placeholder_info"])?;
    let info = &object["placeholder_info"];
    fields(info, &pointer(at, "placeholder_info"), &["defined"])?;
    fields(
        &info["defined"],
        &format!("{at}/placeholder_info/defined"),
        &["kind", "is_visible"],
    )?;
    if info["defined"]["kind"] != "slide_number"
        || info["defined"]["is_visible"].as_bool().is_none()
    {
        return Err(error(
            &format!("{at}/placeholder_info/defined"),
            "number kind and explicit is_visible required",
        ));
    }
    if object["source_kind"] != "placeholder" {
        return Err(error(
            &pointer(at, "source_kind"),
            "number must be a predefined placeholder",
        ));
    }
    fields(&object["object"], &pointer(at, "object"), &["textbox"])?;
    let textbox = &object["object"]["textbox"];
    number_text(
        package,
        textbox,
        &format!("{at}/object/textbox"),
        true,
        expected_east_asian,
    )?;
    Ok(textbox)
}

impl KeyxPackage {
    /// Return only paths whose widths and exact literal strings follow the
    /// number policy. Ordinary content retains its stricter fixed-width audit.
    pub(super) fn assert_page_numbers(&self) -> Result<BTreeSet<String>> {
        let mut paths = BTreeSet::new();
        let mut layouts = BTreeMap::new();
        for (index, layout) in self.main["theme"]["slide_layouts"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
        {
            let mut number = None;
            for (object_index, object) in layout["contents"]
                .as_array()
                .into_iter()
                .flatten()
                .enumerate()
            {
                if !is_number(object) {
                    continue;
                }
                let at = format!("main.json#/theme/slide_layouts/{index}/contents/{object_index}");
                let textbox = number_placeholder(self, object, &at, None)?;
                if number.replace(textbox).is_some() {
                    return Err(error(&at, "layout has duplicate slide_number placeholders"));
                }
                if object["placeholder_info"]["defined"]["is_visible"] != true {
                    return Err(error(
                        &at,
                        "layout number must be available for slides to turn on",
                    ));
                }
                if !number_text(self, textbox, &format!("{at}/object/textbox"), true, None)?
                    .is_empty()
                {
                    return Err(error(&at, "layout number has no authored prompt text"));
                }
                paths.insert(format!("{at}/object/textbox"));
            }
            if let Some(number) = number {
                layouts.insert(
                    layout["identifier"]
                        .as_str()
                        .ok_or("number layout identifier required")?,
                    (number, layout["name"].as_str()),
                );
            }
        }
        for (index, slide) in self.main["slides"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
        {
            let Some((base, layout_name)) = slide["layout"].as_str().and_then(|id| layouts.get(id))
            else {
                continue;
            };
            // Known authored fixture inputs, not values inferred from the
            // emitted run or its selected character preset.
            let expected_east_asian = match (layout_name, index) {
                (Some("script-number-suffix"), _) | (Some("script-overrides"), 0..=2) => {
                    Some("Hiragino Mincho ProN")
                }
                (Some("script-overrides"), 4) => Some("Hiragino Sans"),
                _ => None,
            };
            let mut control = None;
            let mut literals = 0;
            for (object_index, object) in slide["contents"]
                .as_array()
                .into_iter()
                .flatten()
                .enumerate()
            {
                let at = format!("main.json#/slides/{index}/contents/{object_index}");
                if is_number(object) {
                    number_placeholder(self, object, &at, expected_east_asian)?;
                    if control.replace(object).is_some() {
                        return Err(error(&at, "slide has duplicate slide_number placeholders"));
                    }
                    if object["placeholder_info"]["defined"]["is_visible"] != true {
                        return Err(error(
                            &at,
                            "automatic number must be visible; omitted numbers have no object",
                        ));
                    }
                    paths.insert(format!("{at}/object/textbox"));
                } else if object["object"]["textbox"]["preset_identifier"]
                    == base["preset_identifier"]
                {
                    if object["source_kind"] != "user" || object.get("placeholder_info").is_some() {
                        return Err(error(
                            &at,
                            "literal number must be an untagged user text box",
                        ));
                    }
                    fields(object, &at, &["source_kind", "object"])?;
                    fields(&object["object"], &pointer(&at, "object"), &["textbox"])?;
                    if number_text(
                        self,
                        &object["object"]["textbox"],
                        &format!("{at}/object/textbox"),
                        false,
                        None,
                    )?
                    .is_empty()
                    {
                        return Err(error(&at, "literal number cannot be empty"));
                    }
                    literals += 1;
                    paths.insert(format!("{at}/object/textbox"));
                }
            }
            let at = format!("main.json#/slides/{index}/contents");
            if literals > 1 || (literals != 0 && control.is_some()) {
                return Err(error(
                    &at,
                    "literal number must be unique and omit the automatic number",
                ));
            }
        }
        Ok(paths)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn keyx_automatic_number_checker_restricts_script_fonts() -> Result<()> {
        let bytes = crate::fixtures::script_runs_package(false)?.bytes;
        let original = KeyxPackage::read(&bytes)?;
        original.assert_page_numbers()?;
        let textbox_path = "/slides/8/contents/1/object/textbox";
        let run_path = format!("{textbox_path}/text/paragraphs/0/contents/1/run");
        assert_eq!(original.main.pointer(&run_path).unwrap()["string"], "頁");
        for string in ["A", "頁A", " ", ""] {
            let mut package = KeyxPackage::read(&bytes)?;
            package.main.pointer_mut(&run_path).unwrap()["string"] = json!(string);
            assert!(
                package.assert_page_numbers().is_err(),
                "accepted an automatic number font on {string:?}"
            );
        }
        let mut package = KeyxPackage::read(&bytes)?;
        let id = package.main.pointer(&run_path).unwrap()["style"]["preset_identifier"].clone();
        let preset = package
            .presets
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|p| p["identifier"] == id)
            .unwrap();
        preset["properties"]["font_name"] = json!("Wrong East Asian Family");
        assert!(
            package.assert_page_numbers().is_err(),
            "accepted the wrong East Asian family"
        );

        let mut package = KeyxPackage::read(&bytes)?;
        package.main.pointer_mut(&run_path).unwrap()["string"] =
            json!("頁\u{fe0f}\u{e0100}\u{200c}\u{200d}");
        package.assert_page_numbers()?;
        Ok(())
    }

    #[test]
    fn keyx_number_checker_rejects_mutations() -> Result<()> {
        for automatic in [false, true] {
            let form = if automatic {
                crate::fixtures::NumberForm::Total
            } else {
                crate::fixtures::NumberForm::Decorated
            };
            let bytes = crate::fixtures::numbers_fixture(false, form)?.output.bytes;
            let original = KeyxPackage::read(&bytes)?;
            original.assert_all_references_resolve()?;
            let contents = original.main["slides"][0]["contents"].as_array().unwrap();
            let base = &original.layout_named("measurement")?["contents"]
                .as_array()
                .unwrap()
                .iter()
                .find(|o| is_number(o))
                .unwrap()["object"]["textbox"]["preset_identifier"];
            let index = contents
                .iter()
                .position(|o| {
                    if automatic {
                        is_number(o)
                    } else {
                        o["source_kind"] == "user"
                            && o["object"]["textbox"]["preset_identifier"] == *base
                    }
                })
                .unwrap();
            let object = format!("/slides/0/contents/{index}");
            let textbox = format!("{object}/object/textbox");
            let mut mutations = vec![
                (
                    format!("{textbox}/geometry/width_valid"),
                    Value::Null,
                    "explicit wrap width",
                ),
                (
                    format!("{textbox}/geometry/height_valid"),
                    json!(true),
                    "natural height",
                ),
                (
                    format!("{textbox}/geometry/size/width"),
                    json!(0),
                    "finite measured number geometry",
                ),
                (
                    format!("{textbox}/text"),
                    json!({"string":"1"}),
                    "unexpected number field",
                ),
                (
                    format!("{textbox}/text/paragraphs/0/contents/0"),
                    json!({"slide_number":{}}),
                    "unexpected number field",
                ),
                (
                    format!("{textbox}/text/paragraphs/0/contents/0/run"),
                    json!({"string":"1","field":"slide_number"}),
                    "unexpected number field",
                ),
            ];
            if automatic {
                let character = &original
                    .presets
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|p| p["properties"].get("character_fill").is_some())
                    .unwrap()["identifier"];
                mutations.extend([
                    (format!("{object}/placeholder_info/defined/is_visible"), Value::Null, "explicit is_visible"),
                    (format!("{object}/placeholder_info/defined/is_visible"), json!(false), "must be visible"),
                    (format!("{textbox}/text/paragraphs/0"), json!({"style":{"alignment":"left"},"contents":[{"run":{"string":" / 3"}}]}), "textbox preset"),
                    (format!("{textbox}/text/paragraphs/0/contents/0/run"), json!({"string":" / 3","style":{"preset_identifier":character}}), "textbox preset"),
                ]);
            } else {
                mutations.push((
                    format!("{textbox}/text/paragraphs/0/contents/0/run/string"),
                    json!(""),
                    "literal number cannot be empty",
                ));
            }
            for (path, value, message) in mutations {
                let mut package = KeyxPackage::read(&bytes)?;
                *package.main.pointer_mut(&path).unwrap() = value;
                let failure = package
                    .assert_all_references_resolve()
                    .expect_err("accepted invalid number")
                    .to_string();
                assert!(failure.contains(message), "{path}: {failure}");
                assert!(failure.contains("main.json#/slides/0"), "{failure}");
            }
            let mut omitted = KeyxPackage::read(&bytes)?;
            omitted.main["slides"][0]["contents"]
                .as_array_mut()
                .unwrap()
                .remove(index);
            omitted.assert_all_references_resolve()?;
            let mut duplicate = KeyxPackage::read(&bytes)?;
            duplicate.main["slides"][0]["contents"]
                .as_array_mut()
                .unwrap()
                .push(contents[index].clone());
            assert!(duplicate
                .assert_all_references_resolve()
                .unwrap_err()
                .to_string()
                .contains(if automatic {
                    "already claimed"
                } else {
                    "unique"
                }));
            let other_form = if automatic {
                crate::fixtures::NumberForm::Decorated
            } else {
                crate::fixtures::NumberForm::Total
            };
            let other_bytes = crate::fixtures::numbers_fixture(false, other_form)?
                .output
                .bytes;
            let other = KeyxPackage::read(&other_bytes)?;
            let additional = other.main["slides"][0]["contents"]
                .as_array()
                .unwrap()
                .iter()
                .find(|o| {
                    if automatic {
                        o["source_kind"] == "user"
                            && o["object"]["textbox"]["preset_identifier"] == *base
                    } else {
                        is_number(o)
                    }
                })
                .unwrap()
                .clone();
            let mut both = KeyxPackage::read(&bytes)?;
            both.main["slides"][0]["contents"]
                .as_array_mut()
                .unwrap()
                .push(additional);
            assert!(both
                .assert_all_references_resolve()
                .unwrap_err()
                .to_string()
                .contains("omit the automatic number"));
        }
        Ok(())
    }
}
