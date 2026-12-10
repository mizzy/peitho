use std::{
    env, fs,
    io::{Cursor, Read, Write},
    path::{Path, PathBuf},
};

use peitho_core::keyx::test_support::{
    FramePt, Package, ParagraphStyle, ProbeOutput, RgbColor, SizePt, TextLayout,
};
use serde_json::{json, Value};
use zip::{write::SimpleFileOptions, ZipArchive, ZipWriter};

use crate::keyx_package::{KeyxPackage, NumberFontPairs};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[path = "keyx_totality_fixtures.rs"]
mod totality;
pub use totality::{
    assert_retained_content_accounted_for, automatic_totality_fixture,
    expected_keynote_diagnostics, totality_fixture,
};

#[path = "keyx_script_fixtures.rs"]
mod scripts;
pub use scripts::{
    script_override_fixture, script_runs_package, SCRIPT_IVS_TEXT, SCRIPT_NUMBER_FONT_PAIRS,
    SCRIPT_OVERRIDE_NUMBER_FONT_PAIRS, SCRIPT_PROBES, SCRIPT_REVIEW_PROBES, SCRIPT_TEXT,
};

#[path = "keyx_reveal_fixtures.rs"]
mod reveal;
pub use reveal::{reveal_fixture, REVEAL_CSS, REVEAL_LAYOUT};

#[path = "keyx_number_fixtures.rs"]
mod numbers;
pub use numbers::{
    number_emission_report, number_probe_report, numbers_fixture, NumberForm,
    NUMBER_OVERRIDE_PROBE_PREFIX,
};

#[path = "keyx_note_fixtures.rs"]
mod notes;
pub use notes::{
    note_text_package, notes_fixture, notes_fixture_without_notes, notes_package,
    DEFAULT_NOTE_STYLE_PROBES, NOTE_PROBES, NOTE_SEPARATOR_PROBES,
};

#[path = "keyx_background_fixtures.rs"]
mod backgrounds;
pub use backgrounds::{
    background_probe_package, backgrounds_fixture, step_backgrounds_fixture, BACKGROUND_PROBES,
};

#[path = "keyx_picture_fixtures.rs"]
mod pictures;
pub use pictures::{
    animated_probe_gif, animated_probe_gif_with_loop, animated_probe_png,
    animated_probe_png_with_plays, gif_emission_package, gif_emission_package_with_effects,
    picture_fallback_fixtures, picture_grid_png, png_emission_package,
    png_emission_package_with_effects, FallbackFixture, PICTURE_PROBES,
};

pub fn minimal_title_package() -> Result<Vec<u8>> {
    Ok(Package::build(SizePt::new(960.0, 540.0)?, |mut p| {
        let paragraph = p.add_paragraph_preset(ParagraphStyle::new(
            "Helvetica-Bold",
            42.0,
            true,
            RgbColor::new(0.09, 0.09, 0.09)?,
        )?);
        let textbox = p.add_textbox_preset(paragraph, TextLayout::new(0.0, false)?);
        let layout = p.add_probe_layout("minimal")?;
        let title =
            p.add_title_placeholder(layout, textbox, FramePt::new(54.0, 48.0, 852.0, 44.0)?)?;
        p.add_slide(layout)?.fill_text(title, "Title")?;
        p.finish()
    })?)
}

pub fn completed_packages() -> Result<Vec<(Vec<u8>, NumberFontPairs<'static>)>> {
    let mut packages = vec![
        peitho_core::keyx::build(&totality_fixture()?.images)?.bytes,
        scripts::script_review_package()?.bytes,
        layout_binding_package()?.bytes,
        text_geometry_package()?.bytes,
        text_differences_package()?.bytes,
        lists_package()?.bytes,
        links_package()?.bytes,
        tables_package()?.bytes,
        pictures_package()?.bytes,
        pictures_painting_package()?.bytes,
        backgrounds_fixture()?.output.bytes,
        notes_package()?.bytes,
        numbers_fixture(false, NumberForm::Decorated)?.output.bytes,
        numbers_fixture(true, NumberForm::Decorated)?.output.bytes,
        numbers_fixture(false, NumberForm::Missing)?.output.bytes,
        numbers_fixture(false, NumberForm::AllMissing)?.output.bytes,
        reveal_fixture(false)?.output.bytes,
        reveal_fixture(true)?.output.bytes,
    ];
    packages.extend(
        picture_fallback_fixtures()?
            .into_iter()
            .map(|f| f.output.bytes),
    );
    for reason in [
        "nonTilingCells",
        "clippedOrTransformed",
        "conflictingCellBorders",
        "separateCellBorders",
        "unsupportedCellBorders",
    ] {
        packages.push(raster_table_package(reason)?.bytes);
    }
    let mut packages: Vec<_> = packages.into_iter().map(|bytes| (bytes, &[][..])).collect();
    packages.extend([
        (script_runs_package(false)?.bytes, SCRIPT_NUMBER_FONT_PAIRS),
        (
            script_override_fixture()?.0.bytes,
            SCRIPT_OVERRIDE_NUMBER_FONT_PAIRS,
        ),
    ]);
    Ok(packages)
}

/// Reuse the shared PPTX picture/conversion/math fixture and sealed pipeline.
pub fn pictures_package() -> Result<ProbeOutput> {
    Ok(pictures_package_with_derivation()?.0)
}

pub fn pictures_package_with_derivation(
) -> Result<(ProbeOutput, peitho_core::pptx::layout::DerivedLayouts)> {
    let measured = serde_json::to_value(crate::source_support::mixed())?;
    let mut pages = measured["pages"].as_array().unwrap().clone();
    let mut source = crate::source_support::MIXED.to_owned();
    for key in ["pictures-crop", "pictures-override"] {
        source.push_str(&format!(
            "\n---\n\n<!-- {{\"key\":\"{key}\"}} -->\n{}",
            crate::source_support::MIXED
        ));
        let mut page = pages[0].clone();
        page["key"] = json!(key);
        let picture = &mut page["slots"][3]["fragments"][0];
        if key == "pictures-crop" {
            picture["content"]["crop"] = json!({"l":0.25,"t":0.0,"r":0.25,"b":0.0});
            picture["content"]["cornerRadius"] = json!({"px":8.0});
        } else {
            picture["rect"] = json!({"x":80.0,"y":420.0,"w":150.0,"h":100.0});
        }
        pages.push(page);
    }
    // Appended production movie fixtures; the earlier slides keep their inputs.
    let gif = animated_probe_gif();
    let apng = animated_probe_png()?;
    for (key, label, asset, bytes) in [
        ("pictures-animated", "GIF", "animated.gif", gif.as_slice()),
        (
            "pictures-animated-png",
            "PNG",
            "animated.png",
            apng.as_slice(),
        ),
    ] {
        let path = peitho_core::ResolvedImagePath::from_hashed_asset(asset, bytes)?;
        source.push_str(&format!("\n---\n\n<!-- {{\"key\":\"{key}\"}} -->\n# Animated {label}\n\n![Red and blue animated {label}]({asset})\n"));
        let mut page = crate::source_support::page(key, 0, vec![], vec![]);
        let mut image = crate::source_support::fragment(
            "image:0",
            json!({"kind":"picture", "src":path.as_str(),
        "crop":null,"cornerRadius":{"px":0},"opacity":0.5}),
        );
        image["rect"] = json!({"x":100.0/0.75,"y":120.0/0.75,"w":400.0/0.75,"h":200.0/0.75});
        page["slots"][3] = crate::source_support::slot("image", vec![image]);
        pages.push(page);
    }
    text_package_with_derivation_assets(
        &source,
        &[("measurement", LINKS_LAYOUT)],
        pages,
        None,
        &[("animated.gif", &gif), ("animated.png", &apng)],
    )
}

pub fn pictures_painting_package() -> Result<ProbeOutput> {
    let mut measured = serde_json::to_value(crate::source_support::mixed())?;
    let picture = &mut measured["pages"][0]["slots"][3]["fragments"][0];
    picture["content"]["crop"] = json!({"l":0.25,"t":0.0,"r":0.25,"b":0.0});
    picture["content"]["cornerRadius"] = json!({"px":8.0});
    text_package_from_measurement(
        crate::source_support::MIXED,
        &[("measurement", LINKS_LAYOUT)],
        measured["pages"].as_array().unwrap().clone(),
    )
}

pub fn jpeg_only_package() -> Result<ProbeOutput> {
    use crate::source_support as m;
    let mut page = m::page("only", 0, vec![], vec![]);
    let mut image = serde_json::to_value(&m::mixed().pages[0].slots[3].fragments[1])?;
    image["id"] = json!("image:0");
    page["slots"][3] = m::slot("image", vec![image]);
    text_package_from_measurement(
        "# Only\n\n![JPEG](native.jpg)\n",
        &[("measurement", LINKS_LAYOUT)],
        vec![page],
    )
}

const LINKS_LAYOUT: &str = r#"<section><slot name="title" accepts="inline" arity="1"></slot><slot name="body" accepts="blocks" arity="0..*"></slot><slot name="code" accepts="code" arity="0..*"></slot><slot name="image" accepts="image" arity="0..*"></slot></section>"#;
const LINK_PROBE_LAYOUT: &str =
    r#"<section><slot name="body" accepts="blocks" arity="1"></slot></section>"#;
pub const LINK_PROBES: [(&str, &str); 7] = [
    ("link-http-styled", "http://example.com/"),
    ("link-inherited", "https://example.com/inherited"),
    ("link-mailto", "mailto:speaker@example.com"),
    ("link-tel", "tel:+1234"),
    (
        "link-encoded-unicode",
        "https://example.com/%2f/\u{2603}?q=\u{96ea}&encoded=%E2%9C%93",
    ),
    ("link-adjacent-styles", "https://example.com/styled"),
    ("link-numbered-item", "https://example.com/list"),
];
pub const ENCODED_UNICODE_URL: &str =
    "https://example.com/%2f/%E2%98%83?q=%E9%9B%AA&encoded=%E2%9C%93";

/// Project the existing PPTX links fixture onto completed Keynote content.
/// Keep its URL probes, classified plain links, list and code links; tables
/// remain an explicit negative control until Task 9.
fn links_input(table: bool) -> Result<(String, Vec<Value>)> {
    use crate::source_support as m;
    let mut source = m::links_numbers_notes_source(false)
        .replace("page_numbers: current_of_total\n", "")
        .replace("<!-- {\"page_number\":false} -->", "")
        .replace("<!-- First <&> note\n\nSecond note -->", "")
        .replace("<!-- Hidden notes -->", "");
    let mut measured = serde_json::to_value(m::links_numbers_notes(false))?;
    if !table {
        let start = source
            .find("| Link |")
            .ok_or("missing shared links table")?;
        let end = source[start..]
            .find("\n\n- ")
            .ok_or("missing shared links list")?
            + start;
        source.replace_range(start..end, "");
    }
    for page in measured["pages"].as_array_mut().unwrap() {
        page["pageNumber"] = Value::Null;
        if !table {
            let fragments = page["slots"][1]["fragments"].as_array_mut().unwrap();
            fragments.retain(|f| f["content"]["kind"] != "table");
            for (index, fragment) in fragments.iter_mut().enumerate() {
                fragment["id"] = json!(format!("body:{index}"));
            }
        }
    }
    Ok((source, measured["pages"].as_array().unwrap().clone()))
}

fn link_run(text: &str, href: Option<&str>) -> Value {
    let mut run = crate::source_support::run(text);
    run["style"]["fontFamily"] = json!("Helvetica");
    run["style"]["sizePx"] = json!(32);
    run["style"]["color"] = crate::source_support::color(0, 0, 0, 1.0);
    run["href"] = json!(href);
    run
}

fn link_probe_cases() -> Vec<(&'static str, String, Value)> {
    use crate::source_support as m;
    LINK_PROBES
        .into_iter()
        .enumerate()
        .map(|(index, (name, href))| {
            let mut run = link_run("click here", Some(href));
            if matches!(index, 0 | 5) {
                run["style"]["color"] = m::color(0, 0, 255, 1.0);
                run["style"]["underline"] = json!(true);
            }
            let mut runs = vec![link_run(&format!("{name}: "), None), run];
            if index == 5 {
                let mut second = link_run(" then here", Some(href));
                second["style"]["color"] = m::color(255, 0, 0, 1.0);
                second["style"]["bold"] = json!(true);
                runs.push(second);
            }
            let mut paragraph = if index == 6 {
                let mut item = m::item("", 0, true, Some(1));
                item["marginLeftPx"] = json!(32);
                item["list"]["hangingPx"] = json!(32);
                item["list"]["marker"]["color"] = m::color(0, 0, 0, 1.0);
                item
            } else {
                m::paragraph("")
            };
            paragraph["linePitchPx"] = json!(40);
            paragraph["runs"] = json!(runs);
            let source = format!(
                "<!-- {{\"key\":\"{name}\",\"layout\":\"{name}\"}} -->\n{}{}: [{}](<{href}>)\n",
                if index == 6 { "1. " } else { "" },
                name,
                if index == 5 {
                    "click here then here"
                } else {
                    "click here"
                }
            );
            (name, source, paragraph)
        })
        .collect()
}

pub fn links_source() -> Result<String> {
    let (source, _) = links_input(false)?;
    Ok(extend_links_input(source, Vec::new()).0)
}

fn extend_links_input(mut source: String, mut pages: Vec<Value>) -> (String, Vec<Value>) {
    use crate::source_support as m;
    // One authored link spans two counted hard breaks. Every run piece keeps
    // its target, while the two U+2028 characters must stay outside the fields.
    let mut after = link_run("after", Some("https://example.com/break"));
    after["breakBefore"] = json!(2);
    after["style"]["underline"] = json!(true);
    let mut breaks = m::paragraph("");
    breaks["linePitchPx"] = json!(40);
    breaks["runs"] = json!([link_run("before", Some("https://example.com/break")), after]);
    let mut cases = vec![("link-break", "<!-- {\"key\":\"link-break\",\"layout\":\"link-break\"} -->\n[before\\\n\\\nafter](https://example.com/break)\n".to_owned(), breaks)];
    cases.extend(link_probe_cases());
    for (name, case_source, paragraph) in cases {
        source.push_str("\n---\n\n");
        source.push_str(&case_source);
        let mut slot = m::slot(
            "body",
            vec![m::fragment(
                "body:0",
                json!({"kind":"text","paragraphs":[paragraph]}),
            )],
        );
        let frame = json!({"x":72,"y":128,"w":1136,"h":320});
        slot["frame"] = frame.clone();
        slot["fragments"][0]["rect"] = frame;
        pages.push(json!({"key":name,"step":0,"rootStyle":m::root_style(),"pageNumber":null,"slots":[slot]}));
    }
    (source, pages)
}

fn links_package_from(source: String, pages: Vec<Value>) -> Result<ProbeOutput> {
    let (source, pages) = extend_links_input(source, pages);
    let mut layouts = vec![
        ("measurement", LINKS_LAYOUT),
        ("link-break", LINK_PROBE_LAYOUT),
    ];
    layouts.extend(LINK_PROBES.map(|(name, _)| (name, LINK_PROBE_LAYOUT)));
    text_package_from_measurement(&source, &layouts, pages)
}

pub fn links_package() -> Result<ProbeOutput> {
    let (source, pages) = links_input(false)?;
    links_package_from(source, pages)
}

pub fn empty_link_package(break_before: usize) -> Result<ProbeOutput> {
    let (source, mut pages) = links_input(false)?;
    let runs = pages[0]["slots"][1]["fragments"][0]["content"]["paragraphs"][0]["runs"]
        .as_array_mut()
        .unwrap();
    let mut empty = runs[0].clone();
    empty["text"] = json!("");
    empty["breakBefore"] = json!(break_before);
    empty["style"]["underline"] = json!(true);
    runs.push(empty);
    links_package_from(source, pages)
}

pub fn links_table_package() -> Result<ProbeOutput> {
    let (source, pages) = links_input(true)?;
    links_package_from(source, pages)
}

pub fn links_table_frame() -> Result<peitho_core::pptx::design::Rect> {
    let (source, pages) = links_input(true)?;
    derived_table(&source, &[("measurement", LINKS_LAYOUT)], pages).map(|(frame, _)| frame)
}

pub const TABLES_SOURCE: &str = "<!-- {\"key\":\"tables\"} -->\n| Head | Other |\n| ---- | ----- |\n| [1](https://example.com/cell) | |\n| | |\n| 2026-01-01 | =x |\n";

