//! Script-pair inputs use the sealed measurement and capture pipeline.

use super::*;
use crate::source_support as m;

pub const SCRIPT_TEXT: &str = "Latin 日本語 Latin";
pub const SCRIPT_PROBES: [&str; 9] = [
    "script-paragraph",
    "script-bold-italic",
    "script-link",
    "script-list",
    "script-table",
    "script-inline-code",
    "script-number-literal",
    "script-equal-control",
    "script-number-suffix",
];

pub const SCRIPT_IVS_TEXT: &str = "葛\u{e0100}飾区 と 葛飾区";
pub const SCRIPT_REVIEW_PROBES: [&str; 2] = ["script-ivs", "script-ivs-equal-control"];

pub fn script_runs_package(equal: bool) -> Result<ProbeOutput> {
    let layout = r#"<section><slot name="body" accepts="blocks" arity="1..*"></slot></section>"#;
    let mut source = "---\npage_numbers: current\n---\n".to_owned();
    let mut pages = Vec::new();
    for (index, name) in SCRIPT_PROBES.into_iter().enumerate() {
        if index > 0 {
            source.push_str("\n---\n\n");
        }
        source.push_str(&format!(
            "<!-- {{\"key\":\"{name}\",\"layout\":\"{name}\"{}}} -->\n",
            if matches!(index, 6 | 8) {
                ""
            } else {
                ",\"page_number\":false"
            }
        ));
        let markdown = match index {
            1 => format!("***{SCRIPT_TEXT}***"),
            2 => format!("[{SCRIPT_TEXT}](https://example.com/scripts)"),
            3 => format!("- {SCRIPT_TEXT}"),
            4 => format!("| Cell |\n| --- |\n| {SCRIPT_TEXT} |"),
            5 => format!("`{SCRIPT_TEXT}`"),
            _ => SCRIPT_TEXT.to_owned(),
        };
        source.push_str(&markdown);
        source.push('\n');
        let mut paragraph = if index == 3 {
            let mut item = m::item(SCRIPT_TEXT, 0, false, None);
            item["marginLeftPx"] = json!(32);
            item
        } else {
            m::paragraph(SCRIPT_TEXT)
        };
        let run = &mut paragraph["runs"][0];
        match index {
            1 => {
                run["style"]["bold"] = json!(true);
                run["style"]["italic"] = json!(true);
            }
            2 => {
                run["href"] = json!("https://example.com/scripts");
                run["style"]["underline"] = json!(true);
            }
            5 => {
                run["style"]["fontFamily"] = json!("Helvetica");
                run["style"]["highlight"] = m::color(255, 224, 128, 0.5);
            }
            _ => {}
        }
        let content = if index == 4 {
            let cell = |text: &str, y: f64| {
                json!({
                    "rect":{"x":40.0,"y":y,"w":600.0,"h":48.0},
                    "padding":{"l":6.0,"t":6.0,"r":6.0,"b":6.0},
                    "fill":null,"borders":[null,null,null,null],"paragraphs":[m::paragraph(text)]
                })
            };
            json!({"kind":"table","columns":[600.0],"rows":[
                {"heightPx":48.0,"cells":[cell("Cell",100.0)]},
                {"heightPx":48.0,"cells":[cell(SCRIPT_TEXT,148.0)]}
            ]})
        } else {
            json!({"kind":"text","paragraphs":[paragraph]})
        };
        let mut fragment = m::fragment("body:0", content);
        fragment["rect"] = if index == 4 {
            json!({"x":40.0,"y":100.0,"w":600.0,"h":96.0})
        } else {
            json!({"x":72.0,"y":128.0,"w":1136.0,"h":48.0})
        };
        let mut page = json!({"key":name,"step":0,"rootStyle":m::root_style(),
            "pageNumber":null,"slots":[m::slot("body",vec![fragment])]});
        if matches!(index, 6 | 8) {
            page["pageNumber"] = json!({"rect":{"x":1000.0,"y":640.0,"w":208.0,"h":40.0},
                "text":{"prefix":if index==6 {"Page "} else {""},"number":(index+1).to_string(),"suffix":" 頁"},
                "style":m::style(),"align":"right","softWrapped":false,"linePitchPx":40.0});
        }
        if index == 7 {
            page["rootStyle"]["style"]["fontFamily"] = json!("Script Equal");
            page["slots"][0]["fragments"][0]["content"]["paragraphs"][0]["runs"][0]["style"]
                ["fontFamily"] = json!("Script Equal");
        }
        pages.push(page);
    }
    let layouts: Vec<_> = SCRIPT_PROBES
        .into_iter()
        .map(|name| (name, layout))
        .collect();
    text_package_with_font_pairs(&source, &layouts, pages, (!equal).then_some("script-pair"))
}

