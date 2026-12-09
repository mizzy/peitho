//! Retained inputs and independent accounting for the public Keynote builder.

use std::collections::BTreeMap;

use super::*;
use crate::source_support as m;
use peitho_core::{
    keyx::{CellSide, KeyxDiagnostic},
    pptx::{
        capture::{CaptureDiagnostic, CapturePlan, DiagnosticKind, PptxDecorationKind},
        design::Typeface,
        measure::{
            validate_measurement, DecorationOwnership, MeasuredContent, MeasuredParagraph,
            PptxMeasurement,
        },
        test_support::CapturePlanTestExt,
        ImageBytes,
    },
};

pub struct TotalityFixture {
    pub images: ImageBytes,
    pub measured: PptxMeasurement,
    pub source: String,
    assets: BTreeMap<String, Vec<u8>>,
    rasters: Vec<Vec<(Vec<u8>, Value)>>,
    backgrounds: Vec<Vec<u8>>,
}

pub fn totality_fixture() -> Result<TotalityFixture> {
    let list: String = (0..10)
        .map(|depth| format!("{}1. Deep {depth}\n", "    ".repeat(depth)))
        .collect();
    let source = format!("---\npublic_reveal: steps\npage_numbers: current\n---\n<!-- {{\"key\":\"total\",\"layout\":\"mixed\"}} -->\n{}\n![Animated](animated.gif)\n\n{list}\nHidden.\n\n::: {{reveal}}\n\nLater.\n\n:::\n\n<!-- Speaker note. -->\n\n---\n\n<!-- {{\"key\":\"whole\",\"layout\":\"inline\"}} -->\n::: {{slot=title}}\n\n# First\n\n## Second\n\n:::\n", m::MIXED);
    let mixed = r#"<section><slot name="title" accepts="inline" arity="1"></slot><slot name="body" accepts="blocks" arity="0..*"></slot><slot name="code" accepts="code" arity="0..*"></slot><slot name="image" accepts="image" arity="0..*"></slot><slot name="aside" accepts="blocks" arity="0..*"></slot></section>"#;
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
    for step in 0..=1 {
        let mut page = template.clone();
        page["key"] = json!("total");
        page["step"] = json!(step);
        // This fragment's gradient ink belongs to the background capture.
        page["slots"][1]["fragments"][0]["box"] = json!({"fill":m::color(200,210,220,1.0),"border":null,"radiusPx":0,"ownership":"background"});
        let paragraphs: Vec<_> = (0..10)
            .map(|depth| {
                let mut item = m::item(&format!("Deep {depth}"), depth, true, Some(1));
                item["marginLeftPx"] = json!(32 * (depth + 1));
                item
            })
            .collect();
        let mut list = m::fragment("body:5", json!({"kind":"text","paragraphs":paragraphs}));
        list["rect"] = json!({"x":20.125,"y":440,"w":600.5,"h":310});
        let mut hidden = m::fragment("body:6", json!({"kind":"hidden"}));
        hidden["rect"] = Value::Null;
        page["slots"][1]["fragments"]
            .as_array_mut()
            .unwrap()
            .extend([list, hidden]);
        if step == 1 {
            let mut later = m::fragment("body:7", m::text("Later."));
            later["rect"] = json!({"x":20.125,"y":760,"w":600.5,"h":31});
            page["slots"][1]["fragments"]
                .as_array_mut()
                .unwrap()
                .push(later);
        }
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
    let measured = m::measurement(pages);
    let plan = CapturePlan::new(validate_measurement(&deck, &measured)?, 1.0)?;
    let mut results = m::capture_results(&plan);
    for report in results.fonts.values_mut() {
        for font in &mut report.fonts {
            font.font.family = Typeface::new("Helvetica")?;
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
            background
                .diagnostics
                .push(peitho_core::pptx::capture::PptxDecorationDiagnostic {
                    key: id.key.clone(),
                    step: id.step,
                    slot: Some("body".into()),
                    fragment: Some("body:0".into()),
                    kind: PptxDecorationKind::ClipText,
                    detail: None,
                });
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
                .map(|(_, raster)| {
                    let frame = raster.placement();
                    (raster.png().bytes().to_vec(), frame_points(frame))
                })
                .collect()
        })
        .collect();
    let mut assets: BTreeMap<_, _> = ["native.png", "same.png", "native.jpg", "native.gif"]
        .into_iter()
        .map(|name| (m::image_src(name), m::fixture_image_bytes(name)))
        .collect();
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
    })
}