/// Reuse PPTX's rich grid (unequal columns/heights) and mixed cell styling.
/// Only this test input is extended with an empty row and authored strings.
fn tables_input() -> Result<Vec<Value>> {
    use crate::source_support as m;
    let mut fragment = serde_json::to_value(&m::rich().pages[0].slots[1].fragments[2])?;
    let template = serde_json::to_value(&m::mixed().pages[0].slots[1].fragments[1])?;
    fragment["id"] = json!("body:0");
    let mut rows = Vec::new();
    let mut y = 120.375;
    for (r, (height, values)) in [
        (36.5, ["Head", "Other"]),
        (40.75, ["1", ""]),
        (34.25, ["", ""]),
        (36.0, ["2026-01-01", "=x"]),
    ]
    .into_iter()
    .enumerate()
    {
        let mut cells = Vec::new();
        let mut x = 20.125;
        for (c, (width, value)) in [300.25, 299.75].into_iter().zip(values).enumerate() {
            let mut cell = template["content"]["rows"][r.min(1)]["cells"][c].clone();
            cell["rect"] = json!({"x":x,"y":y,"w":width,"h":height});
            if value.is_empty() {
                cell["paragraphs"] = json!([]);
            } else {
                if cell["paragraphs"].as_array().unwrap().is_empty() {
                    cell["paragraphs"] =
                        template["content"]["rows"][0]["cells"][0]["paragraphs"].clone();
                }
                let p = &mut cell["paragraphs"][0];
                p["runs"][0]["text"] = json!(value);
                if r == 0 {
                    cell["fill"] = m::color(20, 60, 180, 1.0);
                    cell["paragraphs"][0]["runs"][0]["style"]["color"] =
                        m::color(255, 255, 255, 1.0);
                }
                if r == 1 {
                    cell["paragraphs"][0]["runs"][0]["href"] = json!("https://example.com/cell");
                }
            }
            if r == 3 && c == 1 {
                cell["fill"] = Value::Null;
            }
            cells.push(cell);
            x += width;
        }
        rows.push(json!({"heightPx":height,"cells":cells}));
        y += height;
    }
    fragment["content"]["rows"] = json!(rows);
    fragment["rect"] = json!({"x":20.125,"y":120.375,"w":600,"h":147.5});
    Ok(vec![
        json!({"key":"tables","step":0,"rootStyle":m::root_style(),"pageNumber":null,
        "slots":[m::slot("body", vec![fragment])]}),
    ])
}

pub fn tables_package() -> Result<ProbeOutput> {
    text_package_from_measurement(
        TABLES_SOURCE,
        &[("tables", LINK_PROBE_LAYOUT)],
        tables_input()?,
    )
}

pub fn table_steps_package() -> Result<ProbeOutput> {
    use crate::source_support as m;
    use peitho_core::pptx::{
        capture::CapturePlan, measure::validate_measurement, test_support::CapturePlanTestExt,
        ImageBytes,
    };

    let source = format!(
        "---\npublic_reveal: steps\n---\n{TABLES_SOURCE}\n::: {{reveal}}\n\nFirst.\n\n:::\n\n::: {{reveal}}\n\nSecond.\n\n:::\n"
    );
    let layout = r#"<section><slot name="body" accepts="blocks" arity="1..*"></slot></section>"#;
    let deck = m::render_with_layout_sources(&source, "", &[("table-steps", layout)]);
    let template = tables_input()?.remove(0);
    let pages = (0..=2)
        .map(|step| {
            let mut page = template.clone();
            page["step"] = json!(step);
            for (index, text) in ["First.", "Second."].into_iter().take(step).enumerate() {
                page["slots"][0]["fragments"]
                    .as_array_mut()
                    .unwrap()
                    .push(m::fragment(&format!("body:{}", index + 1), m::text(text)));
            }
            page
        })
        .collect();
    let measured = m::measurement(pages);
    let plan = CapturePlan::new(validate_measurement(&deck, &measured)?, 1.0)?;
    let results = m::capture_results(&plan);
    let captured = plan.complete(results)?;
    let images = ImageBytes::load(&captured, m::read_image_bytes)?;
    text_package_from(&images)
}

pub fn table_comfortable_padding_package() -> Result<ProbeOutput> {
    let mut pages = tables_input()?;
    for row in pages[0]["slots"][0]["fragments"][0]["content"]["rows"]
        .as_array_mut()
        .unwrap()
    {
        for cell in row["cells"].as_array_mut().unwrap() {
            cell["padding"] = json!({"l":12.0,"t":12.0,"r":12.0,"b":12.0});
        }
    }
    text_package_from_measurement(TABLES_SOURCE, &[("tables", LINK_PROBE_LAYOUT)], pages)
}

pub fn table_all_sides_padding_package() -> Result<ProbeOutput> {
    let mut pages = tables_input()?;
    for row in pages[0]["slots"][0]["fragments"][0]["content"]["rows"]
        .as_array_mut()
        .unwrap()
    {
        for cell in row["cells"].as_array_mut().unwrap() {
            cell["padding"] = json!({"l":0,"t":0,"r":0,"b":0});
            for paragraph in cell["paragraphs"].as_array_mut().unwrap() {
                paragraph["spaceBeforePx"] = json!(0);
            }
        }
    }
    text_package_from_measurement(TABLES_SOURCE, &[("tables", LINK_PROBE_LAYOUT)], pages)
}

/// Independently inspect the fixture's positioned padding and resolved strokes.
pub fn tables_derived() -> Result<peitho_core::pptx::layout::TableOverrides> {
    derived_table(
        TABLES_SOURCE,
        &[("tables", LINK_PROBE_LAYOUT)],
        tables_input()?,
    )
    .map(|(_, table)| table)
}

fn derived_table(
    source: &str,
    layouts: &[(&str, &str)],
    pages: Vec<Value>,
) -> Result<(
    peitho_core::pptx::design::Rect,
    peitho_core::pptx::layout::TableOverrides,
)> {
    use crate::source_support as m;
    use peitho_core::pptx::{
        capture::CapturePlan,
        layout::ContentOverrides,
        measure::validate_measurement,
        test_support::{derive, CapturePlanTestExt},
    };
    let deck = m::render_with_layout_sources(source, "", layouts);
    let measured = m::measurement(pages);
    let plan = CapturePlan::new(validate_measurement(&deck, &measured)?, 1.0)?;
    let results = m::capture_results(&plan);
    let captured = plan.complete(results)?;
    let (derived, _) = derive(&captured)?;
    derived.pages()[0]
        .slots()
        .iter()
        .flat_map(|slot| slot.groups())
        .filter_map(|group| group.content_fragment())
        .find_map(|fragment| match fragment.content() {
            ContentOverrides::Table { frame, table } => Some((*frame, table.clone())),
            _ => None,
        })
        .ok_or_else(|| "fixture has no derived table".into())
}

pub fn table_paragraph_styles_package() -> Result<ProbeOutput> {
    use crate::source_support as m;
    let mut pages = tables_input()?;
    let cells = &mut pages[0]["slots"][0]["fragments"][0]["content"]["rows"][0]["cells"];
    let mut right = m::paragraph("Head");
    right["align"] = json!("right");
    right["linePitchPx"] = json!(24.0);
    cells[0]["paragraphs"] = json!([right]);
    text_package_from_measurement(TABLES_SOURCE, &[("tables", LINK_PROBE_LAYOUT)], pages)
}

pub fn table_rejection_package(kind: &str) -> Result<ProbeOutput> {
    let mut pages = tables_input()?;
    let cell = &mut pages[0]["slots"][0]["fragments"][0]["content"]["rows"][1]["cells"][0];
    match kind {
        "stroke" => cell["borders"][0]["widthPx"] = json!(0.1),
        _ => cell["paragraphs"][0]["runs"][0]["text"] = json!(format!("a{kind}b")),
    }
    text_package_from_measurement(TABLES_SOURCE, &[("tables", LINK_PROBE_LAYOUT)], pages)
}

pub fn table_script_fonts_package(override_font: bool) -> Result<ProbeOutput> {
    let mut pages = tables_input()?;
    let run = &mut pages[0]["slots"][0]["fragments"][0]["content"]["rows"][1]["cells"][0]
        ["paragraphs"][0]["runs"][0];
    run["text"] = json!("Latin 日本語");
    if override_font {
        run["style"]["fontFamily"] = json!("Cell Run");
    }
    text_package_with_font_pairs(
        TABLES_SOURCE,
        &[("tables", LINK_PROBE_LAYOUT)],
        pages,
        Some(if override_font {
            "font-override"
        } else {
            "font-pair"
        }),
    )
}

/// The same unsupported-table classifications used by the PPTX build matrix.
pub fn raster_table_package(reason: &str) -> Result<ProbeOutput> {
    use crate::source_support as m;
    let mut fragment = serde_json::to_value(&m::rich().pages[0].slots[1].fragments[2])?;
    fragment["id"] = json!("body:0");
    fragment["content"] = json!({"kind":"raster","reason":{"kind":"table","reason":reason}});
    let pages = vec![
        json!({"key":"tables","step":0,"rootStyle":m::root_style(),"pageNumber":null,
        "slots":[m::slot("body",vec![fragment])]}),
    ];
    text_package_from_measurement(
        "<!-- {\"key\":\"tables\"} -->\n| Head | Other |\n| ---- | ----- |\n| Cell | |\n",
        &[("tables", LINK_PROBE_LAYOUT)],
        pages,
    )
}

pub fn list_link_package(href: &str) -> Result<ProbeOutput> {
    let (source, mut pages) = links_input(false)?;
    pages[0]["slots"][1]["fragments"][1]["content"]["paragraphs"][0]["runs"][0]["href"] =
        json!(href);
    links_package_from(source.replace("(tel:+1234)", &format!("({href})")), pages)
}

pub fn invalid_link_package(href: &str, cell: bool) -> Result<ProbeOutput> {
    let (source, mut pages) = links_input(cell)?;
    let run = if cell {
        &mut pages[0]["slots"][1]["fragments"][1]["content"]["rows"][1]["cells"][0]["paragraphs"][0]
            ["runs"][0]
    } else {
        &mut pages[0]["slots"][1]["fragments"][0]["content"]["paragraphs"][0]["runs"][0]
    };
    run["href"] = json!(href);
    links_package_from(source, pages)
}

pub fn expected_external_urls() -> Vec<&'static str> {
    let mut targets: Vec<_> = crate::source_support::URL_PROBES
        .into_iter()
        .map(|(_, encoded)| encoded)
        .collect();
    targets.extend([
        "mailto:speaker@example.com",
        crate::source_support::URL_PROBES[0].1,
        "tel:+1234",
        "https://example.com/later",
        "https://example.com/code",
        "https://example.com/break",
        "https://example.com/break",
    ]);
    for (index, (_, href)) in LINK_PROBES.into_iter().enumerate() {
        targets.push(if index == 4 {
            ENCODED_UNICODE_URL
        } else {
            href
        });
        if index == 5 {
            targets.push(href);
        }
    }
    targets
}

pub fn lists_source() -> String {
    list_cases()
        .into_iter()
        .map(|(name, source, _)| {
            format!("<!-- {{\"key\":\"{name}\",\"layout\":\"{name}\"}} -->\n{source}")
        })
        .collect::<Vec<_>>()
        .join("\n---\n\n")
}

/// Measured-wire fixtures go through validation, capture completion, font
/// resolution and sealed derivation, exactly like the completed text fixtures.
pub fn lists_package() -> Result<ProbeOutput> {
    use crate::source_support as m;
    let layout = r#"<section><slot name="body" accepts="blocks" arity="0..*"></slot></section>"#;
    let cases = list_cases();
    let layouts: Vec<_> = cases.iter().map(|(name, _, _)| (*name, layout)).collect();
    let pages = cases
        .iter()
        .map(|(name, _, groups)| {
            let fragments = groups
                .iter()
                .enumerate()
                .map(|(i, paragraphs)| {
                    let mut paragraphs = paragraphs.clone();
                    for paragraph in &mut paragraphs {
                        paragraph["linePitchPx"] = json!(40);
                        for run in paragraph["runs"].as_array_mut().unwrap() {
                            run["style"]["fontFamily"] = json!("Helvetica");
                            run["style"]["sizePx"] = json!(32);
                            run["style"]["color"] = m::color(0, 0, 0, 1.0);
                            if run["text"] == "Small first run" {
                                run["style"]["sizePx"] = json!(24);
                                run["style"]["color"] = m::color(0, 0, 255, 1.0);
                            }
                        }
                    }
                    let mut fragment = m::fragment(
                        &format!("body:{i}"),
                        json!({"kind":"text","paragraphs":paragraphs}),
                    );
                    if matches!(*name, "containers" | "root-ended") && i == 1 {
                        // The overlap makes sealed derivation create a second
                        // text container, whose defaults are the root style.
                        fragment["rect"]["y"] = json!(60);
                    }
                    fragment
                })
                .collect();
            json!({"key":name,"step":0,"rootStyle":m::root_style(),"pageNumber":null,
                "slots":[m::slot("body",fragments)]})
        })
        .collect();
    text_package_from_measurement(&lists_source(), &layouts, pages)
}

