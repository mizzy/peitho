//! Number inputs reuse the shared links/numbers/notes fixture and sealed pipeline.

use super::*;
use crate::source_support as m;

// Frozen wire prefix: changing it would change the retained probe package.
pub const NUMBER_OVERRIDE_PROBE_PREFIX: &str = "phase2-number-";

#[derive(Clone, Copy, Debug)]
pub enum NumberForm {
    Current,
    Total,
    Decorated,
    Affixes,
    Missing,
    AllMissing,
    Wrapped,
    Styled,
    PrefixLineBreak,
    SuffixLineSeparator,
    SeparatorStress,
}

pub struct NumbersFixture {
    pub output: ProbeOutput,
    pub derived: peitho_core::export::measured::layout::DerivedLayouts,
    pub source: String,
}

pub fn numbers_fixture(steps: bool, form: NumberForm) -> Result<NumbersFixture> {
    let mut source = m::links_numbers_notes_source(steps);
    if !matches!(
        form,
        NumberForm::Total
            | NumberForm::Affixes
            | NumberForm::Wrapped
            | NumberForm::Styled
            | NumberForm::PrefixLineBreak
            | NumberForm::SuffixLineSeparator
    ) {
        source = source.replace("page_numbers: current_of_total", "page_numbers: current");
    }
    let mut measured = serde_json::to_value(m::links_numbers_notes(steps))?;
    for page in measured["pages"].as_array_mut().unwrap() {
        let key = page["key"].as_str().unwrap().to_owned();
        let number = &mut page["pageNumber"];
        if number.is_null() {
            continue;
        }
        if matches!(form, NumberForm::AllMissing)
            || (matches!(form, NumberForm::Missing) && key == "last")
        {
            *number = Value::Null;
            continue;
        }
        match form {
            NumberForm::Current | NumberForm::Missing => number["text"]["suffix"] = json!(""),
            NumberForm::Decorated => {
                number["text"]["prefix"] = json!(if key == "links" {
                    "Day 1 · "
                } else {
                    "Day 3 · "
                });
                number["text"]["suffix"] = json!("");
            }
            NumberForm::Affixes => {
                // Repeated digits and whitespace must not be parsed or regenerated.
                number["text"]["prefix"] = json!("  Day 1 · ");
                number["text"]["suffix"] = json!(" / 3 (1)  ");
            }
            NumberForm::Wrapped => number["softWrapped"] = json!(true),
            // CSS content: "Page\A " attr(data-peitho-page-number) ...
            NumberForm::PrefixLineBreak => number["text"]["prefix"] = json!("Page\n "),
            NumberForm::SuffixLineSeparator => number["text"]["suffix"] = json!(" / 3\u{2028}"),
            NumberForm::SeparatorStress => {
                number["text"]["prefix"] = json!("\n\nPage\r\n");
                number["text"]["suffix"] = json!("\u{000B}\u{000C}\u{0085}\u{2028}\u{2029}");
            }
            NumberForm::Styled => {
                if key == "links" {
                    number["style"]["bold"] = json!(true);
                } else {
                    number["style"]["fontFamily"] = json!("Courier");
                    number["style"]["sizePx"] = json!(80.0 / 3.0);
                    number["style"]["color"] = m::color(0, 0, 255, 1.0);
                    number["style"]["italic"] = json!(true);
                    number["style"]["letterSpacingPx"] = json!(4.0 / 3.0);
                    number["style"]["underline"] = json!(true);
                    number["style"]["strike"] = json!(true);
                    number["style"]["highlight"] = m::color(255, 255, 0, 0.5);
                    number["style"]["baselineShift"] = json!("super");
                }
            }
            NumberForm::Total | NumberForm::AllMissing => {}
        }
    }
    let (output, derived) = text_package_with_derivation(
        &source,
        &[("measurement", LINKS_LAYOUT)],
        measured["pages"].as_array().unwrap().clone(),
        None,
    )?;
    Ok(NumbersFixture {
        output,
        derived,
        source,
    })
}

