//! Retained inputs and independent accounting for the public Keynote builder.

use std::collections::{BTreeMap, BTreeSet};

use super::*;
use crate::source_support as m;
use peitho_core::{
    export::measured::{
        capture::{CaptureDiagnostic, DiagnosticKind, ExportDecorationKind},
        measure::{
            validate_measurement, DecorationOwnership, ExportMeasurement, MeasuredColor,
            MeasuredContent, MeasuredParagraph, Rect,
        },
        test_support::CapturePlanTestExt,
        ImageBytes,
    },
    keyx::{CellSide, KeyxDiagnostic},
};

pub struct TotalityFixture {
    pub images: ImageBytes,
    pub measured: ExportMeasurement,
    pub source: String,
    assets: BTreeMap<String, Vec<u8>>,
    rasters: Vec<BTreeMap<String, (Vec<u8>, Value)>>,
    backgrounds: Vec<Vec<u8>>,
    // Authored input group boundaries: each group produces one content object,
    // apart from the explicitly frameless, paragraph-free group.
    groups: Vec<Vec<Vec<String>>>,
    notes: BTreeMap<String, String>,
    automatic_numbers: bool,
    hidden_lines: BTreeMap<(String, String), usize>,
}

pub fn totality_fixture() -> Result<TotalityFixture> {
    let mut list: String = (0..11)
        .map(|depth| {
            let start = match depth {
                9 => 7,
                10 => 11,
                _ => 1,
            };
            format!("{}{start}. Deep {depth}\n\n", "    ".repeat(depth))
        })
        .collect();
    list.push_str(&format!("{}8. Deep sibling\n", "    ".repeat(9)));
    let source = format!("---\npublic_reveal: steps\npage_numbers: current\n---\n<!-- {{\"key\":\"total\",\"layout\":\"mixed\"}} -->\n{}\n![Animated](animated.gif)\n\n{list}\nHidden.\n\n[External](https://example.test/) [Plain](ftp://example.test/file)  \nContinuation.\n\n- Bullet one.\n- Bullet two.\n\nPainted.\n\n| Raster head |\n| --- |\n| Raster cell |\n\nRaster text.\n\n::: {{slot=empty}}\n\n```\n```\n\n:::\n\n::: {{reveal}}\n\nLater.\n\n:::\n\n<!-- Speaker note. -->\n\n---\n\n<!-- {{\"key\":\"whole\",\"layout\":\"inline\"}} -->\n::: {{slot=title}}\n\n# First\n\n## Second\n\n:::\n", m::MIXED);
    let mixed = r#"<section><slot name="title" accepts="inline" arity="1"></slot><slot name="body" accepts="blocks" arity="0..*"></slot><slot name="code" accepts="code" arity="0..*"></slot><slot name="image" accepts="image" arity="0..*"></slot><slot name="empty" accepts="code" arity="1"></slot><slot name="aside" accepts="blocks" arity="0..*"></slot></section>"#;
    let inline = r#"<section><slot name="title" accepts="inline" arity="1..*"></slot><slot name="aside" accepts="blocks" arity="0..*"></slot></section>"#;
    let gif = animated_probe_gif();
    let gif_src = peitho_core::ResolvedImagePath::from_hashed_asset("animated.gif", &gif)?;
    let deck = m::render_with_image_bytes(
        &source,
        "",
        &[("mixed", mixed), ("inline", inline)],
        &[("animated.gif", &gif)],
    );
    let template = serde_json::to_value(m::mixed())?["pages"][0].clone();
    let mut pages = Vec::new();
    let mut groups = Vec::new();
    for step in 0..=1 {
        let mut page = template.clone();
        page["key"] = json!("total");
        page["step"] = json!(step);
        // This fragment's gradient ink belongs to the background capture.
        page["slots"][1]["fragments"][0]["box"] = json!({"fill":m::color(200,210,220,1.0),"border":null,"radiusPx":0,"ownership":"background"});
        let mut paragraphs: Vec<_> = (0..11)
            .map(|depth| {
                let start = match depth {
                    9 => 7,
                    10 => 11,
                    _ => 1,
                };
                let mut item = m::item(&format!("Deep {depth}"), depth, true, Some(start));
                item["marginLeftPx"] = json!(32 * (depth + 1));
                item
            })
            .collect();
        let mut sibling = m::item("Deep sibling", 9, true, None);
        sibling["marginLeftPx"] = json!(320);
        paragraphs.push(sibling);
        let mut list = m::fragment("body:5", json!({"kind":"text","paragraphs":paragraphs}));
        list["rect"] = json!({"x":20.125,"y":440,"w":600.5,"h":380});
        let mut hidden = m::fragment("body:6", json!({"kind":"hidden"}));
        hidden["rect"] = Value::Null;
        page["slots"][1]["fragments"]
            .as_array_mut()
            .unwrap()
            .extend([list, hidden]);
        let mut links = m::paragraph("");
        let mut external = m::run("External");
        external["href"] = json!("https://example.test/");
        let mut plain = m::run("Plain");
        plain["href"] = json!("ftp://example.test/file");
        let mut continued = m::run("Continuation.");
        continued["breakBefore"] = json!(1);
        links["runs"] = json!([external, m::run(" "), plain, continued]);
        let extras = [
            (
                "body:7",
                json!({"kind":"text","paragraphs":[links]}),
                850.0,
                65.0,
            ),
            (
                "body:8",
                json!({"kind":"text","paragraphs":[m::item("Bullet one.",0,false,None),m::item("Bullet two.",0,false,None)]}),
                940.0,
                62.0,
            ),
            ("body:9", m::text("Painted."), 1020.0, 31.0),
            (
                "body:10",
                json!({"kind":"raster","reason":{"kind":"table","reason":"clippedOrTransformed"}}),
                1080.0,
                80.0,
            ),
            (
                "body:11",
                json!({"kind":"raster","reason":{"kind":"fragment","reason":{"kind":"rightToLeft"}}}),
                1200.0,
                31.0,
            ),
        ];
        for (id, content, y, h) in extras {
            let mut fragment = m::fragment(id, content);
            fragment["rect"] = json!({"x":20.125,"y":y,"w":600.5,"h":h});
            if id == "body:9" {
                fragment["decorations"] = json!([
                    {"radiusPx":8,"rect":{"x":30,"y":1020,"w":40,"h":20},"fill":m::color(51,85,119,1.0),"border":null},
                    {"radiusPx":0,"rect":{"x":80,"y":1020,"w":40,"h":20},"fill":m::color(119,85,51,1.0),"border":null}
                ]);
            }
            page["slots"][1]["fragments"]
                .as_array_mut()
                .unwrap()
                .push(fragment);
        }
        if step == 1 {
            let mut later = m::fragment("body:12", m::text("Later."));
            later["rect"] = json!({"x":20.125,"y":1300,"w":600.5,"h":31});
            page["slots"][1]["fragments"]
                .as_array_mut()
                .unwrap()
                .push(later);
        }
        page["slots"][3]["fragments"][0]["content"]["crop"] =
            json!({"l":0.25,"t":0.0,"r":0.25,"b":0.0});
        page["slots"][3]["fragments"][1]["content"]["cornerRadius"] = json!({"px":8.0});
        let mut empty = m::fragment(
            "empty:0",
            json!({"kind":"text","paragraphs":[],"textEndPx":0}),
        );
        empty["rect"] = Value::Null;
        page["slots"]
            .as_array_mut()
            .unwrap()
            .push(m::slot("empty", vec![empty]));
        let mut page_groups = vec![
            vec!["title:0"],
            vec!["body:0"],
            vec!["body:1"],
            vec!["body:2"],
            vec!["body:3"],
            vec!["body:4", "body:5", "body:7", "body:8", "body:9"],
            vec!["body:10"],
            vec!["body:11"],
        ];
        if step == 1 {
            page_groups.push(vec!["body:12"]);
        }
        page_groups.extend([vec!["code:0"], vec!["code:1"]]);
        for id in [
            "image:0", "image:1", "image:2", "image:3", "image:4", "image:5", "image:6", "empty:0",
        ] {
            page_groups.push(vec![id]);
        }
        groups.push(
            page_groups
                .into_iter()
                .map(|group| group.into_iter().map(str::to_owned).collect())
                .collect(),
        );
        let mut animated = m::fragment(
            "image:6",
            json!({"kind":"picture","src":gif_src.as_str(),"opacity":1.0,"crop":null,"cornerRadius":{"px":0}}),
        );
        animated["rect"] = json!({"x":900,"y":500,"w":100,"h":50});
        page["slots"][3]["fragments"]
            .as_array_mut()
            .unwrap()
            .push(animated);
        page["slots"]
            .as_array_mut()
            .unwrap()
            .push(m::slot("aside", vec![]));
        page["pageNumber"] = number("1");
        pages.push(page);
    }
    let mut whole = json!({"key":"whole","step":0,"rootStyle":m::root_style(),"pageNumber":number("2"),"slots":[m::slot("title", vec![m::fragment("title:0",json!({"kind":"slotRaster"})),m::fragment("title:1",json!({"kind":"slotRaster"}))]),m::slot("aside",vec![])]});
    whole["slots"][0]["raster"] = json!({"rect":m::rect(),"reasons":[{"fragment":"title:1","reason":{"kind":"inlineMidLineWrap"}}]});
    for fragment in whole["slots"][0]["fragments"].as_array_mut().unwrap() {
        fragment["rect"] = Value::Null;
    }
    pages.push(whole);
    groups.push(vec![vec!["title:0".into(), "title:1".into()]]);
    let hidden_lines = BTreeMap::from([(
        ("total".into(), "body:6".into()),
        source.lines().position(|line| line == "Hidden.").unwrap() + 1,
    )]);
    complete_fixture(
        &deck,
        m::measurement(pages),
        source,
        groups,
        BTreeMap::from([("total".into(), "Speaker note.".into())]),
        false,
        hidden_lines,
    )
}