type ListCase = (&'static str, String, Vec<Vec<Value>>);

pub fn lists_cell_scopes_probe() -> Result<Value> {
    use crate::source_support as m;
    let source =
        "<!-- {\"key\":\"scopes\"} -->\n1. Item\n2. Item\n\n3) Item\n4) Item\n\n5. Item\n6. Item\n";
    let fragments = [1, 3, 5]
        .into_iter()
        .enumerate()
        .map(|(index, seed)| {
            let paragraphs: Vec<_> = [Some(seed), None]
                .into_iter()
                .map(|start| {
                    let mut paragraph = m::item("Item", 0, true, start);
                    paragraph["marginLeftPx"] = json!(32);
                    paragraph["list"]["hangingPx"] = json!(32);
                    paragraph
                })
                .collect();
            m::fragment(
                &format!("body:{index}"),
                json!({"kind":"text","paragraphs":paragraphs}),
            )
        })
        .collect();
    let pages = vec![
        json!({"key":"scopes","step":0,"rootStyle":m::root_style(),"pageNumber":null,
        "slots":[m::slot("body",fragments)]}),
    ];
    let (_, derived) = text_package_with_derivation(
        source,
        &[(
            "scopes",
            r#"<section><slot name="body" accepts="blocks" arity="1..*"></slot></section>"#,
        )],
        pages,
        None,
    )?;
    let styles = derived.design().first_layout().placeholders()[0]
        .content
        .text_styles()
        .ok_or("missing text styles")?;
    let fragments: Vec<_> = derived.pages()[0].slots()[0]
        .groups()
        .iter()
        .flat_map(|group| group.text_fragments())
        .collect();
    Ok(peitho_core::keyx::test_support::list_scope_probe(
        styles.first(),
        [
            fragments[0].content().paragraphs(),
            fragments[1].content().paragraphs(),
            fragments[2].content().paragraphs(),
        ],
        fragments[0].location(),
    )?)
}

fn list_cases() -> Vec<ListCase> {
    use crate::source_support as m;
    let item = |text, level, ordered, start| {
        let mut p = m::item(text, level, ordered, start);
        p["marginLeftPx"] = json!(32 * (level + 1));
        p["list"]["hangingPx"] = json!(32);
        p["list"]["marker"]["color"] = m::color(0, 0, 0, 1.0);
        p
    };
    let continued = |text, level| {
        let mut p = item(text, level, true, None);
        p["list"]["continuation"] = json!(true);
        p
    };
    let mut retained = item("Retained marker", 0, true, None);
    retained["list"]["marker"] = json!({"style":"none"});
    let mut red = item(
        "Red label with black text and enough words to dominate the inherited paragraph style",
        0,
        false,
        None,
    );
    red["list"]["marker"]["color"] = m::color(255, 0, 0, 1.0);
    let mut indented = item("Indented bullet", 1, false, None);
    indented["marginLeftPx"] = json!(56);
    indented["list"]["hangingPx"] = json!(32);
    let mut no_marker = item("Marker-less child", 1, false, None);
    no_marker["list"]["marker"] = json!({"style":"none"});
    let mut inherited = item("Inherited colour", 0, false, None);
    inherited["list"]["marker"]["style"] = json!("circle");
    let mut small = item("Small first run", 0, false, None);
    small["list"]["marker"]["color"] = m::color(0, 0, 255, 1.0);
    let mut square = item("Square bullet", 0, false, None);
    square["list"]["marker"]["style"] = json!("square");
    let mut cases = vec![
        ("bullets", "- Red label with black text and enough words to dominate the inherited paragraph style\n- Inherited colour\n  - Indented bullet\n  - Marker-less child\n- Small first run\n- Square bullet\n".into(), vec![vec![red, inherited, indented, no_marker, small, square]]),
        ("sequence", "3. Three\n4. Four\n5. Five\n   - Child\n6. Retained marker\n7. Seven\n8. Eight\n".into(), vec![vec![
            item("Three",0,true,Some(3)), item("Four",0,true,None), item("Five",0,true,None),
            item("Child",1,false,None), retained, item("Seven",0,true,Some(7)), item("Eight",0,true,None)]]),
        ("nested", "3. Parent\n\n   7. Child\n\n4. Parent again\n".into(), vec![vec![
            item("Parent",0,true,Some(3)),item("Child",1,true,Some(7)),item("Parent again",0,true,None)]]),
        ("interrupted", "1. One\n2. Two\n\nBreak.\n\n1. Restart\n2. Again\n\nAfter.\n".into(), vec![
            vec![item("One",0,true,Some(1)),item("Two",0,true,None)],vec![m::paragraph("Break.")],
            vec![item("Restart",0,true,Some(1)),item("Again",0,true,None)],vec![m::paragraph("After.")]]),
        ("continuation", "3. First\n\n   Continued\n\n4. Second\n".into(), vec![vec![
            item("First",0,true,Some(3)),continued("Continued",0),item("Second",0,true,None)]]),
        ("nested-plain", "3. Parent\n\n   7. Child\n\n      Child continuation\n\n4. Parent again\n".into(), vec![vec![
            item("Parent",0,true,Some(3)),item("Child",1,true,Some(7)),continued("Child continuation",1),item("Parent again",0,true,None)]]),
        ("adjacent", "1. A\n2. B\n\n1) C\n2) D\n".into(), vec![vec![item("A",0,true,Some(1)),item("B",0,true,None)],vec![item("C",0,true,Some(1)),item("D",0,true,None)]]),
        ("flat", "1. One\n2. Two\n3. Three\n".into(), vec![vec![
            item("One",0,true,Some(1)),item("Two",0,true,None),item("Three",0,true,None)]]),
        ("start-three", "3. Three\n4. Four\n".into(), vec![vec![
            item("Three",0,true,Some(3)),item("Four",0,true,None)]]),
        ("nested-run", "1. One\n2. Two\n   1. Child one\n   2. Child two\n3. Three\n".into(), vec![vec![
            item("One",0,true,Some(1)),item("Two",0,true,None),item("Child one",1,true,Some(1)),
            item("Child two",1,true,None),item("Three",0,true,None)]]),
        ("separated-seven", "3. Three\n4. Four\n\nBreak.\n\n7. Seven\n8. Eight\n".into(), vec![
            vec![item("Three",0,true,Some(3)),item("Four",0,true,None)],vec![m::paragraph("Break.")],
            vec![item("Seven",0,true,Some(7)),item("Eight",0,true,None)]]),
        ("bullet-gap", "1. One\n\n- Bullet\n\n2. Two\n3. Three\n".into(), vec![
            vec![item("One",0,true,Some(1))],vec![item("Bullet",0,false,None)],
            vec![item("Two",0,true,Some(2)),item("Three",0,true,None)]]),
    ];
    let schemes = [
        "decimal",
        "lower-alpha",
        "lower-alpha",
        "upper-alpha",
        "lower-roman",
        "upper-roman",
        "decimal",
    ];
    let paragraphs = schemes
        .into_iter()
        .enumerate()
        .map(|(i, scheme)| {
            let mut p = item(
                "Scheme",
                0,
                true,
                if i == 2 { None } else { Some(i as u64 + 1) },
            );
            p["list"]["marker"]["style"] = json!(scheme);
            p
        })
        .collect();
    cases.push((
        "schemes",
        (1..=7).map(|i| format!("{i}. Scheme\n")).collect(),
        vec![paragraphs],
    ));
    cases.push((
        "clamped",
        (0..11)
            .map(|level| format!("{}1. Deep\n", "    ".repeat(level)))
            .collect(),
        vec![(0..11)
            .map(|level| item("Deep", level, true, Some(1)))
            .collect()],
    ));
    let mut clamped_return_source: String = (0..11)
        .map(|level| format!("{}1. Deep\n", "    ".repeat(level)))
        .collect();
    let mut clamped_return_items: Vec<_> = (0..11)
        .map(|level| item("Deep", level, true, Some(1)))
        .collect();
    for (level, text) in [(9, "Clamped parent again"), (8, "Parent again")] {
        clamped_return_source.push_str(&format!("{}2. {text}\n", "    ".repeat(level)));
        clamped_return_items.push(item(text, level, true, None));
    }
    cases.push((
        "clamped-return",
        clamped_return_source,
        vec![clamped_return_items],
    ));
    let mut clamped_count_source: String = (0..11)
        .map(|level| format!("{}1. Deep\n", "    ".repeat(level)))
        .collect();
    let mut clamped_count_items: Vec<_> = (0..11)
        .map(|level| item("Deep", level, true, Some(1)))
        .collect();
    for (level, text) in [
        (10, "Child two"),
        (9, "Clamped parent two"),
        (8, "Parent two"),
    ] {
        clamped_count_source.push_str(&format!("{}2. {text}\n", "    ".repeat(level)));
        clamped_count_items.push(item(text, level, true, None));
    }
    for paragraph in clamped_count_items.iter_mut().skip(8) {
        // The clamped parent and child deliberately write the same preset.
        // Only the ordinal comparison can detect the parent's required start.
        paragraph["marginLeftPx"] = json!(9 * 32);
    }
    cases.push((
        "clamped-count-on",
        clamped_count_source,
        vec![clamped_count_items],
    ));
    cases.push((
        "containers",
        "1. Before\n2. Before again\n\n1) After\n2) After again\n".into(),
        vec![
            vec![
                item("Before", 0, true, Some(1)),
                item("Before again", 0, true, None),
            ],
            vec![
                item("After", 0, true, Some(1)),
                item("After again", 0, true, None),
            ],
        ],
    ));
    cases.push((
        "begins-plain",
        "Before.\n\n- Native list text is long enough to establish a native-marker layout default\n- Another native item\n".into(),
        vec![vec![m::paragraph("Before.")],vec![item("Native list text is long enough to establish a native-marker layout default",0,false,None),item("Another native item",0,false,None)]],
    ));
    cases.push((
        "root-ended",
        "Placeholder anchor.\n\n1. Root parent\n   1. Root child\n2. Root parent again\n\nAfter root list.\n".into(),
        vec![
            vec![m::paragraph("Placeholder anchor.")],
            vec![item("Root parent",0,true,Some(1)),item("Root child",1,true,Some(1)),item("Root parent again",0,true,None)],
            vec![m::paragraph("After root list.")],
        ],
    ));
    // The trailing plain paragraph pins the explicit list terminator.
    cases.push((
        "ended",
        "- Last list item\n\nAfter the list.\n".into(),
        vec![
            vec![item("Last list item", 0, false, None)],
            vec![m::paragraph("After the list.")],
        ],
    ));
    cases.push((
        "sibling-nested",
        "1. a\n   1. x\n   2. y\n2. b\n   1. z\n".into(),
        vec![vec![
            item("a", 0, true, Some(1)),
            item("x", 1, true, Some(1)),
            item("y", 1, true, None),
            item("b", 0, true, None),
            item("z", 1, true, Some(1)),
        ]],
    ));
    let mut placement = vec![item("Parent", 0, false, None)];
    // Every paragraph is representable, but independent votes yield a level-2
    // default with left=32 and hanging=64. It must fall back only when unused.
    for (left, hanging) in [(32, 32), (32, 16), (64, 64), (128, 64)] {
        let mut child = item("Child", 1, false, None);
        child["marginLeftPx"] = json!(left);
        child["list"]["hangingPx"] = json!(hanging);
        placement.push(child);
    }
    cases.push((
        "list-placement",
        "- Parent\n  - Child\n  - Child\n  - Child\n  - Child\n".into(),
        vec![placement],
    ));
    cases
}

pub fn expected_text() -> Vec<&'static str> {
    vec![
        "Inherited bold text. bold-off italic strike underline super sub inline-code bold-again large-super\nfirst\u{2028}\u{2028}last\u{0001}\u{007f}\t  end",
        "Before code.",
        "    let  x\t= 1;\u{2028}\u{2028}    x\u{2028}\u{2028}done",
        "    second-code  \tend",
    ]
}

pub fn text_differences_package() -> Result<ProbeOutput> {
    use crate::source_support as m;
    let layout = r#"<section><slot name="body" accepts="blocks" arity="0..*"></slot><slot name="code" accepts="code" arity="0..*"></slot></section>"#;
    let source = "<!-- {\"key\":\"text\",\"layout\":\"text\"} -->\nInherited **bold** *italic* ~~strike~~ `inline-code` text.\n\nfirst  \nlast\n\n---\n\n<!-- {\"key\":\"mixed\",\"layout\":\"mixed\"} -->\nBefore code.\n\n```rust\n    let  x\t= 1;\n\n    x\n\n```\n\n```\n    second-code  \tend\n```\n";
    let style_run = |text: &str, property: &str, value: Value| {
        let mut run = m::run(text);
        run["style"]["sizePx"] = json!(32);
        run["style"]["bold"] = json!(true);
        run["style"]["letterSpacingPx"] = json!(4.0 / 3.0);
        if !property.is_empty() {
            run["style"][property] = value;
        }
        run
    };
    let mut paragraph = m::paragraph("");
    paragraph["linePitchPx"] = json!(40);
    paragraph["runs"] = json!([
        style_run("Inherited bold text. ", "", Value::Null),
        style_run("bold-off", "bold", json!(false)),
        style_run(" ", "", Value::Null),
        style_run("italic", "italic", json!(true)),
        style_run(" ", "", Value::Null),
        style_run("strike", "strike", json!(true)),
        style_run(" ", "", Value::Null),
        style_run("underline", "underline", json!(true)),
        style_run(" ", "", Value::Null),
        style_run("super", "baselineShift", json!("super")),
        style_run(" ", "", Value::Null),
        style_run("sub", "baselineShift", json!("sub")),
        style_run(" ", "", Value::Null),
        style_run("inline-code", "highlight", m::color(255, 224, 128, 0.5)),
        style_run(" ", "", Value::Null),
        style_run("bold-again", "bold", json!(false)),
    ]);
    let mut large = style_run("large-super", "baselineShift", json!("super"));
    large["style"]["sizePx"] = json!(48);
    large["style"]["letterSpacingPx"] = json!(2);
    paragraph["runs"]
        .as_array_mut()
        .unwrap()
        .extend([style_run(" ", "", Value::Null), large]);
    let mut breaks = m::paragraph("");
    let mut last = m::run("last\u{0001}\u{007f}\t  end");
    last["breakBefore"] = json!(2);
    breaks["runs"] = json!([m::run("first"), last]);
    let first_page = json!({"key":"text","step":0,"rootStyle":m::root_style(),"pageNumber":null,
        "slots":[m::slot("body", vec![
            m::fragment("body:0",json!({"kind":"text","paragraphs":[paragraph]})),
            m::fragment("body:1",json!({"kind":"text","paragraphs":[breaks]}))]),
            m::slot("code",vec![])]});
    let mut first_code = m::paragraph("");
    let mut keyword = m::run("    let");
    keyword["style"]["color"] = m::color(190, 30, 70, 1.0);
    first_code["runs"] = json!([keyword, m::run("  x\t= 1;")]);
    let mut last_code = m::run("    x");
    last_code["breakBefore"] = json!(2);
    let mut done = m::run("done");
    done["breakBefore"] = json!(2);
    first_code["runs"]
        .as_array_mut()
        .unwrap()
        .extend([last_code, done]);
    let mut code = m::fragment("code:0", json!({"kind":"text","paragraphs":[first_code]}));
    code["rect"] = json!({"x":40,"y":160,"w":600,"h":220});
    code["box"] = json!({"fill":m::color(240,242,244,0.75),
        "border":{"color":m::color(51,85,119,0.5),"widthPx":4.0},"radiusPx":12.0,"ownership":"shape"});
    code["decorations"] = json!([{"radiusPx":0,"rect":{"x":44,"y":164,"w":20,"h":80},
        "fill":m::color(255,128,0,0.25),"border":null}]);
    let mut second = m::fragment("code:1", m::text("    second-code  \tend"));
    second["rect"] = json!({"x":40,"y":420,"w":600,"h":60});
    for fragment in [&mut code, &mut second] {
        for paragraph in fragment["content"]["paragraphs"].as_array_mut().unwrap() {
            for run in paragraph["runs"].as_array_mut().unwrap() {
                run["style"]["fontFamily"] = json!("Courier");
                run["style"]["sizePx"] = json!(24);
            }
        }
    }
    let second_page = json!({"key":"mixed","step":0,"rootStyle":m::root_style(),"pageNumber":null,
        "slots":[m::slot("body",vec![m::fragment("body:0",m::text("Before code."))]),m::slot("code",vec![code,second])]});
    text_package_from_measurement(
        source,
        &[("text", layout), ("mixed", layout)],
        vec![first_page, second_page],
    )
}

pub fn code_box_package() -> Result<ProbeOutput> {
    use crate::source_support as m;
    use peitho_core::pptx::{
        capture::CapturePlan,
        measure::validate_measurement,
        test_support::{self, CapturePlanTestExt},
    };
    let (source, measured) = m::code_box_pairs();
    let deck = m::render(&source);
    let plan = CapturePlan::new(validate_measurement(&deck, &measured)?, 1.0)?;
    let mut results = m::capture_results(&plan);
    for background in results.backgrounds.values_mut() {
        background.diagnostics.clear();
    }
    let captured = plan.complete(results)?;
    let (derived, _) = test_support::derive(&captured)?;
    Ok(peitho_core::keyx::test_support::text_probe(
        &m::image_bytes(&derived),
    )?)
}

fn text_package_from_measurement(
    source: &str,
    layouts: &[(&str, &str)],
    pages: Vec<Value>,
) -> Result<ProbeOutput> {
    text_package_with_font_pairs(source, layouts, pages, None)
}

fn text_package_with_font_pairs(
    source: &str,
    layouts: &[(&str, &str)],
    pages: Vec<Value>,
    font_case: Option<&str>,
) -> Result<ProbeOutput> {
    Ok(text_package_with_derivation(source, layouts, pages, font_case)?.0)
}

fn text_package_with_derivation(
    source: &str,
    layouts: &[(&str, &str)],
    pages: Vec<Value>,
    font_case: Option<&str>,
) -> Result<(ProbeOutput, peitho_core::pptx::layout::DerivedLayouts)> {
    text_package_with_derivation_assets(source, layouts, pages, font_case, &[])
}

fn text_package_with_derivation_assets(
    source: &str,
    layouts: &[(&str, &str)],
    pages: Vec<Value>,
    font_case: Option<&str>,
    assets: &[(&str, &[u8])],
) -> Result<(ProbeOutput, peitho_core::pptx::layout::DerivedLayouts)> {
    use crate::source_support as m;
    use peitho_core::pptx::{
        capture::CapturePlan,
        design::Typeface,
        measure::validate_measurement,
        test_support::{self, CapturePlanTestExt},
    };
    let deck = m::render_with_image_bytes(source, "", layouts, assets);
    let measured = m::measurement(pages);
    let plan = CapturePlan::new(validate_measurement(&deck, &measured)?, 1.0)?;
    // Many-page number probes reuse identical checked white pixels. Encode and
    // decode them once, retaining exactly the same bytes as the small fixtures.
    let mut white = None;
    let mut results = m::capture_results_with(
        &plan,
        |raster| m::raster_png(&raster.id, m::raster_clip(), m::capture_png(620, 120, true)),
        |_| peitho_core::pptx::capture::BackgroundPng {
            clip: peitho_core::pptx::capture::PptxCaptureClip {
                x: 0.0,
                y: 0.0,
                width: 1280.0,
                height: 720.0,
            },
            png: white
                .get_or_insert_with(|| m::capture_png_color(1280, 720, false, [255, 255, 255, 255]))
                .clone(),
            diagnostics: Vec::new(),
        },
    );
    for (id, report) in &mut results.fonts {
        for font in &mut report.fonts {
            font.font.family = Typeface::new(
                if font_case == Some("script-pair")
                    && matches!(id.css_family.as_str(), "Script Asian" | "Script Both")
                    && id.script == peitho_core::pptx::capture::FontScript::EastAsian
                {
                    "Hiragino Sans"
                } else if font_case == Some("script-pair")
                    && matches!(id.css_family.as_str(), "Script Latin" | "Script Both")
                    && id.script == peitho_core::pptx::capture::FontScript::Latin
                {
                    "Courier"
                } else if font_case == Some("script-pair")
                    && id.css_family != "Script Equal"
                    && id.script == peitho_core::pptx::capture::FontScript::EastAsian
                {
                    "Hiragino Mincho ProN"
                } else if (font_case == Some("font-pair")
                    || (font_case == Some("font-override") && id.css_family == "Cell Run"))
                    && id.script == peitho_core::pptx::capture::FontScript::EastAsian
                {
                    "Hiragino Sans"
                } else if id.css_family == "Courier" {
                    "Courier"
                } else {
                    "Helvetica"
                },
            )?;
            font.font.custom = false;
        }
    }
    let captured = plan.complete(results)?;
    let (derived, _) = test_support::derive(&captured)?;
    let images = test_support::load_images(&derived, |src| {
        assets
            .iter()
            .find(|(name, _)| src.as_str().ends_with(name))
            .map_or_else(|| m::read_image_bytes(src), |(_, bytes)| Ok(bytes.to_vec()))
    })?;
    Ok((text_package_from(&images)?, derived))
}

pub fn root_preset_reuse_package() -> Result<ProbeOutput> {
    use crate::source_support as m;
    let source = "<!-- {\"key\":\"root-a\"} -->\n```\none\n```\n\n```\ntwo\n```\n\n---\n\n<!-- {\"key\":\"root-b\"} -->\n```\nthree\n```\n\n```\nfour\n```\n";
    let layout = r#"<section><slot name="code" accepts="code" arity="1..*"></slot></section>"#;
    let pages = [("root-a",["one","two"]),("root-b",["three","four"])].into_iter().map(|(key,lines)| {
        json!({"key":key,"step":0,"rootStyle":m::root_style(),"pageNumber":null,"slots":[m::slot("code",
            lines.into_iter().enumerate().map(|(i,text)|m::fragment(&format!("code:{i}"),m::text(text))).collect())]})
    }).collect();
    text_package_from_measurement(source, &[("root-reuse", layout)], pages)
}