pub fn number_emission_report(fixture: &NumbersFixture) -> Result<Value> {
    use peitho_core::export::measured::{capture::CaptureDiagnostic, measure::MeasurementLocation};
    let package = KeyxPackage::read(&fixture.output.bytes)?;
    let belongs = |location: &MeasurementLocation, key: &str, step: usize| match location {
        MeasurementLocation::Deck => false,
        MeasurementLocation::Page { key: k, step: s }
        | MeasurementLocation::PageNumber { key: k, step: s }
        | MeasurementLocation::NotesBody { key: k, step: s }
        | MeasurementLocation::Slot {
            key: k, step: s, ..
        }
        | MeasurementLocation::Fragment {
            key: k, step: s, ..
        } => k == key && *s == step,
    };
    let shared = |d: &CaptureDiagnostic| json!({"location":d.location.to_string(),"severity":format!("{:?}",d.severity()),"kind":format!("{:?}",d.kind)});
    let keynote = |d: &peitho_core::keyx::test_support::KeynoteDiagnostic| json!({"location":d.location().to_string(),"severity":format!("{:?}",d.severity()),"kind":format!("{:?}",d.kind())});
    let slides = fixture.derived.pages().iter().enumerate().map(|(index, page)| {
        let slide = &package.main["slides"][index];
        let layout = package.main["theme"]["slide_layouts"].as_array().unwrap().iter().find(|l| l["identifier"] == slide["layout"]).unwrap();
        let base = layout["contents"].as_array().unwrap().iter().find(|o| o["placeholder_info"]["defined"]["kind"] == "slide_number").map(|o| &o["object"]["textbox"]["preset_identifier"]);
        let object = slide["contents"].as_array().unwrap().iter().find(|o| o["placeholder_info"]["defined"]["kind"] == "slide_number" || base.is_some_and(|preset| o["source_kind"] == "user" && o["object"]["textbox"]["preset_identifier"] == *preset));
        let form = object.map_or("omitted", |o| if o["placeholder_info"]["defined"]["kind"] == "slide_number" { "automatic" } else { "literal" });
        let measured = page.page_number().map(|n| match n.content() {
            peitho_core::export::measured::layout::PageNumberContent::Field(p) | peitho_core::export::measured::layout::PageNumberContent::Literal(p) => p.plain_text(),
        });
        json!({"slide_number":index+1,"key":page.page().key,"step":page.page().step,
            "form":form,"measured_text":measured,"number_object":object,
            "shared_diagnostics":fixture.output.diagnostics.iter().filter(|d| belongs(&d.location,&page.page().key,page.page().step)).map(shared).collect::<Vec<_>>(),
            "keynote_diagnostics":fixture.output.keynote_diagnostics.iter().filter(|d| belongs(d.location(),&page.page().key,page.page().step)).map(keynote).collect::<Vec<_>>(),
        })
    }).collect::<Vec<_>>();
    Ok(json!({"slides":slides,
        "shared_diagnostics":fixture.output.diagnostics.iter().map(shared).collect::<Vec<_>>(),
        "keynote_diagnostics":fixture.output.keynote_diagnostics.iter().map(keynote).collect::<Vec<_>>(),
    }))
}

struct NumberProbe {
    name: String,
    layout: String,
    layout_number: Option<Value>,
    slide_numbers: Vec<Value>,
}

fn probe(name: &str, layout_number: Option<Value>, slide_numbers: Vec<Value>) -> NumberProbe {
    NumberProbe {
        name: name.into(),
        layout: name.into(),
        layout_number,
        slide_numbers,
    }
}

fn set_text(object: &mut Value, text: Option<Value>) {
    let payload = object["object"]
        .as_object_mut()
        .unwrap()
        .values_mut()
        .next()
        .unwrap()
        .as_object_mut()
        .unwrap();
    if let Some(text) = text {
        payload.insert("text".into(), text);
    } else {
        payload.remove("text");
    }
}