pub fn automatic_totality_fixture() -> Result<TotalityFixture> {
    let source = "---\npage_numbers: current\n---\n<!-- {\"key\":\"automatic\",\"layout\":\"small\"} -->\n# Automatic\n".to_owned();
    let layout = r#"<section><slot name="title" accepts="inline" arity="1"></slot></section>"#;
    let deck = m::render_with_layout_sources(&source, "", &[("small", layout)]);
    let measured = m::measurement(vec![
        json!({"key":"automatic","step":0,"rootStyle":m::root_style(),"pageNumber":number("1"),"slots":[m::slot("title",vec![m::fragment("title:0",m::text("Automatic"))])]}),
    ]);
    complete_fixture(
        &deck,
        measured,
        source,
        vec![vec![vec!["title:0".into()]]],
        BTreeMap::new(),
        true,
        BTreeMap::new(),
    )
}

fn complete_fixture(
    deck: &peitho_core::Deck<peitho_core::Rendered>,
    measured: ExportMeasurement,
    source: String,
    groups: Vec<Vec<Vec<String>>>,
    notes: BTreeMap<String, String>,
    automatic_numbers: bool,
    hidden_lines: BTreeMap<(String, String), usize>,
) -> Result<TotalityFixture> {
    let plan = peitho_core::export::measured::test_support::capture_plan(
        validate_measurement(deck, &measured)?,
        1.0,
    )?;
    let mut results = m::capture_results(&plan);
    for report in results.fonts.values_mut() {
        for font in &mut report.fonts {
            font.font.family = ("Helvetica").into();
            font.font.custom = false;
        }
    }
    for (id, background) in &mut results.backgrounds {
        background.png = m::capture_png_color(
            1280,
            720,
            false,
            if id.key == "total" && id.step == 0 {
                [230, 240, 250, 255]
            } else {
                [255; 4]
            },
        );
        background.diagnostics.clear();
        if id.key == "total" {
            background.diagnostics.push(
                peitho_core::export::measured::capture::ExportDecorationDiagnostic {
                    key: id.key.clone(),
                    step: id.step,
                    slot: Some("body".into()),
                    fragment: Some("body:0".into()),
                    kind: ExportDecorationKind::ClipText,
                    detail: None,
                },
            );
        }
    }
    // Read expectations from the capture response before any emitter runs.
    let backgrounds = measured
        .pages
        .iter()
        .map(|page| {
            results
                .backgrounds
                .iter()
                .find(|(id, _)| id.key == page.key && id.step == page.step)
                .unwrap()
                .1
                .png
                .bytes()
                .to_vec()
        })
        .collect();
    let captured = plan.complete(results)?;
    let rasters = measured
        .pages
        .iter()
        .map(|page| {
            captured
                .images()
                .rasters()
                .iter()
                .filter(|(id, _)| id.key == page.key && id.step == page.step)
                .map(|(id, raster)| {
                    let frame = raster.placement();
                    (
                        id.fragment.clone(),
                        (raster.png().bytes().to_vec(), frame_points(frame)),
                    )
                })
                .collect()
        })
        .collect();
    let mut assets: BTreeMap<_, _> = ["native.png", "same.png", "native.jpg", "native.gif"]
        .into_iter()
        .map(|name| (m::image_src(name), m::fixture_image_bytes(name)))
        .collect();
    let gif = animated_probe_gif();
    let gif_src = peitho_core::ResolvedImagePath::from_hashed_asset("animated.gif", &gif)?;
    assets.insert(gif_src.as_str().to_owned(), gif);
    let images = ImageBytes::load(&captured, |path| {
        assets
            .get(path.as_str())
            .cloned()
            .ok_or_else(|| std::io::Error::other("unexpected native asset"))
    })?;
    Ok(TotalityFixture {
        images,
        measured,
        source,
        assets,
        rasters,
        backgrounds,
        groups,
        notes,
        automatic_numbers,
        hidden_lines,
    })
}