pub fn unsupported_text_package(kind: &str) -> Result<ProbeOutput> {
    use crate::source_support as m;
    use peitho_core::pptx::{
        capture::CapturePlan, design::Typeface, measure::validate_measurement,
        test_support::CapturePlanTestExt, ImageBytes,
    };
    let source = match kind {
        "list" | "bullet-color" => "# Test\n\n- Text.\n",
        "break-highlight" | "break-underline" | "break-strike" => "# Test\n\nfirst  \nsecond\n",
        "code" => "# Test\n\n```rust\nlet x = 1;\n```\n",
        "empty-code" => "# Test\n\nBefore.\n\n```\n```\n",
        "empty-box" | "empty-decoration" => "# Test\n\nBefore.\n\n```\n```\n",
        "picture-decoration" | "picture-box" => "# Test\n\n![Picture](native.png)\n",
        _ => "# Test\n\nText.\n",
    };
    let mut paragraph = if matches!(kind, "list" | "bullet-color") {
        m::item("Text.", 0, false, None)
    } else {
        m::paragraph("Text.")
    };
    let run = &mut paragraph["runs"][0];
    match kind {
        "underline" => run["style"]["underline"] = json!(true),
        "strike" => run["style"]["strike"] = json!(true),
        "baseline" => run["style"]["baselineShift"] = json!("super"),
        "bold" => run["style"]["bold"] = json!(true),
        "highlight" => run["style"]["highlight"] = m::color(255, 255, 0, 0.5),
        "code" => run["text"] = json!("let x = 1;"),
        "run-newline" => run["text"] = json!("Text.\nnext"),
        "run-carriage-return" => run["text"] = json!("Text.\rnext"),
        "run-vertical-tab" => run["text"] = json!("Text.\u{000B}next"),
        "run-form-feed" => run["text"] = json!("Text.\u{000C}next"),
        "run-next-line" => run["text"] = json!("Text.\u{0085}next"),
        "run-paragraph-separator" => run["text"] = json!("Text.\u{2029}next"),
        "run-line-separator" => {
            run["text"] = json!("Text.\u{2028}next");
            run["style"]["highlight"] = m::color(255, 224, 128, 0.5);
        }
        "run-line-separator-plain" => run["text"] = json!("Text.\u{2028}next"),
        "bullet-color" => paragraph["list"]["marker"]["color"] = m::color(200, 20, 30, 1.0),
        "list" | "box" | "box-border" | "decoration" | "empty-code" | "picture-decoration"
        | "picture-box" | "unpainted-radius" | "background-paint" | "box-thin" | "box-wide"
        | "decoration-thin" | "empty-box" | "empty-decoration" | "break-highlight"
        | "break-underline" | "break-strike" => {}
        _ => panic!("unknown unsupported-text fixture {kind}"),
    }
    if kind == "bold" {
        paragraph["runs"]
            .as_array_mut()
            .unwrap()
            .insert(0, m::run("plain "));
    }
    if matches!(kind, "break-highlight" | "break-underline" | "break-strike") {
        let mut second = m::run("second");
        second["breakBefore"] = json!(1);
        match kind {
            "break-highlight" => second["style"]["highlight"] = m::color(255, 224, 128, 0.5),
            "break-underline" => second["style"]["underline"] = json!(true),
            "break-strike" => second["style"]["strike"] = json!(true),
            _ => unreachable!("styled hard-break fixture"),
        }
        paragraph["runs"] = json!([m::run("first"), second]);
    }
    let mut fragment = m::fragment(
        if kind == "code" { "code:0" } else { "body:0" },
        json!({"kind":"text","paragraphs":[paragraph]}),
    );
    if kind == "box" {
        fragment["box"]["fill"] = m::color(240, 240, 240, 1.0);
    }
    if kind == "box-border" {
        fragment["box"]["border"] = json!({"color":m::color(0,0,0,1.0),"widthPx":1.0});
    }
    if matches!(kind, "box-thin" | "box-wide") {
        fragment["box"]["border"] =
            json!({"color":m::color(0,0,0,1.0),"widthPx":if kind=="box-thin" {0.2} else {134.0}});
        if kind == "box-wide" {
            fragment["rect"]["h"] = json!(300);
        }
    }
    if kind == "unpainted-radius" {
        fragment["box"]["radiusPx"] = json!(4.0);
    }
    if kind == "background-paint" {
        fragment["box"] = json!({"fill":m::color(240,240,240,1.0),
            "border":{"color":m::color(0,0,0,1.0),"widthPx":1.0},
            "radiusPx":4.0,"ownership":"background"});
    }
    if kind == "decoration" {
        fragment["decorations"] =
            json!([{"radiusPx":0,"rect":m::rect(),"fill":m::color(51,85,119,1.0),"border":null}]);
    }
    if kind == "decoration-thin" {
        fragment["decorations"] = json!([{"radiusPx":0,"rect":m::rect(),"fill":null,
            "border":{"color":m::color(0,0,0,1.0),"widthPx":0.2}}]);
    }
    if kind == "empty-box" {
        fragment["box"]["fill"] = m::color(0, 0, 0, 1.0);
    }
    if kind == "empty-decoration" {
        fragment["decorations"] =
            json!([{"radiusPx":0,"rect":m::rect(),"fill":m::color(51,85,119,1.0),"border":null}]);
    }
    let mut page = if kind == "code" {
        m::page("test", 0, vec![], vec![fragment])
    } else if matches!(kind, "empty-code" | "empty-box" | "empty-decoration") {
        fragment["id"] = json!("code:0");
        fragment["rect"] = Value::Null;
        fragment["content"] = json!({"kind":"text","paragraphs":[],"textEndPx":0});
        m::page(
            "test",
            0,
            vec![m::fragment("body:0", m::text("Before."))],
            vec![fragment],
        )
    } else if matches!(kind, "picture-decoration" | "picture-box") {
        m::page("test", 0, vec![], vec![])
    } else {
        m::page("test", 0, vec![fragment], vec![])
    };
    if matches!(kind, "picture-decoration" | "picture-box") {
        let mut picture = m::fragment(
            "image:0",
            json!({"kind":"picture", "src":m::image_src("native.png"),
            "crop":null,"cornerRadius":{"px":0},"opacity":1.0}),
        );
        if kind == "picture-decoration" {
            picture["decorations"] = json!([{"radiusPx":0,"rect":m::rect(),"fill":m::color(51,85,119,1.0),"border":null}]);
        } else {
            picture["box"]["fill"] = m::color(240, 240, 240, 1.0);
        }
        page["slots"][3] = m::slot("image", vec![picture]);
    }
    let deck = m::render(source);
    let measured = m::measurement(vec![page]);
    let plan = CapturePlan::new(validate_measurement(&deck, &measured)?, 1.0)?;
    let mut results = m::capture_results(&plan);
    for report in results.fonts.values_mut() {
        for font in &mut report.fonts {
            font.font.family = Typeface::new("Helvetica")?;
            font.font.custom = false;
        }
    }
    for background in results.backgrounds.values_mut() {
        background.diagnostics.clear();
    }
    let captured = plan.complete(results)?;
    let images = ImageBytes::load(&captured, m::read_image_bytes)?;
    text_package_from(&images)
}

pub fn later_text_content_package(kind: &str) -> Result<ProbeOutput> {
    use crate::source_support as m;
    let layout = r#"<section><slot name="title" accepts="inline" arity="1"></slot><slot name="body" accepts="blocks" arity="0..*"></slot><slot name="code" accepts="code" arity="0..*"></slot><slot name="image" accepts="image" arity="0..*"></slot></section>"#;
    match kind {
        "notes" => text_package_from_measurement(
            "# Test\n\nText.\n\n<!-- Speaker note. -->\n",
            &[("later", layout)],
            vec![m::page(
                "test",
                0,
                vec![m::fragment("body:0", m::text("Text."))],
                vec![],
            )],
        ),
        "numbers" => {
            let mut page = m::page(
                "test",
                0,
                vec![m::fragment("body:0", m::text("Text."))],
                vec![],
            );
            page["pageNumber"] = json!({"rect":m::rect(),"text":{"prefix":"","number":"1","suffix":" / 1"},"style":m::style(),"align":"right","softWrapped":false,"linePitchPx":30.31});
            text_package_from_measurement(
                "---\npage_numbers: current_of_total\n---\n# Test\n\nText.\n",
                &[("later", layout)],
                vec![page],
            )
        }
        "table" => {
            let table = serde_json::to_value(&m::mixed().pages[0].slots[1].fragments[1])?;
            let page = m::page(
                "test",
                0,
                vec![
                    m::fragment("body:0", m::text("Before.")),
                    table,
                    m::fragment("body:2", m::text("After.")),
                ],
                vec![],
            );
            text_package_from_measurement("# Test\n\nBefore.\n\n| Head | Other |\n| ---- | ----- |\n| Cell |       |\n\nAfter.\n",&[("later",layout)],vec![page])
        }
        "raster" => {
            let page = m::page(
                "test",
                0,
                vec![m::fragment("body:0", json!({"kind":"raster"}))],
                vec![],
            );
            text_package_from_measurement(
                "# Test\n\n```math\nx^2\n```\n",
                &[("later", layout)],
                vec![page],
            )
        }
        _ => panic!("unknown later text content {kind}"),
    }
}

pub fn text_geometry_package() -> Result<ProbeOutput> {
    use crate::source_support as m;
    use peitho_core::pptx::{
        capture::CapturePlan, design::Typeface, measure::validate_measurement,
        test_support::CapturePlanTestExt, ImageBytes,
    };

    let layout = r#"<section>
<slot name="title" accepts="inline" arity="1"></slot>
<slot name="body" accepts="blocks" arity="1..*"></slot>
<slot name="tagged" accepts="blocks" arity="1..*"></slot>
</section>"#;
    let mut source = String::new();
    let mut pages = Vec::new();
    for (index, key) in ["base-a", "base-b", "base-c", "keyed"]
        .into_iter()
        .enumerate()
    {
        if index > 0 {
            source.push_str("\n---\n\n");
        }
        source.push_str(&format!("<!-- {{\"key\":\"{key}\"}} -->\n# Title Latin\n\n::: {{slot=body}}\n\n短い本文。\n\n日本語の折り返しを測定する長い段落です。同じ書式をレイアウトから継承します。\n\n:::\n\n::: {{slot=tagged}}\n\nTagged paragraph with a measured  \nfirst line displacement.\n\nPlain paragraph.\n\nDeeper plain paragraph.\n\n:::\n"));
        let styled = |mut paragraph: Value, family: &str, size: f64| {
            paragraph["linePitchPx"] = json!(40);
            for run in paragraph["runs"].as_array_mut().unwrap() {
                run["style"]["fontFamily"] = json!(family);
                run["style"]["sizePx"] = json!(size);
                run["style"]["bold"] = json!(true);
                run["style"]["italic"] = json!(true);
            }
            paragraph
        };
        let mut title = styled(m::paragraph("Title Latin"), "Helvetica", 56.0);
        title["align"] = json!("center");
        title["marginLeftPx"] = json!(24);
        title["marginRightPx"] = json!(24);
        title["displacement"] = json!({"kind":"alignmentShift","px":16,"lineWidthPx":100});
        title["spaceBeforePx"] = json!(8);
        title["linePitchPx"] = json!(64);
        title["runs"][0]["style"]["letterSpacingPx"] = json!(4.0 / 3.0);
        title["runs"][0]["style"]["color"] = m::color(17, 34, 51, 0.5);
        let mut first = styled(m::paragraph("短い本文。"), "Hiragino Sans", 32.0);
        first["align"] = json!("right");
        first["spaceBeforePx"] = json!(12);
        first["displacement"] = json!({"kind":"alignmentShift","px":-16,"lineWidthPx":100});
        let mut wrapped = styled(
            m::paragraph(
                "日本語の折り返しを測定する長い段落です。同じ書式をレイアウトから継承します。",
            ),
            "Hiragino Sans",
            32.0,
        );
        wrapped["align"] = json!("right");
        wrapped["spaceBeforePx"] = json!(12);
        wrapped["softWrapped"] = json!(true);
        let mut tagged = styled(
            m::paragraph("Tagged paragraph with a measured\nfirst line displacement."),
            "Helvetica",
            32.0,
        );
        tagged["marginLeftPx"] = json!(24);
        tagged["displacement"] = json!({"kind":"firstLineIndent","px":40});
        for run in tagged["runs"].as_array_mut().unwrap() {
            run["style"]["letterSpacingPx"] = json!(4.0 / 3.0);
        }
        let mut plain_one = styled(m::paragraph("Plain paragraph."), "Helvetica", 32.0);
        let mut plain_two = styled(m::paragraph("Deeper plain paragraph."), "Helvetica", 32.0);
        for paragraph in [&mut plain_one, &mut plain_two] {
            paragraph["marginLeftPx"] = json!(24);
            paragraph["displacement"] = json!({"kind":"firstLineIndent","px":40});
            paragraph["runs"][0]["style"]["letterSpacingPx"] = json!(4.0 / 3.0);
        }
        if index == 3 {
            title["linePitchPx"] = json!(32);
            title["runs"][0]["style"]["sizePx"] = json!(40);
            title["runs"][0]["style"]["bold"] = json!(false);
            title["runs"][0]["style"]["italic"] = json!(false);
            title["runs"][0]["style"]["letterSpacingPx"] = json!(0);
            title["runs"][0]["style"]["fontFamily"] = json!("Hiragino Sans");
            title["runs"][0]["style"]["color"] = m::color(255, 128, 0, 0.25);
            wrapped["spaceBeforePx"] = json!(0);
            wrapped["runs"][0]["style"]["bold"] = json!(false);
            tagged.as_object_mut().unwrap().remove("displacement");
            tagged["marginLeftPx"] = json!(0);
            tagged["runs"][0]["style"]["sizePx"] = json!(40);
        }
        let slot = |name: &str, y: f64, groups: Vec<Vec<Value>>| {
            let mut next_y = y + 16.0;
            let fragments = groups
                .into_iter()
                .enumerate()
                .map(|(index, paragraphs)| {
                    let end: f64 = paragraphs
                        .iter()
                        .map(|p| {
                            p["spaceBeforePx"].as_f64().unwrap()
                                + p["linePitchPx"].as_f64().unwrap()
                                    * (if p["softWrapped"] == true { 2.0 } else { 1.0 }
                                        + p["runs"]
                                            .as_array()
                                            .unwrap()
                                            .iter()
                                            .map(|run| run["breakBefore"].as_u64().unwrap())
                                            .sum::<u64>()
                                            as f64)
                        })
                        .sum();
                    let mut f = m::fragment(
                        &format!("{name}:{index}"),
                        json!({"kind":"text","paragraphs":paragraphs,"textEndPx":end}),
                    );
                    f["rect"] = json!({"x":40,"y":next_y,"w":1120,"h":end});
                    next_y += end;
                    f
                })
                .collect();
            let mut slot = m::slot(name, fragments);
            slot["frame"] = json!({"x":40,"y":y,"w":1120,"h":200});
            slot
        };
        pages.push(json!({"key":key,"step":0,"rootStyle":m::root_style(),"pageNumber":null,
            "slots":[slot("title",40.0,vec![vec![title]]),slot("body",180.0,vec![vec![first],vec![wrapped]]),slot("tagged",400.0,vec![vec![tagged],vec![plain_one],vec![plain_two]])]}));
    }
    let deck = m::render_with_layout_sources(&source, "", &[("text-geometry", layout)]);
    let measured = m::measurement(pages);
    let plan = CapturePlan::new(validate_measurement(&deck, &measured)?, 1.0)?;
    let mut results = m::capture_results(&plan);
    for (id, report) in &mut results.fonts {
        for font in &mut report.fonts {
            font.font.family = Typeface::new(if id.css_family == "Hiragino Sans" {
                "Hiragino Sans"
            } else {
                "Helvetica"
            })?;
            font.font.custom = false;
        }
    }
    for background in results.backgrounds.values_mut() {
        background.png = m::capture_png_color(1280, 720, false, [255, 255, 255, 255]);
        background.diagnostics.clear();
    }
    let captured = plan.complete(results)?;
    let images = ImageBytes::load(&captured, m::read_image_bytes)?;
    layout_binding_package_from(&images)
}

pub fn text_probe_package() -> Result<Vec<u8>> {
    static BYTES: std::sync::OnceLock<std::result::Result<Vec<u8>, String>> =
        std::sync::OnceLock::new();
    BYTES
        .get_or_init(|| {
            before_rounded_decoration_probe_package()
                .and_then(|bytes| append_rounded_decoration_probe(&bytes))
                .map_err(|e| e.to_string())
        })
        .clone()
        .map_err(Into::into)
}

fn append_rounded_decoration_probe(bytes: &[u8]) -> Result<Vec<u8>> {
    use crate::source_support as m;
    use peitho_core::keyx::test_support::edit_probe_json;

    let name = "rounded-code-decoration";
    let source = "<!-- {\"key\":\"rounded-code-decoration\"} -->\n```rust title=example.rs\nlet answer = 42;\nprintln!(\"{answer}\");\n```\n";
    let layout = r#"<section><slot name="code" accepts="code" arity="1"></slot></section>"#;
    let mut title = m::paragraph("example.rs");
    title["spaceBeforePx"] = json!(16);
    title["linePitchPx"] = json!(24);
    let mut body = m::paragraph("let answer = 42;\nprintln!(\"{answer}\");");
    body["spaceBeforePx"] = json!(32);
    body["linePitchPx"] = json!(32);
    let mut code = m::fragment("code:0", json!({"kind":"text","paragraphs":[title,body]}));
    for paragraph in code["content"]["paragraphs"].as_array_mut().unwrap() {
        for run in paragraph["runs"].as_array_mut().unwrap() {
            run["style"]["fontFamily"] = json!("Courier");
            run["style"]["sizePx"] = json!(20);
        }
    }
    code["rect"] = json!({"x":64,"y":104,"w":432,"h":192});
    code["box"] = json!({"fill":m::color(255,255,255,1.0),
        "border":{"color":m::color(51,85,119,1.0),"widthPx":1.0},
        "radiusPx":0.0,"ownership":"shape"});
    code["decorations"] = json!([{"rect":{"x":80,"y":160,"w":400,"h":120},
        "fill":m::color(238,242,247,1.0),
        "border":{"color":m::color(51,85,119,1.0),"widthPx":2.0},"radiusPx":16.0}]);
    let mut slot = m::slot("code", vec![code]);
    slot["frame"] = json!({"x":96,"y":120,"w":368,"h":144});
    let page = json!({"key":name,"step":0,"rootStyle":m::root_style(),"pageNumber":null,
        "slots":[slot]});
    let production = KeyxPackage::read(
        &text_package_from_measurement(source, &[(name, layout)], vec![page])?.bytes,
    )?;
    edit_probe_json(bytes, |main, presets| {
        let mut slide = production.main["slides"][0].clone();
        let mut layout = production.layout_named(name)?.clone();
        let identifier = format!("text-probe-{name}");
        for value in [&mut slide, &mut layout] {
            import_presets(value, &production, presets, "text-probe-rounded-code-")?;
        }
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
        Ok(())
    })
}