fn as_shape(mut object: Value) -> Value {
    let mut payload = object["object"]
        .as_object_mut()
        .unwrap()
        .remove("textbox")
        .unwrap();
    // Keep this control a shape: Apple's Shape description says an invalid
    // width or height turns it into an auto-sizing text box on import.
    payload["geometry"]["width_valid"] = json!(true);
    payload["geometry"]["height_valid"] = json!(true);
    object["object"] = json!({"shape":payload});
    object
}

/// Every Text encoding accepted by Apple's schema, with literal runs around
/// the current digit. Paragraph.Constituent has no number or total field.
fn encoded_text(encoding: &str, prefix: &str, suffix: &str) -> Value {
    match encoding {
        "string" => json!({"string":format!("{prefix}1{suffix}")}),
        "runs" => json!({"text_runs":[{"string":prefix},{"string":"1"},{"string":suffix}]}),
        "paragraphs" => {
            json!({"paragraphs":[{"contents":[{"run":{"string":prefix}},{"run":{"string":"1"}},{"run":{"string":suffix}}]}]})
        }
        _ => unreachable!("the three schema Text encodings"),
    }
}

/// Append Measurement 5 after the frozen Task 12 package. Raw variations are
/// confined to this test module and the feature-gated edit_probe_json helper.
pub fn append_number_probes(bytes: &[u8]) -> Result<Vec<u8>> {
    use peitho_core::keyx::test_support::{edit_probe_json, number_property_probe};
    let controls = KeyxPackage::read(&number_property_probe()?)?;
    edit_probe_json(bytes, |main, presets| {
        let mut label = controls.main["slides"][0]["contents"][0].clone();
        let mut number = controls.main["theme"]["slide_layouts"][0]["contents"][0].clone();
        import_presets(&mut label, &controls, presets, "m5-number-")?;
        import_presets(&mut number, &controls, presets, "m5-number-")?;
        let background = controls.main["theme"]["slide_layouts"][0]["background"].clone();
        let mut hidden = number.clone();
        hidden["placeholder_info"]["defined"]["is_visible"] = json!(false);
        let mut variants = Vec::new();
        for name in ["m5-number-visible-a", "m5-number-visible-b"] {
            let mut variant = probe(name, Some(number.clone()), vec![number.clone()]);
            variant.layout = "m5-number-visible".into();
            variants.push(variant);
        }
        variants.push(probe(
            "m5-number-hidden",
            Some(number.clone()),
            vec![hidden.clone()],
        ));
        let mut moved = number.clone();
        moved["object"]["textbox"]["geometry"]["position"] = json!({"x":760.0,"y":460.0});
        moved["object"]["textbox"]["geometry"]["size"] = json!({"width":160.0,"height":36.0});
        variants.push(probe(
            "m5-number-override-frame",
            Some(number.clone()),
            vec![moved],
        ));
        let mut styled = number.clone();
        let box_id = styled["object"]["textbox"]["preset_identifier"]
            .as_str()
            .unwrap();
        let paragraph_id = presets
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["identifier"] == box_id)
            .unwrap()["properties"]["paragraph_properties"]["preset_identifier"]
            .clone();
        let character = "m5-number-style-override";
        presets.as_array_mut().unwrap().push(json!({"identifier":character,"properties":{
            "font_name":"Courier","font_size":20.0,"bold":true,
            "character_fill":{"color":{"rgba":{"color_space":"srgb","red":0.1,"green":0.2,"blue":0.8,"alpha":1.0}}},
        }}));
        styled["object"]["textbox"]["text"]["paragraphs"][0] = json!({
            "style":{"preset_identifier":paragraph_id,"alignment":"left","line_spacing":{"kind":"exact","value":26.0}},
            "contents":[{"run":{"string":"1","style":{"preset_identifier":character}}}],
        });
        variants.push(probe(
            "m5-number-override-style",
            Some(number.clone()),
            vec![styled],
        ));
        let mut literal = controls.main["slides"][2]["contents"][2].clone();
        import_presets(&mut literal, &controls, presets, "m5-number-")?;
        variants.push(probe(
            "m5-number-literal-7",
            Some(number.clone()),
            vec![hidden, literal],
        ));
        variants.push(probe(
            "m5-number-slide-omits-object",
            Some(number.clone()),
            vec![],
        ));
        variants.push(probe(
            "m5-number-slide-without-layout-number",
            None,
            vec![number.clone()],
        ));
        let mut tagged = number.clone();
        tagged["placeholder_info"] = json!({"tagged":"slide_number"});
        set_text(&mut tagged, Some(json!({"string":"Day 1 · 1"})));
        variants.push(probe(
            "m5-custom-tag-slide-number",
            Some(tagged.clone()),
            vec![tagged],
        ));
        let mut prefix = number.clone();
        set_text(&mut prefix, Some(json!({"string":"Day 1 · 1"})));
        variants.push(probe(
            "m5-number-literal-prefix-text",
            Some(number.clone()),
            vec![prefix],
        ));
        for (form, prefix, suffix) in [("affixes", "Day 1 · ", " (end)"), ("total", "", " / 200")]
        {
            for kind in ["textbox", "shape"] {
                for owner in ["layout", "slide"] {
                    for encoding in ["string", "runs", "paragraphs"] {
                        let name = format!("m5-{kind}-{form}-{owner}-{encoding}");
                        let mut layout_number = if kind == "shape" {
                            as_shape(number.clone())
                        } else {
                            number.clone()
                        };
                        if form == "affixes" {
                            layout_number["object"][kind]["geometry"]["position"]["x"] =
                                json!(660.0);
                            layout_number["object"][kind]["geometry"]["size"]["width"] =
                                json!(280.0);
                        }
                        let mut slide_number = layout_number.clone();
                        let text = encoded_text(encoding, prefix, suffix);
                        set_text(
                            &mut layout_number,
                            (owner == "layout").then(|| text.clone()),
                        );
                        set_text(&mut slide_number, (owner == "slide").then_some(text));
                        variants.push(probe(&name, Some(layout_number), vec![slide_number]));
                    }
                }
            }
        }
        let shape = as_shape(number.clone());
        let mut hidden_shape = shape.clone();
        hidden_shape["placeholder_info"]["defined"]["is_visible"] = json!(false);
        variants.push(probe(
            "m5-number-shape-visible",
            Some(shape.clone()),
            vec![shape.clone()],
        ));
        variants.push(probe(
            "m5-number-shape-hidden",
            Some(shape),
            vec![hidden_shape],
        ));
        let mut default_visibility = number.clone();
        default_visibility["placeholder_info"]["defined"]
            .as_object_mut()
            .unwrap()
            .remove("is_visible");
        variants.push(probe(
            "m5-number-visibility-default",
            Some(number),
            vec![default_visibility],
        ));
        for variant in variants {
            if !main["theme"]["slide_layouts"]
                .as_array()
                .unwrap()
                .iter()
                .any(|l| l["identifier"] == variant.layout)
            {
                main["theme"]["slide_layouts"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!({
                        "identifier":variant.layout,"name":variant.layout,"background":background,
                        "contents":variant.layout_number.into_iter().collect::<Vec<_>>(),
                    }));
            }
            let mut title = label.clone();
            title["object"]["textbox"]["text"]["paragraphs"][0]["contents"][0]["run"]["string"] =
                json!(variant.name);
            let mut contents = vec![title];
            contents.extend(variant.slide_numbers);
            main["slides"].as_array_mut().unwrap().push(json!({
                "identifier":variant.name,"layout":variant.layout,"contents":contents,
            }));
        }
        Ok(())
    })
}