fn number(text: &str) -> Value {
    json!({"rect":{"x":1100,"y":680,"w":100,"h":24},"text":{"prefix":"","number":text,"suffix":""},"style":m::style(),"align":"right","linePitchPx":24,"softWrapped":false})
}

// 1 CSS px = 9,525 EMU = 0.75 pt; round to whole EMU before dividing by 12,700.
fn px_points(px: f64) -> f64 {
    (px * 9525.0).round() / 12700.0
}

fn frame_points(frame: Rect) -> Value {
    json!({"position":{"x":px_points(frame.x),"y":px_points(frame.y)},"size":{"width":px_points(frame.w),"height":px_points(frame.h)}})
}

fn color_value(color: MeasuredColor) -> Value {
    // sRGB bytes become fractions; alpha is quantized to 1/100,000.
    json!({"rgba":{"color_space":"srgb","red":f64::from(color.r)/255.0,"green":f64::from(color.g)/255.0,"blue":f64::from(color.b)/255.0,"alpha":(color.a*100_000.0).round()/100_000.0}})
}

fn paragraph_text(paragraph: &MeasuredParagraph) -> String {
    paragraph
        .runs
        .iter()
        .map(|run| format!("{}{}", "\u{2028}".repeat(run.break_before), run.text))
        .collect()
}