pub fn before_rounded_decoration_probe_package() -> Result<Vec<u8>> {
    static BYTES: std::sync::OnceLock<std::result::Result<Vec<u8>, String>> =
        std::sync::OnceLock::new();
    BYTES
        .get_or_init(|| {
            before_script_review_probes_package()
                .and_then(|bytes| scripts::append_script_review_probes(&bytes))
                .map_err(|e| e.to_string())
        })
        .clone()
        .map_err(Into::into)
}

pub fn before_script_review_probes_package() -> Result<Vec<u8>> {
    static BYTES: std::sync::OnceLock<std::result::Result<Vec<u8>, String>> =
        std::sync::OnceLock::new();
    BYTES
        .get_or_init(|| {
            before_script_probes_package()
                .and_then(|bytes| scripts::append_script_probes(&bytes))
                .map_err(|e| e.to_string())
        })
        .clone()
        .map_err(Into::into)
}

pub fn before_script_probes_package() -> Result<Vec<u8>> {
    static BYTES: std::sync::OnceLock<std::result::Result<Vec<u8>, String>> =
        std::sync::OnceLock::new();
    BYTES
        .get_or_init(|| {
            task13_number_baseline_package()
                .and_then(|bytes| numbers::append_number_override_probes(&bytes))
                .and_then(|bytes| numbers::append_number_alignment_probes(&bytes))
                .map_err(|e| e.to_string())
        })
        .clone()
        .map_err(Into::into)
}

pub fn task13_number_baseline_package() -> Result<Vec<u8>> {
    numbers::append_number_probes(&task12_text_probe_package()?)
}

pub fn task12_text_probe_package() -> Result<Vec<u8>> {
    static BYTES: std::sync::OnceLock<std::result::Result<Vec<u8>, String>> =
        std::sync::OnceLock::new();
    BYTES
        .get_or_init(|| {
            default_note_style_probe_package()
                .and_then(|bytes| notes::append_note_separator_probes(&bytes))
                .map_err(|e| e.to_string())
        })
        .clone()
        .map_err(Into::into)
}

pub fn default_note_style_probe_package() -> Result<Vec<u8>> {
    notes::append_default_note_style_probes(&task12_complete_text_probe_package()?)
}

pub fn task12_complete_text_probe_package() -> Result<Vec<u8>> {
    static BYTES: std::sync::OnceLock<std::result::Result<Vec<u8>, String>> =
        std::sync::OnceLock::new();
    BYTES
        .get_or_init(|| {
            task11_complete_text_probe_package()
                .and_then(|bytes| notes::append_note_probes(&bytes))
                .map_err(|e| e.to_string())
        })
        .clone()
        .map_err(Into::into)
}

pub fn task11_complete_text_probe_package() -> Result<Vec<u8>> {
    static BYTES: std::sync::OnceLock<std::result::Result<Vec<u8>, String>> =
        std::sync::OnceLock::new();
    BYTES
        .get_or_init(|| {
            task10_complete_text_probe_package()
                .and_then(|bytes| backgrounds::append_background_probes(&bytes))
                .map_err(|e| e.to_string())
        })
        .clone()
        .map_err(Into::into)
}

/// Keep the repeatability assertion independent of the shared per-test cache.
pub fn text_probe_package_uncached() -> Result<Vec<u8>> {
    append_rounded_decoration_probe(&scripts::append_script_review_probes(
        &scripts::append_script_probes(&numbers::append_number_alignment_probes(
            &numbers::append_number_override_probes(&numbers::append_number_probes(
                &notes::append_note_separator_probes(&notes::append_default_note_style_probes(
                    &notes::append_note_probes(&backgrounds::append_background_probes(
                        &task10_complete_text_probe_package_uncached()?,
                    )?)?,
                )?)?,
            )?)?,
        )?)?,
    )?)
}

pub fn task10_complete_text_probe_package() -> Result<Vec<u8>> {
    static BYTES: std::sync::OnceLock<std::result::Result<Vec<u8>, String>> =
        std::sync::OnceLock::new();
    BYTES
        .get_or_init(|| task10_complete_text_probe_package_uncached().map_err(|e| e.to_string()))
        .clone()
        .map_err(Into::into)
}

fn task10_complete_text_probe_package_uncached() -> Result<Vec<u8>> {
    pictures::append_picture_probes(&task9_complete_text_probe_package()?)
}

pub fn task9_complete_text_probe_package() -> Result<Vec<u8>> {
    append_table_probes(&task8_text_probe_package()?, TableProbeBatch::Sixth)
}

pub fn table_rich_and_resize_probe_package() -> Result<Vec<u8>> {
    append_table_probes(&task8_text_probe_package()?, TableProbeBatch::Fifth)
}

pub fn table_import_probe_package() -> Result<Vec<u8>> {
    append_table_probes(&task8_text_probe_package()?, TableProbeBatch::Fourth)
}

pub fn table_content_probe_package() -> Result<Vec<u8>> {
    append_table_probes(&task8_text_probe_package()?, TableProbeBatch::Third)
}

pub fn table_padding_probe_package() -> Result<Vec<u8>> {
    append_table_probes(&task8_text_probe_package()?, TableProbeBatch::Second)
}

pub fn task9_text_probe_package() -> Result<Vec<u8>> {
    append_table_probes(&task8_text_probe_package()?, TableProbeBatch::First)
}

pub fn task8_text_probe_package() -> Result<Vec<u8>> {
    append_link_probes(&task7_text_probe_package()?)
}

pub fn task7_text_probe_package() -> Result<Vec<u8>> {
    text_probe_package_with_lists(true)
}

pub fn task6_text_probe_package() -> Result<Vec<u8>> {
    text_probe_package_with_lists(false)
}

/// Copy the seven completed production text boxes, rebasing only registered
/// preset identities. The first 83 slides, layouts and presets stay untouched.
fn import_presets(
    value: &mut Value,
    source: &KeyxPackage,
    presets: &mut Value,
    prefix: &str,
) -> Result<()> {
    match value {
        Value::Object(object) => {
            for (key, child) in object {
                if matches!(key.as_str(), "preset_identifier" | "parent_identifier") {
                    let id = child
                        .as_str()
                        .ok_or("missing production preset identifier")?;
                    let imported_id = format!("{prefix}{id}");
                    if !presets
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|p| p["identifier"] == imported_id)
                    {
                        let mut preset = source.preset(id)?.clone();
                        preset["identifier"] = json!(imported_id);
                        import_presets(&mut preset, source, presets, prefix)?;
                        presets.as_array_mut().unwrap().push(preset);
                    }
                    *child = json!(imported_id);
                } else {
                    import_presets(child, source, presets, prefix)?;
                }
            }
        }
        Value::Array(items) => {
            for child in items {
                import_presets(child, source, presets, prefix)?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn append_link_probes(bytes: &[u8]) -> Result<Vec<u8>> {
    let production = KeyxPackage::read(&links_package()?.bytes)?;
    let mut archive = ZipArchive::new(Cursor::new(bytes))?;
    let mut main: Value = serde_json::from_reader(archive.by_name("main.json")?)?;
    let mut presets: Value = serde_json::from_reader(archive.by_name("presets.json")?)?;
    for (index, (name, _)) in LINK_PROBES.into_iter().enumerate() {
        let number = 84 + index;
        let production_layout = &production.layout_named(name)?["identifier"];
        let slide = production.main["slides"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| &s["layout"] == production_layout)
            .ok_or("missing production link probe")?;
        let mut textbox = slide["contents"][0]["object"]["textbox"].clone();
        import_presets(&mut textbox, &production, &mut presets, "text-probe-links-")?;
        let layout = format!("text-probe-layout-{number}");
        main["theme"]["slide_layouts"]
            .as_array_mut()
            .unwrap()
            .push(json!({"identifier":layout,"name":name,"contents":[]}));
        main["slides"].as_array_mut().unwrap().push(json!({
            "identifier":format!("text-probe-slide-{number}"),"layout":layout,
            "contents":[{"source_kind":"user","object":{"textbox":textbox}}],
        }));
    }
    let mut output = ZipWriter::new(Cursor::new(Vec::new()));
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index)?;
        let options = SimpleFileOptions::default()
            .compression_method(entry.compression())
            .last_modified_time(entry.last_modified().unwrap_or_default())
            .unix_permissions(entry.unix_mode().unwrap_or(0o644));
        output.start_file(entry.name(), options)?;
        match entry.name() {
            "main.json" => serde_json::to_writer(&mut output, &main)?,
            "presets.json" => serde_json::to_writer(&mut output, &presets)?,
            _ => {
                std::io::copy(&mut entry, &mut output)?;
            }
        }
    }
    Ok(output.finish()?.into_inner())
}

enum TableProbeBatch {
    First,
    Second,
    Third,
    Fourth,
    Fifth,
    Sixth,
}

/// Append Measurement 2 without rewriting any existing slide/layout/preset value.
fn append_table_probes(bytes: &[u8], batch: TableProbeBatch) -> Result<Vec<u8>> {
    let production = KeyxPackage::read(&peitho_core::keyx::test_support::table_property_probe()?)?;
    let mut archive = ZipArchive::new(Cursor::new(bytes))?;
    let mut main: Value = serde_json::from_reader(archive.by_name("main.json")?)?;
    let mut presets: Value = serde_json::from_reader(archive.by_name("presets.json")?)?;
    for (index, source_slide) in production.main["slides"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
    {
        let number = 91 + index;
        let mut source_layout = production.main["theme"]["slide_layouts"][index].clone();
        let layout = format!("text-probe-layout-{number}");
        source_layout["identifier"] = json!(layout);
        let mut slide = source_slide.clone();
        import_presets(&mut slide, &production, &mut presets, "text-probe-tables-")?;
        slide["identifier"] = json!(format!("text-probe-slide-{number}"));
        slide["layout"] = json!(layout);
        main["theme"]["slide_layouts"]
            .as_array_mut()
            .unwrap()
            .push(source_layout);
        main["slides"].as_array_mut().unwrap().push(slide);
    }
    if !matches!(batch, TableProbeBatch::First) {
        append_table_padding_probes(&mut main, &mut presets)?;
    }
    if matches!(
        batch,
        TableProbeBatch::Third
            | TableProbeBatch::Fourth
            | TableProbeBatch::Fifth
            | TableProbeBatch::Sixth
    ) {
        append_table_content_probes(&mut main, &mut presets)?;
    }
    if matches!(
        batch,
        TableProbeBatch::Fourth | TableProbeBatch::Fifth | TableProbeBatch::Sixth
    ) {
        append_table_import_probes(&mut main, &mut presets)?;
    }
    if matches!(batch, TableProbeBatch::Fifth | TableProbeBatch::Sixth) {
        append_table_rich_and_resize_probes(&mut main, &mut presets)?;
    }
    if matches!(batch, TableProbeBatch::Sixth) {
        append_table_right_indent_probe(&mut main);
    }
    let mut output = ZipWriter::new(Cursor::new(Vec::new()));
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index)?;
        let options = SimpleFileOptions::default()
            .compression_method(entry.compression())
            .last_modified_time(entry.last_modified().unwrap_or_default())
            .unix_permissions(entry.unix_mode().unwrap_or(0o644));
        output.start_file(entry.name(), options)?;
        match entry.name() {
            "main.json" => serde_json::to_writer(&mut output, &main)?,
            "presets.json" => serde_json::to_writer(&mut output, &presets)?,
            _ => {
                std::io::copy(&mut entry, &mut output)?;
            }
        }
    }
    Ok(output.finish()?.into_inner())
}

/// Clone t1's written defaults; only the requested measurement fields differ.
fn append_table_padding_probes(main: &mut Value, presets: &mut Value) -> Result<()> {
    let baseline = main["slides"][90].clone();
    let base_id = baseline["contents"][1]["object"]["table"]["content"][0]["cells"][0]
        ["text_properties"]["preset_identifier"]
        .as_str()
        .ok_or("t1 paragraph preset missing")?;
    let paragraph = presets
        .as_array()
        .unwrap()
        .iter()
        .find(|preset| preset["identifier"] == base_id)
        .ok_or("t1 paragraph preset not registered")?
        .clone();
    for alignment in ["right", "center"] {
        let mut preset = paragraph.clone();
        preset["identifier"] = json!(format!("text-probe-tables-{alignment}"));
        preset["properties"]["alignment"] = json!(alignment);
        presets.as_array_mut().unwrap().push(preset);
    }
    let label_id = baseline["contents"][0]["object"]["textbox"]["preset_identifier"]
        .as_str()
        .ok_or("t1 label preset missing")?;
    let mut reference_box = presets
        .as_array()
        .unwrap()
        .iter()
        .find(|preset| preset["identifier"] == label_id)
        .ok_or("t1 label preset not registered")?
        .clone();
    reference_box["identifier"] = json!("text-probe-tables-reference-box");
    reference_box["properties"]["paragraph_properties"]["preset_identifier"] = json!(base_id);
    presets.as_array_mut().unwrap().push(reference_box);

    for (index, name) in [
        "t13-left-padding",
        "t14-right-padding",
        "t15-top-padding",
        "t16-center-padding",
        "t17-textbox-reference",
        "t18-null-absent-fill",
        "t19-fill-alpha",
        "t20-paragraph-indents",
    ]
    .into_iter()
    .enumerate()
    {
        let number = 104 + index;
        let layout_id = format!("text-probe-layout-{number}");
        let mut layout = main["theme"]["slide_layouts"][90].clone();
        layout["identifier"] = json!(layout_id);
        layout["name"] = json!(name);
        let mut slide = baseline.clone();
        slide["identifier"] = json!(format!("text-probe-slide-{number}"));
        slide["layout"] = json!(layout_id);
        slide["contents"][0]["object"]["textbox"]["text"]["paragraphs"][0]["contents"][0]["run"]
            ["string"] = json!(name);
        if index == 4 {
            slide["contents"].as_array_mut().unwrap().truncate(1);
            for (x, y, width, text) in [(54.0, 100.0, 120.0, "r1c1"), (174.0, 140.0, 200.0, "r2c2")]
            {
                let mut object = baseline["contents"][0].clone();
                let textbox = &mut object["object"]["textbox"];
                textbox["geometry"]["position"] = json!({"x":x,"y":y});
                textbox["geometry"]["size"] = json!({"width":width,"height":40.0});
                textbox["preset_identifier"] = json!("text-probe-tables-reference-box");
                textbox["text"]["paragraphs"][0]["contents"][0]["run"]["string"] = json!(text);
                slide["contents"].as_array_mut().unwrap().push(object);
            }
        } else {
            let table = &mut slide["contents"][1]["object"]["table"];
            for r in 0..3 {
                for c in 0..3 {
                    let cell = &mut table["content"][r]["cells"][c];
                    if index < 3 {
                        let edge = ["left", "right", "top"][index];
                        cell["cell_properties"]["padding"][edge] =
                            json!([[0.0, 1.0, 2.0], [3.0, 4.0, 6.0], [10.0, 0.5, 0.25]][r][c]);
                    }
                    if index == 1 || index == 3 {
                        let alignment = if index == 1 { "right" } else { "center" };
                        cell["text_properties"]["preset_identifier"] =
                            json!(format!("text-probe-tables-{alignment}"));
                    }
                    if index == 3 && r < 2 {
                        let edge = ["left", "right"][r];
                        cell["cell_properties"]["padding"][edge] = json!([0.0, 10.0, 20.0][c]);
                    }
                    if index == 5 {
                        if r == 1 {
                            cell["cell_properties"]["fill"] = Value::Null;
                        } else if r == 2 {
                            cell["cell_properties"]
                                .as_object_mut()
                                .unwrap()
                                .remove("fill");
                        }
                    }
                    if index == 6 && r == 0 {
                        cell["cell_properties"]["fill"] = json!({"color":{"rgba":{
                            "color_space":"srgb","red":0.0,"green":0.0,"blue":0.0,
                            "alpha":([0.25,0.5,1.0][c])
                        }}});
                    }
                    if index == 7 && r == 1 && c == 1 {
                        let text = "r2c2 alpha beta gamma";
                        cell["value"] = json!(text);
                        let paragraph =
                            &mut cell["unformatted_value"]["rich_text"]["paragraphs"][0];
                        paragraph["contents"][0]["run"]["string"] = json!(text);
                        paragraph["style"] = json!({
                            "preset_identifier":base_id,"left_indent":10.0,"first_line_indent":30.0
                        });
                    }
                }
            }
            if index == 5 || index == 6 {
                slide["contents"].as_array_mut().unwrap().insert(1, json!({
                    "source_kind":"user","object":{"shape":{
                        "geometry":{"position":{"x":40.0,"y":90.0},"size":{"width":430.0,"height":140.0}},
                        "fill":{"color":{"rgba":{"color_space":"srgb","red":1.0,"green":0.5,"blue":0.0,"alpha":1.0}}},
                        "stroke":"empty"
                    }}
                }));
            }
        }
        main["theme"]["slide_layouts"]
            .as_array_mut()
            .unwrap()
            .push(layout);
        main["slides"].as_array_mut().unwrap().push(slide);
    }
    Ok(())
}