/// Emit the two P4 objects at their actual final physical positions. The
/// preceding pages omit their numbers; they still count toward the field.
fn production_number_probes() -> Result<ProbeOutput> {
    let mut source = m::links_numbers_notes_source(false).replace(
        "---\n\n<!-- {\"page_number\":false} -->\n# Hidden\n\nNo number.\n\n<!-- Hidden notes -->\n\n",
        "",
    );
    let measured = serde_json::to_value(m::links_numbers_notes(false))?;
    let mut pages = Vec::new();
    let mut padding = String::new();
    for index in 1..=226 {
        let key = format!("p4-padding-{index}");
        padding.push_str(&format!("<!-- {{\"key\":\"{key}\",\"page_number\":false}} -->\n# Hidden\n\nNo number.\n\n---\n\n"));
        let mut page = measured["pages"][1].clone();
        page["key"] = json!(key);
        pages.push(page);
    }
    source = source.replacen("# Links\n", &format!("{padding}# Links\n"), 1);
    for (index, original) in [(227, 0), (228, 2)] {
        let mut page = measured["pages"][original].clone();
        page["pageNumber"]["text"]["number"] = json!(index.to_string());
        page["pageNumber"]["text"]["suffix"] = json!(if index == 227 { " / 228" } else { "" });
        if index == 228 {
            page["pageNumber"]["text"]["prefix"] = json!("Day 3 · ");
        }
        pages.push(page);
    }
    Ok(text_package_with_derivation(&source, &[("measurement", LINKS_LAYOUT)], pages, None)?.0)
}