/// Shared defaults force independent Latin, East Asian, both-script and equal
/// pair overrides. The code blocks use root defaults and free text boxes.
pub fn script_override_fixture() -> Result<(ProbeOutput, peitho_core::pptx::layout::DerivedLayouts)>
{
    let body = "body";
    let layout = format!(
        r#"<section><slot name="{body}" accepts="blocks" arity="1..*"></slot><slot name="code" accepts="code" arity="0..*"></slot></section>"#
    );
    let mut source = "---\npage_numbers: current\n---\n".to_owned();
    let mut pages = Vec::new();
    for index in 0..5 {
        if index > 0 {
            source.push_str("\n---\n\n");
        }
        let key = format!("script-override-{}", index + 1);
        source.push_str(&format!("<!-- {{\"key\":\"{key}\"}} -->\n"));
        let mut paragraph = if index == 3 {
            let mut paragraph = m::paragraph("");
            let mut runs = vec![m::run("Base ")];
            for (text, family) in [
                ("First 日本語", "Script Latin"),
                (" Second 日本語", "Script Asian"),
                (" Third 日本語", "Script Both"),
                (" Equal 日本語", "Script Equal"),
            ] {
                let mut run = m::run(text);
                run["style"]["fontFamily"] = json!(family);
                run["style"]["bold"] = json!(true);
                run["style"]["italic"] = json!(true);
                runs.push(run);
            }
            paragraph["runs"] = json!(runs);
            paragraph
        } else {
            m::paragraph(&"Base Latin 日本語 ".repeat(10))
        };
        let text: String = paragraph["runs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["text"].as_str().unwrap())
            .collect();
        source.push_str(&text);
        source.push('\n');
        paragraph["linePitchPx"] = json!(40.0);
        let mut fragments = Vec::new();
        if index == 4 {
            for (code_index, text) in ["Block 日本語", "More 日本語"].into_iter().enumerate()
            {
                source.push_str(&format!("\n```\n{text}\n```\n"));
                let mut content = m::text(text);
                content["paragraphs"][0]["runs"][0]["style"]["fontFamily"] = json!("Script Both");
                fragments.push(m::fragment(&format!("code:{code_index}"), content));
            }
        }
        let mut number_style = m::style();
        if index >= 3 {
            number_style["fontFamily"] = json!("Script Both");
            number_style["bold"] = json!(true);
            number_style["italic"] = json!(true);
        }
        pages.push(json!({"key":key,"step":0,"rootStyle":m::root_style(),
            "pageNumber":{"rect":{"x":900.0,"y":640.0,"w":300.0,"h":40.0},
                "text":{"prefix":if index==3 {"頁 "} else {""},"number":(index+1).to_string(),"suffix":" 頁"},
                "style":number_style,"align":"right","softWrapped":false,"linePitchPx":40.0},
            "slots":[m::slot(body,vec![m::fragment(&format!("{body}:0"),json!({"kind":"text","paragraphs":[paragraph]}))]),m::slot("code",fragments)]}));
    }
    text_package_with_derivation(
        &source,
        &[("script-overrides", &layout)],
        pages,
        Some("script-pair"),
    )
}

/// Append production objects after every frozen text, table and number probe.
pub(super) fn append_script_probes(bytes: &[u8]) -> Result<Vec<u8>> {
    let production = KeyxPackage::read(&script_runs_package(false)?.bytes)?;
    append_script_package(bytes, &production, &SCRIPT_PROBES, "text-probe-scripts-")
}

pub fn script_review_package() -> Result<ProbeOutput> {
    let layout = r#"<section><slot name="body" accepts="blocks" arity="1..*"></slot></section>"#;
    let mut source = String::new();
    let mut pages = Vec::new();
    for (index, name) in SCRIPT_REVIEW_PROBES.into_iter().enumerate() {
        if index > 0 {
            source.push_str("\n---\n\n");
        }
        let text = SCRIPT_IVS_TEXT;
        source.push_str(&format!(
            "<!-- {{\"key\":\"{name}\",\"layout\":\"{name}\"}} -->\n"
        ));
        source.push_str(text);
        source.push('\n');
        let mut paragraph = m::paragraph(text);
        let mut root = m::root_style();
        if index % 2 == 1 {
            root["style"]["fontFamily"] = json!("Script Equal");
            paragraph["runs"][0]["style"]["fontFamily"] = json!("Script Equal");
        }
        let mut fragment = m::fragment("body:0", json!({"kind":"text","paragraphs":[paragraph]}));
        fragment["rect"] = json!({"x":72.0,"y":128.0,"w":1136.0,"h":48.0});
        pages.push(
            json!({"key":name,"step":0,"rootStyle":root,"pageNumber":null,
            "slots":[m::slot("body",vec![fragment])]}),
        );
    }
    let layouts: Vec<_> = SCRIPT_REVIEW_PROBES
        .into_iter()
        .map(|name| (name, layout))
        .collect();
    text_package_with_font_pairs(&source, &layouts, pages, Some("script-pair"))
}

pub(super) fn append_script_review_probes(bytes: &[u8]) -> Result<Vec<u8>> {
    let mut production = KeyxPackage::read(&script_review_package()?.bytes)?;
    // Removing the bullet layouts must not renumber slide 240's frozen font preset.
    let font = production
        .presets
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|preset| preset["identifier"] == "preset-5")
        .ok_or("missing script review font preset")?;
    assert_eq!(
        font["properties"],
        json!({"font_name":"Hiragino Mincho ProN"})
    );
    font["identifier"] = json!("preset-9");
    for part in production.main["slides"][0]["contents"][0]["object"]["textbox"]["text"]
        ["paragraphs"][0]["contents"]
        .as_array_mut()
        .unwrap()
    {
        if part["run"]["style"]["preset_identifier"] == "preset-5" {
            part["run"]["style"]["preset_identifier"] = json!("preset-9");
        }
    }
    production.assert_all_references_resolve()?;
    append_script_package(
        bytes,
        &production,
        &SCRIPT_REVIEW_PROBES,
        "text-probe-script-review-",
    )
}

fn append_script_package(
    bytes: &[u8],
    production: &KeyxPackage,
    names: &[&str],
    prefix: &str,
) -> Result<Vec<u8>> {
    use peitho_core::keyx::test_support::edit_probe_json;
    edit_probe_json(bytes, |main, presets| {
        for (index, name) in names.iter().enumerate() {
            let mut slide = production.main["slides"][index].clone();
            let mut layout = production.layout_named(name)?.clone();
            let identifier = format!("text-probe-{name}");
            import_presets(&mut slide, production, presets, prefix)?;
            import_presets(&mut layout, production, presets, prefix)?;
            layout["identifier"] = json!(identifier);
            layout["background"] = json!({"standard":{"color":{"rgba":{
                "color_space":"srgb","red":1.0,"green":1.0,"blue":1.0,"alpha":1.0
            }}}});
            slide["identifier"] = json!(name);
            slide["layout"] = json!(identifier);
            main["theme"]["slide_layouts"]
                .as_array_mut()
                .unwrap()
                .push(layout);
            main["slides"].as_array_mut().unwrap().push(slide);
        }
        Ok(())
    })
}