fn written_paragraph_text(paragraph: &Value) -> Result<String> {
    paragraph["contents"]
        .as_array()
        .ok_or("missing paragraph contents")?
        .iter()
        .map(|part| {
            part["run"]["string"]
                .as_str()
                .or_else(|| part["hyperlink"]["run"]["string"].as_str())
                .map(str::to_owned)
                .ok_or_else(|| "missing written text".into())
        })
        .collect()
}

/// Match every output object, in order, to authored input groups or paint.
/// Text is compared per object, including table rich text, rather than as a page
/// multiset. No emitter IR, model, or formatter supplies these expectations.
pub fn assert_retained_content_accounted_for(
    package: &KeyxPackage,
    fixture: &TotalityFixture,
    diagnostics: &[KeyxDiagnostic],
) -> Result<()> {
    use peitho_core::export::measured::measure::MeasurementLocation;
    assert_eq!(package.slide_count(), fixture.measured.pages.len());
    assert_eq!(fixture.groups.len(), fixture.measured.pages.len());
    for (index, page) in fixture.measured.pages.iter().enumerate() {
        let slide = &package.main["slides"][index];
        let all_objects = slide["contents"]
            .as_array()
            .ok_or("missing slide objects")?;
        let mut objects = all_objects.iter();
        let fragments: BTreeMap<_, _> = page
            .slots
            .iter()
            .flat_map(|slot| {
                slot.fragments
                    .iter()
                    .map(move |fragment| (fragment.id.as_str(), (slot, fragment)))
            })
            .collect();
        let mut accounted = BTreeSet::new();
        // The complete paint prefix is checked before content, in input order.
        for (slot, fragment) in page
            .slots
            .iter()
            .flat_map(|slot| slot.fragments.iter().map(move |fragment| (slot, fragment)))
        {
            let mut paints = Vec::new();
            if fragment.r#box.ownership == DecorationOwnership::Shape
                && (fragment.r#box.fill.is_some() || fragment.r#box.border.is_some())
            {
                paints.push((
                    fragment.rect.ok_or("missing box paint frame")?,
                    fragment.r#box.fill,
                    fragment.r#box.border.as_ref(),
                    fragment.r#box.radius_px,
                ));
            }
            paints.extend(fragment.decorations.iter().map(|decoration| {
                (
                    decoration.rect,
                    decoration.fill,
                    decoration.border.as_ref(),
                    decoration.radius_px,
                )
            }));
            for (rect, fill, border, radius) in paints {
                let object = objects.next().ok_or("missing native paint object")?;
                let shape = &object["object"]["shape"];
                assert!(
                    shape.is_object(),
                    "page {index}, {}: native paint disappeared",
                    fragment.id
                );
                // A native stroke is centered, so inset its path by half the
                // CSS border width before converting the fixture's own rect.
                let width = border.map_or(0.0, |border| border.width_px);
                let frame = Rect {
                    x: rect.x + width / 2.0,
                    y: rect.y + width / 2.0,
                    w: rect.w - width,
                    h: rect.h - width,
                };
                assert_eq!(
                    shape["geometry"],
                    frame_points(frame),
                    "page {index}, {}: native paint placement changed",
                    fragment.id
                );
                let fill = fill.map(|color| json!({"color":color_value(color)}));
                assert_eq!(
                    shape.get("fill"),
                    fill.as_ref(),
                    "page {index}, {}: native paint fill changed",
                    fragment.id
                );
                let stroke = border.map_or_else(
                    || json!("empty"),
                    |border| {
                        json!({"line":{"color":color_value(border.color),"width":px_points(border.width_px),"pattern":"solid"}})
                    },
                );
                assert_eq!(
                    shape["stroke"], stroke,
                    "page {index}, {}: native paint stroke changed",
                    fragment.id
                );
                assert_eq!(
                    shape.get("path").is_some(),
                    radius > 0.0,
                    "page {index}, {}: rounded/rectangular paint changed",
                    fragment.id
                );
                // Ownership is assigned only after this output shape is checked.
                accounted.insert((slot.name.as_str(), fragment.id.as_str()));
            }
        }
        let mut expected_text_objects = usize::from(page.page_number.is_some());
        for ids in &fixture.groups[index] {
            let group = ids
                .iter()
                .map(|id| {
                    fragments
                        .get(id.as_str())
                        .copied()
                        .ok_or_else(|| "input group names an absent fragment".into())
                })
                .collect::<Result<Vec<_>>>()?;
            let (slot, first) = group.first().copied().ok_or("empty input group")?;
            if group.iter().all(|(_, fragment)| matches!(&fragment.content, MeasuredContent::Text { paragraphs, .. } if paragraphs.is_empty()) && fragment.rect.is_none()) {
                // This retained, paragraph-free placeholder has no object.
                continue;
            }
            let object = objects.next().ok_or("missing retained content object")?;
            match &first.content {
                MeasuredContent::Text { .. } => {
                    expected_text_objects += 1;
                    let expected = group
                        .iter()
                        .map(|(_, fragment)| match &fragment.content {
                            MeasuredContent::Text { paragraphs, .. } => {
                                Ok(paragraphs.iter().map(paragraph_text).collect::<Vec<_>>())
                            }
                            _ => Err("mixed native text input group".into()),
                        })
                        .collect::<Result<Vec<_>>>()?
                        .into_iter()
                        .flatten()
                        .collect::<Vec<_>>();
                    let actual = object["object"]["textbox"]["text"]["paragraphs"]
                        .as_array()
                        .ok_or("missing native text object")?
                        .iter()
                        .map(written_paragraph_text)
                        .collect::<Result<Vec<_>>>()?;
                    assert_eq!(
                        actual, expected,
                        "page {index}, {ids:?}: native text flow changed"
                    );
                }
                MeasuredContent::Table { rows, .. } => {
                    assert_eq!(group.len(), 1);
                    let table = &object["object"]["table"];
                    let actual_rows = table["content"].as_array().ok_or("missing native table")?;
                    assert_eq!(actual_rows.len(), rows.len());
                    for (actual_row, row) in actual_rows.iter().zip(rows) {
                        let cells = actual_row["cells"]
                            .as_array()
                            .ok_or("missing table cells")?;
                        assert_eq!(cells.len(), row.cells.len());
                        for (actual_cell, cell) in cells.iter().zip(&row.cells) {
                            let expected = if cell.paragraphs.is_empty() {
                                vec![String::new()]
                            } else {
                                cell.paragraphs.iter().map(paragraph_text).collect()
                            };
                            let actual = actual_cell["unformatted_value"]["rich_text"]
                                ["paragraphs"]
                                .as_array()
                                .ok_or("missing cell paragraphs")?
                                .iter()
                                .map(written_paragraph_text)
                                .collect::<Result<Vec<_>>>()?;
                            assert_eq!(
                                actual, expected,
                                "page {index}: table cell paragraph disappeared"
                            );
                            assert_eq!(
                                actual_cell["value"].as_str(),
                                Some(expected.join("\n").as_str())
                            );
                        }
                    }
                }
                MeasuredContent::Picture {
                    src,
                    crop,
                    corner_radius,
                    ..
                } => {
                    assert_eq!(group.len(), 1);
                    let picture = object["object"]
                        .get("image")
                        .or_else(|| object["object"].get("movie"))
                        .ok_or("missing native picture")?;
                    assert_eq!(
                        package.picture_bytes(picture)?,
                        fixture.assets[src],
                        "page {index}, {ids:?}: native picture changed"
                    );
                    let masked = crop.is_some() || corner_radius.px > 0.0;
                    assert_eq!(picture.get("mask").is_some(), masked);
                    if masked {
                        assert_eq!(
                            picture["mask"]["geometry"],
                            frame_points(first.rect.ok_or("missing masked picture frame")?)
                        );
                        assert_eq!(
                            picture["mask"].get("path").is_some(),
                            corner_radius.px > 0.0
                        );
                    } else {
                        assert_eq!(
                            picture["geometry"],
                            frame_points(first.rect.ok_or("missing native picture frame")?),
                            "page {index}, {ids:?}: native picture placement changed"
                        );
                    }
                }
                MeasuredContent::Raster { .. } | MeasuredContent::SlotRaster => {
                    let id = if slot.raster.is_some() {
                        slot.name.as_str()
                    } else {
                        first.id.as_str()
                    };
                    let (bytes, frame) = fixture.rasters[index]
                        .get(id)
                        .ok_or("missing expected capture")?;
                    let picture = &object["object"]["image"];
                    assert_eq!(
                        package.picture_bytes(picture)?,
                        bytes,
                        "page {index}, {ids:?}: captured pixels changed"
                    );
                    assert_eq!(
                        &picture["geometry"], frame,
                        "page {index}, {ids:?}: capture placement changed"
                    );
                }
                MeasuredContent::Hidden => {
                    return Err("hidden fragment cannot name an output group".into())
                }
            }
            for (slot, fragment) in group {
                accounted.insert((slot.name.as_str(), fragment.id.as_str()));
            }
        }
        if let Some(number) = &page.page_number {
            let object = objects.next().ok_or("missing page number object")?;
            let automatic = object["placeholder_info"]["defined"]["kind"] == "slide_number";
            assert_eq!(
                automatic, fixture.automatic_numbers,
                "page {index}: page number path changed"
            );
            let paragraphs = object["object"]["textbox"]["text"]["paragraphs"]
                .as_array()
                .ok_or("missing page number paragraphs")?;
            let actual = paragraphs
                .iter()
                .map(written_paragraph_text)
                .collect::<Result<Vec<_>>>()?;
            let expected = if fixture.automatic_numbers {
                assert_eq!(number.text.prefix, "");
                assert_eq!(number.text.number, (index + 1).to_string());
                assert_eq!(object["placeholder_info"]["defined"]["is_visible"], true);
                number.text.suffix.clone()
            } else {
                format!(
                    "{}{}{}",
                    number.text.prefix, number.text.number, number.text.suffix
                )
            };
            assert_eq!(
                actual,
                [expected],
                "page {index}: measured page number disappeared"
            );
        }
        // This bijection leaves no output object that could belong to hidden
        // or empty input. Each match above records only checked visible origins.
        assert!(
            objects.next().is_none(),
            "page {index}: an unaccounted object was exported"
        );
        assert_eq!(
            all_objects
                .iter()
                .filter(|object| object["object"].get("textbox").is_some())
                .count(),
            expected_text_objects,
            "page {index}: native text object count changed"
        );
        for slot in &page.slots {
            for fragment in &slot.fragments {
                let origin = (slot.name.as_str(), fragment.id.as_str());
                match &fragment.content {
                    MeasuredContent::Hidden => {
                        assert!(
                            !accounted.contains(&origin),
                            "page {index}, {origin:?}: hidden input has an output object"
                        );
                        let first_step = fixture
                            .measured
                            .pages
                            .iter()
                            .filter(|candidate| {
                                candidate.key == page.key
                                    && candidate.slots.iter().any(|s| {
                                        s.name == slot.name
                                            && s.fragments.iter().any(|f| {
                                                f.id == fragment.id
                                                    && matches!(f.content, MeasuredContent::Hidden)
                                            })
                                    })
                            })
                            .map(|candidate| candidate.step)
                            .min()
                            .ok_or("hidden input has no first step")?;
                        let location = MeasurementLocation::Fragment {
                            key: page.key.clone(),
                            step: first_step,
                            slot: slot.name.clone(),
                            fragment: fragment.id.clone(),
                            line: Some(
                                *fixture
                                    .hidden_lines
                                    .get(&(page.key.clone(), fragment.id.clone()))
                                    .ok_or("hidden input needs its source line")?,
                            ),
                        };
                        assert!(diagnostics.iter().any(|fact| matches!(fact, KeyxDiagnostic::Shared(CaptureDiagnostic { location: actual, kind: DiagnosticKind::HiddenFragment }) if actual == &location)), "{location}: missing hidden-content diagnostic");
                    }
                    MeasuredContent::Text { paragraphs, .. }
                        if paragraphs.is_empty() && fragment.rect.is_none() =>
                    {
                        assert!(
                            !accounted.contains(&origin),
                            "page {index}, {origin:?}: empty input has an output object"
                        );
                    }
                    _ => assert!(
                        accounted.contains(&origin),
                        "page {index}, {origin:?}: retained input has no output object"
                    ),
                }
            }
        }
        assert_eq!(
            package.note_text(index)?.as_ref(),
            fixture.notes.get(&page.key),
            "page {index}: speaker note disappeared"
        );
        let background = slide.get("background").unwrap_or_else(|| {
            package.main["theme"]["slide_layouts"]
                .as_array()
                .unwrap()
                .iter()
                .find(|layout| layout["identifier"] == slide["layout"])
                .unwrap()
                .get("background")
                .unwrap()
        });
        assert_eq!(
            package.picture_bytes(&background["standard"]["image"])?,
            fixture.backgrounds[index]
        );
    }
    Ok(())
}

pub fn expected_keynote_diagnostics(fixture: &TotalityFixture) -> Vec<KeyxDiagnostic> {
    use peitho_core::export::measured::measure::{
        FragmentRasterReason, MeasurementLocation, SlotRasterReason,
    };
    let fragment = |slot: &str, id: &str, needle: &str| MeasurementLocation::Fragment {
        key: "total".into(),
        step: 0,
        slot: slot.into(),
        fragment: id.into(),
        line: Some(
            fixture
                .source
                .lines()
                .position(|line| line.starts_with(needle))
                .unwrap()
                + 1,
        ),
    };
    let mut expected = [
        CaptureDiagnostic {
            location: fragment("body", "body:3", "```math"),
            kind: DiagnosticKind::RasterizedFragment { reason: None },
        },
        CaptureDiagnostic {
            location: fragment("body", "body:6", "Hidden."),
            kind: DiagnosticKind::HiddenFragment,
        },
        CaptureDiagnostic {
            location: fragment("body", "body:7", "[External]"),
            kind: DiagnosticKind::PlainTextLink {
                href: "ftp://example.test/file".into(),
                reason: peitho_core::export::measured::links::PlainTextReason::UnsupportedScheme,
            },
        },
        CaptureDiagnostic {
            location: fragment("body", "body:10", "| Raster head |"),
            kind: DiagnosticKind::RasterizedTable {
                reason:
                    peitho_core::export::measured::measure::TableRasterReason::ClippedOrTransformed,
            },
        },
        CaptureDiagnostic {
            location: fragment("body", "body:11", "Raster text."),
            kind: DiagnosticKind::RasterizedFragment {
                reason: Some(FragmentRasterReason::RightToLeft),
            },
        },
        CaptureDiagnostic {
            location: fragment("image", "image:3", "![SVG](converted.svg)"),
            kind: DiagnosticKind::RasterizedFragment { reason: None },
        },
        CaptureDiagnostic {
            location: fragment("image", "image:4", "![WebP](converted.webp)"),
            kind: DiagnosticKind::RasterizedFragment { reason: None },
        },
        CaptureDiagnostic {
            location: MeasurementLocation::Slot {
                key: "whole".into(),
                step: 0,
                slot: "title".into(),
            },
            kind: DiagnosticKind::RasterizedSlot {
                reasons: vec![SlotRasterReason {
                    fragment: "title:1".into(),
                    reason: FragmentRasterReason::InlineMidLineWrap,
                }],
            },
        },
        CaptureDiagnostic {
            location: fragment("body", "body:0", "Before."),
            kind: DiagnosticKind::Decoration {
                kind: ExportDecorationKind::ClipText,
                detail: None,
            },
        },
        CaptureDiagnostic {
            location: MeasurementLocation::Deck,
            kind: DiagnosticKind::UnfilledSlot {
                layout: "mixed".into(),
                slot: "empty".into(),
            },
        },
        CaptureDiagnostic {
            location: MeasurementLocation::Deck,
            kind: DiagnosticKind::UnfilledSlot {
                layout: "mixed".into(),
                slot: "aside".into(),
            },
        },
        CaptureDiagnostic {
            location: MeasurementLocation::Deck,
            kind: DiagnosticKind::UnfilledSlot {
                layout: "inline".into(),
                slot: "aside".into(),
            },
        },
        CaptureDiagnostic {
            location: fragment("body", "body:5", "1. Deep 0"),
            kind: DiagnosticKind::ListLevelClamped { list: 9 },
        },
        CaptureDiagnostic {
            location: fragment("body", "body:5", "1. Deep 0"),
            kind: DiagnosticKind::ListLevelClamped { list: 10 },
        },
    ]
    .into_iter()
    .map(KeyxDiagnostic::Shared)
    .collect::<Vec<_>>();
    for row in 1..=2 {
        for column in 1..=2 {
            expected.push(KeyxDiagnostic::Keynote(
                peitho_core::keyx::test_support::cell_padding_diagnostic(
                    fragment("body", "body:1", "| Head | Other |"),
                    row,
                    column,
                    &[(CellSide::Left, 52_388), (CellSide::Right, 4_762)],
                ),
            ));
        }
    }
    expected
}