/// Measurement 6: textbox-preset overrides, wrapping and production controls.
/// The Measurement 5 builder above remains frozen.
pub fn append_number_override_probes(bytes: &[u8]) -> Result<Vec<u8>> {
    use peitho_core::keyx::test_support::{edit_probe_json, number_property_probe};
    let controls = KeyxPackage::read(&number_property_probe()?)?;
    let production = KeyxPackage::read(&production_number_probes()?.bytes)?;
    edit_probe_json(bytes, |main, presets| {
        assert_eq!(main["slides"].as_array().unwrap().len(), 222);
        let mut label = controls.main["slides"][0]["contents"][0].clone();
        let mut number = controls.main["theme"]["slide_layouts"][0]["contents"][0].clone();
        import_presets(&mut label, &controls, presets, NUMBER_OVERRIDE_PROBE_PREFIX)?;
        import_presets(
            &mut number,
            &controls,
            presets,
            NUMBER_OVERRIDE_PROBE_PREFIX,
        )?;
        let box_id = number["object"]["textbox"]["preset_identifier"]
            .as_str()
            .unwrap();
        let textbox_preset = presets
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["identifier"] == box_id)
            .unwrap()
            .clone();
        let paragraph_id = textbox_preset["properties"]["paragraph_properties"]
            ["preset_identifier"]
            .as_str()
            .unwrap();
        let paragraph = presets
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|p| p["identifier"] == paragraph_id)
            .unwrap();
        paragraph["properties"]["character_properties"]["character_fill"]["color"]["rgba"] = json!({
            "color_space":"srgb","red":1.0,"green":0.0,"blue":0.0,"alpha":1.0,
        });
        let mut different_paragraph = paragraph.clone();
        let different_paragraph_id = format!("{NUMBER_OVERRIDE_PROBE_PREFIX}preset-b-paragraph");
        let different_box_id = format!("{NUMBER_OVERRIDE_PROBE_PREFIX}preset-b-textbox");
        different_paragraph["identifier"] = json!(different_paragraph_id);
        different_paragraph["properties"]["alignment"] = json!("left");
        different_paragraph["properties"]["line_spacing"]["value"] = json!(26.0);
        different_paragraph["properties"]["character_properties"]["font_name"] = json!("Courier");
        different_paragraph["properties"]["character_properties"]["font_size"] = json!(20.0);
        different_paragraph["properties"]["character_properties"]["bold"] = json!(true);
        different_paragraph["properties"]["character_properties"]["character_fill"]["color"]
            ["rgba"] = json!({
            "color_space":"srgb","red":0.0,"green":0.0,"blue":1.0,"alpha":1.0,
        });
        let mut different_box = textbox_preset;
        different_box["identifier"] = json!(different_box_id);
        different_box["properties"]["paragraph_properties"]["preset_identifier"] =
            json!(different_paragraph_id);
        presets
            .as_array_mut()
            .unwrap()
            .extend([different_paragraph, different_box]);

        let mut variants = Vec::new();
        for (name, suffix) in [
            ("P1-different-slide-textbox-preset-empty", ""),
            ("P2-different-slide-textbox-preset-suffix", " / 9"),
        ] {
            let mut slide_number = number.clone();
            slide_number["object"]["textbox"]["preset_identifier"] = json!(different_box_id);
            set_text(
                &mut slide_number,
                Some(json!({"paragraphs":[{"contents":[{"run":{"string":suffix}}]}]})),
            );
            let mut variant = probe(name, Some(number.clone()), vec![slide_number]);
            variant.layout = format!("{NUMBER_OVERRIDE_PROBE_PREFIX}preset-override");
            variants.push(variant);
        }
        for (name, width_valid) in [
            ("P3-NoWrap-long-suffix", false),
            ("P3-Square-long-suffix", true),
        ] {
            let mut slide_number = number.clone();
            slide_number["object"]["textbox"]["geometry"]["width_valid"] = json!(width_valid);
            set_text(
                &mut slide_number,
                Some(
                    json!({"paragraphs":[{"contents":[{"run":{"string":" / 200 total pages long"}}]}]}),
                ),
            );
            let mut variant = probe(name, Some(number.clone()), vec![slide_number]);
            variant.layout = format!("{NUMBER_OVERRIDE_PROBE_PREFIX}wrap");
            variants.push(variant);
        }
        let production_number = production.layout_named("measurement")?["contents"]
            .as_array()
            .unwrap()
            .iter()
            .find(|o| o["placeholder_info"]["defined"]["kind"] == "slide_number")
            .unwrap();
        let number_preset = &production_number["object"]["textbox"]["preset_identifier"];
        let production_prefix = format!("{NUMBER_OVERRIDE_PROBE_PREFIX}p4-");
        for (index, name) in [
            (226, "P4-production-automatic-suffix"),
            (227, "P4-production-literal-prefix"),
        ] {
            let mut base = production_number.clone();
            let mut objects = production.main["slides"][index]["contents"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|o| {
                    o["placeholder_info"]["defined"]["kind"] == "slide_number"
                        || (o["source_kind"] == "user"
                            && o["object"]["textbox"]["preset_identifier"] == *number_preset)
                })
                .cloned()
                .collect::<Vec<_>>();
            assert_eq!(objects.len(), 1);
            import_presets(&mut base, &production, presets, &production_prefix)?;
            for object in &mut objects {
                import_presets(object, &production, presets, &production_prefix)?;
            }
            let mut variant = probe(name, Some(base), objects);
            variant.layout = format!("{NUMBER_OVERRIDE_PROBE_PREFIX}production");
            variants.push(variant);
        }
        let background = controls.main["theme"]["slide_layouts"][0]["background"].clone();
        for variant in variants {
            if !main["theme"]["slide_layouts"]
                .as_array()
                .unwrap()
                .iter()
                .any(|layout| layout["identifier"] == variant.layout)
            {
                main["theme"]["slide_layouts"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!({
                        "identifier":variant.layout,"name":variant.layout,"background":background,
                        "contents":variant.layout_number.into_iter().collect::<Vec<_>>(),
                    }));
            }
            let mut title = label.clone();
            title["object"]["textbox"]["text"]["paragraphs"][0]["contents"][0]["run"]["string"] =
                json!(variant.name);
            let mut contents = vec![title];
            contents.extend(variant.slide_numbers);
            main["slides"].as_array_mut().unwrap().push(json!({
                "identifier":variant.name,"layout":variant.layout,"contents":contents,
            }));
        }
        Ok(())
    })
}

