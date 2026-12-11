//! Retained notes enter through the public parser and sealed capture pipeline.

use super::*;
use crate::source_support as m;
use peitho_core::export::measured::{
    measure::validate_measurement, test_support::CapturePlanTestExt, ImageBytes,
};
use peitho_core::keyx::test_support::edit_probe_json;

pub use peitho_core::keyx::test_support::NOTE_PROBES;

pub const DEFAULT_NOTE_STYLE_PROBES: [&str; 4] = [
    "n9-default-no-paragraph-style",
    "n10-default-no-list-style-or-level",
    "n11-default-contents-only",
    "n12-default-inline-empty-style",
];

pub const NOTE_SEPARATOR_PROBES: [&str; 4] = [
    "n13-raw-u2028-in-note-run",
    "n14-raw-u000b-in-note-run",
    "n15-u0001-and-u007f-in-note",
    "n16-production-u2028-two-paragraphs",
];

const LAYOUT: &str = r#"<section><slot name="title" accepts="inline" arity="1"></slot><slot name="body" accepts="blocks" arity="0..*"></slot></section>"#;

pub struct NotesFixture {
    pub images: ImageBytes,
    pub derived: peitho_core::export::measured::layout::DerivedLayouts,
    pub source: String,
}

fn capture(source: &str, pages: Vec<Value>) -> Result<NotesFixture> {
    let deck = m::render_with_layout_sources(source, "", &[("notes", LAYOUT)]);
    let measurement = m::measurement(pages);
    let plan = peitho_core::export::measured::test_support::capture_plan(
        validate_measurement(&deck, &measurement)?,
        1.0,
    )?;
    let mut results = m::capture_results(&plan);
    for report in results.fonts.values_mut() {
        for font in &mut report.fonts {
            font.font.family = ("Helvetica").into();
            font.font.custom = false;
        }
    }
    for background in results.backgrounds.values_mut() {
        background.png = m::capture_png_color(1280, 720, false, [255, 255, 255, 255]);
        background.diagnostics.clear();
    }
    let captured = plan.complete(results)?;
    let (derived, _) = peitho_core::export::measured::test_support::derive(&captured)?;
    Ok(NotesFixture {
        images: ImageBytes::load(&captured, m::read_image_bytes)?,
        derived,
        source: source.to_owned(),
    })
}

fn page(key: &str, step: usize, body: Vec<Value>) -> Value {
    titled_page(key, key, step, body)
}

fn titled_page(key: &str, title: &str, step: usize, body: Vec<Value>) -> Value {
    json!({"key":key,"step":step,"pageNumber":null,"rootStyle":m::root_style(),
        "slots":[m::slot("title",vec![m::fragment("title:0",m::text(title))]),
        m::slot("body",body)]})
}

pub fn notes_fixture() -> Result<NotesFixture> {
    notes_fixture_with_notes(true)
}

pub fn notes_fixture_without_notes() -> Result<NotesFixture> {
    notes_fixture_with_notes(false)
}

fn notes_fixture_with_notes(include_notes: bool) -> Result<NotesFixture> {
    let mut source = "---\npublic_reveal: steps\n---\n".to_owned();
    let mut pages = Vec::new();
    for (key, note) in [
        ("first", Some("First\n\nThird")),
        ("absent", None),
        ("empty", Some(" \t\r\n\r ")),
        ("boundaries", Some("a\r\nb\rc\nd")),
        ("whitespace", Some(" \tfirst  \n \tinner\t \nlast\t ")),
        ("unicode", Some("日本語 😀 e\u{301}")),
    ] {
        if !pages.is_empty() {
            source.push_str("\n---\n\n");
        }
        source.push_str(&format!("<!-- {{\"key\":\"{key}\"}} -->\n# {key}\n"));
        if let Some(note) = note.filter(|_| include_notes) {
            source.push_str(&format!("\n<!--{note}-->\n"));
        }
        pages.push(page(key, 0, vec![]));
        if key == "first" {
            source.push_str("\n---\n\n<!-- {\"key\":\"private\",\"present_only\":true} -->\n# Private\n\n<!-- PRESENT_ONLY_NOTES_MUST_NOT_APPEAR -->\n");
        } else if key == "whitespace" {
            source.push_str("\n---\n\n<!-- {\"key\":\"draft\",\"draft\":true} -->\n# Draft\n\n<!-- DRAFT_NOTES_MUST_NOT_APPEAR -->\n");
        }
    }
    source.push_str("\n---\n\n<!-- {\"key\":\"reveal\"} -->\n# reveal\n\nBase.\n\n::: {reveal}\n\nLater.\n\n:::\n");
    if include_notes {
        source.push_str("\n<!-- Repeat\n\nnote. -->\n");
    }
    source.push_str("\n---\n\n<!-- {\"key\":\"last\"} -->\n# last\n");
    if include_notes {
        source.push_str("\n<!-- After discarded slides -->\n");
    }
    for step in 0..=1 {
        let mut body = vec![m::fragment("body:0", m::text("Base."))];
        if step == 1 {
            body.push(m::fragment("body:1", m::text("Later.")));
        }
        pages.push(page("reveal", step, body));
    }
    pages.push(page("last", 0, vec![]));
    source.push_str(
        "\n---\n\n<!-- {\"key\":\"notes-with-separators\"} -->\n# notes with separators\n",
    );
    if include_notes {
        source.push_str("\n<!--A\u{2028}B-->\n");
    }
    pages.push(titled_page(
        "notes-with-separators",
        "notes with separators",
        0,
        vec![],
    ));
    capture(&source, pages)
}