/// Compare inline paragraph overrides with the cell's paragraph defaults.
fn append_table_content_probes(main: &mut Value, presets: &mut Value) -> Result<()> {
    let baseline = main["slides"][90].clone();
    let base_id = baseline["contents"][1]["object"]["table"]["content"][0]["cells"][0]
        ["text_properties"]["preset_identifier"]
        .as_str()
        .ok_or("t1 paragraph preset missing")?;
    let list_id = "text-probe-tables-t23-bullet";
    // The production list plan uses points for label_indent and a font-size
    // multiple for text_indent: 24 pt / 24 pt = 1. Native lists have no
    // paragraph-indent overrides and need no terminator at the end of a cell.
    presets.as_array_mut().unwrap().push(json!({
        "identifier":list_id,
        "properties":{
            "levels":[{"label":{"string":{"string":"•"}},"label_indent":0.0,"text_indent":1.0}],
            "font_color":{"rgba":{"color_space":"srgb","red":0.0,"green":0.0,"blue":0.0,"alpha":1.0}}
        }
    }));
    for (index, name) in [
        "t21-stroke-content-inset",
        "t22-inline-paragraph-indents",
        "t23-paragraph-spacing-lists",
        "t24-cell-paragraph-indents",
    ]
    .into_iter()
    .enumerate()
    {
        let number = 112 + index;
        let layout_id = format!("text-probe-layout-{number}");
        let mut layout = main["theme"]["slide_layouts"][90].clone();
        layout["identifier"] = json!(layout_id);
        layout["name"] = json!(name);
        let mut slide = baseline.clone();
        slide["identifier"] = json!(format!("text-probe-slide-{number}"));
        slide["layout"] = json!(layout_id);
        slide["contents"][0]["object"]["textbox"]["text"]["paragraphs"][0]["contents"][0]["run"]
            ["string"] = json!(name);
        let table = &mut slide["contents"][1]["object"]["table"];
        let heights = match index {
            0 => [60.0; 3],
            2 => [120.0, 120.0, 40.0],
            _ => [80.0; 3],
        };
        table["geometry"]["size"]["height"] = json!(heights.into_iter().sum::<f64>());
        table["default_row_height"] = json!(heights[0]);
        for (r, height) in heights.into_iter().enumerate() {
            table["content"][r]["row_height"] = json!(height);
            for c in 0..3 {
                let cell = &mut table["content"][r]["cells"][c];
                if index == 0 {
                    cell["cell_properties"]["padding"]["left"] = json!(10.0);
                    cell["cell_properties"]["padding"]["top"] = json!(10.0);
                }
                if (index == 1 && c < 2) || (index == 3 && c == 1) {
                    let mut style = json!({"preset_identifier":base_id});
                    if c == 1 {
                        set_probe_cell_paragraphs(
                            cell,
                            json!([{
                                "contents":[{"run":{"string":"r2c2 alpha beta gamma delta"}}]
                            }]),
                        );
                        // Production emits sparse indents relative to the adopted
                        // preset's zeros. first_line_indent is absolute in keyx.
                        if r != 1 {
                            style["left_indent"] = json!(20.0);
                        }
                        if r != 2 {
                            style["first_line_indent"] = json!(20.0);
                        }
                    } else {
                        match r {
                            1 => {
                                style["alignment"] = json!("right");
                                style["right_indent"] = json!(20.0);
                            }
                            _ => {
                                style["left_indent"] = json!(20.0);
                                style["first_line_indent"] = json!(20.0);
                                if r == 2 {
                                    style["alignment"] = json!("center");
                                }
                            }
                        }
                    }
                    if index == 3 {
                        cell["text_properties"] = style;
                    } else {
                        cell["unformatted_value"]["rich_text"]["paragraphs"][0]["style"] = style;
                    }
                }
                if index == 2 {
                    match (r, c) {
                        (0, 0) => set_probe_cell_paragraphs(
                            cell,
                            json!([{
                                "contents":[{"run":{"string":"a\u{2028}b"}}],
                                "style":{"preset_identifier":base_id,"line_spacing":{"kind":"exact","value":48.0}}
                            }]),
                        ),
                        (0, 1) => set_probe_cell_paragraphs(
                            cell,
                            json!([
                                {"contents":[{"run":{"string":"one"}}]},
                                {"contents":[{"run":{"string":"two"}}],"style":{"preset_identifier":base_id,"space_before":12.0}}
                            ]),
                        ),
                        (1, 1) => set_probe_cell_paragraphs(
                            cell,
                            json!([
                                {"contents":[{"run":{"string":"one"}}],"style":{"preset_identifier":base_id},"list_style":{"preset_identifier":list_id},"list_level":0},
                                {"contents":[{"run":{"string":"two"}}],"style":{"preset_identifier":base_id},"list_style":{"preset_identifier":list_id},"list_level":0}
                            ]),
                        ),
                        _ => {}
                    }
                }
            }
        }
        if index == 0 {
            isolate_table_stroke_probes(table);
        }
        main["theme"]["slide_layouts"]
            .as_array_mut()
            .unwrap()
            .push(layout);
        main["slides"].as_array_mut().unwrap().push(slide);
    }
    Ok(())
}

fn isolate_table_stroke_probes(table: &mut Value) {
    let targets = table["content"].clone();
    let line = targets[0]["cells"][0]["strokes"]["left"].clone();
    let mut blank = targets[0]["cells"][0].clone();
    blank["value"] = json!("");
    blank["unformatted_value"]["rich_text"]["paragraphs"] = json!([{"contents":[]}]);
    blank["strokes"] = json!({"left":"empty","top":"empty","right":"empty","bottom":"empty"});
    let mut row = targets[0].clone();
    row["cells"] = json!(vec![blank; 7]);
    table["content"] = json!(vec![row; 7]);
    // Adjacent targets cannot each own a different width on the same edge.
    // Blank helper rows/columns separate the logical 3x3 test grid so every
    // target keeps all four requested strokes and both facing sides agree.
    let widths = [12.0, 120.0, 12.0, 200.0, 12.0, 80.0, 12.0];
    let header = table["column_headers"][0].clone();
    table["column_headers"] = json!(widths.map(|width| {
        let mut column = header.clone();
        column["column_width"] = json!(width);
        column
    }));
    table["number_of_columns"] = json!(7);
    table["number_of_rows"] = json!(7);
    table["default_column_width"] = json!(12.0);
    table["geometry"]["size"] = json!({"width":448.0,"height":420.0});
    for r in 0..3 {
        for c in 0..3 {
            let edge_widths = match (r, c) {
                (0, 0) => [None; 4],
                (0, 2) => [Some(4.0); 4],
                (1, 0) => [Some(8.0); 4],
                (1, 1) => [Some(8.0), Some(8.0), Some(1.0), Some(1.0)],
                (1, 2) => [None, None, Some(8.0), Some(8.0)],
                _ => [Some(1.0); 4],
            };
            let mut target = targets[r]["cells"][c].clone();
            for (edge, width) in ["left", "top", "right", "bottom"]
                .into_iter()
                .zip(edge_widths)
            {
                target["strokes"][edge] = if let Some(width) = width {
                    let mut stroke = line.clone();
                    stroke["line"]["width"] = json!(width);
                    stroke
                } else {
                    json!("empty")
                };
            }
            let (row, col) = (2 * r + 1, 2 * c + 1);
            for (nr, nc, facing, edge) in [
                (row, col - 1, "right", "left"),
                (row - 1, col, "bottom", "top"),
                (row, col + 1, "left", "right"),
                (row + 1, col, "top", "bottom"),
            ] {
                table["content"][nr]["cells"][nc]["strokes"][facing] =
                    target["strokes"][edge].clone();
            }
            table["content"][row]["cells"][col] = target;
        }
    }
}

fn set_probe_cell_paragraphs(cell: &mut Value, paragraphs: Value) {
    cell["value"] = json!(paragraphs
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["contents"][0]["run"]["string"].as_str().unwrap())
        .collect::<Vec<_>>()
        .join("\n"));
    cell["unformatted_value"]["rich_text"]["paragraphs"] = paragraphs;
}

/// Distinguish Keynote's plain-cell import from its rich-text import.
fn append_table_import_probes(main: &mut Value, presets: &mut Value) -> Result<()> {
    let baseline = main["slides"][90].clone();
    let base_id = baseline["contents"][1]["object"]["table"]["content"][0]["cells"][0]
        ["text_properties"]["preset_identifier"]
        .as_str()
        .ok_or("t1 paragraph preset missing")?;
    let mut character = presets
        .as_array()
        .unwrap()
        .iter()
        .find(|preset| preset["identifier"] == base_id)
        .ok_or("t1 paragraph preset not registered")?["properties"]["character_properties"]
        .clone();
    character["character_fill"]["color"]["rgba"]["red"] = json!(1.0);
    let red_id = "text-probe-tables-t25-red";
    presets.as_array_mut().unwrap().push(json!({
        "identifier":red_id,"properties":character
    }));
    let plain = json!({"preset_identifier":base_id});
    let right = json!({"preset_identifier":base_id,"alignment":"right"});
    let indented = json!({"preset_identifier":base_id,"left_indent":20.0,"first_line_indent":20.0});
    for (index, name) in [
        "t25-plain-rich-inline-alignment",
        "t26-cell-inline-indent-precedence",
        "t27-right-stroke-content-inset",
        "t28-text-wrap-overflow",
        "t29-wrap-width-padding-0-2-4",
        "t29-wrap-width-padding-6-8-10",
    ]
    .into_iter()
    .enumerate()
    {
        let number = 116 + index;
        let layout_id = format!("text-probe-layout-{number}");
        let mut layout = main["theme"]["slide_layouts"][90].clone();
        layout["identifier"] = json!(layout_id);
        layout["name"] = json!(name);
        let mut slide = baseline.clone();
        slide["identifier"] = json!(format!("text-probe-slide-{number}"));
        slide["layout"] = json!(layout_id);
        slide["contents"][0]["object"]["textbox"]["text"]["paragraphs"][0]["contents"][0]["run"]
            ["string"] = json!(name);
        let table = &mut slide["contents"][1]["object"]["table"];
        let height = match index {
            3 => 40.0,
            4 | 5 => 70.0,
            _ => 60.0,
        };
        table["geometry"]["size"]["height"] = json!(3.0 * height);
        table["default_row_height"] = json!(height);
        for r in 0..3 {
            table["content"][r]["row_height"] = json!(height);
            for c in 0..3 {
                let cell = &mut table["content"][r]["cells"][c];
                let text = format!("r{}c{}", r + 1, c + 1);
                match index {
                    0 if c < 2 => {
                        let contents = match (r, c) {
                            (1, 1) => json!([{"run":{
                                "string":text,"style":{"preset_identifier":red_id}
                            }}]),
                            (2, 1) => json!([{"run":{"string":"r3"}},{"run":{"string":"c2"}}]),
                            (1, 0) => json!([{"hyperlink":{
                                "target":{"url":"https://example.com/t25"},"run":{"string":text}
                            }}]),
                            (2, 0) => json!([{"run":{"string":"a\u{2028}b"}}]),
                            _ => json!([{"run":{"string":text}}]),
                        };
                        let value = if (r, c) == (2, 0) {
                            "a\u{2028}b"
                        } else {
                            &text
                        };
                        set_probe_cell_content(
                            cell,
                            value,
                            json!([{"contents":contents,"style":right}]),
                        );
                        if (r, c) == (0, 0) {
                            cell["text_properties"] = right.clone();
                        }
                    }
                    1 if c < 2 => {
                        let rich = (c == 1 && r > 0) || (r, c) == (0, 0);
                        let run = if rich {
                            json!({"string":text,"style":{"preset_identifier":red_id}})
                        } else {
                            json!({"string":text})
                        };
                        let inline = match (r, c) {
                            (0 | 1, 1) | (0, 0) => &indented,
                            _ => &plain,
                        };
                        let mut paragraphs = json!([{"contents":[{"run":run}],"style":inline}]);
                        if (r, c) == (1, 0) {
                            paragraphs = json!([
                                {"contents":[{"run":{"string":text}}],"style":plain},
                                {"contents":[{"run":{"string":text}}],"style":right}
                            ]);
                        } else if (r, c) == (2, 0) {
                            paragraphs[0].as_object_mut().unwrap().remove("style");
                        }
                        let value = if (r, c) == (1, 0) {
                            "r2c1\nr2c1"
                        } else {
                            &text
                        };
                        set_probe_cell_content(cell, value, paragraphs);
                        cell["text_properties"] = if c == 1 {
                            indented.clone()
                        } else if r == 2 {
                            right.clone()
                        } else {
                            plain.clone()
                        };
                    }
                    2 => {
                        cell["text_properties"] = right.clone();
                        cell["cell_properties"]["padding"]["right"] = json!(10.0);
                        if r == 0 {
                            match c {
                                0 => cell["strokes"]["right"] = json!("empty"),
                                2 => cell["strokes"]["right"]["line"]["width"] = json!(8.0),
                                _ => {}
                            }
                        }
                    }
                    3 if c == 1 => {
                        let value = "r1c2 alpha beta gamma delta epsilon";
                        set_probe_cell_content(
                            cell,
                            value,
                            json!([{"contents":[{"run":{"string":value}}]}]),
                        );
                        cell["cell_properties"]["text_wrap"] = json!(r == 2);
                    }
                    3 if (r, c) == (0, 2) => {
                        set_probe_cell_content(cell, "", json!([{"contents":[]}]));
                    }
                    4 | 5 if c == 1 => {
                        let value = "alpha beta gamma delta";
                        set_probe_cell_content(
                            cell,
                            value,
                            json!([{"contents":[{"run":{"string":value}}]}]),
                        );
                        cell["cell_properties"]["padding"]["left"] =
                            json!((6 * (index - 4) + 2 * r) as f64);
                    }
                    _ => {}
                }
            }
        }
        if index == 2 {
            isolate_table_right_stroke_probes(table);
        }
        if index >= 4 {
            // Use the requested width-reference fallback rather than assuming
            // Keynote's exact Helvetica advances and wrapping threshold.
            for (i, width) in [200.0, 198.0, 196.0, 194.0].into_iter().enumerate() {
                let mut object = baseline["contents"][0].clone();
                let textbox = &mut object["object"]["textbox"];
                textbox["geometry"]["position"] = json!({"x":54.0 + 216.0 * i as f64,"y":330.0});
                textbox["geometry"]["size"] = json!({"width":width,"height":90.0});
                textbox["preset_identifier"] = json!("text-probe-tables-reference-box");
                textbox["text"]["paragraphs"][0]["contents"][0]["run"]["string"] =
                    json!("alpha beta gamma delta");
                slide["contents"].as_array_mut().unwrap().push(object);
            }
        }
        main["theme"]["slide_layouts"]
            .as_array_mut()
            .unwrap()
            .push(layout);
        main["slides"].as_array_mut().unwrap().push(slide);
    }
    Ok(())
}

/// Single list items, visually neutral run styles, and automatic row resizing.
fn append_table_rich_and_resize_probes(main: &mut Value, presets: &mut Value) -> Result<()> {
    let baseline = main["slides"][90].clone();
    let base_id = baseline["contents"][1]["object"]["table"]["content"][0]["cells"][0]
        ["text_properties"]["preset_identifier"]
        .as_str()
        .ok_or("t1 paragraph preset missing")?;
    let character = presets
        .as_array()
        .unwrap()
        .iter()
        .find(|preset| preset["identifier"] == base_id)
        .ok_or("t1 paragraph preset not registered")?["properties"]["character_properties"]
        .clone();
    let character_id = "text-probe-tables-t31-identical";
    let empty_id = "text-probe-tables-t31-empty";
    // CharacterProperties has no required fields in the pinned schema.
    presets.as_array_mut().unwrap().extend([
        json!({"identifier":character_id,"properties":character}),
        json!({"identifier":empty_id,"properties":{}}),
    ]);
    let plain = json!({"preset_identifier":base_id});
    let right = json!({"preset_identifier":base_id,"alignment":"right"});
    let list_item = main["slides"][113]["contents"][1]["object"]["table"]["content"][1]["cells"][1]
        ["unformatted_value"]["rich_text"]["paragraphs"][0]
        .clone();
    let large = main["slides"][98]["contents"][1]["object"]["table"]["content"][0]["cells"][1]
        ["text_properties"]
        .clone();
    for (index, (name, source_index)) in [
        ("t30-single-list-item", 90),
        ("t31-no-op-character-styles", 90),
        ("t32-auto-resize-row-heights", 91),
        ("t33-auto-resize-small-row", 92),
        ("t34-auto-resize-wrapping", 93),
        ("t35-auto-resize-large-multiparagraph", 90),
    ]
    .into_iter()
    .enumerate()
    {
        let number = 122 + index;
        let layout_id = format!("text-probe-layout-{number}");
        let mut layout = main["theme"]["slide_layouts"][90].clone();
        layout["identifier"] = json!(layout_id);
        layout["name"] = json!(name);
        let mut slide = main["slides"][source_index].clone();
        slide["identifier"] = json!(format!("text-probe-slide-{number}"));
        slide["layout"] = json!(layout_id);
        slide["contents"][0]["object"]["textbox"]["text"]["paragraphs"][0]["contents"][0]["run"]
            ["string"] = json!(name);
        let table = &mut slide["contents"][1]["object"]["table"];
        if index < 2 {
            table["geometry"]["size"]["height"] = json!(180.0);
            table["default_row_height"] = json!(60.0);
            for r in 0..3 {
                table["content"][r]["row_height"] = json!(60.0);
                let cell = &mut table["content"][r]["cells"][1];
                if index == 0 {
                    let mut item = list_item.clone();
                    if r == 1 {
                        item["contents"][0]["run"]["style"] =
                            json!({"preset_identifier":"text-probe-tables-t25-red"});
                    }
                    set_probe_cell_content(cell, "one", json!([item]));
                    if r == 2 {
                        // ParagraphProperties.list_style is a string reference,
                        // unlike Paragraph.list_style's ListProperties object.
                        cell["text_properties"]["list_style"] =
                            list_item["list_style"]["preset_identifier"].clone();
                    }
                } else {
                    let style = match r {
                        0 => json!({"preset_identifier":character_id}),
                        1 => json!({"preset_identifier":empty_id}),
                        _ => character.clone(),
                    };
                    let text = format!("r{}c2", r + 1);
                    set_probe_cell_content(
                        cell,
                        &text,
                        json!([{"contents":[{"run":{"string":text,"style":style}}],"style":right}]),
                    );
                }
            }
        } else {
            table["visual_properties"]["overall_properties"]["auto_resize"] = json!(true);
            if index == 5 {
                table["content"][0]["cells"][1]["text_properties"] = large.clone();
                set_probe_cell_content(
                    &mut table["content"][1]["cells"][1],
                    "one\ntwo\nthree",
                    json!([
                        {"contents":[{"run":{"string":"one"}}],"style":plain},
                        {"contents":[{"run":{"string":"two"}}],"style":plain},
                        {"contents":[{"run":{"string":"three"}}],"style":plain}
                    ]),
                );
            }
        }
        main["theme"]["slide_layouts"]
            .as_array_mut()
            .unwrap()
            .push(layout);
        main["slides"].as_array_mut().unwrap().push(slide);
    }
    Ok(())
}