/// Extend the frozen slides 1–228 with the unmeasured NoWrap alignments.
pub fn append_number_alignment_probes(bytes: &[u8]) -> Result<Vec<u8>> {
    use peitho_core::keyx::test_support::{edit_probe_json, number_property_probe};
    let controls = KeyxPackage::read(&number_property_probe()?)?;
    edit_probe_json(bytes, |main, presets| {
        assert_eq!(main["slides"].as_array().unwrap().len(), 228);
        let prefix = format!("{NUMBER_OVERRIDE_PROBE_PREFIX}alignment-");
        let mut label = controls.main["slides"][0]["contents"][0].clone();
        let base = controls.main["theme"]["slide_layouts"][0]["contents"][0].clone();
        import_presets(&mut label, &controls, presets, &prefix)?;
        let textbox = controls
            .preset(
                base["object"]["textbox"]["preset_identifier"]
                    .as_str()
                    .unwrap(),
            )?
            .clone();
        let paragraph = controls
            .preset(
                textbox["properties"]["paragraph_properties"]["preset_identifier"]
                    .as_str()
                    .unwrap(),
            )?
            .clone();
        for alignment in ["center", "left"] {
            let name = format!("P3-NoWrap-{alignment}-long-suffix");
            let layout = format!("{prefix}{alignment}");
            let paragraph_id = format!("{layout}-paragraph");
            let textbox_id = format!("{layout}-textbox");
            let mut paragraph = paragraph.clone();
            paragraph["identifier"] = json!(paragraph_id);
            paragraph["properties"]["alignment"] = json!(alignment);
            let mut textbox = textbox.clone();
            textbox["identifier"] = json!(textbox_id);
            textbox["properties"]["paragraph_properties"]["preset_identifier"] =
                json!(paragraph_id);
            presets.as_array_mut().unwrap().extend([paragraph, textbox]);
            let mut number = base.clone();
            number["object"]["textbox"]["preset_identifier"] = json!(textbox_id);
            number["object"]["textbox"]["geometry"]["width_valid"] = json!(false);
            main["theme"]["slide_layouts"]
                .as_array_mut()
                .unwrap()
                .push(json!({
                    "identifier":layout,"name":layout,
                    "background":controls.main["theme"]["slide_layouts"][0]["background"],
                    "contents":[number],
                }));
            set_text(
                &mut number,
                Some(
                    json!({"paragraphs":[{"contents":[{"run":{"string":" / 200 total pages long"}}]}]}),
                ),
            );
            let mut title = label.clone();
            title["object"]["textbox"]["text"]["paragraphs"][0]["contents"][0]["run"]["string"] =
                json!(name);
            main["slides"].as_array_mut().unwrap().push(json!({
                "identifier":name,"layout":layout,"contents":[title,number],
            }));
        }
        Ok(())
    })
}