pub fn notes_package() -> Result<ProbeOutput> {
    text_package_from(&notes_fixture()?.images)
}

pub fn note_text_package(note: &str) -> Result<ProbeOutput> {
    note_package("note-audit", &format!("start{note}end"))
}

fn note_package(key: &str, note: &str) -> Result<ProbeOutput> {
    let source = format!("<!-- {{\"key\":\"{key}\"}} -->\n# {key}\n\n<!--{note}-->\n");
    let fixture = capture(&source, vec![page(key, 0, vec![])])?;
    text_package_from(&fixture.images)
}

/// Append controls without rewriting any earlier slide, layout or preset.
pub fn append_note_probes(bytes: &[u8]) -> Result<Vec<u8>> {
    let controls = KeyxPackage::read(&peitho_core::keyx::test_support::note_property_probe()?)?;
    edit_probe_json(bytes, |main, presets| {
        let template = main["slides"][159]["contents"][0].clone();
        for (index, name) in NOTE_PROBES.into_iter().enumerate() {
            let mut label = template.clone();
            label["object"]["textbox"]["text"]["paragraphs"][0]["contents"][0]["run"]["string"] =
                json!(name);
            let mut note = controls.main["slides"][index]["note"].clone();
            import_presets(&mut note, &controls, presets, "text-probe-notes-")?;
            main["slides"].as_array_mut().unwrap().push(json!({
                "identifier":format!("notes-probe-slide-{}",170+index),
                "layout":"background-probe-solid-layout","contents":[label],"note":note,
            }));
        }
        Ok(())
    })
}

/// Slide.note documents that omitting Paragraph.style inherits Presenter Notes.
/// Text has no note-level/default style field, so there is no control for it.
pub fn append_default_note_style_probes(bytes: &[u8]) -> Result<Vec<u8>> {
    edit_probe_json(bytes, |main, _| {
        let template = main["slides"][169].clone();
        for (index, name) in DEFAULT_NOTE_STYLE_PROBES.into_iter().enumerate() {
            let mut slide = template.clone();
            slide["identifier"] = json!(format!("notes-probe-slide-{}", 178 + index));
            slide["contents"][0]["object"]["textbox"]["text"]["paragraphs"][0]["contents"][0]
                ["run"]["string"] = json!(name);
            let paragraph = &mut slide["note"]["paragraphs"][0];
            paragraph["contents"][0]["run"]["string"] = json!("Default style probe 日本語");
            let fields = paragraph.as_object_mut().unwrap();
            match index {
                0 => {
                    fields.remove("style");
                }
                1 => {
                    fields.remove("list_style");
                    fields.remove("list_level");
                }
                2 => {
                    fields.remove("style");
                    fields.remove("list_style");
                    fields.remove("list_level");
                }
                3 => {
                    // Paragraph.style is ParagraphProperties itself, not a wrapper
                    // with a nested `properties` key.
                    fields.insert("style".into(), json!({}));
                }
                _ => unreachable!("four default note style probes"),
            }
            main["slides"].as_array_mut().unwrap().push(slide);
        }
        Ok(())
    })
}

/// Raw separator runs are probe-only; slide 185 comes through the public parser
/// and production note emitter. Rebase its list reference onto the existing
/// identical no-label preset so every non-main ZIP entry stays untouched.
pub fn append_note_separator_probes(bytes: &[u8]) -> Result<Vec<u8>> {
    let production =
        KeyxPackage::read(&note_package(NOTE_SEPARATOR_PROBES[3], "A\u{2028}B")?.bytes)?;
    edit_probe_json(bytes, |main, presets| {
        let template = main["slides"][177].clone();
        let list_style = &template["note"]["paragraphs"][0]["list_style"];
        let preset = presets
            .as_array()
            .unwrap()
            .iter()
            .find(|preset| preset["identifier"] == list_style["preset_identifier"])
            .unwrap();
        let mut split_note = production.main["slides"][0]["note"].clone();
        for paragraph in split_note["paragraphs"].as_array_mut().unwrap() {
            let id = paragraph["list_style"]["preset_identifier"]
                .as_str()
                .unwrap();
            assert_eq!(production.preset_properties(id)?, &preset["properties"]);
            paragraph["list_style"] = list_style.clone();
        }
        for (index, name) in NOTE_SEPARATOR_PROBES.into_iter().enumerate() {
            let mut slide = template.clone();
            slide["identifier"] = json!(format!("notes-probe-slide-{}", 182 + index));
            slide["contents"][0]["object"]["textbox"]["text"]["paragraphs"][0]["contents"][0]
                ["run"]["string"] = json!(name);
            if index < 3 {
                // Deliberately bypass splitting to measure Keynote's raw runs.
                slide["note"]["paragraphs"][0]["contents"][0]["run"]["string"] =
                    json!(["A\u{2028}B", "A\u{000B}B", "A\u{0001}B\u{007F}C"][index]);
            } else {
                slide["note"] = split_note.clone();
            }
            main["slides"].as_array_mut().unwrap().push(slide);
        }
        Ok(())
    })
}