/// Plain and styled right-aligned text share cell-level and inline right indents.
fn append_table_right_indent_probe(main: &mut Value) {
    let name = "t36-right-indent";
    let number = 128;
    let layout_id = format!("text-probe-layout-{number}");
    let mut layout = main["theme"]["slide_layouts"][90].clone();
    layout["identifier"] = json!(layout_id);
    layout["name"] = json!(name);
    let mut slide = main["slides"][90].clone();
    slide["identifier"] = json!(format!("text-probe-slide-{number}"));
    slide["layout"] = json!(layout_id);
    slide["contents"][0]["object"]["textbox"]["text"]["paragraphs"][0]["contents"][0]["run"]
        ["string"] = json!(name);
    let table = &mut slide["contents"][1]["object"]["table"];
    table["geometry"]["size"]["height"] = json!(180.0);
    table["default_row_height"] = json!(60.0);
    for (r, text) in ["r1c2 PLAIN", "r2c2 STYLED", "r3c2 reference"]
        .into_iter()
        .enumerate()
    {
        table["content"][r]["row_height"] = json!(60.0);
        let cell = &mut table["content"][r]["cells"][1];
        let mut style = cell["text_properties"].clone();
        style["alignment"] = json!("right");
        if r < 2 {
            style["right_indent"] = json!(20.0);
        }
        let mut run = json!({"string":text});
        if r == 1 {
            run["style"] = json!({"preset_identifier":"text-probe-tables-t25-red"});
        }
        cell["text_properties"] = style.clone();
        set_probe_cell_content(
            cell,
            text,
            json!([{"contents":[{"run":run}],"style":style}]),
        );
    }
    main["theme"]["slide_layouts"]
        .as_array_mut()
        .unwrap()
        .push(layout);
    main["slides"].as_array_mut().unwrap().push(slide);
}

fn isolate_table_right_stroke_probes(table: &mut Value) {
    let header = table["column_headers"][0].clone();
    table["column_headers"] = json!([12.0, 120.0, 12.0, 200.0, 12.0, 80.0, 12.0].map(|width| {
        let mut column = header.clone();
        column["column_width"] = json!(width);
        column
    }));
    table["number_of_columns"] = json!(7);
    table["default_column_width"] = json!(12.0);
    table["geometry"]["size"]["width"] = json!(448.0);
    for row in table["content"].as_array_mut().unwrap() {
        let targets = row["cells"].clone();
        let mut blank = targets[0].clone();
        set_probe_cell_content(&mut blank, "", json!([{"contents":[]}]));
        blank["strokes"] = json!({"left":"empty","top":"empty","right":"empty","bottom":"empty"});
        row["cells"] = json!(vec![blank; 7]);
        for c in 0..3 {
            let column = 2 * c + 1;
            let target = &targets[c];
            row["cells"][column - 1]["strokes"]["right"] = target["strokes"]["left"].clone();
            row["cells"][column + 1]["strokes"]["left"] = target["strokes"]["right"].clone();
            row["cells"][column] = target.clone();
        }
    }
}

fn set_probe_cell_content(cell: &mut Value, text: &str, paragraphs: Value) {
    cell["value"] = json!(text);
    cell["unformatted_value"]["rich_text"]["paragraphs"] = paragraphs;
}

fn text_probe_package_with_lists(lists: bool) -> Result<Vec<u8>> {
    let bytes = peitho_core::keyx::test_support::text_property_probe()?;
    // Preserve the original Measurement 1 negative control byte-for-byte at
    // the JSON value level. Normal typed construction now requires adoption;
    // only this explicit test-side wire mutation can reproduce the old bug.
    let bytes = edit_main_json(&bytes, |main| {
        let style = main
            .pointer_mut("/slides/9/contents/0/object/textbox/text/paragraphs/1/style")
            .and_then(Value::as_object_mut)
            .ok_or("missing legacy paragraph-style control")?;
        style
            .remove("preset_identifier")
            .ok_or("legacy control unexpectedly lacks its typed preset")?;
        Ok(())
    })?;
    append_text_probes(&bytes, lists)
}

/// Append isolated controls after the frozen Measurement 1 slides. Character
/// deltas and code paint come from the completed emitter, except slide 55's
/// deliberately minimal character preset and slide 56's inline comparison.
fn append_text_probes(bytes: &[u8], lists: bool) -> Result<Vec<u8>> {
    let production = KeyxPackage::read(&text_differences_package()?.bytes)?;
    let bold =
        KeyxPackage::read(&unsupported_text_package("bold")?.bytes)?.character_delta("Text.")?;
    let mut archive = ZipArchive::new(Cursor::new(bytes))?;
    let mut main: Value = serde_json::from_reader(archive.by_name("main.json")?)?;
    let mut presets: Value = serde_json::from_reader(archive.by_name("presets.json")?)?;
    let template = main["slides"][0]["contents"][0]["object"]["textbox"].clone();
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
    for (offset, name) in names.into_iter().enumerate() {
        let number = 55 + offset;
        let layout_id = format!("text-probe-layout-{number}");
        let preset_id = format!("text-probe-character-{number}");
        let label = if matches!(offset, 7 | 8) {
            format!("{name}:\u{2028}")
        } else {
            format!("{name}: ")
        };
        let mut contents = vec![json!({"run":{"string":label}})];
        let delta = match offset {
            0 => Some(json!({"bold":true})),
            1 => Some(bold.clone()),
            2 => Some(production.character_delta("strike")?),
            3 => Some(production.character_delta("underline")?),
            4 => Some(production.character_delta("super")?),
            5 => Some(production.character_delta("sub")?),
            6 => Some(production.character_delta("inline-code")?),
            7..=9 => None,
            _ => unreachable!("ten append-only text probes"),
        };
        if let Some(delta) = delta {
            presets
                .as_array_mut()
                .unwrap()
                .push(json!({"identifier":preset_id,"properties":delta}));
            contents
                .push(json!({"run":{"string":"sample","style":{"preset_identifier":preset_id}}}));
            contents.push(json!({"run":{"string":" plain"}}));
            if offset == 1 {
                contents.push(json!({"run":{"string":" inline sample","style":bold}}));
            }
        } else {
            let string = match offset {
                7 => "    a  b\tc\u{2028}\u{2028}    a  b\tc",
                8 => "    editable code",
                9 => "a\u{0001}b\u{007f}c\td",
                _ => unreachable!("unstyled text probe"),
            };
            contents.push(json!({"run":{"string":string}}));
        }
        let mut textbox = template.clone();
        textbox["text"] = json!({"paragraphs":[{"contents":contents}]});
        let mut objects = Vec::new();
        if offset == 8 {
            let code = &production.main["slides"][1]["contents"];
            objects.push(code[0].clone());
            textbox["geometry"] = code[3]["object"]["textbox"]["geometry"].clone();
        }
        objects.push(json!({"source_kind":"user","object":{"textbox":textbox}}));
        main["theme"]["slide_layouts"]
            .as_array_mut()
            .unwrap()
            .push(json!({"identifier":layout_id,"name":name,"contents":[]}));
        main["slides"].as_array_mut().unwrap().push(json!({"identifier":format!("text-probe-slide-{number}"),"layout":layout_id,"contents":objects}));
    }
    append_round1_probes(&mut main, &mut presets, &template)?;
    if lists {
        append_list_probes(&mut main, &mut presets, &template)?;
    }
    let mut output = ZipWriter::new(Cursor::new(Vec::new()));
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index)?;
        let options = SimpleFileOptions::default()
            .compression_method(entry.compression())
            .last_modified_time(entry.last_modified().unwrap_or_default())
            .unix_permissions(entry.unix_mode().unwrap_or(0o644));
        output.start_file(entry.name(), options)?;
        match entry.name() {
            "main.json" => serde_json::to_writer(&mut output, &main)?,
            "presets.json" => serde_json::to_writer(&mut output, &presets)?,
            _ => {
                std::io::copy(&mut entry, &mut output)?;
            }
        }
    }
    Ok(output.finish()?.into_inner())
}

/// Append-only controls. Production supplies labels and list-style
/// shape; only the explicitly requested probe coordinates and variants differ.
fn append_list_probes(main: &mut Value, presets: &mut Value, template: &Value) -> Result<()> {
    let production = KeyxPackage::read(&lists_package()?.bytes)?;
    let bullets = production.paragraphs_named("bullets")?;
    let bullet = production.list_level_properties(bullets[0])?.clone();
    let native_paragraph_style = bullets[0]["style"].clone();
    let numbered = production.paragraphs_named("nested")?;
    let number = production.list_level_properties(numbered[0])?.clone();
    let no_label = production.list_level_properties(bullets[3])?.clone();
    let red = production.list_properties(bullets[0])?["font_color"].clone();
    let black = production.list_properties(bullets[1])?["font_color"].clone();
    let base_box = presets
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["identifier"] == template["preset_identifier"])
        .ok_or("missing probe box preset")?["properties"]
        .clone();
    let mut base_paragraph = presets
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["identifier"] == base_box["paragraph_properties"]["preset_identifier"])
        .ok_or("missing probe paragraph preset")?["properties"]
        .clone();
    base_paragraph["character_properties"]["character_fill"]["color"]["rgba"] =
        json!({"color_space":"srgb","red":0.0,"green":0.0,"blue":0.0,"alpha":1.0});
    let font_size = base_paragraph["character_properties"]["font_size"]
        .as_f64()
        .ok_or("missing probe font size")?;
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
    const WRAP: &str = "This item contains enough words to wrap in the 852 point text box, so its first and subsequent lines expose both the label column and the text column. The second sentence continues across the slide and makes the wrapping position visible.";
    for (index, name) in names.into_iter().enumerate() {
        let slide_number = 70 + index;
        let layout_id = format!("text-probe-layout-{slide_number}");
        let paragraph_id = format!("text-probe-list-paragraph-{slide_number}");
        let box_id = format!("text-probe-list-box-{slide_number}");
        let mut paragraph_properties = base_paragraph.clone();
        if index == 2 {
            paragraph_properties["left_indent"] = json!(42.0);
            paragraph_properties["first_line_indent"] = json!(18.0);
        }
        let mut box_properties = base_box.clone();
        box_properties["paragraph_properties"]["preset_identifier"] = json!(paragraph_id);
        presets.as_array_mut().unwrap().extend([
            json!({"identifier":paragraph_id,"properties":paragraph_properties}),
            json!({"identifier":box_id,"properties":box_properties}),
        ]);
        let level = |prototype: &Value, label_indent: f64| {
            let mut level = prototype.clone();
            level["label_indent"] = json!(label_indent);
            level["text_indent"] = json!(24.0 / font_size);
            level
        };
        let mut add_style = |suffix: &str, levels: Vec<Value>, color: Option<Value>| {
            let id = format!("text-probe-list-{slide_number}-{suffix}");
            let mut properties = json!({"levels":levels});
            if let Some(color) = color {
                properties["font_color"] = color;
            }
            presets
                .as_array_mut()
                .unwrap()
                .push(json!({"identifier":id,"properties":properties}));
            json!({"preset_identifier":id})
        };
        let indent = if matches!(index, 1 | 2) { 18.0 } else { 0.0 };
        let list = add_style(
            "native",
            if matches!(index, 3..=5) {
                vec![level(&number, 0.0), level(&number, 24.0)]
            } else if index == 6 {
                vec![
                    level(&bullet, 0.0),
                    level(&bullet, 24.0),
                    level(&bullet, 48.0),
                ]
            } else if index == 8 {
                vec![no_label.clone(), no_label.clone()]
            } else {
                vec![level(&bullet, indent)]
            },
            if index == 7 {
                Some(red.clone())
            } else if index == 8 {
                None
            } else {
                Some(black.clone())
            },
        );
        let none = if index == 5 {
            Some(add_style("none", vec![no_label.clone()], None))
        } else {
            None
        };
        let red_number = if index == 7 {
            Some(add_style(
                "number",
                vec![level(&number, 0.0)],
                Some(red.clone()),
            ))
        } else {
            None
        };
        let p = |text: String, style: &Value, level: u8, start: Option<u32>| {
            let mut p = json!({"contents":[{"run":{"string":text}}],
                "style":native_paragraph_style,"list_style":style,"list_level":level});
            p["style"]["preset_identifier"] = json!(paragraph_id);
            if index == 2 {
                p["style"].as_object_mut().unwrap().remove("left_indent");
                p["style"]
                    .as_object_mut()
                    .unwrap()
                    .remove("first_line_indent");
            }
            if let Some(start) = start {
                p["list_start"] = json!(start);
            }
            p
        };
        let paragraphs = match index {
            0..=2 => vec![
                p(format!("{name}: first item"), &list, 0, None),
                p(WRAP.into(), &list, 0, None),
                p("Third item".into(), &list, 0, None),
            ],
            3 | 4 => [3, 4, 5, 1, 7, 8]
                .into_iter()
                .enumerate()
                .map(|(i, start)| {
                    p(
                        if i == 0 {
                            format!("{name}: first item")
                        } else if i == 3 {
                            "Level 2 item".into()
                        } else {
                            format!("Item {start}")
                        },
                        &list,
                        u8::from(i == 3),
                        (index == 3).then_some(start),
                    )
                })
                .collect(),
            5 => vec![
                p(format!("{name}: explicit starts"), &list, 0, Some(1)),
                p("Second item".into(), &list, 0, Some(2)),
                p("Non-list paragraph".into(), none.as_ref().unwrap(), 0, None),
                p("Restarted item".into(), &list, 0, Some(1)),
                p("Second restarted item".into(), &list, 0, Some(2)),
            ],
            6 => [0, 1, 2, 1, 0]
                .into_iter()
                .enumerate()
                .map(|(i, level)| {
                    p(
                        if i == 0 {
                            format!("{name}: level 0")
                        } else {
                            format!("Level {level}")
                        },
                        &list,
                        level,
                        None,
                    )
                })
                .collect(),
            7 => vec![
                p(format!("{name}: red bullet, black text"), &list, 0, None),
                p("Second red bullet".into(), &list, 0, None),
                p(
                    "Red number, black text".into(),
                    red_number.as_ref().unwrap(),
                    0,
                    Some(1),
                ),
                p(
                    "Second red number".into(),
                    red_number.as_ref().unwrap(),
                    0,
                    Some(2),
                ),
            ],
            8 => {
                let mut retained = p(format!("{name}: marker-less child"), &list, 1, None);
                // Production no-label styles preserve ordinary paragraph indents.
                retained["style"]["left_indent"] = json!(48.0);
                retained["style"]["first_line_indent"] = json!(48.0);
                vec![retained]
            }
            9 => {
                let mut paragraphs = vec![
                    json!({"contents":[{"run":{"string":format!("{name}: preceding paragraph")}}]}),
                ];
                for text in ["First list item", "Second list item", "Third list item"] {
                    let mut item = p(text.into(), &list, 0, None);
                    item["style"]["space_before"] = json!(18.0);
                    paragraphs.push(item);
                }
                paragraphs
            }
            _ => unreachable!("ten append-only list probes"),
        };
        let mut textbox = template.clone();
        textbox["preset_identifier"] = json!(box_id);
        textbox["text"] = json!({"paragraphs":paragraphs});
        textbox["geometry"]["width_valid"] = json!(true);
        textbox["geometry"]["height_valid"] = json!(false);
        if index == 5 {
            textbox["geometry"]["size"]["width"] = json!(852.0 / 2.0);
        }
        let mut objects = vec![json!({"source_kind":"user","object":{"textbox":textbox}})];
        if index == 5 {
            let mut automatic = objects[0].clone();
            let textbox = &mut automatic["object"]["textbox"];
            textbox["geometry"]["position"]["x"] = json!(54.0 + 852.0 / 2.0);
            let paragraphs = textbox["text"]["paragraphs"].as_array_mut().unwrap();
            paragraphs[0]["contents"][0]["run"]["string"] =
                json!(format!("{name}: automatic starts"));
            for paragraph in paragraphs {
                paragraph.as_object_mut().unwrap().remove("list_start");
            }
            objects.push(automatic);
        }
        main["theme"]["slide_layouts"]
            .as_array_mut()
            .unwrap()
            .push(json!({"identifier":layout_id,"name":name,"contents":[]}));
        main["slides"].as_array_mut().unwrap().push(json!({"identifier":format!("text-probe-slide-{slide_number}"),"layout":layout_id,"contents":objects}));
    }
    // Isolate the paragraph size used by text_indent from the runs' glyph sizes.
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
        let slide_number = 80 + index;
        let layout_id = format!("text-probe-layout-{slide_number}");
        let paragraph_id = format!("text-probe-list-paragraph-{slide_number}");
        let box_id = format!("text-probe-list-box-{slide_number}");
        let list_id = format!("text-probe-list-{slide_number}-native");
        let mut paragraph_properties = base_paragraph.clone();
        paragraph_properties["character_properties"]["font_size"] = json!(paragraph_size);
        let mut box_properties = base_box.clone();
        box_properties["paragraph_properties"]["preset_identifier"] = json!(paragraph_id);
        let mut level = bullet.clone();
        level["label_indent"] = json!(0.0);
        level["text_indent"] = json!(1.0);
        presets.as_array_mut().unwrap().extend([
            json!({"identifier":paragraph_id,"properties":paragraph_properties}),
            json!({"identifier":box_id,"properties":box_properties}),
            json!({"identifier":list_id,"properties":{"levels":[level],"font_color":black}}),
        ]);
        let mut contents = Vec::new();
        for (run_index, (text, size)) in runs.into_iter().enumerate() {
            let mut run = json!({"string":text});
            if let Some(size) = size {
                let character_id = format!("text-probe-character-{slide_number}-{run_index}");
                presets
                    .as_array_mut()
                    .unwrap()
                    .push(json!({"identifier":character_id,"properties":{"font_size":size}}));
                run["style"] = json!({"preset_identifier":character_id});
            }
            contents.push(json!({"run":run}));
        }
        let mut style = native_paragraph_style.clone();
        style["preset_identifier"] = json!(paragraph_id);
        let mut textbox = template.clone();
        textbox["preset_identifier"] = json!(box_id);
        textbox["text"] = json!({"paragraphs":[{"contents":contents,"style":style,
            "list_style":{"preset_identifier":list_id},"list_level":0}]});
        textbox["geometry"]["width_valid"] = json!(true);
        textbox["geometry"]["height_valid"] = json!(false);
        main["theme"]["slide_layouts"]
            .as_array_mut()
            .unwrap()
            .push(json!({"identifier":layout_id,"name":name,"contents":[]}));
        main["slides"].as_array_mut().unwrap().push(
            json!({"identifier":format!("text-probe-slide-{slide_number}"),
            "layout":layout_id,"contents":[{"source_kind":"user","object":{"textbox":textbox}}]}),
        );
    }
    // Slide 83 isolates DecimalParenRight's exact production number format.
    // It remains unmeasured until opened and measured in Keynote.
    let slide_number = 83;
    let name = "list-decimal-paren-right";
    let layout_id = format!("text-probe-layout-{slide_number}");
    let paragraph_id = format!("text-probe-list-paragraph-{slide_number}");
    let box_id = format!("text-probe-list-box-{slide_number}");
    let list_id = format!("text-probe-list-{slide_number}-native");
    let mut box_properties = base_box;
    box_properties["paragraph_properties"]["preset_identifier"] = json!(paragraph_id);
    let mut level = number;
    level["label"]["number"]["number_format"] =
        peitho_core::keyx::test_support::decimal_paren_right_number_format();
    level["label_indent"] = json!(0.0);
    level["text_indent"] = json!(1.0);
    presets.as_array_mut().unwrap().extend([
        json!({"identifier":paragraph_id,"properties":base_paragraph}),
        json!({"identifier":box_id,"properties":box_properties}),
        json!({"identifier":list_id,"properties":{"levels":[level],"font_color":black}}),
    ]);
    let mut style = native_paragraph_style;
    style["preset_identifier"] = json!(paragraph_id);
    let paragraphs: Vec<_> = (1..=3)
        .map(|ordinal| {
            json!({
                "contents":[{"run":{"string":format!("{name}: item {ordinal}")}}],
                "style":style,"list_style":{"preset_identifier":list_id},
                "list_level":0,"list_start":ordinal,
            })
        })
        .collect();
    let mut textbox = template.clone();
    textbox["preset_identifier"] = json!(box_id);
    textbox["text"] = json!({"paragraphs":paragraphs});
    textbox["geometry"]["width_valid"] = json!(true);
    textbox["geometry"]["height_valid"] = json!(false);
    main["theme"]["slide_layouts"]
        .as_array_mut()
        .unwrap()
        .push(json!({"identifier":layout_id,"name":name,"contents":[]}));
    main["slides"].as_array_mut().unwrap().push(
        json!({"identifier":format!("text-probe-slide-{slide_number}"),
        "layout":layout_id,"contents":[{"source_kind":"user","object":{"textbox":textbox}}]}),
    );
    Ok(())
}