fn number(text: &str) -> Value {
    json!({"rect":{"x":1100,"y":680,"w":100,"h":24},"text":{"prefix":"","number":text,"suffix":""},"style":m::style(),"align":"right","linePitchPx":24,"softWrapped":false})
}

fn frame_points(frame: peitho_core::pptx::measure::Rect) -> Value {
    let pt = |n: f64| (n * 9525.0).round() / 12700.0;
    json!({"position":{"x":pt(frame.x),"y":pt(frame.y)},"size":{"width":pt(frame.w),"height":pt(frame.h)}})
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

/// Count input fragments and package objects separately. Expected text, tables,
/// media and captures come from the wire input/assets, never the emitter's IR
/// or diagnostics. Group counts are authored for this fixture's six text flows.
pub fn assert_retained_content_accounted_for(
    package: &KeyxPackage,
    fixture: &TotalityFixture,
) -> Result<()> {
    assert_eq!(package.slide_count(), fixture.measured.pages.len());
    let mut input_fragments = 0;
    let mut accounted_fragments = 0;
    let mut package_objects = 0;
    for (index, page) in fixture.measured.pages.iter().enumerate() {
        let slide = &package.main["slides"][index];
        let objects = slide["contents"]
            .as_array()
            .ok_or("missing slide objects")?;
        package_objects += objects.len();
        let mut expected_text = Vec::new();
        let mut expected_tables = Vec::new();
        let mut expected_pictures = Vec::new();
        let mut native_fragments = 0;
        let mut hidden = 0;
        let mut captured_fragments = 0;
        let mut expected_shapes = 0;
        for slot in &page.slots {
            for fragment in &slot.fragments {
                input_fragments += 1;
                if fragment.r#box.ownership == DecorationOwnership::Shape
                    && (fragment.r#box.fill.is_some() || fragment.r#box.border.is_some())
                {
                    expected_shapes += 1;
                }
                expected_shapes += fragment.decorations.len();
                match &fragment.content {
                    MeasuredContent::Text { paragraphs, .. } => {
                        assert!(
                            !paragraphs.is_empty(),
                            "this fixture expects every native fragment to have content"
                        );
                        native_fragments += 1;
                        expected_text.extend(paragraphs.iter().map(paragraph_text));
                    }
                    MeasuredContent::Table { rows, .. } => {
                        expected_tables.push(
                            rows.iter()
                                .map(|row| {
                                    row.cells
                                        .iter()
                                        .map(|cell| {
                                            cell.paragraphs
                                                .iter()
                                                .map(paragraph_text)
                                                .collect::<Vec<_>>()
                                                .join("\n")
                                        })
                                        .collect::<Vec<_>>()
                                })
                                .collect::<Vec<_>>(),
                        );
                    }
                    MeasuredContent::Picture { src, .. } => {
                        expected_pictures.push(fixture.assets[src].clone())
                    }
                    MeasuredContent::Raster { .. } | MeasuredContent::SlotRaster => {
                        captured_fragments += 1
                    }
                    MeasuredContent::Hidden => hidden += 1,
                }
            }
        }
        let native_paragraphs = expected_text.len();
        if let Some(number) = &page.page_number {
            expected_text.push(format!(
                "{}{}{}",
                number.text.prefix, number.text.number, number.text.suffix
            ));
        }
        let mut actual_text = Vec::new();
        let mut actual_tables = Vec::new();
        let mut actual_pictures = Vec::new();
        let mut actual_captures = Vec::new();
        let mut actual_shapes = 0;
        let mut text_objects = 0;
        for object in objects {
            let object = object["object"].as_object().ok_or("missing object")?;
            assert_eq!(object.len(), 1);
            let (kind, value) = object.iter().next().unwrap();
            match kind.as_str() {
                "textbox" => {
                    text_objects += 1;
                    for paragraph in value["text"]["paragraphs"]
                        .as_array()
                        .ok_or("missing text paragraphs")?
                    {
                        actual_text.push(written_paragraph_text(paragraph)?);
                    }
                }
                "table" => actual_tables.push(
                    value["content"]
                        .as_array()
                        .ok_or("missing table rows")?
                        .iter()
                        .map(|row| {
                            row["cells"]
                                .as_array()
                                .unwrap()
                                .iter()
                                .map(|cell| cell["value"].as_str().unwrap().to_owned())
                                .collect::<Vec<_>>()
                        })
                        .collect::<Vec<_>>(),
                ),
                "image" | "movie" => {
                    let bytes = package.picture_bytes(value)?.to_vec();
                    if fixture.rasters[index]
                        .iter()
                        .any(|(capture, _)| *capture == bytes)
                    {
                        actual_captures.push((bytes, value["geometry"].clone()));
                    } else {
                        actual_pictures.push(bytes);
                    }
                }
                "shape" => actual_shapes += 1,
                other => return Err(format!("unexpected retained object {other}").into()),
            }
        }
        expected_text.sort();
        actual_text.sort();
        expected_pictures.sort();
        actual_pictures.sort();
        let sort_captures = |items: &mut Vec<(Vec<u8>, Value)>| {
            items.sort_by_key(|(bytes, frame)| (bytes.clone(), frame.to_string()))
        };
        let mut expected_captures = fixture.rasters[index].clone();
        sort_captures(&mut expected_captures);
        sort_captures(&mut actual_captures);
        assert_eq!(
            actual_text, expected_text,
            "page {index}: retained native text disappeared"
        );
        assert_eq!(
            text_objects,
            if index < 2 { 7 } else { 1 },
            "page {index}: native text flow disappeared"
        );
        assert_eq!(
            actual_tables, expected_tables,
            "page {index}: retained table disappeared"
        );
        assert_eq!(
            actual_pictures, expected_pictures,
            "page {index}: native picture disappeared"
        );
        assert_eq!(
            actual_captures, expected_captures,
            "page {index}: raster or whole-slot picture disappeared"
        );
        assert_eq!(
            actual_shapes, expected_shapes,
            "page {index}: native paint disappeared"
        );
        assert_eq!(
            package.note_text(index)?.as_deref(),
            if index < 2 {
                Some("Speaker note.")
            } else {
                None
            }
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
        // Count output paragraphs/pictures independently, then normalize the
        // many-paragraph list and many-fragment whole-slot capture back to
        // input fragments. Hidden fragments are covered by the exact facts
        // vector asserted alongside this package check.
        let extra_paragraphs = native_paragraphs - native_fragments;
        let extra_slot_fragments = captured_fragments - expected_captures.len();
        accounted_fragments +=
            actual_text.len() - usize::from(page.page_number.is_some()) - extra_paragraphs
                + actual_tables.len()
                + actual_pictures.len()
                + actual_captures.len()
                + extra_slot_fragments
                + hidden;
    }
    assert_eq!(
        input_fragments, 37,
        "the input corpus must retain every fixture fragment"
    );
    assert_eq!(accounted_fragments, input_fragments);
    assert_eq!(
        package_objects, 38,
        "the independent object count includes grouped text, numbers and paint"
    );
    Ok(())
}

pub fn expected_keynote_diagnostics(fixture: &TotalityFixture) -> Vec<KeyxDiagnostic> {
    use peitho_core::pptx::measure::{FragmentRasterReason, MeasurementLocation, SlotRasterReason};
    let fragment = |slot: &str, id: &str, needle: &str| MeasurementLocation::Fragment {
        key: "total".into(),
        step: 0,
        slot: slot.into(),
        fragment: id.into(),
        line: Some(
            fixture
                .source
                .lines()
                .position(|line| line == needle)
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
                kind: PptxDecorationKind::ClipText,
                detail: None,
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