/// The retained manifest contains the exact wire objects, not reconstructed
/// descriptions. Include all new presets so every frame and style is reviewable.
pub fn number_probe_report(bytes: &[u8]) -> Result<Value> {
    let package = KeyxPackage::read(bytes)?;
    let probes: Vec<_> = package.main["slides"].as_array().unwrap().iter().enumerate().skip(185).take(45).map(|(index, slide)| {
        let layout = package.main["theme"]["slide_layouts"].as_array().unwrap().iter().find(|l| l["identifier"] == slide["layout"]).unwrap();
        json!({"slide_number":index+1,"title":slide["identifier"],"layout":slide["layout"],
            "layout_number_objects":layout["contents"],
            "slide_number_objects":slide["contents"].as_array().unwrap().iter().skip(1).collect::<Vec<_>>()})
    }).collect();
    Ok(
        json!({"measurement":5,"first_probe_slide":186,"override_first_probe_slide":223,"probes":probes,
            "presets":package.presets.as_array().unwrap().iter().filter(|p| p["identifier"].as_str().is_some_and(|id| id.starts_with("m5-number-") || id.starts_with(NUMBER_OVERRIDE_PROBE_PREFIX))).collect::<Vec<_>>(),
            "schema_limits":{"inline_slide_number_field":false,"total_count_field":false,"skipped_slide_flag":false},
        }),
    )
}