fn append_round1_probes(main: &mut Value, presets: &mut Value, template: &Value) -> Result<()> {
    let border = KeyxPackage::read(&unsupported_text_package("box-border")?.bytes)?;
    let filled = KeyxPackage::read(&unsupported_text_package("decoration")?.bytes)?;
    let geometry = json!({"position":{"x":54.0,"y":96.0},"size":{"width":300.0,"height":180.0}});
    let names = [
        "shape-border-only",
        "shape-border-alpha0",
        "shape-fill-no-stroke",
        "break-before-highlight",
        "break-before-underline",
    ];
    for (offset, name) in names.into_iter().enumerate() {
        let number = 65 + offset;
        let layout = format!("text-probe-layout-{number}");
        let mut textbox = template.clone();
        let mut objects = Vec::new();
        if offset < 3 {
            let source = if offset == 2 { &filled } else { &border };
            let mut shape = source.main["slides"][0]["contents"][0].clone();
            shape["object"]["shape"]["geometry"] = geometry.clone();
            if offset == 1 {
                // This is an isolated measurement control; production's absent
                // border-only fill stays untouched until Keynote is measured.
                shape["object"]["shape"]["fill"] = json!({"color":{"rgba":{
                    "color_space":"srgb","red":0.0,"green":0.0,"blue":0.0,"alpha":0.0}}});
            }
            objects.push(shape);
            textbox["geometry"]["position"]["x"] = json!(390.0);
            textbox["geometry"]["size"]["width"] = json!(516.0);
            textbox["text"] = json!({"paragraphs":[{"contents":[{"run":{"string":name}}]}]});
        } else {
            let kind = if offset == 3 {
                "break-highlight"
            } else {
                "break-underline"
            };
            let production = KeyxPackage::read(&unsupported_text_package(kind)?.bytes)?;
            let delta = production.character_delta("second")?;
            let preset_id = format!("text-probe-character-{number}");
            presets
                .as_array_mut()
                .unwrap()
                .push(json!({"identifier":preset_id,"properties":delta}));
            let body = production.text_placeholder(&production.main["slides"][0], "body")?;
            let mut current = body["text"]["paragraphs"][0]["contents"].clone();
            for constituent in current.as_array_mut().unwrap() {
                if constituent["run"].get("style").is_some() {
                    constituent["run"]["style"] = json!({"preset_identifier":preset_id});
                }
            }
            textbox["text"] = json!({"paragraphs":[
                {"contents":[{"run":{"string":name}}]},
                {"contents":current},
                {"contents":[{"run":{"string":"first"}},
                    {"run":{"string":"\u{2028}second","style":{"preset_identifier":preset_id}}}]}]});
        }
        objects.push(json!({"source_kind":"user","object":{"textbox":textbox}}));
        main["theme"]["slide_layouts"]
            .as_array_mut()
            .unwrap()
            .push(json!({"identifier":layout,"name":name,"contents":[]}));
        main["slides"].as_array_mut().unwrap().push(json!({"identifier":format!("text-probe-slide-{number}"),"layout":layout,"contents":objects}));
    }
    Ok(())
}

pub fn layout_binding_package() -> Result<ProbeOutput> {
    let images = layout_binding_images()?;
    layout_binding_package_from(&images)
}

pub fn layout_binding_package_from(images: &peitho_core::pptx::ImageBytes) -> Result<ProbeOutput> {
    Ok(peitho_core::keyx::test_support::text_probe(images)?)
}

fn text_package_from(images: &peitho_core::pptx::ImageBytes) -> Result<ProbeOutput> {
    Ok(peitho_core::keyx::test_support::text_probe(images)?)
}

pub fn layout_binding_images() -> Result<peitho_core::pptx::ImageBytes> {
    use crate::source_support as m;
    use peitho_core::pptx::{
        capture::CapturePlan, design::Typeface, measure::validate_measurement,
        test_support::CapturePlanTestExt, ImageBytes,
    };

    let ordered = r#"<section>
<slot name="title" accepts="inline" arity="1"></slot>
<slot name="zeta" accepts="blocks" arity="1..*"></slot>
<slot name="image" accepts="image" arity="1..*"></slot>
<slot name="alpha" accepts="blocks" arity="1..*"></slot>
<slot name="unused" accepts="blocks" arity="0..*"></slot>
</section>"#;
    let untitled = r#"<section>
<slot name="image" accepts="image" arity="1..*"></slot>
<slot name="zeta" accepts="blocks" arity="1..*"></slot>
<slot name="alpha" accepts="blocks" arity="1..*"></slot>
<slot name="unused" accepts="blocks" arity="0..*"></slot>
</section>"#;
    let clash = r#"<section>
<slot name="zeta" accepts="blocks" arity="1..*"></slot>
<slot name="body" accepts="blocks" arity="1..*"></slot>
</section>"#;
    let mut source = String::new();
    let mut pages = Vec::new();
    for (index, (layout, key, title)) in [
        ("ordered", "first", Some("First")),
        ("untitled", "without-title", None),
        ("ordered", "again", Some("Again")),
        ("twin", "twin", Some("Twin")),
        ("clash", "clash", None),
    ]
    .into_iter()
    .enumerate()
    {
        if index > 0 {
            source.push_str("\n---\n\n");
        }
        source.push_str(&format!(
            "<!-- {{\"layout\":\"{layout}\",\"key\":\"{key}\"}} -->\n"
        ));
        if let Some(title) = title {
            source.push_str(&format!("# {title}\n\n"));
        }
        source.push_str(if layout == "clash" {
            "::: {slot=zeta}\n\nZeta.\n\n:::\n\n::: {slot=body}\n\nBody.\n\n:::\n"
        } else {
            "::: {slot=zeta}\n\nBefore.\n\nAfter.\n\n:::\n\n![First image](native.png)\n\n![Second image](same.png)\n\n::: {slot=alpha}\n\nAlpha.\n\n:::\n"
        });
        let picture = |id: &str, name: &str, x: f64, y: f64| {
            let mut f = m::fragment(
                id,
                json!({"kind":"picture", "src":m::image_src(name),
                "crop":null, "cornerRadius":{"px":0}, "opacity":1.0}),
            );
            f["rect"] = json!({"x":x,"y":y,"w":120,"h":60});
            f
        };
        let text_slot = |name: &str, text: &str, x: f64, y: f64| {
            let mut f = m::fragment(&format!("{name}:0"), m::text(text));
            f["rect"] = json!({"x":x,"y":y,"w":600,"h":40});
            let mut slot = m::slot(name, vec![f]);
            slot["frame"] = json!({"x":x,"y":y,"w":600,"h":100});
            slot
        };
        if layout == "clash" {
            let slots = vec![
                text_slot("zeta", "Zeta.", 40.0, 160.0),
                text_slot("body", "Body.", 40.0, 460.0),
            ];
            pages.push(json!({"key":key,"step":0,"rootStyle":m::root_style(),"pageNumber":null,"slots":slots}));
            continue;
        }
        let mut zeta = text_slot("zeta", "Before.", 40.0, 160.0);
        zeta["fragments"][0]["rect"]["w"] = json!(250);
        let mut after = m::fragment("zeta:1", m::text("After."));
        after["rect"] = json!({"x":360,"y":160,"w":250,"h":40});
        after["content"]["paragraphs"][0]["marginLeftPx"] = json!(320);
        zeta["fragments"].as_array_mut().unwrap().push(after);
        zeta["frame"]["h"] = json!(220);
        let image = m::slot(
            "image",
            vec![
                picture("image:0", "native.png", 700.0, 160.0),
                picture("image:1", "same.png", 860.0, 160.0),
            ],
        );
        let alpha = text_slot("alpha", "Alpha.", 40.0, 460.0);
        let unused = m::slot("unused", vec![]);
        let mut slots = if let Some(title) = title {
            vec![
                text_slot("title", title, 40.0, 40.0),
                zeta,
                image,
                alpha,
                unused,
            ]
        } else {
            vec![image, zeta, alpha, unused]
        };
        if index == 2 {
            // A keyed title and first-image placement differ from the modal
            // layout; the handles must survive these per-page transforms.
            for rect in ["frame", "fragments/0/rect"] {
                let rect = slots[0].pointer_mut(&format!("/{rect}")).unwrap();
                rect["x"] = json!(56);
                rect["y"] = json!(80);
            }
            slots[2]["fragments"][0]["rect"]["x"] = json!(716);
            slots[2]["fragments"][0]["rect"]["y"] = json!(200);
        }
        pages.push(
            json!({"key":key,"step":0,"rootStyle":m::root_style(),"pageNumber":null,"slots":slots}),
        );
    }
    let deck = m::render_with_layout_sources(
        &source,
        "",
        &[
            ("ordered", ordered),
            ("untitled", untitled),
            ("twin", ordered),
            ("clash", clash),
        ],
    );
    let measured = m::measurement(pages);
    let plan = CapturePlan::new(validate_measurement(&deck, &measured)?, 1.0)?;
    let mut results = m::capture_results(&plan);
    for report in results.fonts.values_mut() {
        for font in &mut report.fonts {
            font.font.family = Typeface::new("Helvetica")?;
            font.font.custom = false;
        }
    }
    for background in results.backgrounds.values_mut() {
        background.diagnostics.clear();
    }
    let captured = plan.complete(results)?;
    Ok(ImageBytes::load(&captured, m::read_image_bytes)?)
}

// Deliberately bypass the emitter's typed handles. These are the four JSON
// mutations measured in Keynote 16 on 2026-12-08, not valid export fixtures.
pub fn broken_probe_packages() -> Result<Vec<(&'static str, Vec<u8>)>> {
    let valid = minimal_title_package()?;
    retain("minimal.keyx", &valid)?;
    retain_minimal_source()?;
    let mutations = [
        (
            "broken-preset.keyx",
            "/slides/0/contents/0/object/textbox/preset_identifier",
            json!("no-such-preset"),
        ),
        (
            "broken-layout.keyx",
            "/slides/0/layout",
            json!("no-such-layout"),
        ),
        (
            "broken-resource.keyx",
            "/slides/0/background",
            json!({"standard": {"image": {
                "resource": {"indirect": {"filename": "missing.png"}},
                "technique": "stretch"
            }}}),
        ),
        (
            "broken-style.keyx",
            "/slides/0/contents/0/object/textbox/text/paragraphs/0/contents/0/run/style",
            json!({"underline": "wavy-bogus"}),
        ),
    ];
    mutations
        .into_iter()
        .map(|(name, pointer, value)| {
            let bytes = edit_main_json(&valid, |main| {
                let (parent, field) = pointer.rsplit_once('/').unwrap();
                let object = main
                    .pointer_mut(parent)
                    .and_then(Value::as_object_mut)
                    .ok_or_else(|| format!("probe mutation parent missing: main.json#{parent}"))?;
                object.insert(field.to_owned(), value);
                Ok(())
            })?;
            retain(name, &bytes)?;
            Ok((name, bytes))
        })
        .collect()
}

fn edit_main_json(bytes: &[u8], edit: impl FnOnce(&mut Value) -> Result<()>) -> Result<Vec<u8>> {
    let mut archive = ZipArchive::new(Cursor::new(bytes))?;
    let mut main: Value = serde_json::from_reader(archive.by_name("main.json")?)?;
    edit(&mut main)?;
    let mut output = ZipWriter::new(Cursor::new(Vec::new()));
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index)?;
        let options = SimpleFileOptions::default()
            .compression_method(entry.compression())
            .last_modified_time(entry.last_modified().unwrap_or_default())
            .unix_permissions(entry.unix_mode().unwrap_or(0o644));
        if entry.is_dir() {
            output.add_directory(entry.name(), options)?;
        } else {
            output.start_file(entry.name(), options)?;
            if entry.name() == "main.json" {
                serde_json::to_writer(&mut output, &main)?;
            } else {
                let mut content = Vec::new();
                entry.read_to_end(&mut content)?;
                output.write_all(&content)?;
            }
        }
    }
    Ok(output.finish()?.into_inner())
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
