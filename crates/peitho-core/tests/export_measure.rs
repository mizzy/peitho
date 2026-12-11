#![allow(clippy::result_large_err)]

use peitho_core::export::measured::test_support::CapturePlanTestExt;
use peitho_core::export::measured::test_support::PlannedCaptureTestExt;

use peitho_core::{
    export::measured::measure::{
        validate_measurement, ExportMeasurement, InvalidMeasurement, MeasuredContent,
        MeasurementLocation,
    },
    highlight::Highlighter,
    Deck, Rendered,
};
use serde_json::{json, Value};

#[path = "support/export_measure.rs"]
mod measurement_fixtures;
use measurement_fixtures::*;

use peitho_core::export::measured::capture::{
    CaptureOperation, DiagnosticKind, DiagnosticSeverity, ExportDecorationDiagnostic,
    ExportDecorationKind, FontScript, FontUsage, FontVariant,
};
use peitho_core::export::measured::links::{LinkTarget, PlainTextReason};

#[test]
fn export_decoration_radius_is_required_and_round_trips() {
    use peitho_core::export::measured::measure::MeasuredDecoration;
    let value = json!({"rect":rect(),"fill":color(17,34,51,1.0),"border":null,"radiusPx":12.5});
    let measured: MeasuredDecoration = serde_json::from_value(value.clone()).unwrap();
    assert_eq!(serde_json::to_value(measured).unwrap(), value);

    let mut missing = value.clone();
    missing.as_object_mut().unwrap().remove("radiusPx");
    let error = serde_json::from_value::<MeasuredDecoration>(missing).unwrap_err();
    assert!(
        error.to_string().contains("missing field `radiusPx`"),
        "{error}"
    );

    let mut unknown = value;
    unknown["radius"] = json!(12.5);
    assert!(serde_json::from_value::<MeasuredDecoration>(unknown).is_err());
}

#[test]
fn export_decoration_radius_rejects_negative_and_nonfinite_values_at_the_fragment() {
    use peitho_core::export::measured::measure::MeasuredDecoration;
    let deck = render(BASELINE);
    for radius in [-1.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let mut measured = baseline();
        let mut decoration: MeasuredDecoration = serde_json::from_value(json!({
            "rect":rect(),"fill":color(17,34,51,1.0),"border":null,"radiusPx":0
        }))
        .unwrap();
        decoration.radius_px = radius;
        measured.pages[0].slots[0].fragments[0]
            .decorations
            .push(decoration);
        let error = validate_measurement(&deck, &measured).unwrap_err();
        assert_eq!(
            error.message,
            "decoration radius must be finite and nonnegative"
        );
        assert_eq!(
            error.location,
            MeasurementLocation::Fragment {
                key: "intro".into(),
                step: 0,
                slot: "title".into(),
                fragment: "title:0".into(),
                line: Some(1)
            }
        );
    }
}

#[test]
fn export_page_number_requires_soft_wrapped() {
    use peitho_core::export::measured::measure::MeasuredPageNumber;
    let value = json!({"rect":rect(),"text":{"prefix":"","number":"1","suffix":""},
        "style":style(),"align":"right","linePitchPx":23.25});
    let error = serde_json::from_value::<MeasuredPageNumber>(value).unwrap_err();
    assert!(
        error.to_string().contains("missing field `softWrapped`"),
        "{error}"
    );
}

#[test]
fn export_displacement_is_tagged_and_absence_preserves_the_wire() {
    use peitho_core::export::measured::measure::MeasuredParagraph;
    let original = serde_json::to_value(
        serde_json::from_value::<MeasuredParagraph>(paragraph("Text")).unwrap(),
    )
    .unwrap();
    let measured: MeasuredParagraph = serde_json::from_value(original.clone()).unwrap();
    assert!(measured.displacement.is_none());
    assert_eq!(serde_json::to_value(measured).unwrap(), original);
    for displacement in [
        json!({"kind":"firstLineIndent", "px":40.125}),
        json!({"kind":"alignmentShift", "px":-12.25, "lineWidthPx":100.0}),
    ] {
        let mut value = original.clone();
        value["displacement"] = displacement;
        let measured: MeasuredParagraph = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(serde_json::to_value(measured).unwrap(), value);
    }
    for invalid in [
        json!({"kind":"firstLineIndent", "px":40, "lineWidthPx":100}),
        json!({"kind":"alignmentShift", "px":40}),
        json!({"kind":"firstLineIndent", "px":40, "alignmentShiftPx":20}),
        json!({"kind":"alignmentShift", "lineWidthPx":100}),
        json!({"kind":"unknown", "px":40}),
        json!({"px":40}),
        json!(40),
        json!([]),
    ] {
        let mut value = original.clone();
        value["displacement"] = invalid;
        assert!(serde_json::from_value::<MeasuredParagraph>(value).is_err());
    }
}

#[test]
fn export_first_line_indent_and_native_marker_cannot_share_marker_geometry() {
    let deck = render("# List\n\n- Item\n");
    let mut item = item("Item", 0, false, None);
    item["displacement"] = json!({"kind":"firstLineIndent", "px":24});
    let measured = measurement(vec![page(
        "list",
        0,
        vec![fragment(
            "body:0",
            json!({"kind":"text","paragraphs":[item]}),
        )],
        vec![],
    )]);
    let error = validate_measurement(&deck, &measured).unwrap_err();
    assert!(error.message.contains("first-line indent"), "{error}");
    assert!(matches!(
        error.location,
        MeasurementLocation::Fragment { .. }
    ));
}

#[test]
fn export_first_line_indent_rejects_nonfinite_and_nonleft_measurements_at_the_fragment() {
    use peitho_core::export::measured::measure::TextAlign;
    let deck = render(BASELINE);
    for (indent, align, message) in [
        (f64::NAN, TextAlign::Left, "must be finite"),
        (f64::INFINITY, TextAlign::Left, "must be finite"),
        (f64::NEG_INFINITY, TextAlign::Left, "must be finite"),
        (12.0, TextAlign::Right, "requires left alignment"),
        (12.0, TextAlign::Center, "requires left alignment"),
    ] {
        let mut measured = baseline();
        let MeasuredContent::Text { paragraphs, .. } =
            &mut measured.pages[0].slots[0].fragments[0].content
        else {
            panic!("text fixture")
        };
        paragraphs[0].displacement = Some(
            peitho_core::export::measured::measure::ParagraphDisplacement::FirstLineIndent {
                px: indent,
            },
        );
        paragraphs[0].align = align;
        let error = validate_measurement(&deck, &measured).unwrap_err();
        assert!(
            error.message.contains("first-line indent") && error.message.contains(message),
            "{error}"
        );
        assert!(matches!(
            error.location,
            MeasurementLocation::Fragment { .. }
        ));
    }
}

#[test]
fn export_alignment_displacement_rechecks_the_measured_line_against_its_column() {
    let deck = render(BASELINE);
    for (align, shift, width, wrapped, message) in [
        ("center", 20.0, 100.0, false, None),
        ("right", -40.0, 100.0, false, None),
        (
            "center",
            400.0,
            100.0,
            false,
            Some("outside the paragraph column"),
        ),
        (
            "right",
            1.0,
            100.0,
            false,
            Some("outside the paragraph column"),
        ),
        (
            "right",
            -600.0,
            100.0,
            false,
            Some("outside the paragraph column"),
        ),
        (
            "left",
            20.0,
            100.0,
            false,
            Some("single unwrapped center/right line"),
        ),
        (
            "center",
            20.0,
            100.0,
            true,
            Some("single unwrapped center/right line"),
        ),
        ("center", 20.0, 0.0, false, Some("alignment line width")),
    ] {
        let mut value = serde_json::to_value(baseline()).unwrap();
        let p = &mut value["pages"][0]["slots"][0]["fragments"][0]["content"]["paragraphs"][0];
        p["align"] = json!(align);
        p["softWrapped"] = json!(wrapped);
        p["displacement"] = json!({"kind":"alignmentShift", "px":shift, "lineWidthPx":width});
        let measured: ExportMeasurement = serde_json::from_value(value).unwrap();
        match message {
            None => {
                validate_measurement(&deck, &measured).unwrap();
            }
            Some(message) => {
                let error = validate_measurement(&deck, &measured).unwrap_err();
                assert!(error.message.contains(message), "{error}");
                assert!(matches!(
                    error.location,
                    MeasurementLocation::Fragment { .. }
                ));
            }
        }
    }
}

#[test]
fn export_first_line_indent_rechecks_column_bounds() {
    let deck = render(BASELINE);
    for indent in [600.0 + 2.0 / 64.0, 1000.0] {
        let mut value = serde_json::to_value(baseline()).unwrap();
        value["pages"][0]["slots"][0]["fragments"][0]["content"]["paragraphs"][0]["displacement"] =
            json!({"kind":"firstLineIndent", "px":indent});
        let measured: ExportMeasurement = serde_json::from_value(value).unwrap();
        let error = validate_measurement(&deck, &measured).unwrap_err();
        assert!(
            error.message.contains("outside the paragraph column"),
            "{error}"
        );
    }
}

#[test]
fn export_displacement_column_boundaries_allow_one_chrome_layout_unit() {
    use peitho_core::export::measured::measure::{ParagraphDisplacement, TextAlign};
    let deck = render(BASELINE);
    for excess in [0.0, 1.0 / 128.0, 1.0 / 64.0, 2.0 / 64.0] {
        // Reconstructing the column from body width and margins can cross the
        // page's exact indent bound by one layout unit. Alignment also permits
        // that unit on either edge after reconstructing the measured anchor.
        for (align, displacement) in [
            (
                TextAlign::Left,
                ParagraphDisplacement::FirstLineIndent { px: 600.0 + excess },
            ),
            (
                TextAlign::Center,
                ParagraphDisplacement::AlignmentShift {
                    px: -250.0 - excess,
                    line_width_px: 100.0,
                },
            ),
            (
                TextAlign::Center,
                ParagraphDisplacement::AlignmentShift {
                    px: 250.0 + excess,
                    line_width_px: 100.0,
                },
            ),
            (
                TextAlign::Right,
                ParagraphDisplacement::AlignmentShift {
                    px: -500.0 - excess,
                    line_width_px: 100.0,
                },
            ),
            (
                TextAlign::Center,
                ParagraphDisplacement::AlignmentShift {
                    px: -50.0,
                    line_width_px: 500.0 + 2.0 * excess,
                },
            ),
        ] {
            let mut measured = baseline();
            let MeasuredContent::Text { paragraphs, .. } =
                &mut measured.pages[0].slots[0].fragments[0].content
            else {
                panic!("text fixture")
            };
            let p = &mut paragraphs[0];
            p.align = align;
            p.soft_wrapped = false;
            p.displacement = Some(displacement);
            let result = validate_measurement(&deck, &measured);
            if excess <= 1.0 / 64.0 {
                result.unwrap();
            } else {
                let error = result.unwrap_err();
                assert!(
                    error.message.contains("outside the paragraph column"),
                    "{error}"
                );
            }
        }
    }
}

#[test]
fn export_alignment_displacement_rejects_nonfinite_values_and_zero() {
    use peitho_core::export::measured::measure::TextAlign;
    let deck = render(BASELINE);
    for (shift, width, message) in [
        (f64::NAN, 100.0, "alignment shift must be finite"),
        (f64::INFINITY, 100.0, "alignment shift must be finite"),
        (f64::NEG_INFINITY, 100.0, "alignment shift must be finite"),
        (20.0, f64::NAN, "alignment line width must be finite"),
        (20.0, f64::INFINITY, "alignment line width must be finite"),
        (
            20.0,
            f64::NEG_INFINITY,
            "alignment line width must be finite",
        ),
        (0.0, 100.0, "omit zero displacement"),
    ] {
        let mut measured = baseline();
        let MeasuredContent::Text { paragraphs, .. } =
            &mut measured.pages[0].slots[0].fragments[0].content
        else {
            panic!("text fixture")
        };
        paragraphs[0].align = TextAlign::Center;
        paragraphs[0].displacement = Some(
            peitho_core::export::measured::measure::ParagraphDisplacement::AlignmentShift {
                px: shift,
                line_width_px: width,
            },
        );
        let error = validate_measurement(&deck, &measured).unwrap_err();
        assert!(error.message.contains(message), "{error}");
        assert!(matches!(
            error.location,
            MeasurementLocation::Fragment { .. }
        ));
    }
}

#[test]
fn export_displacement_rejects_zero_with_the_shared_layout_unit_tolerance() {
    use peitho_core::export::measured::measure::{ParagraphDisplacement, TextAlign};
    const TEXT_END_TOLERANCE_PX: f64 = 1.0 / 64.0;
    let deck = render(BASELINE);
    for px in [
        0.0,
        -0.0,
        TEXT_END_TOLERANCE_PX / 2.0,
        TEXT_END_TOLERANCE_PX,
        -TEXT_END_TOLERANCE_PX / 2.0,
        -TEXT_END_TOLERANCE_PX,
    ] {
        for shift in [false, true] {
            let mut measured = baseline();
            let MeasuredContent::Text { paragraphs, .. } =
                &mut measured.pages[0].slots[0].fragments[0].content
            else {
                panic!("text fixture")
            };
            let p = &mut paragraphs[0];
            p.align = if shift {
                TextAlign::Center
            } else {
                TextAlign::Left
            };
            p.displacement = Some(if shift {
                ParagraphDisplacement::AlignmentShift {
                    px,
                    line_width_px: 100.0,
                }
            } else {
                ParagraphDisplacement::FirstLineIndent { px }
            });
            let error = validate_measurement(&deck, &measured).unwrap_err();
            assert!(
                error.message.contains("omit zero displacement"),
                "{px}, {shift}: {error}"
            );
        }
    }
}

#[test]
fn export_displacement_rejects_invalid_values_and_frameless_fragments() {
    use peitho_core::export::measured::measure::{ParagraphDisplacement, TextAlign};
    let deck = render(BASELINE);
    for (displacement, align, wrapped, forced, message) in [
        (
            ParagraphDisplacement::FirstLineIndent { px: -1.0 },
            TextAlign::Left,
            false,
            false,
            "must be positive",
        ),
        (
            ParagraphDisplacement::FirstLineIndent { px: f64::NAN },
            TextAlign::Left,
            false,
            false,
            "must be finite",
        ),
        (
            ParagraphDisplacement::FirstLineIndent { px: 20.0 },
            TextAlign::Justify,
            false,
            false,
            "requires left alignment",
        ),
        (
            ParagraphDisplacement::AlignmentShift {
                px: 20.0,
                line_width_px: 100.0,
            },
            TextAlign::Left,
            false,
            false,
            "single unwrapped center/right line",
        ),
        (
            ParagraphDisplacement::AlignmentShift {
                px: 20.0,
                line_width_px: 100.0,
            },
            TextAlign::Justify,
            false,
            false,
            "single unwrapped center/right line",
        ),
        (
            ParagraphDisplacement::AlignmentShift {
                px: 20.0,
                line_width_px: 100.0,
            },
            TextAlign::Center,
            true,
            false,
            "single unwrapped center/right line",
        ),
        (
            ParagraphDisplacement::AlignmentShift {
                px: 20.0,
                line_width_px: 100.0,
            },
            TextAlign::Right,
            false,
            true,
            "single unwrapped center/right line",
        ),
        (
            ParagraphDisplacement::AlignmentShift {
                px: 20.0,
                line_width_px: -1.0,
            },
            TextAlign::Center,
            false,
            false,
            "line width must be finite and positive",
        ),
        (
            ParagraphDisplacement::AlignmentShift {
                px: f64::INFINITY,
                line_width_px: 100.0,
            },
            TextAlign::Center,
            false,
            false,
            "shift must be finite",
        ),
        (
            ParagraphDisplacement::AlignmentShift {
                px: 20.0,
                line_width_px: f64::NAN,
            },
            TextAlign::Center,
            false,
            false,
            "line width must be finite",
        ),
    ] {
        for frameless in [false, true] {
            let mut measured = baseline();
            let fragment = &mut measured.pages[0].slots[0].fragments[0];
            if frameless {
                fragment.rect = None;
            }
            let MeasuredContent::Text { paragraphs, .. } = &mut fragment.content else {
                panic!("text fixture")
            };
            let p = &mut paragraphs[0];
            p.displacement = Some(displacement);
            p.align = align;
            p.soft_wrapped = wrapped;
            if forced {
                p.runs[0].break_before = 1;
            }
            let error = validate_measurement(&deck, &measured).unwrap_err();
            assert!(
                error.message.contains(if frameless {
                    "frameless text must have no paragraph positions and a zero text end"
                } else {
                    message
                }),
                "{displacement:?}, frameless={frameless}: {error}"
            );
            assert!(matches!(
                error.location,
                MeasurementLocation::Fragment { .. }
            ));
        }
    }
}

#[test]
fn export_frameless_fragments_reject_otherwise_valid_displacements() {
    use peitho_core::export::measured::measure::{ParagraphDisplacement, TextAlign};
    let deck = render(BASELINE);
    for (align, displacement) in [
        (
            TextAlign::Left,
            ParagraphDisplacement::FirstLineIndent { px: 20.0 },
        ),
        (
            TextAlign::Center,
            ParagraphDisplacement::AlignmentShift {
                px: 20.0,
                line_width_px: 100.0,
            },
        ),
        (
            TextAlign::Right,
            ParagraphDisplacement::AlignmentShift {
                px: -20.0,
                line_width_px: 100.0,
            },
        ),
    ] {
        let mut measured = baseline();
        let fragment = &mut measured.pages[0].slots[0].fragments[0];
        fragment.rect = None;
        let MeasuredContent::Text { paragraphs, .. } = &mut fragment.content else {
            panic!("text fixture")
        };
        paragraphs[0].align = align;
        paragraphs[0].displacement = Some(displacement);
        let error = validate_measurement(&deck, &measured).unwrap_err();
        assert_eq!(
            error.message,
            "frameless text must have no paragraph positions and a zero text end"
        );
        assert!(matches!(
            error.location,
            MeasurementLocation::Fragment { .. }
        ));
    }
}

#[test]
fn export_multi_fragment_inline_slots_reject_paragraph_displacements() {
    let deck = render_with_layout_sources(
        "::: {slot=title}\n\n# First\n\n## Second\n\n:::\n",
        "",
        &[(
            "inline",
            r#"<section><h1><slot name="title" accepts="inline" arity="1..*"></slot></h1></section>"#,
        )],
    );
    let measured = measurement(vec![
        json!({"key":"slide-1","step":0,"rootStyle":root_style(),"pageNumber":null,
        "slots":[slot("title",vec![fragment("title:0",text("First")),fragment("title:1",text("Second"))])]}),
    ]);
    validate_measurement(&deck, &measured).unwrap();
    let original = serde_json::to_value(measured).unwrap();
    for index in 0..2 {
        for (align, displacement) in [
            ("left", json!({"kind":"firstLineIndent","px":20})),
            (
                "center",
                json!({"kind":"alignmentShift","px":20,"lineWidthPx":100}),
            ),
            (
                "right",
                json!({"kind":"alignmentShift","px":-20,"lineWidthPx":100}),
            ),
        ] {
            let mut value = original.clone();
            let p =
                &mut value["pages"][0]["slots"][0]["fragments"][index]["content"]["paragraphs"][0];
            p["align"] = json!(align);
            p["displacement"] = displacement;
            let measured = serde_json::from_value(value).unwrap();
            let error = validate_measurement(&deck, &measured).unwrap_err();
            assert_eq!(
                error.message,
                "multi-fragment inline slots must not carry paragraph displacement"
            );
            assert!(
                matches!(error.location, MeasurementLocation::Fragment { fragment, .. } if fragment == format!("title:{index}"))
            );
        }
    }
}

#[test]
fn export_displacement_requires_a_positive_original_column() {
    use peitho_core::export::measured::measure::ParagraphDisplacement;
    let deck = render(BASELINE);
    for margin in [600.0, 1000.0] {
        let mut measured = baseline();
        let width = measured.pages[0].slots[0].frame.unwrap().w;
        let MeasuredContent::Text { paragraphs, .. } =
            &mut measured.pages[0].slots[0].fragments[0].content
        else {
            panic!("text fixture")
        };
        paragraphs[0].margin_left_px = width + margin;
        paragraphs[0].displacement = Some(ParagraphDisplacement::FirstLineIndent { px: 20.0 });
        let error = validate_measurement(&deck, &measured).unwrap_err();
        assert!(
            error.message.contains("finite positive paragraph column"),
            "{error}"
        );
    }
}

#[test]
fn export_table_displacements_use_the_padded_column_and_the_same_basic_rules() {
    use peitho_core::export::measured::measure::{ParagraphDisplacement, TextAlign};
    let deck = render(RICH);
    for (displacement, align, wrapped, forced, message) in [
        (
            ParagraphDisplacement::FirstLineIndent { px: 20.0 },
            TextAlign::Left,
            false,
            false,
            None,
        ),
        (
            ParagraphDisplacement::AlignmentShift {
                px: 20.0,
                line_width_px: 100.0,
            },
            TextAlign::Center,
            false,
            false,
            None,
        ),
        (
            ParagraphDisplacement::FirstLineIndent { px: -1.0 },
            TextAlign::Left,
            false,
            false,
            Some("must be positive"),
        ),
        (
            ParagraphDisplacement::FirstLineIndent { px: 1.0 / 64.0 },
            TextAlign::Left,
            false,
            false,
            Some("omit zero displacement"),
        ),
        (
            ParagraphDisplacement::FirstLineIndent { px: f64::NAN },
            TextAlign::Left,
            false,
            false,
            Some("must be finite"),
        ),
        (
            ParagraphDisplacement::FirstLineIndent { px: 20.0 },
            TextAlign::Justify,
            false,
            false,
            Some("requires left alignment"),
        ),
        (
            ParagraphDisplacement::AlignmentShift {
                px: 20.0,
                line_width_px: 100.0,
            },
            TextAlign::Left,
            false,
            false,
            Some("single unwrapped center/right line"),
        ),
        (
            ParagraphDisplacement::AlignmentShift {
                px: 20.0,
                line_width_px: 100.0,
            },
            TextAlign::Right,
            true,
            false,
            Some("single unwrapped center/right line"),
        ),
        (
            ParagraphDisplacement::AlignmentShift {
                px: 20.0,
                line_width_px: 100.0,
            },
            TextAlign::Center,
            false,
            true,
            Some("single unwrapped center/right line"),
        ),
        (
            ParagraphDisplacement::AlignmentShift {
                px: 20.0,
                line_width_px: 0.0,
            },
            TextAlign::Center,
            false,
            false,
            Some("alignment line width"),
        ),
        (
            ParagraphDisplacement::AlignmentShift {
                px: f64::NAN,
                line_width_px: 100.0,
            },
            TextAlign::Center,
            false,
            false,
            Some("shift must be finite"),
        ),
        (
            ParagraphDisplacement::AlignmentShift {
                px: 1.0 / 64.0,
                line_width_px: 100.0,
            },
            TextAlign::Center,
            false,
            false,
            Some("omit zero displacement"),
        ),
        (
            ParagraphDisplacement::AlignmentShift {
                px: 1000.0,
                line_width_px: 100.0,
            },
            TextAlign::Center,
            false,
            false,
            Some("outside the paragraph column"),
        ),
    ] {
        let mut measured = rich();
        let MeasuredContent::Table { rows, .. } =
            &mut measured.pages[0].slots[1].fragments[2].content
        else {
            panic!("table fixture")
        };
        let p = &mut rows[0].cells[0].paragraphs[0];
        p.displacement = Some(displacement);
        p.align = align;
        p.soft_wrapped = wrapped;
        if forced {
            p.runs[0].break_before = 1;
        }
        if let Some(message) = message {
            let error = validate_measurement(&deck, &measured).unwrap_err();
            assert!(error.message.contains(message), "{displacement:?}: {error}");
        } else {
            validate_measurement(&deck, &measured).unwrap();
        }
    }
    for excess in [0.0, 1.0 / 128.0, 1.0 / 64.0, 2.0 / 64.0] {
        let mut measured = rich();
        let MeasuredContent::Table { rows, .. } =
            &mut measured.pages[0].slots[1].fragments[2].content
        else {
            panic!("table fixture")
        };
        let cell = &mut rows[0].cells[0];
        cell.paragraphs[0].displacement = Some(ParagraphDisplacement::FirstLineIndent {
            px: cell.rect.w - cell.padding.l - cell.padding.r + excess,
        });
        let result = validate_measurement(&deck, &measured);
        if excess <= 1.0 / 64.0 {
            result.unwrap();
        } else {
            let error = result.unwrap_err();
            assert!(
                error.message.contains("outside the paragraph column"),
                "{error}"
            );
        }
    }
}

#[test]
fn export_soft_wrapped_is_a_required_boolean_for_every_paragraph() {
    use peitho_core::export::measured::measure::MeasuredParagraph;

    for value in [json!(false), json!(true)] {
        let mut p = paragraph("Text");
        p["softWrapped"] = value.clone();
        assert_eq!(
            serde_json::from_value::<MeasuredParagraph>(p)
                .unwrap()
                .soft_wrapped,
            value.as_bool().unwrap()
        );
    }
    let mut missing = paragraph("Text");
    missing.as_object_mut().unwrap().remove("softWrapped");
    assert!(serde_json::from_value::<MeasuredParagraph>(missing)
        .unwrap_err()
        .to_string()
        .contains("softWrapped"));
    for value in [Value::Null, json!(0), json!("false"), json!([]), json!({})] {
        let mut p = paragraph("Text");
        p["softWrapped"] = value;
        assert!(serde_json::from_value::<MeasuredParagraph>(p).is_err());
    }
}

#[test]
fn export_only_ir_empty_slots_can_have_a_required_null_frame() {
    let deck = render(BASELINE);
    let mut value = serde_json::to_value(baseline()).unwrap();
    value["pages"][0]["slots"][0]["frame"] = Value::Null;
    let measured: ExportMeasurement = serde_json::from_value(value.clone()).unwrap();
    reject(
        &deck,
        &measured,
        at_slot("intro", 0, "title"),
        "nonempty slot requires a frame",
    );
    value["pages"][0]["slots"][0]
        .as_object_mut()
        .unwrap()
        .remove("frame");
    assert!(serde_json::from_value::<ExportMeasurement>(value).is_err());
}

#[test]
fn export_boxless_empty_fragment_requires_explicit_null_and_never_zero_some() {
    let deck = render("# \n");
    let mut p = page("slide-1", 0, vec![], vec![]);
    p["slots"][0]["fragments"][0]["content"] = text("");
    p["slots"][0]["fragments"][0]["content"]["paragraphs"] = json!([]);
    p["slots"][0]["fragments"][0]["content"]["textEndPx"] = json!(0);
    let mut value = serde_json::to_value(measurement(vec![p])).unwrap();
    value["pages"][0]["slots"][0]["fragments"][0]["rect"] = Value::Null;
    let measured: ExportMeasurement = serde_json::from_value(value.clone()).unwrap();
    validate_measurement(&deck, &measured).expect("boxless empty heading has no rect");
    for (w, h) in [(0, 100), (600, 0), (0, 0)] {
        let mut bad = value.clone();
        bad["pages"][0]["slots"][0]["fragments"][0]["rect"] = json!({"x":0,"y":0,"w":w,"h":h});
        reject(
            &deck,
            &serde_json::from_value(bad).unwrap(),
            at_fragment("slide-1", 0, "title", "title:0", Some(1)),
            "fragment rect size must be positive",
        );
    }
    value["pages"][0]["slots"][0]["fragments"][0]
        .as_object_mut()
        .unwrap()
        .remove("rect");
    reject_wire(value, "missing field `rect`");
}

#[test]
fn export_dom_emptied_text_is_hidden_but_ir_empty_text_stays_frameless() {
    use peitho_core::export::measured::measure::ValidatedContent;
    for (source, key, hidden) in [
        ("# Vanished\n", "vanished", true),
        ("# \n", "slide-1", false),
    ] {
        let deck = render(source);
        let mut p = page(key, 0, vec![], vec![]);
        let f = &mut p["slots"][0]["fragments"][0];
        f["rect"] = Value::Null;
        f["box"] = json!({"fill":null,"border":null,"radiusPx":0,"ownership":"shape"});
        f["decorations"] = json!([]);
        f["content"] = json!({"kind":"text","paragraphs":[],"textEndPx":0});
        let measured = measurement(vec![p]);
        let validated = validate_measurement(&deck, &measured).unwrap();
        let title = validated.pages().next().unwrap().slots().next().unwrap();
        let content = title.fragments().next().unwrap().content();
        assert!(if hidden {
            matches!(content, ValidatedContent::Hidden)
        } else {
            matches!(content, ValidatedContent::FramelessText)
        });
        if hidden {
            assert!(title.frame().is_none());
        }
        let plan =
            peitho_core::export::measured::test_support::capture_plan(validated, 1.0).unwrap();
        assert!(!plan
            .operations()
            .any(|op| matches!(op, CaptureOperation::Raster(_))));
        let mut results = capture_results(&plan);
        for background in results.backgrounds.values_mut() {
            background.diagnostics.clear();
        }
        let completed = plan.complete(results).unwrap();
        assert_eq!(
            completed
                .diagnostics()
                .iter()
                .filter(|d| matches!(d.kind, DiagnosticKind::HiddenFragment))
                .count(),
            usize::from(hidden)
        );
    }
}

#[test]
fn export_visible_text_and_nontext_content_require_a_nonnull_fragment_rect() {
    let deck = render(RICH);
    let value = serde_json::to_value(rich()).unwrap();
    for (slot_index, fragment_index) in [(0, 0), (1, 0), (1, 2), (1, 3), (2, 0), (3, 0), (3, 1)] {
        let mut bad = value.clone();
        bad["pages"][0]["slots"][slot_index]["fragments"][fragment_index]["rect"] = Value::Null;
        let fragment = &mut bad["pages"][0]["slots"][slot_index]["fragments"][fragment_index];
        fragment["box"] = json!({"fill":null,"border":null,"radiusPx":0,"ownership":"shape"});
        fragment["decorations"] = json!([]);
        let measured: ExportMeasurement = serde_json::from_value(bad).unwrap();
        let error = validate_measurement(&deck, &measured).unwrap_err();
        let fragment = &measured.pages[0].slots[slot_index].fragments[fragment_index];
        assert!(
            matches!(&error.location, MeasurementLocation::Fragment { key, step: 0, slot, fragment: id, line: Some(_) }
            if key == "rich" && slot == &measured.pages[0].slots[slot_index].name && id == &fragment.id),
            "{error}"
        );
        assert!(
            error.message.contains("requires a rect") || error.message.contains("frameless text"),
            "{error}"
        );
    }
}

#[test]
fn export_non_null_slot_frame_requires_positive_width_and_height() {
    let deck = render(BASELINE);
    for (width, height, valid) in [
        (0.0, 10.0, false),
        (0.0, 0.0, false),
        (1.0, 0.0, false),
        (1.0, -1.0, false),
        (1.0, 1.0, true),
    ] {
        let mut value = serde_json::to_value(baseline()).unwrap();
        value["pages"][0]["slots"][0]["frame"]["w"] = json!(width);
        value["pages"][0]["slots"][0]["frame"]["h"] = json!(height);
        let measured: ExportMeasurement = serde_json::from_value(value).unwrap();
        if valid {
            validate_measurement(&deck, &measured).unwrap();
        } else {
            reject(
                &deck,
                &measured,
                at_slot("intro", 0, "title"),
                "slot frame size must be positive",
            );
        }
    }
}

#[test]
fn export_null_rect_fragment_rejects_box_and_decoration_paint() {
    let deck = render("# \n");
    let mut p = page("slide-1", 0, vec![], vec![]);
    let fragment = &mut p["slots"][0]["fragments"][0];
    fragment["rect"] = Value::Null;
    fragment["content"] = text("");
    fragment["content"]["paragraphs"] = json!([]);
    let measured = measurement(vec![p]);
    validate_measurement(&deck, &measured).unwrap();
    for (field, paint) in [
        ("fill", color(1, 2, 3, 1.0)),
        ("border", json!({"color":color(1, 2, 3, 1.0),"widthPx":1})),
        ("radiusPx", json!(4)),
        ("ownership", json!("background")),
        (
            "decorations",
            json!([{"rect":rect(),"fill":color(1, 2, 3, 1.0),"border":null,"radiusPx":0}]),
        ),
    ] {
        let mut value = serde_json::to_value(&measured).unwrap();
        let fragment = &mut value["pages"][0]["slots"][0]["fragments"][0];
        if field == "decorations" {
            fragment[field] = paint;
        } else {
            fragment["box"][field] = paint;
        }
        reject(
            &deck,
            &serde_json::from_value(value).unwrap(),
            at_fragment("slide-1", 0, "title", "title:0", Some(1)),
            "fragment without a rect must not carry box paint or decorations",
        );
    }
}

#[test]
fn export_empty_slot_frames_match_ordinary_render_deletion() {
    let deck = render(BASELINE);
    let mut measured = baseline();
    measured.pages[0].slots[3].frame = Some(serde_json::from_value(rect()).unwrap());
    reject(
        &deck,
        &measured,
        at_slot("intro", 0, "image"),
        "deleted empty slot must have a null frame",
    );

    let deck =
        render("---\npublic_reveal: steps\n---\n# Intro\n\n::: {reveal}\n\nFuture.\n\n:::\n");
    let mut measured = measurement(vec![
        page("intro", 0, vec![], vec![]),
        page(
            "intro",
            1,
            vec![fragment("body:0", text("Future."))],
            vec![],
        ),
    ]);
    // An existing slot with reveal-hidden fragments may keep a positive frame.
    measured.pages[0].slots[1].frame = Some(serde_json::from_value(rect()).unwrap());
    validate_measurement(&deck, &measured).unwrap();
}

#[test]
fn export_root_style_and_page_number_metrics_are_required_and_validated() {
    let deck = render(RICH);
    let mut value = serde_json::to_value(rich()).unwrap();
    value["pages"][0]["rootStyle"] = json!({"style":style(),"align":"center","linePitchPx":37.5});
    value["pages"][0]["pageNumber"]["align"] = json!("right");
    value["pages"][0]["pageNumber"]["linePitchPx"] = json!(23.25);
    let measured: ExportMeasurement = serde_json::from_value(value.clone()).unwrap();
    validate_measurement(&deck, &measured).unwrap();
    for (pointer, field) in [
        ("/pages/0", "rootStyle"),
        ("/pages/0/rootStyle", "style"),
        ("/pages/0/rootStyle", "align"),
        ("/pages/0/rootStyle", "linePitchPx"),
        ("/pages/0/pageNumber", "align"),
        ("/pages/0/pageNumber", "linePitchPx"),
        ("/pages/0/pageNumber", "text"),
        ("/pages/0/pageNumber/text", "prefix"),
        ("/pages/0/pageNumber/text", "number"),
        ("/pages/0/pageNumber/text", "suffix"),
    ] {
        let mut bad = value.clone();
        bad.pointer_mut(pointer)
            .unwrap()
            .as_object_mut()
            .unwrap()
            .remove(field);
        reject_wire(bad, &format!("missing field `{field}`"));
    }
    for (site, location) in [
        ("rootStyle", at_page("rich", 0)),
        (
            "pageNumber",
            MeasurementLocation::PageNumber {
                key: "rich".into(),
                step: 0,
            },
        ),
    ] {
        for pitch in [0.0, -1.0] {
            let mut bad = value.clone();
            bad["pages"][0][site]["linePitchPx"] = json!(pitch);
            reject(
                &deck,
                &serde_json::from_value(bad).unwrap(),
                location.clone(),
                "line pitch",
            );
        }
        let mut bad = value.clone();
        bad["pages"][0][site]["style"]["fontFamily"] = json!("");
        reject(
            &deck,
            &serde_json::from_value(bad).unwrap(),
            location,
            "font family",
        );
    }
}

#[test]
fn export_page_number_split_is_a_closed_wire_contract_without_token_inference() {
    let deck = render(RICH);
    let mut value = serde_json::to_value(rich()).unwrap();
    // Adjacent digits and repeated literal numbers do not affect the boundary.
    value["pages"][0]["pageNumber"]["text"] =
        json!({"prefix":"Day 1 · 1", "number":"1", "suffix":"1 / 1"});
    let measured: ExportMeasurement = serde_json::from_value(value.clone()).unwrap();
    validate_measurement(&deck, &measured).unwrap();
    for text in [
        json!("Day 1 · 1 / 1"),
        json!({"prefix":"", "number":1, "suffix":""}),
        json!({"prefix":"", "number":"1", "suffix":"", "position":0}),
    ] {
        let mut bad = value.clone();
        bad["pages"][0]["pageNumber"]["text"] = text;
        assert!(serde_json::from_value::<ExportMeasurement>(bad).is_err());
    }
}

#[test]
fn export_root_family_without_text_gets_a_latin_probe() {
    let deck = render("# 日本語\n");
    let mut value = page("slide-1", 0, vec![], vec![]);
    value["slots"][0]["fragments"][0]["content"] = text("日本語");
    let mut root = style();
    root["fontFamily"] = json!("Root only");
    value["rootStyle"] = json!({"style":root,"align":"left","linePitchPx":31});
    let measured = measurement(vec![value]);
    let plan = peitho_core::export::measured::test_support::capture_plan(
        validate_measurement(&deck, &measured).unwrap(),
        1.0,
    )
    .unwrap();
    let root = plan
        .operations()
        .find_map(|op| match op {
            CaptureOperation::Probe(probe) if probe.id.css_family == "Root only" => Some(probe),
            _ => None,
        })
        .expect("root family is captured even without text");
    assert_eq!(root.id.script, FontScript::Latin);
    assert_eq!(root.characters, "A");
    assert_eq!(root.character_count, 0);
    assert_eq!(root.id.location, at_page("slide-1", 0));
}

fn at_fragment(
    key: &str,
    step: usize,
    slot: &str,
    id: &str,
    line: Option<usize>,
) -> MeasurementLocation {
    MeasurementLocation::Fragment {
        key: key.into(),
        step,
        slot: slot.into(),
        fragment: id.into(),
        line,
    }
}

fn at_page(key: &str, step: usize) -> MeasurementLocation {
    MeasurementLocation::Page {
        key: key.into(),
        step,
    }
}

fn at_slot(key: &str, step: usize, slot: &str) -> MeasurementLocation {
    MeasurementLocation::Slot {
        key: key.into(),
        step,
        slot: slot.into(),
    }
}

fn reject(
    deck: &Deck<Rendered>,
    m: &ExportMeasurement,
    location: MeasurementLocation,
    reason: &str,
) {
    let error: InvalidMeasurement = validate_measurement(deck, m).unwrap_err();
    assert_eq!(error.location, location, "{error}");
    assert!(error.message.contains(reason), "{error}");
    assert_eq!(error.to_string(), format!("{location}: {}", error.message));
}

fn reject_wire(value: Value, reason: &str) {
    let error = serde_json::from_value::<ExportMeasurement>(value)
        .unwrap_err()
        .to_string();
    assert!(error.contains(reason), "{error}");
}

#[test]
fn export_paragraph_origins_are_on_the_wire() {
    let deck = render(BASELINE);
    let mut value = serde_json::to_value(baseline()).unwrap();
    let paragraph = &mut value["pages"][0]["slots"][1]["fragments"][0]["content"]["paragraphs"][0];
    paragraph["marginLeftPx"] = json!(18.5);
    paragraph["spaceBeforePx"] = json!(12.25);
    value["pages"][0]["slots"][1]["fragments"][0]["content"]["textEndPx"] = json!(42.56);
    let measured: ExportMeasurement = serde_json::from_value(value.clone()).unwrap();
    validate_measurement(&deck, &measured).unwrap();
    assert_eq!(serde_json::to_value(measured).unwrap(), value);
}

#[test]
fn export_paragraph_offsets_reject_even_subpixel_negatives() {
    let deck = render(BASELINE);
    for (margin, space, reason) in [
        (0.0, -0.003125, "paragraph space before"),
        (0.0, -1.0, "paragraph space before"),
    ] {
        let mut bad = baseline();
        let MeasuredContent::Text { paragraphs, .. } =
            &mut bad.pages[0].slots[1].fragments[0].content
        else {
            unreachable!("fixture contains text");
        };
        paragraphs[0].margin_left_px = margin;
        paragraphs[0].space_before_px = space;
        reject(
            &deck,
            &bad,
            at_fragment("intro", 0, "body", "body:0", Some(3)),
            reason,
        );
    }
}

#[test]
fn export_list_hanging_offsets_are_required_on_the_wire() {
    let deck = render("# List\n\n- Item\n");
    for hanging in [0.0, 24.5] {
        let mut paragraph = item("Item", 0, false, None);
        paragraph["list"]["hangingPx"] = json!(hanging);
        let measured = measurement(vec![page(
            "list",
            0,
            vec![fragment(
                "body:0",
                json!({"kind":"text","paragraphs":[paragraph]}),
            )],
            vec![],
        )]);
        validate_measurement(&deck, &measured).unwrap();
        let mut value = serde_json::to_value(&measured).unwrap();
        let marker =
            &mut value["pages"][0]["slots"][1]["fragments"][0]["content"]["paragraphs"][0]["list"];
        assert_eq!(marker["hangingPx"], json!(hanging));
        marker.as_object_mut().unwrap().remove("hangingPx");
        reject_wire(value, "missing field `hangingPx`");
    }
}

#[test]
fn export_list_hanging_offsets_reject_negative_and_nonfinite_values() {
    let deck = render("# List\n\n- Item\n\n  Continued\n");
    let mut continued = item("Continued", 0, false, None);
    continued["list"]["continuation"] = json!(true);
    let measured = measurement(vec![page(
        "list",
        0,
        vec![fragment(
            "body:0",
            json!({"kind":"text","paragraphs":[item("Item",0,false,None),continued]}),
        )],
        vec![],
    )]);
    validate_measurement(&deck, &measured).unwrap();
    for index in [0, 1] {
        for hanging in [-1.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let mut bad = measured.clone();
            let MeasuredContent::Text { paragraphs, .. } =
                &mut bad.pages[0].slots[1].fragments[0].content
            else {
                unreachable!("fixture contains list text");
            };
            paragraphs[index].list.as_mut().unwrap().hanging_px = hanging;
            reject(
                &deck,
                &bad,
                at_fragment("list", 0, "body", "body:0", Some(3)),
                "list hanging indent must be finite and nonnegative",
            );
        }
    }
}

#[test]
fn export_paragraph_margins_must_be_finite_and_may_be_negative() {
    let deck = render(RICH);
    for side in ["left", "right"] {
        for (fragment, line) in [(0, 6), (2, 10)] {
            for margin in [0.0, 18.5, -0.25, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
                let mut measured = rich();
                let paragraph = match &mut measured.pages[0].slots[1].fragments[fragment].content {
                    MeasuredContent::Text { paragraphs, .. } => &mut paragraphs[0],
                    MeasuredContent::Table { rows, .. } => &mut rows[0].cells[0].paragraphs[0],
                    _ => unreachable!("fixture contains text or a table"),
                };
                match side {
                    "left" => paragraph.margin_left_px = margin,
                    "right" => paragraph.margin_right_px = margin,
                    _ => unreachable!(),
                }
                if margin.is_finite() {
                    validate_measurement(&deck, &measured).unwrap();
                } else {
                    reject(
                        &deck,
                        &measured,
                        at_fragment("rich", 0, "body", &format!("body:{fragment}"), Some(line)),
                        &format!("paragraph margin {side} must be finite"),
                    );
                }
            }
        }
    }
}

#[test]
fn export_totality_rejects_missing_extra_duplicate_and_wrong_kind() {
    let deck = render(BASELINE);
    let m = baseline();
    assert!(validate_measurement(&deck, &m).is_ok());

    let mut bad = m.clone();
    bad.pages[0].slots[2].fragments.clear();
    reject(
        &deck,
        &bad,
        at_fragment("intro", 0, "code", "code:0", Some(5)),
        "missing",
    );

    let mut bad = m.clone();
    let mut extra = slot("unknown", vec![fragment("unknown:0", text("extra"))]);
    extra["fragments"][0]["content"]["textEndPx"] = json!(30.31);
    bad.pages[0]
        .slots
        .push(serde_json::from_value(extra).unwrap());
    reject(&deck, &bad, at_slot("intro", 0, "unknown"), "unknown slot");

    let mut bad = m.clone();
    bad.pages[0].slots[2].fragments[0].id = "code:99".into();
    reject(
        &deck,
        &bad,
        at_fragment("intro", 0, "code", "code:99", None),
        "unknown fragment",
    );

    let mut bad = m.clone();
    let duplicate = bad.pages[0].slots[2].fragments[0].clone();
    bad.pages[0].slots[2].fragments.push(duplicate);
    reject(
        &deck,
        &bad,
        at_fragment("intro", 0, "code", "code:0", Some(5)),
        "duplicate fragment",
    );

    let mut bad = m.clone();
    bad.pages.push(bad.pages[0].clone());
    reject(&deck, &bad, at_page("intro", 0), "duplicate page");

    let mut bad = m.clone();
    bad.pages.swap(0, 1);
    reject(&deck, &bad, at_page("intro", 0), "page order");

    let mut bad = m.clone();
    bad.pages[0].slots[1].fragments.swap(0, 1);
    reject(
        &deck,
        &bad,
        at_fragment("intro", 0, "body", "body:0", Some(3)),
        "fragment order",
    );

    let mut bad = m.clone();
    bad.pages[0].slots.swap(1, 2);
    reject(&deck, &bad, at_slot("intro", 0, "body"), "slot order");

    let mut bad = m.clone();
    bad.pages[0].slots[2].fragments[0].content = MeasuredContent::Raster { reason: None };
    reject(
        &deck,
        &bad,
        at_fragment("intro", 0, "code", "code:0", Some(5)),
        "content kind",
    );

    for value in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        for coordinate in 0..4 {
            let mut bad = m.clone();
            let rect = bad.pages[0].slots[2].fragments[0].rect.as_mut().unwrap();
            match coordinate {
                0 => rect.x = value,
                1 => rect.y = value,
                2 => rect.w = value,
                3 => rect.h = value,
                _ => unreachable!(),
            }
            reject(
                &deck,
                &bad,
                at_fragment("intro", 0, "code", "code:0", Some(5)),
                "finite",
            );
        }
    }
    for dimension in 0..2 {
        let mut bad = m.clone();
        let rect = bad.pages[0].slots[2].fragments[0].rect.as_mut().unwrap();
        if dimension == 0 {
            rect.w = -1.0;
        } else {
            rect.h = -1.0;
        }
        reject(
            &deck,
            &bad,
            at_fragment("intro", 0, "code", "code:0", Some(5)),
            "size",
        );
    }
    for value in [f64::NAN, f64::INFINITY, -1.0, 0.0, 1920.0] {
        let mut bad = m.clone();
        bad.canvas.w = value;
        reject(&deck, &bad, MeasurementLocation::Deck, "canvas");
    }
    let mut bad = m.clone();
    bad.pages.pop();
    reject(&deck, &bad, at_page("closing", 0), "missing page");
    let mut bad = m.clone();
    bad.pages[1].key = "unknown".into();
    reject(&deck, &bad, at_page("unknown", 0), "unknown page");
    let mut bad = m.clone();
    bad.pages[0].step = 1;
    reject(&deck, &bad, at_page("intro", 1), "unexpected step");
    let mut bad = m.clone();
    bad.pages[0].slots.remove(2);
    reject(&deck, &bad, at_slot("intro", 0, "code"), "missing slot");
    let mut bad = m.clone();
    let duplicate = bad.pages[0].slots[1].clone();
    bad.pages[0].slots.push(duplicate);
    reject(&deck, &bad, at_slot("intro", 0, "body"), "duplicate slot");

    let mut signed = m.clone();
    signed.pages[0].slots[2].fragments[0]
        .rect
        .as_mut()
        .unwrap()
        .x = -10.0;
    assert!(validate_measurement(&deck, &signed).is_ok());
    let mut bad = m.clone();
    bad.pages[0].slots[2].fragments[0].rect.as_mut().unwrap().w = 0.0;
    reject(
        &deck,
        &bad,
        at_fragment("intro", 0, "code", "code:0", Some(5)),
        "size",
    );
    assert_list_and_footnote_visibility();
}

const STEPS: &str = r#"---
public_reveal: steps
resolution: 1920x1080
---
# Steps

Always[^a].

::: {reveal}

- First[^b].
  - Nested.
- Second[^c].

Later.

:::

[^a]: Always note.
[^b]: First note.
[^c]: Second note.
"#;

fn step_page(step: usize) -> Value {
    let mut body = vec![fragment("body:0", text("Always1."))];
    if step >= 1 {
        let mut items = vec![
            item("First2.", 0, false, None),
            item("Nested.", 1, false, None),
        ];
        if step >= 2 {
            items.push(item("Second3.", 0, false, None));
        }
        body.push(fragment(
            "body:1",
            json!({"kind": "text", "paragraphs": items}),
        ));
    }
    if step >= 3 {
        body.push(fragment("body:2", text("Later.")));
    }
    let mut notes = vec![item("Always note.", 0, true, Some(1))];
    if step >= 1 {
        notes.push(item("First note.", 0, true, None));
    }
    if step >= 2 {
        notes.push(item("Second note.", 0, true, None));
    }
    body.push(fragment(
        "body:3",
        json!({"kind": "text", "paragraphs": notes}),
    ));
    page("steps", step, body, vec![])
}

fn assert_list_and_footnote_visibility() {
    let deck = render(STEPS);
    let m = measurement((0..=3).map(step_page).collect());
    assert!(validate_measurement(&deck, &m).is_ok());

    // Future list and whole-fragment content must not appear early.
    let mut bad = m.clone();
    bad.pages[0].slots[1]
        .fragments
        .insert(1, m.pages[1].slots[1].fragments[1].clone());
    reject(
        &deck,
        &bad,
        at_fragment("steps", 0, "body", "body:1", Some(11)),
        "not visible",
    );
    let mut bad = m.clone();
    bad.pages[1].slots[1].fragments[1] = m.pages[2].slots[1].fragments[1].clone();
    reject(
        &deck,
        &bad,
        at_fragment("steps", 1, "body", "body:1", Some(11)),
        "visible list items",
    );
    let mut bad = m.clone();
    bad.pages[0].slots[1].fragments[1] = m.pages[1].slots[1].fragments[2].clone();
    reject(
        &deck,
        &bad,
        at_fragment("steps", 0, "body", "body:3", Some(19)),
        "visible footnotes",
    );

    // An all-revealed footnote wrapper is absent until its first reference.
    let delayed = STEPS
        .replace("Always[^a].", "Always.")
        .replace("[^a]: Always note.\n", "");
    let deck = render(&delayed);
    let mut delayed_pages: Vec<Value> = (0..=3).map(step_page).collect();
    for (step, page) in delayed_pages.iter_mut().enumerate() {
        let fragments = page["slots"][1]["fragments"].as_array_mut().unwrap();
        if step == 0 {
            fragments.pop();
        } else {
            let notes = fragments.last_mut().unwrap()["content"]["paragraphs"]
                .as_array_mut()
                .unwrap();
            notes.remove(0);
            notes[0]["list"]["start"] = json!(1);
        }
    }
    assert!(validate_measurement(&deck, &measurement(delayed_pages)).is_ok());

    let final_deck = render(&STEPS.replace("public_reveal: steps", "public_reveal: final"));
    assert!(validate_measurement(&final_deck, &measurement(vec![step_page(3)])).is_ok());

    // Emphasis contributes page positions, but never hides the code fragment.
    let emphasis =
        "---\npublic_reveal: steps\n---\n# Emphasis\n\n```rust {1|2}\nfirst();\nsecond();\n```\n";
    let deck = render(emphasis);
    let pages = (0..=2)
        .map(|step| {
            page(
                "emphasis",
                step,
                vec![],
                vec![fragment("code:0", text("first();\nsecond();"))],
            )
        })
        .collect();
    assert!(validate_measurement(&deck, &measurement(pages)).is_ok());
    let deck = render(&emphasis.replace("public_reveal: steps", "public_reveal: final"));
    assert!(validate_measurement(
        &deck,
        &measurement(vec![page(
            "emphasis",
            2,
            vec![],
            vec![fragment("code:0", text("first();\nsecond();"))]
        )])
    )
    .is_ok());
}

#[test]
fn export_measurement_serde_is_closed_and_never_defaults_fields() {
    let value = serde_json::to_value(baseline()).unwrap();
    assert_eq!(
        serde_json::from_value::<ExportMeasurement>(value.clone()).unwrap(),
        baseline()
    );
    for path in [
        "/canvas",
        "/pages/0",
        "/pages/0/slots/0",
        "/pages/0/slots/0/frame",
        "/pages/0/slots/0/fragments/0",
        "/pages/0/slots/0/fragments/0/box",
        "/pages/0/slots/0/fragments/0/content",
        "/pages/0/slots/0/fragments/0/content/paragraphs/0",
        "/pages/0/slots/0/fragments/0/content/paragraphs/0/runs/0",
    ] {
        let mut bad = value.clone();
        bad.pointer_mut(path)
            .unwrap()
            .as_object_mut()
            .unwrap()
            .insert("unexpected".into(), json!(true));
        reject_wire(bad, "unknown field `unexpected`");
    }
    for (path, field) in [
        ("", "pages"),
        ("/pages/0", "pageNumber"),
        ("/pages/0/slots/0/fragments/0/box", "fill"),
        ("/pages/0/slots/0/fragments/0/content/paragraphs/0", "list"),
        (
            "/pages/0/slots/0/fragments/0/content/paragraphs/0/runs/0",
            "href",
        ),
    ] {
        let mut bad = value.clone();
        bad.pointer_mut(path)
            .unwrap()
            .as_object_mut()
            .unwrap()
            .remove(field);
        reject_wire(bad, &format!("missing field `{field}`"));
    }

    // Deserialization preserves untrusted values; validation rejects unsupported
    // native starts rather than silently clamping them during OOXML conversion.
    for start in [0, 32768] {
        let mut value = value.clone();
        let paragraph =
            &mut value["pages"][0]["slots"][0]["fragments"][0]["content"]["paragraphs"][0];
        paragraph["level"] = json!(9);
        paragraph["list"] = json!({"marker":{"style":"decimal","color":color(17,34,51,1.0)}, "start": start, "continuation": false, "hangingPx": 24.5});
        paragraph["runs"][0]["breakBefore"] = json!(3);
        paragraph["runs"][0]["style"]["baselineShift"] = json!("super");
        let decoded: ExportMeasurement = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(serde_json::to_value(decoded).unwrap(), value);
    }
}

#[test]
fn export_totality_accepts_null_rect_for_boxless_empty_code_and_blank_code_lines() {
    for body in ["", "\n"] {
        let source = format!("# Empty\n\n```\n{body}```\n");
        let deck = render(&source);
        let mut m = measurement(vec![page(
            "empty",
            0,
            vec![],
            vec![fragment("code:0", text(""))],
        )]);
        m.pages[0].slots[2].fragments[0].rect = None;
        m.pages[0].slots[2].fragments[0].content = MeasuredContent::Text {
            text_end_px: 0.0,
            paragraphs: vec![],
        };
        assert!(
            validate_measurement(&deck, &m).is_ok(),
            "blank code {body:?}"
        );
    }
}

#[test]
fn export_totality_validates_tables_picture_sources_and_nested_payloads() {
    let deck = render(RICH);
    let m = rich();
    assert!(validate_measurement(&deck, &m).is_ok());

    let mut css_raster = m.clone();
    css_raster.pages[0].slots[3].fragments[0].content = MeasuredContent::Raster {
        reason: Some(peitho_core::export::measured::measure::RasterReason::Fragment(
            peitho_core::export::measured::measure::FragmentRasterReason::UnsupportedPicturePainting,
        )),
    };
    validate_measurement(&deck, &css_raster)
        .expect("page-classified image clips use the raster path");
    css_raster.pages[0].slots[3].fragments[0].content = MeasuredContent::Raster { reason: None };
    reject(
        &deck,
        &css_raster,
        at_fragment("rich", 0, "image", "image:0", Some(22)),
        "a native picture raster requires a picture reason",
    );
    for (index, extension) in [(1, "svg"), (2, "webp")] {
        let mut bad = m.clone();
        bad.pages[0].slots[3].fragments[index].content = MeasuredContent::Picture {
            crop: None,
            corner_radius: peitho_core::export::measured::measure::MeasuredCornerRadius { px: 0.0 },
            opacity: 1.0,
            src: image_src(&format!("converted.{extension}")),
        };
        reject(
            &deck,
            &bad,
            at_fragment(
                "rich",
                0,
                "image",
                &format!("image:{index}"),
                Some(22 + index * 2),
            ),
            "content kind",
        );
    }
    let mut bad = m.clone();
    bad.pages[0].slots[3].fragments[0].content = MeasuredContent::Picture {
        crop: None,
        corner_radius: peitho_core::export::measured::measure::MeasuredCornerRadius { px: 0.0 },
        opacity: 1.0,
        src: "assets/another.png".into(),
    };
    reject(
        &deck,
        &bad,
        at_fragment("rich", 0, "image", "image:0", Some(22)),
        "resolved IR asset",
    );

    let value = serde_json::to_value(&m).unwrap();
    let fragment = |slot, id, line| at_fragment("rich", 0, slot, id, Some(line));
    for (path, replacement, reason, location) in [
        (
            "/pages/0/slots/0/frame/w",
            json!(-1),
            "size",
            at_slot("rich", 0, "title"),
        ),
        (
            "/pages/0/slots/1/fragments/0/content/paragraphs",
            json!([]),
            "paragraphs",
            fragment("body", "body:0", 6),
        ),
        (
            "/pages/0/slots/1/fragments/0/content/paragraphs/0/runs/0/style/sizePx",
            json!(0),
            "font size",
            fragment("body", "body:0", 6),
        ),
        (
            "/pages/0/slots/1/fragments/0/content/paragraphs/0/linePitchPx",
            json!(-1),
            "line pitch",
            fragment("body", "body:0", 6),
        ),
        (
            "/pages/0/slots/1/fragments/0/content/paragraphs/0/spaceBeforePx",
            json!(-1),
            "space before",
            fragment("body", "body:0", 6),
        ),
        (
            "/pages/0/slots/1/fragments/1/decorations/0/rect/h",
            json!(-1),
            "size",
            fragment("body", "body:1", 8),
        ),
        (
            "/pages/0/slots/1/fragments/2/content/columns/0",
            json!(-1),
            "column width",
            fragment("body", "body:2", 10),
        ),
        (
            "/pages/0/slots/1/fragments/2/content/rows/0/heightPx",
            json!(-1),
            "row height",
            fragment("body", "body:2", 10),
        ),
        (
            "/pages/0/slots/1/fragments/2/content/rows/0/cells/0/padding/l",
            json!(-1),
            "padding",
            fragment("body", "body:2", 10),
        ),
        (
            "/pages/0/slots/1/fragments/2/content/rows/0/cells/0/borders/1/widthPx",
            json!(-1),
            "border width",
            fragment("body", "body:2", 10),
        ),
        (
            "/pages/0/slots/1/fragments/2/content/rows/0/cells",
            json!([]),
            "cell count",
            fragment("body", "body:2", 10),
        ),
        (
            "/pages/0/slots/1/fragments/2/content",
            json!({"kind":"table","columns":[],"rows":[]}),
            "table dimensions differ from retained IR: expected 2 rows x 2 columns, got 0 rows x 0 columns",
            fragment("body","body:2",10),
        ),
        (
            "/pages/0/slots/1/fragments/2/content/rows",
            json!([]),
            "table dimensions differ from retained IR: expected 2 rows x 2 columns, got 0 rows x 2 columns",
            fragment("body", "body:2", 10),
        ),
        (
            "/pages/0/slots/2/fragments/0/box/radiusPx",
            json!(-1),
            "radius",
            fragment("code", "code:0", 18),
        ),
        (
            "/pages/0/pageNumber/rect/w",
            json!(-1),
            "size",
            MeasurementLocation::PageNumber {
                key: "rich".into(),
                step: 0,
            },
        ),
        (
            "/pages/0/pageNumber/style/sizePx",
            json!(0),
            "font size",
            MeasurementLocation::PageNumber {
                key: "rich".into(),
                step: 0,
            },
        ),
        (
            "/pages/0/pageNumber/style/highlight",
            color(0, 0, 0, 1.1),
            "alpha",
            MeasurementLocation::PageNumber {
                key: "rich".into(),
                step: 0,
            },
        ),
        (
            "/pages/0/pageNumber/text/number",
            json!(""),
            "logical page number",
            MeasurementLocation::PageNumber {
                key: "rich".into(),
                step: 0,
            },
        ),
    ] {
        let mut bad = value.clone();
        *bad.pointer_mut(path).unwrap() = replacement;
        let bad = serde_json::from_value(bad).unwrap();
        reject(&deck, &bad, location, reason);
    }

    let mut bad = m.clone();
    if let MeasuredContent::Text { paragraphs, .. } =
        &mut bad.pages[0].slots[1].fragments[0].content
    {
        paragraphs[0].runs[0].style.letter_spacing_px = f64::NAN;
    }
    reject(
        &deck,
        &bad,
        at_fragment("rich", 0, "body", "body:0", Some(6)),
        "letter spacing must be finite",
    );
}

#[test]
fn export_measurement_rejects_unknown_or_missing_fields_in_every_supporting_type() {
    fn objects(value: &Value, path: &str, paths: &mut Vec<String>) {
        match value {
            Value::Object(map) => {
                paths.push(path.into());
                for (key, value) in map {
                    objects(value, &format!("{path}/{key}"), paths);
                }
            }
            Value::Array(values) => {
                for (index, value) in values.iter().enumerate() {
                    objects(value, &format!("{path}/{index}"), paths);
                }
            }
            _ => {}
        }
    }
    for m in [rich(), measurement((0..=3).map(step_page).collect())] {
        let value = serde_json::to_value(m).unwrap();
        let mut paths = Vec::new();
        objects(&value, "", &mut paths);
        for path in paths {
            let mut bad = value.clone();
            bad.pointer_mut(&path)
                .unwrap()
                .as_object_mut()
                .unwrap()
                .insert("unexpected".into(), json!(true));
            reject_wire(bad, "unknown field `unexpected`");
            for key in value.pointer(&path).unwrap().as_object().unwrap().keys() {
                let mut bad = value.clone();
                bad.pointer_mut(&path)
                    .unwrap()
                    .as_object_mut()
                    .unwrap()
                    .remove(key);
                reject_wire(bad, &format!("missing field `{key}`"));
            }
        }
    }
}

#[test]
fn export_totality_uses_public_filtering_and_keeps_skipped_slides() {
    let source = format!("{BASELINE}\n---\n<!-- {{\"draft\":true}} -->\n# Draft\n\n---\n<!-- {{\"present_only\":true}} -->\n# Live\n\n---\n<!-- {{\"skip\":true}} -->\n# Skipped\n");
    let deck = render(&source);
    let mut m = baseline();
    m.pages
        .extend(measurement(vec![page("skipped", 0, vec![], vec![])]).pages);
    assert!(validate_measurement(&deck, &m).is_ok());
    for key in ["draft", "live"] {
        let mut bad = m.clone();
        bad.pages
            .extend(measurement(vec![page(key, 0, vec![], vec![])]).pages);
        reject(&deck, &bad, at_page(key, 0), "unknown page");
    }
    m.pages.pop();
    reject(&deck, &m, at_page("skipped", 0), "missing page");
}

#[test]
fn export_wire_rejects_page_supplied_fonts() {
    let mut value = serde_json::to_value(baseline()).unwrap();
    value["fonts"] = json!([]);
    reject_wire(value, "unknown field `fonts`");
}

#[test]
fn export_svg_picture_is_rejected_and_empty_table_cells_are_valid() {
    let deck = render(RICH);
    let mut m = rich();
    m.pages[0].slots[3].fragments[1].content = MeasuredContent::Picture {
        crop: None,
        corner_radius: peitho_core::export::measured::measure::MeasuredCornerRadius { px: 0.0 },
        opacity: 1.0,
        src: image_src("converted.svg"),
    };
    reject(
        &deck,
        &m,
        at_fragment("rich", 0, "image", "image:1", Some(24)),
        "content kind",
    );
    m.pages[0].slots[3].fragments[1].content = MeasuredContent::Raster { reason: None };
    if let MeasuredContent::Table { rows, .. } = &mut m.pages[0].slots[1].fragments[2].content {
        rows[1].cells[1].paragraphs.clear();
    }
    assert!(
        validate_measurement(&deck, &m).is_ok(),
        "empty cells need no measured paragraphs"
    );
}

#[test]
fn export_native_picture_opacity_is_required_finite_and_bounded() {
    let deck = render(RICH);
    for value in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -0.01, 1.01] {
        let mut measured = rich();
        let MeasuredContent::Picture { opacity, .. } =
            &mut measured.pages[0].slots[3].fragments[0].content
        else {
            unreachable!()
        };
        *opacity = value;
        reject(
            &deck,
            &measured,
            at_fragment("rich", 0, "image", "image:0", Some(22)),
            "picture opacity",
        );
    }
    let mut value = serde_json::to_value(rich()).unwrap();
    value["pages"][0]["slots"][3]["fragments"][0]["content"]
        .as_object_mut()
        .unwrap()
        .remove("opacity");
    reject_wire(value, "missing field `opacity`");
}

#[test]
fn export_accepts_empty_href() {
    let deck = render("# Link\n\n[text]()\n");
    let mut p = paragraph("text");
    p["runs"][0]["href"] = json!("");
    let measured = measurement(vec![page(
        "link",
        0,
        vec![fragment("body:0", json!({"kind":"text","paragraphs":[p]}))],
        vec![],
    )]);
    validate_measurement(&deck, &measured).unwrap();
    assert_eq!(
        serde_json::to_value(measured).unwrap()["pages"][0]["slots"][1]["fragments"][0]["content"]
            ["paragraphs"][0]["runs"][0]["href"],
        json!("")
    );
}

#[test]
fn export_rejects_unknown_alignment() {
    let mut value = serde_json::to_value(baseline()).unwrap();
    value["pages"][0]["slots"][0]["fragments"][0]["content"]["paragraphs"][0]["align"] =
        json!("arbitrary");
    reject_wire(value.clone(), "unknown variant `arbitrary`");
    for align in ["left", "center", "right", "justify"] {
        value["pages"][0]["slots"][0]["fragments"][0]["content"]["paragraphs"][0]["align"] =
            json!(align);
        assert!(serde_json::from_value::<ExportMeasurement>(value.clone()).is_ok());
    }
}

#[test]
fn export_page_and_deck_errors_do_not_invent_fragment_sources() {
    let deck = render(BASELINE);
    let mut m = baseline();
    m.canvas.w = -1.0;
    reject(&deck, &m, MeasurementLocation::Deck, "canvas");
    let mut m = baseline();
    m.pages[1].key = "unknown".into();
    reject(
        &deck,
        &m,
        at_page("unknown", 0),
        "unknown page key: expected one of [\"intro\", \"closing\"], got \"unknown\"",
    );
}

#[test]
fn export_page_number_style_contains_only_run_style_fields() {
    let mut value = serde_json::to_value(rich()).unwrap();
    let style = value["pages"][0]["pageNumber"]["style"]
        .as_object_mut()
        .unwrap();
    for field in ["text", "href", "breakBefore"] {
        style.remove(field);
    }
    assert!(serde_json::from_value::<ExportMeasurement>(value.clone()).is_ok());
    for field in ["text", "href", "breakBefore"] {
        let mut bad = value.clone();
        bad["pages"][0]["pageNumber"]["style"][field] = json!("");
        reject_wire(bad, &format!("unknown field `{field}`"));
    }
}

#[test]
fn export_validated_pairing_keeps_page_slot_and_ir_order() {
    let deck = render(STEPS);
    let m = measurement((0..=3).map(step_page).collect());
    let validated = validate_measurement(&deck, &m).unwrap();
    assert_eq!(validated.canvas(), m.canvas);
    let body_indices: [&[usize]; 4] = [&[0, 3], &[0, 1, 3], &[0, 1, 3], &[0, 1, 2, 3]];
    for (step, page) in validated.pages().enumerate() {
        assert!(std::ptr::eq(page.slide(), &deck.slides()[0]));
        assert_eq!(page.step(), step);
        assert!(page.page_number().is_none());
        assert_eq!(
            page.slots()
                .map(|slot| slot.name().as_str())
                .collect::<Vec<_>>(),
            ["title", "body", "code", "image"]
        );
        for (slot_index, slot) in page.slots().enumerate() {
            assert_eq!(slot.frame(), m.pages[step].slots[slot_index].frame);
        }
        let body = page.slots().nth(1).unwrap();
        let source = deck.slides()[0]
            .slots()
            .get_by_str("body")
            .unwrap()
            .fragments();
        assert_eq!(body.fragments().len(), body_indices[step].len());
        for (position, fragment) in body.fragments().enumerate() {
            assert!(std::ptr::eq(
                fragment.source(),
                &source[body_indices[step][position]]
            ));
            assert!(std::ptr::eq(
                fragment.box_style(),
                &m.pages[step].slots[1].fragments[position].r#box
            ));
            assert_eq!(fragment.id(), m.pages[step].slots[1].fragments[position].id);
            assert_eq!(
                fragment.rect(),
                m.pages[step].slots[1].fragments[position].rect
            );
        }
        assert_eq!(page.slots().nth(2).unwrap().fragments().len(), 0);
        assert_eq!(page.slots().nth(3).unwrap().fragments().len(), 0);
    }
}

fn font(css: &str, family: &str) -> peitho_core::export::measured::measure::FontResolution {
    use peitho_core::export::measured::measure::FontResolution;
    FontResolution {
        css_family: css.into(),
        latin: peitho_core::export::measured::test_support::resolved_font(family, true),
        east_asian: None,
    }
}

#[test]
fn export_exporter_fonts_bind_to_each_run_after_capture() {
    let deck = render(RICH);
    let mut value = serde_json::to_value(rich()).unwrap();
    value["pages"][0]["slots"][0]["fragments"][0]["content"]["paragraphs"][0]["runs"][0]["style"]
        ["fontFamily"] = json!("Title, serif");
    value["pages"][0]["slots"][1]["fragments"][2]["content"]["rows"][0]["cells"][0]["paragraphs"]
        [0]["runs"][0]["style"]["fontFamily"] = json!("Table, sans-serif");
    value["pages"][0]["pageNumber"]["style"]["fontFamily"] = json!("Number, monospace");
    let m = serde_json::from_value(value).unwrap();
    let families = [
        "Title, serif",
        "Inter, sans-serif",
        "Table, sans-serif",
        "Number, monospace",
    ];
    let validated = validate_measurement(&deck, &m).unwrap();
    assert_eq!(validated.used_font_families().collect::<Vec<_>>(), families);
    let fonts: Vec<_> = families
        .iter()
        .map(|css| font(css, &format!("Resolved {css}")))
        .collect();

    let plan = peitho_core::export::measured::capture::CapturePlan::new(validated, 1.0, || {
        fonts
            .iter()
            .enumerate()
            .map(|(index, font)| {
                (
                    format!("fonts/fixture-{index}").into(),
                    peitho_core::export::measured::test_support::font_file(&[(
                        1,
                        font.latin.family().as_str(),
                    )]),
                )
            })
            .collect()
    })
    .unwrap();
    let mut results = capture_results(&plan);
    for (id, report) in &mut results.fonts {
        let font = &fonts
            .iter()
            .find(|font| font.css_family == id.css_family)
            .unwrap()
            .latin;
        report.fonts[0].font = peitho_core::export::measured::font_names::ReportedFont::new(
            font.family().as_str(),
            font.is_custom(),
        );
    }
    let completed = plan.complete(results).unwrap();
    let resolved = completed.measurement();
    assert_eq!(resolved.canvas(), m.canvas);
    let page = resolved.pages().next().unwrap();
    assert!(std::ptr::eq(page.slide(), &deck.slides()[0]));
    assert_eq!(page.slots().len(), 4);
    let title = page.slots().next().unwrap().fragments().next().unwrap();
    use peitho_core::export::measured::measure::FontResolvedContent;
    let FontResolvedContent::Text(text) = title.content() else {
        panic!("text pairing");
    };
    let title_run = text.paragraphs().next().unwrap().runs().next().unwrap();
    assert_eq!(title_run.style().font_family, families[0]);
    assert_eq!(title_run.font(), &fonts[0]);
    let table = page.slots().nth(1).unwrap().fragments().nth(2).unwrap();
    let FontResolvedContent::Table(table) = table.content() else {
        panic!("table pairing");
    };
    let paragraph = table
        .rows()
        .next()
        .unwrap()
        .cells()
        .next()
        .unwrap()
        .paragraphs()
        .next()
        .unwrap();
    let table_run = paragraph.runs().next().unwrap();
    assert_eq!(table_run.font(), &fonts[2]);
    let MeasuredContent::Table { rows, .. } = &m.pages[0].slots[1].fragments[2].content else {
        panic!("measured table")
    };
    assert!(std::ptr::eq(
        table_run.style(),
        &rows[0].cells[0].paragraphs[0].runs[0].style
    ));
    assert_eq!(page.page_number().unwrap().font(), &fonts[3]);
    assert!(std::ptr::eq(
        page.page_number().unwrap().measured(),
        m.pages[0].page_number.as_ref().unwrap()
    ));
}

#[test]
fn export_rejects_invalid_steps_page_numbers_lists_and_content_kinds() {
    let deck = render(STEPS);
    let mut m = measurement((0..=3).map(step_page).collect());
    m.pages[3].step = 4;
    reject(
        &deck,
        &m,
        at_page("steps", 4),
        "unexpected step for public reveal mode: expected 0..=3 (steps), got 4",
    );
    let deck = render(&STEPS.replace("public_reveal: steps", "public_reveal: final"));
    let mut m = measurement(vec![step_page(3)]);
    m.pages[0].step = 0;
    reject(
        &deck,
        &m,
        at_page("steps", 0),
        "unexpected step for public reveal mode: expected 3 (final), got 0",
    );

    for source in [
        BASELINE.to_string(),
        format!("---\npage_numbers: current\n---\n<!-- {{\"page_number\":false}} -->\n{BASELINE}"),
    ] {
        let deck = render(&source);
        let mut m = baseline();
        m.pages[0].page_number = rich().pages[0].page_number.clone();
        reject(
            &deck,
            &m,
            MeasurementLocation::PageNumber {
                key: "intro".into(),
                step: 0,
            },
            "disabled",
        );
    }

    let deck = render(RICH);
    let mut value = serde_json::to_value(rich()).unwrap();
    value["pages"][0]["slots"][1]["fragments"][1]["decorations"][0]["fill"] = Value::Null;
    let m = serde_json::from_value(value).unwrap();
    reject(
        &deck,
        &m,
        at_fragment("rich", 0, "body", "body:1", Some(8)),
        "neither fill nor border",
    );
    let mut m = rich();
    let table = m.pages[0].slots[1].fragments[2].content.clone();
    m.pages[0].slots[1].fragments[2].content = m.pages[0].slots[1].fragments[0].content.clone();
    reject(
        &deck,
        &m,
        at_fragment("rich", 0, "body", "body:2", Some(10)),
        "content kind",
    );
    m = rich();
    m.pages[0].slots[1].fragments[0].content = table;
    reject(
        &deck,
        &m,
        at_fragment("rich", 0, "body", "body:0", Some(6)),
        "content kind",
    );

    let deck = render(&format!("---\naspect_ratio: '4:3'\n---\n{BASELINE}"));
    let mut m = baseline();
    m.canvas.w = 960.0;
    assert!(validate_measurement(&deck, &m).is_ok());
    m.canvas.w = 1280.0;
    reject(&deck, &m, MeasurementLocation::Deck, "canvas");
}

#[test]
fn export_list_paragraphs_cannot_smuggle_future_items() {
    let source =
        "---\npublic_reveal: steps\n---\n# List\n\n::: {reveal}\n\n- First.\n- Future.\n\n:::\n";
    let deck = render(source);
    let m = measurement(vec![
        page("list", 0, vec![], vec![]),
        page(
            "list",
            1,
            vec![fragment(
                "body:0",
                json!({"kind":"text", "paragraphs":[item("First.", 0, false, None)]}),
            )],
            vec![],
        ),
        page(
            "list",
            2,
            vec![fragment(
                "body:0",
                json!({"kind":"text", "paragraphs":[item("First.", 0, false, None),item("Future.", 0, false, None)]}),
            )],
            vec![],
        ),
    ]);
    assert!(validate_measurement(&deck, &m).is_ok());
    for continuation in [false, true] {
        let mut value = serde_json::to_value(&m).unwrap();
        let mut extra = paragraph("Future.");
        if continuation {
            extra["list"] = json!({"marker":{"style":"disc","color":color(17,34,51,1.0)},"start":null,"continuation":true,"hangingPx":24.5});
        }
        value["pages"][1]["slots"][1]["fragments"][0]["content"]["paragraphs"]
            .as_array_mut()
            .unwrap()
            .push(extra);
        let bad = serde_json::from_value(value).unwrap();
        reject(
            &deck,
            &bad,
            at_fragment("list", 1, "body", "body:0", Some(8)),
            "visible list items: expected 1 IR paragraphs, got 2",
        );
    }
    let mut missing_marker = serde_json::to_value(&m).unwrap();
    missing_marker["pages"][1]["slots"][1]["fragments"][0]["content"]["paragraphs"][0]["list"] =
        Value::Null;
    reject(
        &deck,
        &serde_json::from_value(missing_marker).unwrap(),
        at_fragment("list", 1, "body", "body:0", Some(8)),
        "list paragraph must carry a list marker",
    );
    let mut bad = serde_json::to_value(&m).unwrap();
    bad["pages"][1]["slots"][1]["fragments"][0]["content"]["paragraphs"][0]["list"]
        ["continuation"] = json!(true);
    reject(
        &deck,
        &serde_json::from_value(bad).unwrap(),
        at_fragment("list", 1, "body", "body:0", Some(8)),
        "visible list items: list continuation differs from IR",
    );
}

#[test]
fn export_marker_styles_require_exactly_their_own_colour() {
    use peitho_core::export::measured::measure::ListMarkerKind;
    for style in [
        "disc",
        "circle",
        "square",
        "decimal",
        "lower-alpha",
        "upper-alpha",
        "lower-roman",
        "upper-roman",
    ] {
        let valid = json!({"style":style,"color":color(1,2,3,0.5)});
        let decoded: ListMarkerKind = serde_json::from_value(valid.clone()).unwrap();
        assert_eq!(serde_json::to_value(decoded).unwrap(), valid);
        assert!(serde_json::from_value::<ListMarkerKind>(json!({"style":style})).is_err());
        assert!(serde_json::from_value::<ListMarkerKind>(
            json!({"style":style,"color":color(1,2,3,0.5),"extra":true})
        )
        .is_err());
    }
    assert!(serde_json::from_value::<ListMarkerKind>(json!({"style":"none"})).is_ok());
    assert!(serde_json::from_value::<ListMarkerKind>(
        json!({"style":"none","color":color(1,2,3,1.0)})
    )
    .is_err());
    assert!(serde_json::from_value::<ListMarkerKind>(
        json!({"style":"hiragana","color":color(1,2,3,1.0)})
    )
    .is_err());
}

#[test]
fn export_marker_colours_are_validated_for_every_supported_style() {
    let deck = render("# List\n\n- Item\n");
    for (index, style) in [
        "disc",
        "circle",
        "square",
        "decimal",
        "lower-alpha",
        "upper-alpha",
        "lower-roman",
        "upper-roman",
    ]
    .iter()
    .enumerate()
    {
        let mut paragraph = item("Item", 0, false, (index >= 3).then_some(1));
        paragraph["list"]["marker"] = json!({"style":style,"color":color(1,2,3,0.5)});
        let value = measurement(vec![page(
            "list",
            0,
            vec![fragment(
                "body:0",
                json!({"kind":"text","paragraphs":[paragraph]}),
            )],
            vec![],
        )]);
        validate_measurement(&deck, &value).unwrap();
        for alpha in [-0.01, 1.01, f64::NAN, f64::INFINITY] {
            let mut bad = value.clone();
            if let MeasuredContent::Text { paragraphs, .. } =
                &mut bad.pages[0].slots[1].fragments[0].content
            {
                let marker = &mut paragraphs[0].list.as_mut().unwrap().marker;
                use peitho_core::export::measured::measure::ListMarkerKind;
                match marker {
                    ListMarkerKind::Disc { color }
                    | ListMarkerKind::Circle { color }
                    | ListMarkerKind::Square { color }
                    | ListMarkerKind::Decimal { color }
                    | ListMarkerKind::LowerAlpha { color }
                    | ListMarkerKind::UpperAlpha { color }
                    | ListMarkerKind::LowerRoman { color }
                    | ListMarkerKind::UpperRoman { color } => color.a = alpha,
                    ListMarkerKind::None {} => unreachable!(),
                }
            }
            reject(
                &deck,
                &bad,
                at_fragment("list", 0, "body", "body:0", Some(3)),
                "color alpha",
            );
        }
    }
}

#[test]
fn export_alphabetic_list_starts_must_be_within_measured_powerpoint_range() {
    let deck = render("# List\n\n- Item\n");
    for style in ["lower-alpha", "upper-alpha"] {
        for start in [0, 1, 26, 27, 3999, 4000, u64::MAX] {
            let mut paragraph = item("Item", 0, true, Some(start));
            paragraph["list"]["marker"]["style"] = json!(style);
            let measured = measurement(vec![page(
                "list",
                0,
                vec![fragment(
                    "body:0",
                    json!({"kind":"text","paragraphs":[paragraph]}),
                )],
                vec![],
            )]);
            if !(1..=26).contains(&start) {
                reject(
                    &deck,
                    &measured,
                    at_fragment("list", 0, "body", "body:0", Some(3)),
                    "alphabetic list start must be within 1..=26",
                );
            } else {
                validate_measurement(&deck, &measured).unwrap();
            }
        }
    }
}

#[test]
fn export_decimal_list_starts_must_be_in_native_range() {
    let deck = render("# List\n\n- Item\n");
    for start in [0, 1, 32767, 32768, u64::MAX] {
        let paragraph = item("Item", 0, true, Some(start));
        let measured = measurement(vec![page(
            "list",
            0,
            vec![fragment(
                "body:0",
                json!({"kind":"text","paragraphs":[paragraph]}),
            )],
            vec![],
        )]);
        if (1..=32767).contains(&start) {
            validate_measurement(&deck, &measured).unwrap();
        } else {
            reject(
                &deck,
                &measured,
                at_fragment("list", 0, "body", "body:0", Some(3)),
                "decimal list start must be within 1..=32767",
            );
        }
    }
}

#[test]
fn export_roman_list_starts_must_be_within_browser_range() {
    let deck = render("# List\n\n- Item\n");
    for style in ["lower-roman", "upper-roman"] {
        for start in [3999, 4000, 0, 1, u64::MAX] {
            let mut paragraph = item("Item", 0, true, Some(start));
            paragraph["list"]["marker"]["style"] = json!(style);
            let measured = measurement(vec![page(
                "list",
                0,
                vec![fragment(
                    "body:0",
                    json!({"kind":"text","paragraphs":[paragraph]}),
                )],
                vec![],
            )]);
            if (1..=3999).contains(&start) {
                validate_measurement(&deck, &measured).unwrap();
            } else {
                reject(
                    &deck,
                    &measured,
                    at_fragment("list", 0, "body", "body:0", Some(3)),
                    "Roman list start must be within 1..=3999",
                );
            }
        }
    }
}

#[test]
fn export_counter_style_changes_require_the_actual_restart_ordinal() {
    for source in [
        "# List\n\n7. First.\n8. Second.\n9. Third.\n",
        "# List\n\n- First.\n- Second.\n- Third.\n",
    ] {
        let deck = render(source);
        let paragraphs: Vec<_> = [
            ("First.", "lower-alpha", Some(7)),
            ("Second.", "upper-roman", Some(8)),
            ("Third.", "upper-roman", None),
        ]
        .into_iter()
        .map(|(text, style, start)| {
            let mut paragraph = item(text, 0, true, start);
            paragraph["list"]["marker"]["style"] = json!(style);
            paragraph
        })
        .collect();
        let good = measurement(vec![page(
            "list",
            0,
            vec![fragment(
                "body:0",
                json!({"kind":"text","paragraphs":paragraphs}),
            )],
            vec![],
        )]);
        validate_measurement(&deck, &good).unwrap();
        for (index, start) in [(1, Value::Null), (2, json!(9))] {
            let mut bad = serde_json::to_value(&good).unwrap();
            bad["pages"][0]["slots"][1]["fragments"][0]["content"]["paragraphs"][index]["list"]
                ["start"] = start;
            reject(
                &deck,
                &serde_json::from_value(bad).unwrap(),
                at_fragment("list", 0, "body", "body:0", Some(3)),
                "list start differs from its IR paragraph role",
            );
        }
    }
}

#[test]
fn export_marker_ownership_is_required_and_closed() {
    let mut value = item("Item", 0, false, None);
    value["list"]["marker"] = json!({"style":"disc","color":color(17,34,51,1.0)});
    assert!(
        serde_json::from_value::<peitho_core::export::measured::measure::MeasuredParagraph>(
            value.clone()
        )
        .is_ok()
    );
    value["list"].as_object_mut().unwrap().remove("marker");
    assert!(
        serde_json::from_value::<peitho_core::export::measured::measure::MeasuredParagraph>(
            value.clone()
        )
        .is_err()
    );
    value["list"]["marker"] = json!("custom");
    assert!(
        serde_json::from_value::<peitho_core::export::measured::measure::MeasuredParagraph>(value)
            .is_err()
    );
}

#[test]
fn export_native_list_markers_require_left_alignment() {
    for ordered in [false, true] {
        let deck = render(if ordered {
            "# List\n\n1. Item\n"
        } else {
            "# List\n\n- Item\n"
        });
        for align in ["left", "center", "right", "justify"] {
            for native in [false, true] {
                let mut p = item("Item", 0, ordered, (native && ordered).then_some(1));
                p["align"] = json!(align);
                if !native {
                    p["list"]["marker"] = json!({"style":"none"});
                }
                let measured = measurement(vec![page(
                    "list",
                    0,
                    vec![fragment("body:0", json!({"kind":"text","paragraphs":[p]}))],
                    vec![],
                )]);
                if native && align != "left" {
                    reject(
                        &deck,
                        &measured,
                        at_fragment("list", 0, "body", "body:0", Some(3)),
                        "native list markers require left alignment",
                    );
                } else {
                    validate_measurement(&deck, &measured).unwrap();
                }
            }
        }
    }
}

#[test]
fn export_background_markers_keep_structure_without_numbering() {
    let deck = render("# List\n\n7. Custom.\n8. Native.\n9. Custom again.\n10. Next.\n");
    let mut custom = item("Custom.", 0, true, None);
    custom["list"]["marker"] = json!({"style":"none"});
    let mut native = item("Native.", 0, true, Some(8));
    native["list"]["marker"] = json!({"style":"decimal","color":color(17,34,51,1.0)});
    let mut custom_again = item("Custom again.", 0, true, None);
    custom_again["list"]["marker"] = json!({"style":"none"});
    let mut next = item("Next.", 0, true, Some(10));
    next["list"]["marker"] = json!({"style":"decimal","color":color(17,34,51,1.0)});
    let m = measurement(vec![page(
        "list",
        0,
        vec![fragment(
            "body:0",
            json!({"kind":"text",
        "paragraphs":[custom, native, custom_again, next]}),
        )],
        vec![],
    )]);
    assert!(validate_measurement(&deck, &m).is_ok());
    let value = serde_json::to_value(&m).unwrap();
    for (index, start) in [
        (0, json!(7)),
        (1, Value::Null),
        (2, json!(9)),
        (3, Value::Null),
    ] {
        let mut bad = value.clone();
        bad["pages"][0]["slots"][1]["fragments"][0]["content"]["paragraphs"][index]["list"]
            ["start"] = start;
        reject(
            &deck,
            &serde_json::from_value(bad).unwrap(),
            at_fragment("list", 0, "body", "body:0", Some(3)),
            "list start differs from its IR paragraph role",
        );
    }
}

#[test]
fn export_list_markers_follow_the_ir_and_ordered_starts_are_required() {
    let deck = render(BASELINE);
    let mut value = serde_json::to_value(baseline()).unwrap();
    value["pages"][0]["slots"][0]["fragments"][0]["content"]["paragraphs"][0]["list"] = json!({"marker":{"style":"disc","color":color(17,34,51,1.0)},"start":null,"continuation":false,"hangingPx":24.5});
    reject(
        &deck,
        &serde_json::from_value(value).unwrap(),
        at_fragment("intro", 0, "title", "title:0", Some(1)),
        "non-list text paragraphs must not carry list markers",
    );

    let deck = render("# List\n\n7. First.\n8. Second.\n");
    let m = measurement(vec![page(
        "list",
        0,
        vec![fragment(
            "body:0",
            json!({"kind":"text", "paragraphs":[item("First.",0,true,None),item("Second.",0,true,None)]}),
        )],
        vec![],
    )]);
    reject(
        &deck,
        &m,
        at_fragment("list", 0, "body", "body:0", Some(3)),
        "list start differs from its IR paragraph role",
    );

    let deck = render("# List\n\n- First.\n");
    let mut p = item("", 0, false, None);
    p["runs"] = json!([]);
    let m = measurement(vec![page(
        "list",
        0,
        vec![fragment("body:0", json!({"kind":"text", "paragraphs":[p]}))],
        vec![],
    )]);
    reject(
        &deck,
        &m,
        at_fragment("list", 0, "body", "body:0", Some(3)),
        "text-bearing IR paragraph requires a non-empty run",
    );
}

#[test]
fn export_wire_color_is_rgba() {
    let mut value = serde_json::to_value(baseline()).unwrap();
    value["pages"][0]["slots"][0]["fragments"][0]["content"]["paragraphs"][0]["runs"][0]["style"]
        ["color"] = json!({"r":17,"g":34,"b":51,"a":0.5});
    assert!(
        serde_json::from_value::<ExportMeasurement>(value).is_ok(),
        "sRGB plus alpha is the wire color"
    );
}

#[test]
fn export_alignment_is_resolved_to_physical_directions() {
    for align in ["start", "end"] {
        let mut value = serde_json::to_value(baseline()).unwrap();
        value["pages"][0]["slots"][0]["fragments"][0]["content"]["paragraphs"][0]["align"] =
            json!(align);
        reject_wire(value, &format!("unknown variant `{align}`"));
    }
}

#[test]
fn export_content_pairing_preserves_empty_structure_and_picture_policy() {
    use peitho_core::export::measured::measure::{FontResolvedContent, ValidatedContent};
    let source = RICH
        .replace("fn main() {}\n```", "\n```")
        .replace("| Cell |       |", "|      |       |");
    let deck = render(&source);
    let mut value = serde_json::to_value(rich()).unwrap();
    value["pages"][0]["slots"][1]["fragments"][2]["content"]["rows"][1]["cells"][1]["paragraphs"] =
        json!([]);
    value["pages"][0]["slots"][1]["fragments"][2]["content"]["rows"][1]["cells"][0]["paragraphs"] =
        json!([]);
    let mut empty = paragraph("");
    empty["runs"] = json!([]);
    value["pages"][0]["slots"][2]["fragments"][0]["content"]["paragraphs"][1] = empty;
    let m = serde_json::from_value(value).unwrap();
    let paired = validate_measurement(&deck, &m).unwrap();
    let page = paired.pages().next().unwrap();
    let body = page.slots().nth(1).unwrap();
    let ValidatedContent::Table { columns, rows, .. } = body.fragments().nth(2).unwrap().content()
    else {
        panic!("validated table")
    };
    assert_eq!(*columns, [300.25, 299.75]);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[1].cells().len(), 2);
    assert!(rows[1].cells().all(|cell| cell.paragraphs().len() == 0));
    assert_eq!(rows[1].cells().nth(1).unwrap().paragraphs().len(), 0);
    let ValidatedContent::Text { paragraphs, .. } = page
        .slots()
        .nth(2)
        .unwrap()
        .fragments()
        .next()
        .unwrap()
        .content()
    else {
        panic!("validated code text")
    };
    assert_eq!(paragraphs.len(), 2);
    assert_eq!(paragraphs[1].runs().len(), 0);
    let images = page.slots().nth(3).unwrap();
    let ValidatedContent::Picture { src, .. } = images.fragments().next().unwrap().content() else {
        panic!("validated native picture")
    };
    assert_eq!(src.as_str(), image_src("native.png"));
    assert!(matches!(
        images.fragments().nth(1).unwrap().content(),
        ValidatedContent::Raster { .. }
    ));

    let plan = peitho_core::export::measured::test_support::capture_plan(paired, 1.0).unwrap();
    let results = capture_results(&plan);
    let completed = plan.complete(results).unwrap();
    let resolved = completed.measurement();
    let page = resolved.pages().next().unwrap();
    let table_fragment = page.slots().nth(1).unwrap().fragments().nth(2).unwrap();
    let FontResolvedContent::Table(table) = table_fragment.content() else {
        panic!("resolved table")
    };
    assert_eq!(table.columns(), [300.25, 299.75]);
    assert_eq!(table.rows().len(), 2);
    let row = table.rows().nth(1).unwrap();
    assert_eq!(row.height_px(), 40.75);
    assert_eq!(row.cells().nth(1).unwrap().paragraphs().len(), 0);
    let first_cell = table.rows().next().unwrap().cells().next().unwrap();
    let first_paragraph = first_cell.paragraphs().next().unwrap();
    assert_eq!(
        first_paragraph
            .runs()
            .next()
            .unwrap()
            .font()
            .latin
            .family()
            .as_str(),
        "Actual custom fallback"
    );
    assert_eq!(first_paragraph.runs().next().unwrap().text(), "Head");
    let code = page.slots().nth(2).unwrap().fragments().next().unwrap();
    let FontResolvedContent::Text(text) = code.content() else {
        panic!("resolved code text")
    };
    assert_eq!(text.paragraphs().len(), 2);
    assert_eq!(text.paragraphs().nth(1).unwrap().runs().len(), 0);
    let image = page.slots().nth(3).unwrap().fragments().next().unwrap();
    let FontResolvedContent::Picture { src, .. } = image.content() else {
        panic!("resolved native picture")
    };
    assert_eq!(src.as_str(), image_src("native.png"));
    assert!(matches!(
        page.slots()
            .nth(3)
            .unwrap()
            .fragments()
            .nth(1)
            .unwrap()
            .content(),
        FontResolvedContent::Raster { .. }
    ));
}

#[test]
fn export_list_continuations_retain_their_ir_owner() {
    let source = "# Lists\n\n- First.\n\n  More.\n\n  - Nested.\n\n  After child.\n\n- Second.\n\n> Quote.\n>\n> - Quoted.\n>\n>   Continued.\n";
    let deck = render(source);
    let continuation = |text, level| {
        let mut p = item(text, level, false, None);
        p["list"]["continuation"] = json!(true);
        p
    };
    let mut nested = item("Nested.", 1, false, None);
    nested["list"]["marker"]["style"] = json!("circle");
    let m = measurement(vec![page(
        "lists",
        0,
        vec![
            fragment(
                "body:0",
                json!({"kind":"text","paragraphs":[
            item("First.",0,false,None), continuation("More.",0), nested,
            continuation("After child.",0), item("Second.",0,false,None)]}),
            ),
            fragment(
                "body:1",
                json!({"kind":"text","paragraphs":[paragraph("Quote."),item("Quoted.",0,false,None),continuation("Continued.",0)]}),
            ),
        ],
        vec![],
    )]);
    assert!(validate_measurement(&deck, &m).is_ok());
    for index in [1, 3] {
        for marker in [
            json!({"style":"circle","color":color(17,34,51,1.0)}),
            json!({"style":"disc","color":color(200,100,50,1.0)}),
            json!({"style":"disc","color":color(17,34,51,0.5)}),
            json!({"style":"none"}),
            json!({"style":"decimal","color":color(17,34,51,1.0)}),
        ] {
            let mut bad = serde_json::to_value(&m).unwrap();
            bad["pages"][0]["slots"][1]["fragments"][0]["content"]["paragraphs"][index]["list"]
                ["marker"] = marker;
            reject(
                &deck,
                &serde_json::from_value(bad).unwrap(),
                at_fragment("lists", 0, "body", "body:0", Some(3)),
                "list continuation marker differs from its item's first paragraph",
            );
        }
    }
    let mut bad = serde_json::to_value(&m).unwrap();
    bad["pages"][0]["slots"][1]["fragments"][0]["content"]["paragraphs"][3]["level"] = json!(1);
    reject(
        &deck,
        &serde_json::from_value(bad).unwrap(),
        at_fragment("lists", 0, "body", "body:0", Some(3)),
        "list level differs from its IR owner",
    );

    let deck = render("# Ordered\n\n7. First.\n8. Second.\n");
    let m = measurement(vec![page(
        "ordered",
        0,
        vec![fragment(
            "body:0",
            json!({"kind":"text","paragraphs":[item("First.",0,true,Some(7)),item("Second.",0,true,None)]}),
        )],
        vec![],
    )]);
    assert!(validate_measurement(&deck, &m).is_ok());
    let mut bad = serde_json::to_value(&m).unwrap();
    bad["pages"][0]["slots"][1]["fragments"][0]["content"]["paragraphs"][1]["list"]["start"] =
        json!(8);
    reject(
        &deck,
        &serde_json::from_value(bad).unwrap(),
        at_fragment("ordered", 0, "body", "body:0", Some(3)),
        "list start differs from its IR paragraph role",
    );
}

#[test]
fn export_measured_colors_validate_every_site_without_css_parsing() {
    let deck = render(RICH);
    let mut value = serde_json::to_value(rich()).unwrap();
    value["pages"][0]["slots"][0]["fragments"][0]["content"]["paragraphs"][0]["runs"][0]["style"]
        ["highlight"] = color(1, 2, 3, 0.5);
    value["pages"][0]["slots"][1]["fragments"][1]["decorations"][0]["border"] =
        json!({"color":color(4,5,6,0.5),"widthPx":1.0});
    value["pages"][0]["pageNumber"]["style"]["highlight"] = color(7, 8, 9, 0.5);
    let sites = [
        "/pages/0/slots/0/fragments/0/content/paragraphs/0/runs/0/style/color",
        "/pages/0/slots/0/fragments/0/content/paragraphs/0/runs/0/style/highlight",
        "/pages/0/slots/2/fragments/0/box/fill",
        "/pages/0/slots/2/fragments/0/box/border/color",
        "/pages/0/slots/1/fragments/1/decorations/0/fill",
        "/pages/0/slots/1/fragments/1/decorations/0/border/color",
        "/pages/0/slots/1/fragments/2/content/rows/0/cells/0/fill",
        "/pages/0/slots/1/fragments/2/content/rows/0/cells/0/borders/1/color",
        "/pages/0/slots/1/fragments/2/content/rows/0/cells/0/paragraphs/0/runs/0/style/color",
        "/pages/0/pageNumber/style/color",
        "/pages/0/pageNumber/style/highlight",
    ];
    for site in sites {
        let location = if site.contains("pageNumber") {
            MeasurementLocation::PageNumber {
                key: "rich".into(),
                step: 0,
            }
        } else if site.contains("slots/2") {
            at_fragment("rich", 0, "code", "code:0", Some(18))
        } else if site.contains("slots/0") {
            at_fragment("rich", 0, "title", "title:0", Some(4))
        } else if site.contains("fragments/1") {
            at_fragment("rich", 0, "body", "body:1", Some(8))
        } else {
            at_fragment("rich", 0, "body", "body:2", Some(10))
        };
        for alpha in [0.0, 0.5, 1.0] {
            let mut good = value.clone();
            *good.pointer_mut(site).unwrap() = color(0, 128, 255, alpha);
            assert!(
                validate_measurement(&deck, &serde_json::from_value(good).unwrap()).is_ok(),
                "valid alpha at {site}"
            );
        }
        for alpha in [-0.01, 1.01] {
            let mut bad = value.clone();
            *bad.pointer_mut(site).unwrap() = color(0, 128, 255, alpha);
            reject(
                &deck,
                &serde_json::from_value(bad).unwrap(),
                location.clone(),
                "color alpha",
            );
        }
        for channel in ["r", "g", "b"] {
            for invalid in [json!(-1), json!(256), json!(1.5)] {
                let mut bad = value.clone();
                bad.pointer_mut(site).unwrap()[channel] = invalid;
                reject_wire(bad, "expected u8");
            }
        }
        let mut bad = value.clone();
        *bad.pointer_mut(site).unwrap() = json!("#123456");
        reject_wire(bad, "expected struct MeasuredColor");
    }
    for alpha in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let mut bad = rich();
        if let MeasuredContent::Text { paragraphs, .. } =
            &mut bad.pages[0].slots[1].fragments[0].content
        {
            paragraphs[0].runs[0].style.color.a = alpha;
        }
        reject(
            &deck,
            &bad,
            at_fragment("rich", 0, "body", "body:0", Some(6)),
            "color alpha",
        );
        let mut bad = rich();
        bad.pages[0].page_number.as_mut().unwrap().style.color.a = alpha;
        reject(
            &deck,
            &bad,
            MeasurementLocation::PageNumber {
                key: "rich".into(),
                step: 0,
            },
            "color alpha",
        );
    }
}

#[test]
fn export_container_comments_are_retained_in_ir_and_raw_html_is_rejected_at_parse() {
    for (source, needle) in [
        (
            "# Quote\n\n> Quote.\n>\n> <!-- pause here -->\n",
            "<!-- pause here -->",
        ),
        ("# List\n\n- a\n\n  <!-- note -->\n\n  b\n", "<!-- note -->"),
    ] {
        let deck = render(source);
        let slide = &deck.slides()[0];
        let fragment = &slide.slots().get_by_str("body").unwrap().fragments()[0];
        assert!(
            fragment.markdown().contains(needle),
            "retained Markdown: {:?}",
            fragment.markdown()
        );
        assert!(
            !slide.html().contains(needle),
            "rendered HTML: {}",
            slide.html()
        );
    }
    for source in [
        "# Raw\n\n- a <span>raw</span>\n",
        "# Raw\n\n> <div>\n> raw\n> </div>\n",
    ] {
        let error = peitho_core::parse_deck(
            source,
            peitho_core::parse_frontmatter(source).unwrap(),
            &Highlighter::defaults(),
        )
        .err()
        .expect("raw HTML is rejected during parse");
        assert_eq!(error.line, Some(3));
        assert_eq!(error.message, "unsupported construct 'html'");
        assert!(!error.help.is_empty());
    }
}

#[test]
fn export_plan_drops_renderer_comments() {
    let deck = render("# Quote\n\n> Quote.\n>\n> <!-- pause here -->\n");
    let m = measurement(vec![page(
        "quote",
        0,
        vec![fragment("body:0", text("Quote."))],
        vec![],
    )]);
    validate_measurement(&deck, &m).expect("renderer drops the comment block");
    let deck = render("# List\n\n- a\n\n  <!-- note -->\n\n  b\n");
    let mut continued = item("b", 0, false, None);
    continued["list"]["continuation"] = json!(true);
    let m = measurement(vec![page(
        "list",
        0,
        vec![fragment(
            "body:0",
            json!({"kind":"text", "paragraphs":[item("a",0,false,None),continued]}),
        )],
        vec![],
    )]);
    validate_measurement(&deck, &m).expect("comment is not a continuation paragraph");
}

#[test]
fn export_paragraph_counts_and_non_list_levels_follow_ir() {
    let deck = render(BASELINE);
    let mut value = serde_json::to_value(baseline()).unwrap();
    value["pages"][0]["slots"][0]["fragments"][0]["content"]["paragraphs"]
        .as_array_mut()
        .unwrap()
        .push(paragraph("extra"));
    reject(
        &deck,
        &serde_json::from_value(value).unwrap(),
        at_fragment("intro", 0, "title", "title:0", Some(1)),
        "expected 1 IR paragraphs",
    );
    let mut value = serde_json::to_value(baseline()).unwrap();
    value["pages"][0]["slots"][1]["fragments"][0]["content"]["paragraphs"][0]["level"] = json!(1);
    reject(
        &deck,
        &serde_json::from_value(value).unwrap(),
        at_fragment("intro", 0, "body", "body:0", Some(3)),
        "non-list paragraph level must be zero",
    );
    let mut value = serde_json::to_value(baseline()).unwrap();
    value["pages"][0]["slots"][2]["fragments"][0]["content"]["paragraphs"]
        .as_array_mut()
        .unwrap()
        .push(paragraph("extra code line"));
    reject(
        &deck,
        &serde_json::from_value(value).unwrap(),
        at_fragment("intro", 0, "code", "code:0", Some(5)),
        "expected 1 IR paragraphs",
    );
    let deck = render(RICH);
    let mut value = serde_json::to_value(rich()).unwrap();
    value["pages"][0]["slots"][1]["fragments"][2]["content"]["rows"][0]["cells"][0]["paragraphs"]
        .as_array_mut()
        .unwrap()
        .push(paragraph("extra cell paragraph"));
    reject(
        &deck,
        &serde_json::from_value(value).unwrap(),
        at_fragment("rich", 0, "body", "body:2", Some(10)),
        "table cell expects at most 1 paragraph",
    );
}

#[test]
fn export_run_style_is_nested_and_titled_code_has_two_paragraphs() {
    let mut value = serde_json::to_value(baseline()).unwrap();
    let wire_run =
        &mut value["pages"][0]["slots"][0]["fragments"][0]["content"]["paragraphs"][0]["runs"][0];
    assert_eq!(wire_run["style"], style());
    assert!(wire_run.get("fontFamily").is_none());
    assert!(serde_json::from_value::<ExportMeasurement>(value).is_ok());
    let mut flat = serde_json::to_value(baseline()).unwrap();
    flat["pages"][0]["slots"][0]["fragments"][0]["content"]["paragraphs"][0]["runs"][0]
        ["fontFamily"] = json!("Inter");
    reject_wire(flat, "unknown field `fontFamily`");
    let deck = render("# Titled\n\n```rust title=Example\nfirst();\nsecond();\n```\n");
    let mut code = paragraph("first();");
    let mut second = run("second();");
    second["breakBefore"] = json!(1);
    code["runs"].as_array_mut().unwrap().push(second);
    let m = measurement(vec![page(
        "titled",
        0,
        vec![],
        vec![fragment(
            "code:0",
            json!({"kind":"text","paragraphs":[paragraph("Example"),code]}),
        )],
    )]);
    validate_measurement(&deck, &m).unwrap();
    let mut missing = serde_json::to_value(&m).unwrap();
    missing["pages"][0]["slots"][2]["fragments"][0]["content"]["paragraphs"]
        .as_array_mut()
        .unwrap()
        .remove(0);
    reject(
        &deck,
        &serde_json::from_value(missing).unwrap(),
        at_fragment("titled", 0, "code", "code:0", Some(3)),
        "expected 2 IR paragraphs",
    );
    let mut extra = serde_json::to_value(&m).unwrap();
    extra["pages"][0]["slots"][2]["fragments"][0]["content"]["paragraphs"]
        .as_array_mut()
        .unwrap()
        .push(paragraph("extra"));
    reject(
        &deck,
        &serde_json::from_value(extra).unwrap(),
        at_fragment("titled", 0, "code", "code:0", Some(3)),
        "expected 2 IR paragraphs",
    );
}

#[test]
fn export_pairs_expose_the_ir_slots_without_lookup() {
    let deck = render(BASELINE);
    let m = baseline();
    let paired = validate_measurement(&deck, &m).unwrap();
    for slot in paired.pages().next().unwrap().slots() {
        assert_eq!(slot.name(), &slot.source().contract().name);
        assert!(std::ptr::eq(
            slot.source(),
            deck.slides()[0].slots().get(slot.name()).unwrap()
        ));
    }
    let plan = peitho_core::export::measured::test_support::capture_plan(paired, 1.0).unwrap();
    let results = capture_results(&plan);
    let completed = plan.complete(results).unwrap();
    let resolved = completed.measurement();
    for slot in resolved.pages().next().unwrap().slots() {
        assert_eq!(slot.name(), &slot.source().contract().name);
        assert!(std::ptr::eq(
            slot.source(),
            deck.slides()[0].slots().get(slot.name()).unwrap()
        ));
    }
}

#[test]
fn export_footnote_continuations_follow_public_parser_and_nested_tables_keep_owners() {
    let deck = render("# Notes\n\nRef[^n].\n\n[^n]: First.\n\n    Second.\n");
    let peitho_core::domain::FragmentKind::Footnotes { entries } = deck.slides()[0]
        .slots()
        .get_by_str("body")
        .unwrap()
        .fragments()[1]
        .kind()
    else {
        panic!("footnotes");
    };
    assert_eq!(entries[0].markdown(), "First.");
    // The public parser keeps the first paragraph as the entry and makes the
    // separated, indented continuation a code fragment (existing behavior).
    let m = measurement(vec![page(
        "notes",
        0,
        vec![
            fragment("body:0", text("Ref1.")),
            fragment(
                "body:1",
                json!({"kind":"text","paragraphs":[item("First.",0,true,Some(1))]}),
            ),
        ],
        vec![fragment("code:0", text("Second."))],
    )]);
    validate_measurement(&deck, &m).expect("preserve the parser's footnote/code boundary");

    let source = "# Containers\n\n- Lead.\n\n  | A | B |\n  | - | - |\n  | C | D |\n\n  Tail.\n\n> Lead.\n>\n> | Q | R |\n> | - | - |\n> | S | T |\n";
    let deck = render(source);
    let list_paragraphs: Vec<_> = ["Lead.", "A", "B", "C", "D", "Tail."]
        .into_iter()
        .enumerate()
        .map(|(i, text)| {
            let mut p = item(text, 0, false, None);
            p["list"]["continuation"] = json!(i > 0);
            p
        })
        .collect();
    let quote_paragraphs: Vec<_> = ["Lead.", "Q", "R", "S", "T"]
        .into_iter()
        .map(paragraph)
        .collect();
    let m = measurement(vec![page(
        "containers",
        0,
        vec![
            fragment(
                "body:0",
                json!({"kind":"text","paragraphs":list_paragraphs}),
            ),
            fragment(
                "body:1",
                json!({"kind":"text","paragraphs":quote_paragraphs}),
            ),
        ],
        vec![],
    )]);
    validate_measurement(&deck, &m).expect("nested tables flatten to one paragraph per cell");
    for (index, line) in [(0, 3), (1, 11)] {
        let mut bad = serde_json::to_value(&m).unwrap();
        bad["pages"][0]["slots"][1]["fragments"][index]["content"]["paragraphs"][3]["runs"] =
            json!([]);
        reject(
            &deck,
            &serde_json::from_value(bad).unwrap(),
            at_fragment(
                "containers",
                0,
                "body",
                &format!("body:{index}"),
                Some(line),
            ),
            "text-bearing IR paragraph requires a non-empty run",
        );
    }
}

#[test]
fn export_list_start_rules_cover_unordered_and_continuation_paragraphs() {
    for ordered in [false, true] {
        let deck = render(if ordered {
            "# List\n\n7. First.\n\n   Continued.\n"
        } else {
            "# List\n\n- First.\n\n  Continued.\n"
        });
        let mut continued = item("Continued.", 0, ordered, None);
        continued["list"]["continuation"] = json!(true);
        let m = measurement(vec![page(
            "list",
            0,
            vec![fragment(
                "body:0",
                json!({"kind":"text","paragraphs":[item("First.",0,ordered,ordered.then_some(42)),continued]}),
            )],
            vec![],
        )]);
        validate_measurement(&deck, &m)
            .expect("the first rendered ordinal need not equal the Markdown start");
        for index in if ordered { vec![1] } else { vec![0, 1] } {
            let mut bad = serde_json::to_value(&m).unwrap();
            bad["pages"][0]["slots"][1]["fragments"][0]["content"]["paragraphs"][index]["list"]
                ["start"] = json!(1);
            reject(
                &deck,
                &serde_json::from_value(bad).unwrap(),
                at_fragment("list", 0, "body", "body:0", Some(3)),
                "list start differs from its IR paragraph role",
            );
        }
    }
}

#[test]
fn export_table_cell_levels_and_code_line_shape_are_validated() {
    let deck = render(RICH);
    let mut bad = serde_json::to_value(rich()).unwrap();
    bad["pages"][0]["slots"][1]["fragments"][2]["content"]["rows"][0]["cells"][0]["paragraphs"]
        [0]["level"] = json!(1);
    reject(
        &deck,
        &serde_json::from_value(bad).unwrap(),
        at_fragment("rich", 0, "body", "body:2", Some(10)),
        "non-list paragraph level must be zero",
    );
    let deck = render(BASELINE);
    let mut bad = serde_json::to_value(baseline()).unwrap();
    bad["pages"][0]["slots"][2]["fragments"][0]["content"]["paragraphs"][0]["runs"][0]["text"] =
        json!("line one\nline two");
    reject(
        &deck,
        &serde_json::from_value(bad).unwrap(),
        at_fragment("intro", 0, "code", "code:0", Some(5)),
        "code lines must use breakBefore",
    );
}

#[test]
fn export_resolved_font_family_is_validated_at_the_exporter_boundary() {
    use peitho_core::export::measured::design::Typeface;
    let resolved = peitho_core::export::measured::test_support::resolved_font("Inter", false);
    assert_eq!(resolved.family().as_str(), "Inter");
    for (family, reason) in [
        ("", "must be non-empty XML text"),
        (" ", "must be non-empty XML text"),
        ("+mn-lt", "theme-font reference"),
        ("bad\u{000b}font", "must be non-empty XML text"),
    ] {
        let error = Typeface::new(family).unwrap_err().to_string();
        assert!(error.contains(reason), "{error}");
    }
}

#[test]
fn export_empty_list_item_preserves_a_zero_run_paragraph() {
    let deck = render("# Empty\n\n- \n");
    let source = &deck.slides()[0]
        .slots()
        .get_by_str("body")
        .unwrap()
        .fragments()[0];
    assert!(matches!(
        source.kind(),
        peitho_core::domain::FragmentKind::List
    ));
    assert_eq!(source.markdown(), "-");
    assert!(deck.slides()[0].html().contains("<li></li>"));
    let mut empty = item("", 0, false, None);
    empty["runs"] = json!([]);
    let m = measurement(vec![page(
        "empty",
        0,
        vec![fragment(
            "body:0",
            json!({"kind":"text","paragraphs":[empty]}),
        )],
        vec![],
    )]);
    validate_measurement(&deck, &m).expect("the real empty item has one zero-run paragraph");
    let mut zero_height = m.clone();
    zero_height.pages[0].slots[1].fragments[0].rect = None;
    zero_height.pages[0].slots[1].fragments[0].content = MeasuredContent::Text {
        text_end_px: 0.0,
        paragraphs: vec![],
    };
    validate_measurement(&deck, &zero_height).expect("an empty item may have no box");
}

#[test]
fn export_bare_blockquote_preserves_its_empty_paragraph_plan() {
    let deck = render("# Empty\n\n> \n");
    let source = &deck.slides()[0]
        .slots()
        .get_by_str("body")
        .unwrap()
        .fragments()[0];
    assert!(matches!(
        source.kind(),
        peitho_core::domain::FragmentKind::Blockquote
    ));
    assert_eq!(source.markdown(), ">");
    assert!(deck.slides()[0]
        .html()
        .contains("<blockquote>\n</blockquote>"));
    let mut m = measurement(vec![page(
        "empty",
        0,
        vec![fragment("body:0", json!({"kind":"text","paragraphs":[]}))],
        vec![],
    )]);
    m.pages[0].slots[1].fragments[0].rect = None;
    validate_measurement(&deck, &m).expect("the bare blockquote has no inner paragraph");
}

#[test]
fn export_zero_size_rects_reject_text_bearing_ir_and_non_text_content() {
    let deck = render(RICH);
    let m = rich();
    validate_measurement(&deck, &m).unwrap();
    for (slot_index, fragment_index, slot, id, line) in [
        (0, 0, "title", "title:0", 4),
        (1, 0, "body", "body:0", 6),
        (1, 1, "body", "body:1", 8),
        (1, 2, "body", "body:2", 10),
        (1, 3, "body", "body:3", 14),
        (2, 0, "code", "code:0", 18),
        (3, 0, "image", "image:0", 22),
        (3, 1, "image", "image:1", 24),
        (3, 2, "image", "image:2", 26),
    ] {
        for (w, h) in [(0.0, 100.0), (600.0, 0.0), (0.0, 0.0)] {
            let mut bad = m.clone();
            let rect = bad.pages[0].slots[slot_index].fragments[fragment_index]
                .rect
                .as_mut()
                .unwrap();
            rect.w = w;
            rect.h = h;
            reject(
                &deck,
                &bad,
                at_fragment("rich", 0, slot, id, Some(line)),
                "fragment rect size must be positive",
            );
        }
    }

    let mut empty_table =
        serde_json::to_value(&rich().pages[0].slots[1].fragments[2].content).unwrap();
    for row in empty_table["rows"].as_array_mut().unwrap() {
        for cell in row["cells"].as_array_mut().unwrap() {
            cell["paragraphs"] = json!([]);
        }
    }
    for (source, key, content) in [
        (
            "# List\n\n- Item\n",
            "list",
            json!({"kind":"text","paragraphs":[item("Item",0,false,None)]}),
        ),
        (
            "# Table\n\n| | |\n| --- | --- |\n| | |\n",
            "table",
            empty_table,
        ),
    ] {
        let deck = render(source);
        let m = measurement(vec![page(
            key,
            0,
            vec![fragment("body:0", content)],
            vec![],
        )]);
        let mut m = m;
        if key == "table" {
            // The copied cell geometry and its table frame share one origin.
            m.pages[0].slots[1].fragments[0].rect = rich().pages[0].slots[1].fragments[2].rect;
        }
        validate_measurement(&deck, &m).unwrap();
        for (w, h) in [(0.0, 100.0), (600.0, 0.0), (0.0, 0.0)] {
            let mut bad = m.clone();
            bad.pages[0].slots[1].fragments[0].rect.as_mut().unwrap().w = w;
            bad.pages[0].slots[1].fragments[0].rect.as_mut().unwrap().h = h;
            reject(
                &deck,
                &bad,
                at_fragment(key, 0, "body", "body:0", Some(3)),
                "fragment rect size must be positive",
            );
        }
    }
}

#[test]
fn export_text_bearing_ir_paragraphs_require_nonempty_runs() {
    let deck = render(BASELINE);
    let value = serde_json::to_value(baseline()).unwrap();
    for (path, slot, id, line) in [
        (
            "/pages/0/slots/0/fragments/0/content/paragraphs/0/runs",
            "title",
            "title:0",
            1,
        ),
        (
            "/pages/0/slots/1/fragments/0/content/paragraphs/0/runs",
            "body",
            "body:0",
            3,
        ),
        (
            "/pages/0/slots/2/fragments/0/content/paragraphs/0/runs",
            "code",
            "code:0",
            5,
        ),
    ] {
        for runs in [json!([]), json!([run("")])] {
            let mut bad = value.clone();
            *bad.pointer_mut(path).unwrap() = runs;
            reject(
                &deck,
                &serde_json::from_value(bad).unwrap(),
                at_fragment("intro", 0, slot, id, Some(line)),
                "text-bearing IR paragraph requires a non-empty run",
            );
        }
    }
    let deck = render(RICH);
    let value = serde_json::to_value(rich()).unwrap();
    // Text in the other paragraph must not mask a missing code title or body.
    for index in [0, 1] {
        for runs in [json!([]), json!([run("")])] {
            let mut bad = value.clone();
            bad["pages"][0]["slots"][2]["fragments"][0]["content"]["paragraphs"][index]["runs"] =
                runs;
            reject(
                &deck,
                &serde_json::from_value(bad).unwrap(),
                at_fragment("rich", 0, "code", "code:0", Some(18)),
                "text-bearing IR paragraph requires a non-empty run",
            );
        }
    }
}

#[test]
fn export_native_table_cells_require_their_own_ir_text() {
    let deck = render(RICH);
    let value = serde_json::to_value(rich()).unwrap();
    let mut zero_run = paragraph("");
    zero_run["runs"] = json!([]);
    for (row, column) in [(0, 0), (0, 1), (1, 0)] {
        for (paragraphs, reason) in [
            (json!([]), "table cell: expected 1 IR paragraphs, got 0"),
            (
                json!([zero_run]),
                "text-bearing IR paragraph requires a non-empty run",
            ),
            (
                json!([paragraph("")]),
                "text-bearing IR paragraph requires a non-empty run",
            ),
        ] {
            let mut bad = value.clone();
            let cell = &mut bad["pages"][0]["slots"][1]["fragments"][2]["content"]["rows"][row]
                ["cells"][column];
            cell["paragraphs"] = paragraphs;
            reject(
                &deck,
                &serde_json::from_value(bad).unwrap(),
                at_fragment("rich", 0, "body", "body:2", Some(10)),
                reason,
            );
        }
    }
}

#[test]
fn export_text_presence_follows_visible_ir_and_inline_code() {
    let deck =
        render("---\npublic_reveal: steps\n---\n# List\n\n::: {reveal}\n\n- \n- `Future`\n\n:::\n");
    let mut empty = item("", 0, false, None);
    empty["runs"] = json!([]);
    let mut m = measurement(vec![
        page("list", 0, vec![], vec![]),
        page(
            "list",
            1,
            vec![fragment(
                "body:0",
                json!({"kind":"text","paragraphs":[empty]}),
            )],
            vec![],
        ),
        page(
            "list",
            2,
            vec![fragment(
                "body:0",
                json!({"kind":"text","paragraphs":[empty,item("Future",0,false,None)]}),
            )],
            vec![],
        ),
    ]);
    m.pages[1].slots[1].fragments[0].rect = None;
    m.pages[1].slots[1].fragments[0].content = MeasuredContent::Text {
        text_end_px: 0.0,
        paragraphs: vec![],
    };
    validate_measurement(&deck, &m)
        .expect("hidden text must not make the visible empty item text-bearing");
    let mut zero_height = m.clone();
    zero_height.pages[2].slots[1].fragments[0]
        .rect
        .as_mut()
        .unwrap()
        .h = 0.0;
    reject(
        &deck,
        &zero_height,
        at_fragment("list", 2, "body", "body:0", Some(8)),
        "fragment rect size must be positive",
    );
    let mut bad = serde_json::to_value(&m).unwrap();
    bad["pages"][2]["slots"][1]["fragments"][0]["content"]["paragraphs"][1]["runs"] = json!([]);
    reject(
        &deck,
        &serde_json::from_value(bad).unwrap(),
        at_fragment("list", 2, "body", "body:0", Some(8)),
        "text-bearing IR paragraph requires a non-empty run",
    );
}

#[test]
fn export_whitespace_only_code_and_title_may_have_zero_runs() {
    let deck = render("# Blank\n\n~~~rust title=\"` `\"\n \t\n~~~\n");
    let mut blank = paragraph("");
    blank["runs"] = json!([]);
    let m = measurement(vec![page(
        "blank",
        0,
        vec![],
        vec![fragment(
            "code:0",
            json!({"kind":"text","paragraphs":[blank,blank]}),
        )],
    )]);
    validate_measurement(&deck, &m).expect("whitespace-only IR is not text-bearing");
}

#[test]
fn export_empty_heading_rect_requires_finite_positive_extents() {
    let deck = render("# \n");
    let title = &deck.slides()[0]
        .slots()
        .get_by_str("title")
        .unwrap()
        .fragments()[0];
    assert!(matches!(
        title.kind(),
        peitho_core::domain::FragmentKind::Heading { level: 1 }
    ));
    assert_eq!(title.plain_text(), "");
    assert_eq!(title.markdown(), "#");

    let mut blank = paragraph("");
    blank["runs"] = json!([]);
    let mut p = page("slide-1", 0, vec![], vec![]);
    p["slots"][0]["fragments"][0]["content"] = json!({"kind":"text","paragraphs":[blank]});
    let mut m = measurement(vec![p]);
    for (w, h) in [(0.0, 100.0), (600.0, 0.0), (0.0, 0.0)] {
        m.pages[0].slots[0].fragments[0].rect.as_mut().unwrap().w = w;
        m.pages[0].slots[0].fragments[0].rect.as_mut().unwrap().h = h;
        reject(
            &deck,
            &m,
            at_fragment("slide-1", 0, "title", "title:0", Some(1)),
            "fragment rect size must be positive",
        );
    }
    for (w, h, reason) in [
        (-1.0, 0.0, "fragment rect size must be positive"),
        (0.0, -1.0, "fragment rect size must be positive"),
        (f64::NAN, 0.0, "fragment rect coordinates must be finite"),
        (0.0, f64::NAN, "fragment rect coordinates must be finite"),
        (
            f64::INFINITY,
            0.0,
            "fragment rect coordinates must be finite",
        ),
        (
            0.0,
            f64::NEG_INFINITY,
            "fragment rect coordinates must be finite",
        ),
    ] {
        m.pages[0].slots[0].fragments[0].rect.as_mut().unwrap().w = w;
        m.pages[0].slots[0].fragments[0].rect.as_mut().unwrap().h = h;
        reject(
            &deck,
            &m,
            at_fragment("slide-1", 0, "title", "title:0", Some(1)),
            reason,
        );
    }
}

#[test]
fn export_rendered_footnote_reference_is_text_bearing() {
    let deck = render("# Note\n\n[^n]\n\n[^n]: Note.\n");
    let m = measurement(vec![page(
        "note",
        0,
        vec![
            fragment("body:0", text("1")),
            fragment(
                "body:1",
                json!({"kind":"text","paragraphs":[item("Note.",0,true,Some(1))]}),
            ),
        ],
        vec![],
    )]);
    validate_measurement(&deck, &m).unwrap();
    let mut bad = serde_json::to_value(&m).unwrap();
    bad["pages"][0]["slots"][1]["fragments"][0]["content"]["paragraphs"][0]["runs"] = json!([]);
    reject(
        &deck,
        &serde_json::from_value(bad).unwrap(),
        at_fragment("note", 0, "body", "body:0", Some(3)),
        "text-bearing IR paragraph requires a non-empty run",
    );
}

#[test]
fn export_capture_plan_accounts_for_backgrounds_rasters_and_diagnostics() {
    let source = RICH.replace(
        "Text with `code` and [link](https://example.com).",
        "Text with `code` and [link](#local). 日本語日本",
    );
    let deck = render_with_css(
        &source,
        "@font-face { font-family: 'Declared but unused'; src: url(unused.woff2); }",
    );
    let mut value = serde_json::to_value(rich()).unwrap();
    value["pages"][0]["slots"][1]["fragments"][0]["content"]["paragraphs"][0]["runs"] = json!([
        run("Text with code and "), {"text":"link", "style":style(), "href":"#local", "breakBefore":0}, run(". 日本語日本")
    ]);
    value["pages"][0]["pageNumber"] = Value::Null;
    let measured: ExportMeasurement = serde_json::from_value(value).unwrap();
    let plan = peitho_core::export::measured::test_support::capture_plan(
        validate_measurement(&deck, &measured).unwrap(),
        1.0,
    )
    .unwrap();
    let mut phases = Vec::new();
    let mut rasters = Vec::new();
    for operation in plan.operations() {
        phases.push(match operation {
            CaptureOperation::Probe(probe) => {
                assert_eq!(probe.id.css_family, "Inter, sans-serif");
                if probe.id.script == FontScript::EastAsian {
                    assert_eq!(
                        probe
                            .characters
                            .chars()
                            .collect::<std::collections::BTreeSet<_>>(),
                        "日本語".chars().collect()
                    );
                    assert_eq!(probe.characters.chars().count(), 3);
                }
                0
            }
            CaptureOperation::Raster(raster) => {
                rasters.push(raster.id.fragment.clone());
                1
            }
            CaptureOperation::Background(_) => 2,
        });
    }
    assert_eq!(phases, [0, 0, 1, 1, 1, 2]);
    assert_eq!(rasters, ["body:3", "image:1", "image:2"]);
    let results = capture_results(&plan);
    let completed = plan.complete(results).unwrap();
    assert_eq!(completed.images().rasters().len(), 3);
    assert_eq!(completed.images().backgrounds().len(), 1);
    for raster in completed.images().rasters().values() {
        assert_eq!(
            raster.placement(),
            peitho_core::export::measured::measure::Rect {
                x: 16.0,
                y: 32.0,
                w: 620.0,
                h: 120.0
            }
        );
        assert_ne!(
            raster.placement(),
            measured.pages[0].slots[1].fragments[3].rect.unwrap()
        );
    }
    let peitho_core::export::measured::measure::FontResolvedContent::Text(text) = completed
        .measurement()
        .pages()
        .next()
        .unwrap()
        .slots()
        .next()
        .unwrap()
        .fragments()
        .next()
        .unwrap()
        .content()
    else {
        panic!("title is text")
    };
    let font = text
        .paragraphs()
        .next()
        .unwrap()
        .runs()
        .next()
        .unwrap()
        .font();
    assert_eq!(font.latin.family().as_str(), "Actual custom fallback");
    assert!(font.latin.is_custom());
    assert_eq!(
        font.east_asian.as_ref().unwrap().family().as_str(),
        "Actual Japanese"
    );
    assert!(!font.east_asian.as_ref().unwrap().is_custom());
    let count = |predicate: fn(&DiagnosticKind) -> bool| {
        completed
            .diagnostics()
            .iter()
            .filter(|diagnostic| predicate(&diagnostic.kind))
            .count()
    };
    assert_eq!(
        count(|kind| matches!(kind, DiagnosticKind::RasterizedFragment { .. })),
        3
    );
    assert_eq!(
        count(|kind| matches!(
            kind,
            DiagnosticKind::Decoration {
                kind: ExportDecorationKind::Gradient,
                ..
            }
        )),
        1
    );
    assert_eq!(
        count(
            |kind| matches!(kind, DiagnosticKind::PlainTextLink { href, reason: PlainTextReason::Relative } if href == "#local")
        ),
        1
    );
    assert_eq!(
        count(
            |kind| matches!(kind, DiagnosticKind::CustomFont { family } if family == "Actual custom fallback")
        ),
        1
    );
    assert_eq!(
        count(|kind| matches!(kind, DiagnosticKind::MissingPageNumber { .. })),
        1
    );
    assert!(completed
        .diagnostics()
        .iter()
        .any(|diagnostic| diagnostic.severity() == DiagnosticSeverity::Note));
    assert!(completed
        .diagnostics()
        .iter()
        .any(|diagnostic| diagnostic.severity() == DiagnosticSeverity::Warning));
    assert!(!completed
        .diagnostics()
        .iter()
        .any(|diagnostic| matches!(&diagnostic.kind,
        DiagnosticKind::CustomFont { family } if family == "Declared but unused")));
    assert_eq!(
        capture_png(3, 2, false).pixel_hash(),
        capture_png(3, 2, true).pixel_hash()
    );
    assert_ne!(
        capture_png(3, 2, false).bytes(),
        capture_png(3, 2, true).bytes()
    );
    assert_ne!(
        capture_png(3, 2, false).pixel_hash(),
        capture_png(2, 3, false).pixel_hash()
    );
}

#[test]
fn export_capture_coverage_is_total_and_located_before_font_resolution() {
    let deck = render(RICH);
    let measured = rich();
    for category in ["font", "raster", "background"] {
        for extra in [false, true] {
            let plan = peitho_core::export::measured::test_support::capture_plan(
                validate_measurement(&deck, &measured).unwrap(),
                1.0,
            )
            .unwrap();
            let mut results = capture_results(&plan);
            let (expected_location, label) = match category {
                "font" => {
                    let (mut id, result) = results.fonts.pop_first().unwrap();
                    let location = id.location.clone();
                    if extra {
                        results.fonts.insert(id.clone(), result.clone());
                        id.css_family = "Declared but unused".into();
                        results.fonts.insert(id, result);
                    }
                    (location, "font probe")
                }
                "raster" => {
                    let (mut id, result) = results.rasters.pop_first().unwrap();
                    let mut location = at_fragment("rich", 0, "body", "body:3", Some(14));
                    if extra {
                        results.rasters.insert(id.clone(), result.clone());
                        id.fragment = "body:999".into();
                        results.rasters.insert(id, result);
                        location = at_fragment("rich", 0, "body", "body:999", None);
                    }
                    (location, "raster PNG")
                }
                "background" => {
                    let (mut id, result) = results.backgrounds.pop_first().unwrap();
                    let mut location = at_page("rich", 0);
                    if extra {
                        results.backgrounds.insert(id.clone(), result.clone());
                        id.step = 99;
                        results.backgrounds.insert(id, result);
                        location = at_page("rich", 99);
                    }
                    (location, "background PNG")
                }
                other => panic!("unexpected test category {other}"),
            };
            let error = plan.complete(results).unwrap_err();
            assert_eq!(error.location, expected_location, "{error}");
            assert!(error.message.contains(label), "{error}");
            assert!(
                error
                    .message
                    .contains(if extra { "extra" } else { "missing" }),
                "{error}"
            );
        }
    }
}

#[test]
fn export_font_reports_choose_majority_deterministically_and_warn_only_for_written_families() {
    let source = BASELINE.replace("Before.", "日本語");
    let deck = render(&source);
    let mut measured = baseline();
    if let MeasuredContent::Text { paragraphs, .. } =
        &mut measured.pages[0].slots[1].fragments[0].content
    {
        paragraphs[0].runs[0].text = "日本語".into();
    } else {
        panic!("paragraph")
    }
    let plan = peitho_core::export::measured::test_support::capture_plan(
        validate_measurement(&deck, &measured).unwrap(),
        1.0,
    )
    .unwrap();
    let mut results = capture_results(&plan);
    for (id, report) in &mut results.fonts {
        report.fonts = if id.script == FontScript::Latin {
            vec![
                ("Z family", false, 5),
                ("A family", false, 5),
                ("Custom fallback", true, 1),
                (".SF NS", false, 1),
            ]
        } else {
            vec![(".Japanese", true, 8)]
        }
        .into_iter()
        .map(|(family, custom, glyph_count)| FontUsage {
            font: peitho_core::export::measured::font_names::ReportedFont::new(family, custom),
            glyph_count,
        })
        .collect();
    }
    // No font declaration is consulted: only reports of actual deck glyphs matter.
    let completed = plan.complete(results).unwrap();
    let diagnostics = completed.diagnostics();
    assert_eq!(
        diagnostics
            .iter()
            .filter(|d| matches!(&d.kind, DiagnosticKind::CustomFont { .. }))
            .count(),
        1
    );
    assert!(!diagnostics.iter().any(
        |d| matches!(&d.kind, DiagnosticKind::CustomFont {family} if family == "Custom fallback")
    ));
    assert!(!diagnostics.iter().any(
        |d| matches!(&d.kind, DiagnosticKind::PrivateSystemFont {family} if family == ".SF NS")
    ));
    assert_eq!(diagnostics.iter().filter(|d| matches!(&d.kind, DiagnosticKind::PrivateSystemFont {family} if family == ".Japanese")).count(), 1);
    let fallback = diagnostics
        .iter()
        .find_map(|d| match &d.kind {
            DiagnosticKind::FontFallback {
                selected, others, ..
            } => Some((selected, others)),
            _ => None,
        })
        .unwrap();
    assert_eq!(fallback.0.family().as_str(), "A family");
    assert_eq!(
        fallback
            .1
            .iter()
            .map(|f| f.family().as_str())
            .collect::<Vec<_>>(),
        ["Z family", ".SF NS", "Custom fallback"]
    );
}

#[test]
fn export_decoration_wire_kinds_are_closed() {
    let diagnostic =
        json!({"key":"intro", "step":0, "slot":"body", "fragment":"body:0", "kind":"gradient"});
    assert!(serde_json::from_value::<ExportDecorationDiagnostic>(diagnostic.clone()).is_ok());
    let mut unknown = diagnostic;
    unknown["kind"] = json!("future-silent-drop");
    assert!(serde_json::from_value::<ExportDecorationDiagnostic>(unknown).is_err());
}

#[test]
fn export_capture_backgrounds_follow_all_pages_rasters_and_translate_ink_clips() {
    let first = RICH.replace("# Rich", "# First");
    let second = RICH.split_once("# Rich").unwrap().1;
    let deck = render(&format!("{first}\n---\n# Second{second}"));
    let mut pages = vec![rich().pages.remove(0), rich().pages.remove(0)];
    pages[0].key = "first".into();
    pages[1].key = "second".into();
    for (index, page) in pages.iter_mut().enumerate() {
        let text = &mut page.page_number.as_mut().unwrap().text;
        text.number = (index + 1).to_string();
        text.suffix = " / 2".into();
    }
    let measured = ExportMeasurement {
        canvas: rich().canvas,
        pages,
    };
    let plan = peitho_core::export::measured::test_support::capture_plan(
        validate_measurement(&deck, &measured).unwrap(),
        1.0,
    )
    .unwrap();
    let phases = plan
        .operations()
        .map(|operation| match operation {
            CaptureOperation::Probe(_) => 0,
            CaptureOperation::Raster(_) => 1,
            CaptureOperation::Background(_) => 2,
        })
        .collect::<Vec<_>>();
    assert_eq!(phases, [0, 1, 1, 1, 1, 1, 1, 2, 2]);
    let mut results = capture_results(&plan);
    for (id, raster) in &mut results.rasters {
        if id.key == "second" {
            let mut clip = raster.clip();
            clip.x += 20.25;
            clip.y += 1000.5;
            *raster = raster_png(id, clip, capture_png(620, 120, true));
        }
    }
    let second = results
        .backgrounds
        .iter_mut()
        .find(|(id, _)| id.key == "second")
        .unwrap()
        .1;
    second.clip.x = 20.25;
    second.clip.y = 1000.5;
    second.png = capture_png(1280, 720, true);
    let completed = plan.complete(results).unwrap();
    assert!(completed
        .images()
        .rasters()
        .values()
        .all(|raster| raster.placement().x == 16.0 && raster.placement().y == 32.0));
    let hashes = completed
        .images()
        .backgrounds()
        .values()
        .map(|image| image.png.pixel_hash())
        .collect::<Vec<_>>();
    assert_eq!(hashes[0], hashes[1]);
}

#[test]
fn export_capture_rejects_invalid_geometry_and_foreign_decoration_diagnostics() {
    let deck = render(RICH);
    let measured = rich();
    for case in [
        "outside",
        "invalid clip",
        "size",
        "canvas",
        "unknown fragment",
        "foreign page",
    ] {
        let plan = peitho_core::export::measured::test_support::capture_plan(
            validate_measurement(&deck, &measured).unwrap(),
            1.0,
        )
        .unwrap();
        let mut results = capture_results(&plan);
        let expected = match case {
            "outside" => {
                let mut entry = results.rasters.first_entry().unwrap();
                let mut clip = entry.get().clip();
                clip.x = 2000.0;
                let raster = raster_png(entry.key(), clip, capture_png(620, 120, true));
                entry.insert(raster);
                "outside"
            }
            "invalid clip" => {
                let mut entry = results.rasters.first_entry().unwrap();
                let mut clip = entry.get().clip();
                clip.x = f64::NAN;
                let raster = raster_png(entry.key(), clip, capture_png(620, 120, true));
                entry.insert(raster);
                "finite"
            }
            "size" => {
                let mut entry = results.rasters.first_entry().unwrap();
                let raster = raster_png(entry.key(), entry.get().clip(), capture_png(1, 1, true));
                entry.insert(raster);
                "dimensions"
            }
            "canvas" => {
                results
                    .backgrounds
                    .first_entry()
                    .unwrap()
                    .get_mut()
                    .clip
                    .width = 1000.0;
                "canvas"
            }
            "unknown fragment" => {
                results
                    .backgrounds
                    .first_entry()
                    .unwrap()
                    .get_mut()
                    .diagnostics[0]
                    .fragment = Some("body:999".into());
                "unknown fragment"
            }
            "foreign page" => {
                results
                    .backgrounds
                    .first_entry()
                    .unwrap()
                    .get_mut()
                    .diagnostics[0]
                    .key = "other".into();
                "different background page"
            }
            other => panic!("unexpected case {other}"),
        };
        let error = plan.complete(results).unwrap_err();
        assert!(error.message.contains(expected), "{case}: {error}");
        assert_ne!(error.location, MeasurementLocation::Deck, "{error}");
        if case == "canvas" {
            let help = error
                .help
                .as_deref()
                .expect("canvas mismatch needs sizing help");
            assert!(help.contains(".peitho-slide"), "{help}");
            assert!(help.contains("var(--peitho-canvas-width)"), "{help}");
            assert!(help.contains("var(--peitho-canvas-height)"), "{help}");
            assert!(help.contains("base theme"), "{help}");
        }
    }
}

#[test]
fn export_capture_preserves_distinct_decoration_details_and_locates_relative_links() {
    let source = BASELINE.replace("Before.", "[Before.](../talk.md)");
    let deck = render(&source);
    let mut measured = baseline();
    if let MeasuredContent::Text { paragraphs, .. } =
        &mut measured.pages[0].slots[1].fragments[0].content
    {
        paragraphs[0].runs[0].href = Some("../talk.md".into());
    } else {
        panic!("text fixture")
    }
    let plan = peitho_core::export::measured::test_support::capture_plan(
        validate_measurement(&deck, &measured).unwrap(),
        1.0,
    )
    .unwrap();
    let mut results = capture_results(&plan);
    for background in results.backgrounds.values_mut() {
        let mut repeated = background.diagnostics[0].clone();
        repeated.detail = Some("a second element of the same kind".into());
        background.diagnostics.push(repeated);
    }
    let completed = plan.complete(results).unwrap();
    let notes = completed.diagnostics()
        .iter()
        .filter(
            |d| matches!(&d.kind, DiagnosticKind::PlainTextLink { href, reason: PlainTextReason::Relative } if href == "../talk.md"),
        )
        .collect::<Vec<_>>();
    assert_eq!(notes.len(), 1);
    assert_eq!(
        notes[0].location,
        at_fragment("intro", 0, "body", "body:0", Some(3))
    );
    assert_eq!(
        completed
            .diagnostics()
            .iter()
            .filter(|d| matches!(d.kind, DiagnosticKind::Decoration { .. }))
            .count(),
        4
    );
    assert!(!completed
        .diagnostics()
        .iter()
        .any(|d| matches!(d.kind, DiagnosticKind::MissingPageNumber { .. })));
}

#[test]
fn export_fragment_run_walker_includes_every_native_table_cell_in_order() {
    let deck = render(RICH);
    let mut measured = rich();
    let MeasuredContent::Table { rows, .. } = &mut measured.pages[0].slots[1].fragments[2].content
    else {
        panic!("native table fixture")
    };
    let mut second_run = rows[0].cells[0].paragraphs[0].runs[0].clone();
    rows[0].cells[0].paragraphs[0].runs[0].text = "He".into();
    second_run.text = "ad".into();
    rows[0].cells[0].paragraphs[0].runs.push(second_run);
    let validated = validate_measurement(&deck, &measured).unwrap();
    let runs: Vec<_> = validated
        .pages()
        .next()
        .unwrap()
        .slots()
        .flat_map(|slot| slot.fragments())
        .map(|fragment| {
            (
                fragment.id(),
                fragment.runs().map(|run| run.text()).collect::<Vec<_>>(),
            )
        })
        .collect();
    assert_eq!(
        runs,
        [
            ("title:0", vec!["rich"]),
            ("body:0", vec!["Text with code and link."]),
            ("body:1", vec!["Quote."]),
            ("body:2", vec!["He", "ad", "Other", "Cell", ""]),
            ("body:3", vec![]),
            ("code:0", vec!["Example", "fn main() {}"]),
            ("image:0", vec![]),
            ("image:1", vec![]),
            ("image:2", vec![]),
        ]
    );
}

#[test]
fn export_table_plain_links_are_located_once_per_logical_fragment() {
    for steps in [false, true] {
        let source = format!(
            "---\npublic_reveal: {}\n---\n# Links\n\n[Body](../table)\n\n\
             | [Relative](../table) | [Fragment](#table) |\n\
             | --- | --- |\n\
             | [Relative **again**](../table) | [Fragment](#table) |\n\n\
             | [Relative](../table) | [Fragment](#table) |\n\
             | --- | --- |\n\
             | [Relative **again**](../table) | [Fragment](#table) |\n\n\
             ::: {{reveal}}\n\nLater.\n\n:::\n",
            if steps { "steps" } else { "final" }
        );
        let linked = |text: &str, href: &str| {
            let mut value = run(text);
            value["href"] = json!(href);
            value
        };
        let mut body = paragraph("");
        body["runs"] = json!([linked("Body", "../table")]);
        // Reuse only the native fixture's tiling geometry; links repeat across
        // cells, split styled runs, fragments and physical reveal pages.
        let mut table = serde_json::to_value(&rich().pages[0].slots[1].fragments[2]).unwrap();
        table["id"] = json!("body:1");
        for row in table["content"]["rows"].as_array_mut().unwrap() {
            row["cells"][0]["paragraphs"] = json!([paragraph("")]);
            row["cells"][0]["paragraphs"][0]["runs"] = json!([linked("Relative", "../table")]);
            row["cells"][1]["paragraphs"] = json!([paragraph("")]);
            row["cells"][1]["paragraphs"][0]["runs"] = json!([linked("Fragment", "#table")]);
        }
        let mut styled = linked("again", "../table");
        styled["style"]["bold"] = json!(true);
        table["content"]["rows"][1]["cells"][0]["paragraphs"][0]["runs"] =
            json!([linked("Relative ", "../table"), styled]);
        let mut other_table = table.clone();
        other_table["id"] = json!("body:2");
        let body = vec![
            fragment("body:0", json!({"kind":"text", "paragraphs":[body]})),
            table,
            other_table,
        ];
        let mut revealed = body.clone();
        revealed.push(fragment("body:3", text("Later.")));
        let mut pages = Vec::new();
        if steps {
            pages.push(page("links", 0, body, vec![]));
        }
        pages.push(page("links", 1, revealed, vec![]));
        let deck = render(&source);
        let measured = measurement(pages);
        let plan = peitho_core::export::measured::test_support::capture_plan(
            validate_measurement(&deck, &measured).unwrap(),
            1.0,
        )
        .unwrap();
        let results = capture_results(&plan);
        let captured = plan.complete(results).unwrap();
        let links: Vec<_> = captured
            .diagnostics()
            .iter()
            .filter(|d| matches!(d.kind, DiagnosticKind::PlainTextLink { .. }))
            .collect();
        let first_step = usize::from(!steps);
        let expected = [
            ("body:0", 6, "../table"),
            ("body:1", 8, "../table"),
            ("body:1", 8, "#table"),
            ("body:2", 12, "../table"),
            ("body:2", 12, "#table"),
        ];
        assert_eq!(links.len(), expected.len(), "{links:?}");
        for (diagnostic, (fragment, line, href)) in links.into_iter().zip(expected) {
            assert_eq!(
                diagnostic.location,
                at_fragment("links", first_step, "body", fragment, Some(line))
            );
            assert_eq!(
                diagnostic.kind,
                DiagnosticKind::PlainTextLink {
                    href: href.into(),
                    reason: PlainTextReason::Relative,
                }
            );
            assert_eq!(diagnostic.severity(), DiagnosticSeverity::Note);
        }
    }
}

#[test]
fn export_run_validation_retains_classified_links_for_text_and_table_writers() {
    use peitho_core::export::measured::measure::{FontResolvedContent, ValidatedContent};

    fn assert_link(link: Option<&LinkTarget>, expected: Option<Result<&str, PlainTextReason>>) {
        match (link, expected) {
            (None, None) => (),
            (Some(LinkTarget::External(external)), Some(Ok(url))) => {
                assert_eq!(external.url().as_str(), url);
            }
            (Some(LinkTarget::PlainText(reason)), Some(Err(expected))) => {
                assert_eq!(*reason, expected);
            }
            _ => panic!("unexpected link {link:?}, expected {expected:?}"),
        }
    }

    let deck = render(RICH);
    for (href, expected) in [
        (None, None),
        (Some("http://example.com"), Some(Ok("http://example.com/"))),
        (
            Some("HTTPS://EXAMPLE.COM/path"),
            Some(Ok("https://example.com/path")),
        ),
        (
            Some("mailto:a@example.com"),
            Some(Ok("mailto:a@example.com")),
        ),
        (Some("tel:123"), Some(Ok("tel:123"))),
        (Some(""), Some(Err(PlainTextReason::Relative))),
        (Some("#local"), Some(Err(PlainTextReason::Relative))),
        (Some("../deck"), Some(Err(PlainTextReason::Relative))),
        (
            Some("//example.com/deck"),
            Some(Err(PlainTextReason::Relative)),
        ),
        (
            Some("javascript:alert(1)"),
            Some(Err(PlainTextReason::UnsupportedScheme)),
        ),
        (
            Some("ftp://example.com/deck"),
            Some(Err(PlainTextReason::UnsupportedScheme)),
        ),
    ] {
        let mut measured = rich();
        let MeasuredContent::Text { paragraphs, .. } =
            &mut measured.pages[0].slots[1].fragments[0].content
        else {
            panic!("text fixture")
        };
        paragraphs[0].runs[0].href = href.map(str::to_owned);
        let MeasuredContent::Table { rows, .. } =
            &mut measured.pages[0].slots[1].fragments[2].content
        else {
            panic!("table fixture")
        };
        rows[0].cells[0].paragraphs[0].runs[0].href = href.map(str::to_owned);
        let validated = validate_measurement(&deck, &measured).unwrap();
        let stored = {
            let body = validated.pages().next().unwrap().slots().nth(1).unwrap();
            let ValidatedContent::Text { paragraphs, .. } =
                body.fragments().next().unwrap().content()
            else {
                panic!("validated text")
            };
            let ValidatedContent::Table { rows, .. } = body.fragments().nth(2).unwrap().content()
            else {
                panic!("validated table")
            };
            [
                paragraphs[0].runs().next().unwrap(),
                rows[0]
                    .cells()
                    .next()
                    .unwrap()
                    .paragraphs()
                    .next()
                    .unwrap()
                    .runs()
                    .next()
                    .unwrap(),
            ]
            .map(|run| {
                assert_link(run.link(), expected);
                run.link().cloned()
            })
        };
        let plan =
            peitho_core::export::measured::test_support::capture_plan(validated, 1.0).unwrap();
        let results = capture_results(&plan);
        let completed = plan.complete(results).unwrap();
        let body = completed
            .measurement()
            .pages()
            .next()
            .unwrap()
            .slots()
            .nth(1)
            .unwrap();
        let FontResolvedContent::Text(text) = body.fragments().next().unwrap().content() else {
            panic!("resolved text")
        };
        let FontResolvedContent::Table(table) = body.fragments().nth(2).unwrap().content() else {
            panic!("resolved table")
        };
        for (run, stored) in [
            text.paragraphs().next().unwrap().runs().next().unwrap(),
            table
                .rows()
                .next()
                .unwrap()
                .cells()
                .next()
                .unwrap()
                .paragraphs()
                .next()
                .unwrap()
                .runs()
                .next()
                .unwrap(),
        ]
        .into_iter()
        .zip(stored)
        {
            assert_link(run.link(), expected);
            assert_eq!(run.link(), stored.as_ref());
        }
        let notes = completed
            .diagnostics()
            .iter()
            .filter(|d| matches!(d.kind, DiagnosticKind::PlainTextLink { .. }))
            .collect::<Vec<_>>();
        if let Some(Err(reason)) = expected {
            assert_eq!(notes.len(), 2);
            for (note, location) in notes.into_iter().zip([
                at_fragment("rich", 0, "body", "body:0", Some(6)),
                at_fragment("rich", 0, "body", "body:2", Some(10)),
            ]) {
                assert_eq!(note.location, location);
                assert_eq!(
                    note.kind,
                    DiagnosticKind::PlainTextLink {
                        href: href.unwrap().into(),
                        reason
                    }
                );
            }
        } else {
            assert!(notes.is_empty());
        }
    }
}

#[test]
fn export_run_validation_rejects_malformed_absolute_links_with_source_locations() {
    let deck = render(RICH);
    for href in ["http://[", "https://[", "https://example.com:invalid"] {
        for table in [false, true] {
            let mut measured = rich();
            let (paragraphs, location) = if table {
                let MeasuredContent::Table { rows, .. } =
                    &mut measured.pages[0].slots[1].fragments[2].content
                else {
                    panic!("table fixture")
                };
                (
                    &mut rows[0].cells[0].paragraphs,
                    at_fragment("rich", 0, "body", "body:2", Some(10)),
                )
            } else {
                let MeasuredContent::Text { paragraphs, .. } =
                    &mut measured.pages[0].slots[1].fragments[0].content
                else {
                    panic!("text fixture")
                };
                (
                    paragraphs,
                    at_fragment("rich", 0, "body", "body:0", Some(6)),
                )
            };
            paragraphs[0].runs[0].href = Some(href.into());
            let Err(error) = validate_measurement(&deck, &measured) else {
                panic!("malformed links must fail before capture planning")
            };
            assert_eq!(error.location, location);
            assert!(
                error.message.contains(&format!("invalid link {href:?}:")),
                "{error}"
            );
        }
    }
}

#[test]
fn export_run_validation_rejects_encoded_authority_with_source_location() {
    let deck = render(BASELINE);
    let mut measured = baseline();
    let MeasuredContent::Text { paragraphs, .. } =
        &mut measured.pages[0].slots[1].fragments[0].content
    else {
        panic!("text fixture")
    };
    // Markdown's href escaping can produce this authority; it is not a valid URL.
    let href = "https://%5B::1%5D:8080/a";
    paragraphs[0].runs[0].href = Some(href.into());
    reject(
        &deck,
        &measured,
        at_fragment("intro", 0, "body", "body:0", Some(3)),
        &format!("invalid link {href:?}: invalid international domain name"),
    );
}

#[test]
fn export_capture_locates_unsupported_scheme_links_as_plain_text() {
    for href in [
        "javascript:alert(1)",
        "file:///tmp/deck.md",
        "data:text/plain,deck",
        "C:/path",
        "custom:target",
    ] {
        let source = BASELINE.replace("Before.", &format!("[Before.](<{href}>)"));
        let deck = render(&source);
        let mut measured = baseline();
        let MeasuredContent::Text { paragraphs, .. } =
            &mut measured.pages[0].slots[1].fragments[0].content
        else {
            panic!("text fixture")
        };
        paragraphs[0].runs[0].href = Some(href.into());
        let plan = peitho_core::export::measured::test_support::capture_plan(
            validate_measurement(&deck, &measured).unwrap(),
            1.0,
        )
        .unwrap();
        let results = capture_results(&plan);
        let completed = plan.complete(results).unwrap();
        let notes = completed.diagnostics().iter().filter(|diagnostic| matches!(
            &diagnostic.kind, DiagnosticKind::PlainTextLink { href: target, reason: PlainTextReason::UnsupportedScheme } if target == href
        )).collect::<Vec<_>>();
        assert_eq!(notes.len(), 1, "{href}");
        assert_eq!(notes[0].severity(), DiagnosticSeverity::Note);
        assert_eq!(
            notes[0].location,
            at_fragment("intro", 0, "body", "body:0", Some(3))
        );
    }
}

#[test]
fn export_capture_probes_latin_a_for_cjk_only_families() {
    let deck = render("# 日本語\n");
    let measured = measurement(vec![
        json!({"key":"slide-1", "step":0,"rootStyle":root_style(),"pageNumber":null,"slots":[
            slot("title",vec![fragment("title:0",text("日本語"))]), slot("body",vec![]), slot("code",vec![]),slot("image",vec![])
        ]}),
    ]);
    let plan = peitho_core::export::measured::test_support::capture_plan(
        validate_measurement(&deck, &measured).unwrap(),
        1.0,
    )
    .unwrap();
    let probes = plan
        .operations()
        .filter_map(|op| {
            if let CaptureOperation::Probe(probe) = op {
                Some(probe)
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    assert_eq!(probes.len(), 2);
    assert_eq!(probes[0].id.script, FontScript::Latin);
    assert_eq!(probes[0].characters, "A");
    assert_eq!(probes[0].character_count, 0);
    assert_eq!(probes[1].id.script, FontScript::EastAsian);
    assert_eq!(probes[1].characters, "日本語");
    assert_eq!(probes[1].character_count, 3);
    let mut results = capture_results(&plan);
    for background in results.backgrounds.values_mut() {
        background.diagnostics.clear();
    }
    let completed = plan.complete(results).unwrap();
    let peitho_core::export::measured::measure::FontResolvedContent::Text(title) = completed
        .measurement()
        .pages()
        .next()
        .unwrap()
        .slots()
        .next()
        .unwrap()
        .fragments()
        .next()
        .unwrap()
        .content()
    else {
        panic!("title")
    };
    let font = title
        .paragraphs()
        .next()
        .unwrap()
        .runs()
        .next()
        .unwrap()
        .font();
    assert_eq!(font.latin.family().as_str(), "Actual custom fallback");
    assert_eq!(
        font.east_asian.as_ref().unwrap().family().as_str(),
        "Actual Japanese"
    );
}

#[test]
fn export_capture_synthetic_latin_probes_never_outvote_deck_characters() {
    let deck = render("# a\n\n**漢漢漢**\n");
    let mut body = paragraph("漢漢漢");
    body["runs"][0]["style"]["bold"] = json!(true);
    let measured = measurement(vec![page(
        "a",
        0,
        vec![fragment(
            "body:0",
            json!({"kind":"text", "paragraphs":[body]}),
        )],
        vec![],
    )]);
    let plan = peitho_core::export::measured::test_support::capture_plan(
        validate_measurement(&deck, &measured).unwrap(),
        1.0,
    )
    .unwrap();
    let probe = plan
        .operations()
        .find_map(|op| match op {
            CaptureOperation::Probe(probe)
                if probe.id.script == FontScript::Latin && probe.id.variant.bold =>
            {
                Some(probe)
            }
            _ => None,
        })
        .expect("a CJK-only variant still needs a Latin probe");
    assert_eq!(probe.characters, "A");
    assert_eq!(probe.character_count, 0);
    let mut results = capture_results(&plan);
    for (id, report) in &mut results.fonts {
        if id.script == FontScript::Latin {
            report.fonts[0].font.family = (if id.variant.bold {
                "A synthetic"
            } else {
                "Z actual"
            })
            .into();
            report.fonts[0].glyph_count = if id.variant.bold { 100 } else { 1 };
            if id.variant.bold {
                let mut fallback = report.fonts[0].clone();
                fallback.font.family = ("Synthetic fallback").into();
                fallback.glyph_count = 1;
                report.fonts.push(fallback);
            }
        }
    }
    for background in results.backgrounds.values_mut() {
        background.diagnostics.clear();
    }
    let completed = plan.complete(results).unwrap();
    let peitho_core::export::measured::measure::FontResolvedContent::Text(title) = completed
        .measurement()
        .pages()
        .next()
        .unwrap()
        .slots()
        .next()
        .unwrap()
        .fragments()
        .next()
        .unwrap()
        .content()
    else {
        panic!("title text")
    };
    assert_eq!(
        title
            .paragraphs()
            .next()
            .unwrap()
            .runs()
            .next()
            .unwrap()
            .font()
            .latin
            .family()
            .as_str(),
        "Z actual"
    );
    assert!(
        !completed.diagnostics().iter().any(|diagnostic| matches!(
            &diagnostic.kind,
            DiagnosticKind::FontVariant {
                script: FontScript::Latin,
                ..
            } | DiagnosticKind::FontFallback {
                script: FontScript::Latin,
                ..
            }
        )),
        "{:?}",
        completed.diagnostics()
    );
}

#[test]
fn export_capture_synthetic_latin_probes_prefer_the_least_styled_variant() {
    let variants = [
        (false, false, "Z regular"),
        (true, false, "Y bold"),
        (false, true, "B italic"),
        (true, true, "A bold italic"),
    ];
    for first in 0..variants.len() {
        let deck = render(&format!(
            "# Probe\n\n{}\n",
            "漢".repeat(variants.len() - first)
        ));
        let mut p = paragraph("");
        p["runs"] = Value::Array(
            variants[first..]
                .iter()
                .map(|(bold, italic, _)| {
                    let mut r = run("漢");
                    r["style"]["bold"] = json!(bold);
                    r["style"]["italic"] = json!(italic);
                    r
                })
                .collect(),
        );
        let mut page = page(
            "probe",
            0,
            vec![fragment("body:0", json!({"kind":"text", "paragraphs":[p]}))],
            vec![],
        );
        page["slots"][0]["fragments"][0]["content"]["paragraphs"][0]["runs"][0]["style"]
            ["fontFamily"] = json!("Title, serif");
        page["rootStyle"]["style"]["fontFamily"] = json!("Title, serif");
        let measured = measurement(vec![page]);
        let plan = peitho_core::export::measured::test_support::capture_plan(
            validate_measurement(&deck, &measured).unwrap(),
            1.0,
        )
        .unwrap();
        for operation in plan.operations() {
            if let CaptureOperation::Probe(probe) = operation {
                if probe.id.css_family == "Inter, sans-serif"
                    && probe.id.script == FontScript::Latin
                {
                    assert_eq!(probe.characters, "A");
                    assert_eq!(probe.character_count, 0);
                }
            }
        }
        let mut results = capture_results(&plan);
        for (id, report) in &mut results.fonts {
            if id.css_family == "Inter, sans-serif" && id.script == FontScript::Latin {
                let (_, _, family) = variants
                    .iter()
                    .find(|(bold, italic, _)| {
                        *bold == id.variant.bold && *italic == id.variant.italic
                    })
                    .unwrap();
                report.fonts[0].font.family = (*family).into();
            }
        }
        let completed = plan.complete(results).unwrap();
        let peitho_core::export::measured::measure::FontResolvedContent::Text(body) = completed
            .measurement()
            .pages()
            .next()
            .unwrap()
            .slots()
            .nth(1)
            .unwrap()
            .fragments()
            .next()
            .unwrap()
            .content()
        else {
            panic!("body text")
        };
        assert_eq!(
            body.paragraphs()
                .next()
                .unwrap()
                .runs()
                .next()
                .unwrap()
                .font()
                .latin
                .family()
                .as_str(),
            variants[first].2
        );
        assert!(!completed.diagnostics().iter().any(|d| matches!(
            d.kind,
            DiagnosticKind::FontVariant {
                script: FontScript::Latin,
                ..
            } | DiagnosticKind::FontFallback {
                script: FontScript::Latin,
                ..
            }
        )));
    }
}

#[test]
fn export_capture_locates_extra_native_picture_and_probes_empty_family_for_line_sizing() {
    let deck = render(RICH);
    let measured = rich();
    let plan = peitho_core::export::measured::test_support::capture_plan(
        validate_measurement(&deck, &measured).unwrap(),
        1.0,
    )
    .unwrap();
    let mut results = capture_results(&plan);
    let mut id = results.rasters.first_key_value().unwrap().0.clone();
    id.fragment = "image:0".into();
    results
        .rasters
        .insert(id, results.rasters.first_key_value().unwrap().1.clone());
    let error = plan.complete(results).unwrap_err();
    assert_eq!(
        error.location,
        at_fragment("rich", 0, "image", "image:0", Some(22))
    );

    let deck = render("# Empty\n\n```\n\n```\n");
    let mut empty = page("empty", 0, vec![], vec![fragment("code:0", text(""))]);
    empty["slots"][2]["fragments"][0]["content"]["paragraphs"][0]["runs"][0]["style"]
        ["fontFamily"] = json!("Empty only family");
    let measured = measurement(vec![empty]);
    let plan = peitho_core::export::measured::test_support::capture_plan(
        validate_measurement(&deck, &measured).unwrap(),
        1.0,
    )
    .unwrap();
    let probe = plan
        .operations()
        .find_map(|operation| match operation {
            CaptureOperation::Probe(probe) if probe.id.css_family == "Empty only family" => {
                Some(probe)
            }
            _ => None,
        })
        .unwrap();
    assert_eq!(
        probe.id.location,
        at_fragment("empty", 0, "code", "code:0", Some(3))
    );
    assert_eq!(probe.characters, "A");
    assert_eq!(probe.character_count, 0);
    let mut results = capture_results(&plan);
    for background in results.backgrounds.values_mut() {
        background.diagnostics.clear();
    }
    plan.complete(results).unwrap();
}

#[test]
fn export_probe_character_sets_classify_halfwidth_punctuation_and_ignore_format_controls() {
    let content = "A漢｡｢｣､\u{fe00}\u{fe0f}\u{e0100}\u{e01ef}\u{200c}\u{200d}😀";
    let deck = render(&format!("# Probe\n\n{content}\n"));
    let measured = measurement(vec![page(
        "probe",
        0,
        vec![fragment("body:0", text(content))],
        vec![],
    )]);
    let plan = peitho_core::export::measured::test_support::capture_plan(
        validate_measurement(&deck, &measured).unwrap(),
        1.0,
    )
    .unwrap();
    for operation in plan.operations() {
        if let CaptureOperation::Probe(probe) = operation {
            let expected = match probe.id.script {
                FontScript::Latin => "Aprobe😀",
                FontScript::EastAsian => "漢｡｢｣､",
            };
            assert_eq!(
                probe
                    .characters
                    .chars()
                    .collect::<std::collections::BTreeSet<_>>(),
                expected.chars().collect()
            );
        }
    }
}

#[test]
fn export_capture_probes_every_drawn_font_variant() {
    let deck = render("# Variants\n\nplain漢 bold漢 italic漢 both漢\n");
    let mut p = paragraph("plain漢 bold漢 italic漢 both漢");
    p["runs"] = json!([
        run("plain漢 "),
        run("bold漢 "),
        run("italic漢 "),
        run("both漢")
    ]);
    p["runs"][1]["style"]["bold"] = json!(true);
    p["runs"][2]["style"]["italic"] = json!(true);
    p["runs"][3]["style"]["bold"] = json!(true);
    p["runs"][3]["style"]["italic"] = json!(true);
    let measured = measurement(vec![page(
        "variants",
        0,
        vec![fragment("body:0", json!({"kind":"text", "paragraphs":[p]}))],
        vec![],
    )]);
    let plan = peitho_core::export::measured::test_support::capture_plan(
        validate_measurement(&deck, &measured).unwrap(),
        1.0,
    )
    .unwrap();
    let variants = plan
        .operations()
        .filter_map(|operation| match operation {
            CaptureOperation::Probe(probe) => Some((probe.id.script, probe.id.variant)),
            _ => None,
        })
        .collect::<std::collections::BTreeSet<_>>();
    for script in [FontScript::Latin, FontScript::EastAsian] {
        for bold in [false, true] {
            for italic in [false, true] {
                assert!(variants.contains(&(script, FontVariant { bold, italic })));
            }
        }
    }
    assert_eq!(variants.len(), 8);
}

#[test]
fn export_family_resolution_prefers_variant_covering_most_deck_characters_and_reports_differences()
{
    let deck = render("# Pick\n\nshort aaaaaaaaaaaaaaaaaaaa\n");
    let mut p = paragraph("short aaaaaaaaaaaaaaaaaaaa");
    p["runs"] = json!([run("short "), run("aaaaaaaaaaaaaaaaaaaa")]);
    p["runs"][1]["style"]["bold"] = json!(true);
    let measured = measurement(vec![page(
        "pick",
        0,
        vec![fragment("body:0", json!({"kind":"text", "paragraphs":[p]}))],
        vec![],
    )]);
    let plan = peitho_core::export::measured::test_support::capture_plan(
        validate_measurement(&deck, &measured).unwrap(),
        1.0,
    )
    .unwrap();
    let mut results = capture_results(&plan);
    for (id, report) in &mut results.fonts {
        report.fonts = vec![FontUsage {
            font: peitho_core::export::measured::font_names::ReportedFont::new(
                if id.variant.bold {
                    "Majority"
                } else {
                    ".Private Variant"
                },
                !id.variant.bold,
            ),
            glyph_count: if id.variant.bold { 1 } else { 9 },
        }];
    }
    let completed = plan.complete(results).unwrap();
    let peitho_core::export::measured::measure::FontResolvedContent::Text(title) = completed
        .measurement()
        .pages()
        .next()
        .unwrap()
        .slots()
        .next()
        .unwrap()
        .fragments()
        .next()
        .unwrap()
        .content()
    else {
        panic!("title")
    };
    let font = title
        .paragraphs()
        .next()
        .unwrap()
        .runs()
        .next()
        .unwrap()
        .font();
    assert_eq!(font.latin.family().as_str(), "Majority");
    assert!(!completed.diagnostics().iter().any(|diagnostic| matches!(&diagnostic.kind, DiagnosticKind::CustomFont { family } if family == ".Private Variant")));
    assert!(!completed.diagnostics().iter().any(|diagnostic| matches!(&diagnostic.kind, DiagnosticKind::PrivateSystemFont { family } if family == ".Private Variant")));
    let notes = completed.diagnostics().iter().filter(|diagnostic| matches!(&diagnostic.kind, DiagnosticKind::FontVariant { css_family, script: FontScript::Latin, variant, actual, selected } if css_family == "Inter, sans-serif" && *variant == FontVariant::default() && actual.family().as_str() == ".Private Variant" && selected.family().as_str() == "Majority")).collect::<Vec<_>>();
    assert_eq!(
        notes.len(),
        1,
        "a differing variant is reported once at its first location"
    );
    assert_eq!(
        notes[0].location,
        at_fragment("pick", 0, "title", "title:0", Some(1))
    );
    assert!(notes
        .iter()
        .all(|diagnostic| diagnostic.severity() == DiagnosticSeverity::Note));
}

#[test]
fn export_planning_diagnostics_keep_first_reveal_location() {
    let deck = render("---\npublic_reveal: steps\npage_numbers: current\n---\n# Once\n\n[Before.](#local)\n\n```math\nx^2\n```\n\n::: {reveal}\n\nAfter.\n\n:::\n");
    let mut before = paragraph("Before.");
    before["runs"][0]["href"] = json!("#local");
    before["runs"][0]["style"]["italic"] = json!(true);
    let body = vec![
        fragment("body:0", json!({"kind":"text", "paragraphs":[before]})),
        fragment("body:1", json!({"kind":"raster"})),
    ];
    let mut revealed = body.clone();
    revealed.push(fragment("body:2", text("After.")));
    let measured = measurement(vec![
        page("once", 0, body, vec![]),
        page("once", 1, revealed, vec![]),
    ]);
    let plan = peitho_core::export::measured::test_support::capture_plan(
        validate_measurement(&deck, &measured).unwrap(),
        1.0,
    )
    .unwrap();
    let mut results = capture_results(&plan);
    for (id, report) in &mut results.fonts {
        if id.variant.italic {
            report.fonts[0].font.family = ("Italic face").into();
        }
    }
    let completed = plan.complete(results).unwrap();
    for predicate in [
        (|kind: &DiagnosticKind| matches!(kind, DiagnosticKind::RasterizedFragment { .. }))
            as fn(&DiagnosticKind) -> bool,
        |kind| matches!(kind, DiagnosticKind::PlainTextLink { .. }),
        |kind| matches!(kind, DiagnosticKind::Decoration { .. }),
    ] {
        let diagnostics = completed
            .diagnostics()
            .iter()
            .filter(|diagnostic| predicate(&diagnostic.kind))
            .collect::<Vec<_>>();
        assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
        assert!(diagnostics[0].location.to_string().contains("step 0"));
    }
    let missing = completed
        .diagnostics()
        .iter()
        .filter(|d| matches!(d.kind, DiagnosticKind::MissingPageNumber { .. }))
        .collect::<Vec<_>>();
    assert_eq!(missing.len(), 1);
    assert_eq!(missing[0].location, MeasurementLocation::Deck);
    assert_eq!(
        missing[0].kind,
        DiagnosticKind::MissingPageNumber {
            pages: 2,
            first: MeasurementLocation::PageNumber {
                key: "once".into(),
                step: 0
            },
        }
    );
    let notes = completed
        .diagnostics()
        .iter()
        .filter(|diagnostic| matches!(diagnostic.kind, DiagnosticKind::FontVariant { .. }))
        .collect::<Vec<_>>();
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert_eq!(
        notes[0].location,
        at_fragment("once", 0, "body", "body:0", Some(7))
    );
}

#[test]
fn export_capture_warns_about_missing_page_numbers_once_per_deck() {
    let deck = render(&format!("---\npage_numbers: current\n---\n{BASELINE}"));
    let measured = baseline();
    let plan = peitho_core::export::measured::test_support::capture_plan(
        validate_measurement(&deck, &measured).unwrap(),
        1.0,
    )
    .unwrap();
    let results = capture_results(&plan);
    let completed = plan.complete(results).unwrap();
    let warnings = completed
        .diagnostics()
        .iter()
        .filter(|diagnostic| matches!(diagnostic.kind, DiagnosticKind::MissingPageNumber { .. }))
        .collect::<Vec<_>>();
    assert_eq!(warnings.len(), 1);
    assert_eq!(warnings[0].location, MeasurementLocation::Deck);
    assert_eq!(warnings[0].severity(), DiagnosticSeverity::Warning);
    assert_eq!(
        warnings[0].kind,
        DiagnosticKind::MissingPageNumber {
            pages: 2,
            first: MeasurementLocation::PageNumber {
                key: "intro".into(),
                step: 0
            },
        }
    );
}

#[test]
fn export_capture_counts_only_enabled_pages_without_measured_numbers() {
    use peitho_core::export::measured::measure::MeasuredPageNumber;

    for (disable_first, measured_pages, missing) in [
        (false, &[0][..], Some("closing")),
        (true, &[][..], Some("closing")),
        (false, &[0, 1][..], None),
    ] {
        let override_first = if disable_first {
            "<!-- {\"page_number\":false} -->\n"
        } else {
            ""
        };
        let deck = render(&format!(
            "---\npage_numbers: current\n---\n{override_first}{BASELINE}"
        ));
        let mut measured = baseline();
        let number: MeasuredPageNumber =
            serde_json::from_value(json!({"rect":rect(), "text":{"prefix":"","number":"1","suffix":""}, "style":style(), "align":"right", "softWrapped":false,"linePitchPx":23.25})).unwrap();
        for &index in measured_pages {
            let mut number = number.clone();
            number.text.number = (index + 1).to_string();
            measured.pages[index].page_number = Some(number);
        }
        let plan = peitho_core::export::measured::test_support::capture_plan(
            validate_measurement(&deck, &measured).unwrap(),
            1.0,
        )
        .unwrap();
        let results = capture_results(&plan);
        let completed = plan.complete(results).unwrap();
        let warnings = completed
            .diagnostics()
            .iter()
            .filter(|d| matches!(d.kind, DiagnosticKind::MissingPageNumber { .. }))
            .collect::<Vec<_>>();
        if let Some(key) = missing {
            assert_eq!(warnings.len(), 1);
            assert_eq!(warnings[0].location, MeasurementLocation::Deck);
            assert_eq!(
                warnings[0].kind,
                DiagnosticKind::MissingPageNumber {
                    pages: 1,
                    first: MeasurementLocation::PageNumber {
                        key: key.into(),
                        step: 0
                    }
                }
            );
        } else {
            assert!(warnings.is_empty());
        }
    }
}

#[test]
fn export_background_png_must_match_the_requested_scale_on_every_page() {
    let deck = render(BASELINE);
    let measured = baseline();
    let plan = peitho_core::export::measured::test_support::capture_plan(
        validate_measurement(&deck, &measured).unwrap(),
        1.0,
    )
    .unwrap();
    let mut results = capture_results(&plan);
    results
        .backgrounds
        .iter_mut()
        .find(|(id, _)| id.key == "closing")
        .unwrap()
        .1
        .png = capture_png(2560, 1440, false);
    let error = plan
        .complete(results)
        .expect_err("wrong background scale must be rejected");
    assert_eq!(error.location, at_page("closing", 0));
    assert!(error.message.contains("scale"), "{error}");
}

#[test]
fn export_capture_uses_one_validated_device_scale_for_the_export() {
    let deck = render(BASELINE);
    let measured = baseline();
    for invalid in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        let error = peitho_core::export::measured::test_support::capture_plan(
            validate_measurement(&deck, &measured).unwrap(),
            invalid,
        )
        .unwrap_err();
        assert_eq!(error.location, MeasurementLocation::Deck);
        assert!(error.message.contains("scale"));
    }
    for fractional in [0.5, 1.5, 2.5] {
        let error = peitho_core::export::measured::test_support::capture_plan(
            validate_measurement(&deck, &measured).unwrap(),
            fractional,
        )
        .expect_err("whole CSS-pixel clips require an integer capture scale");
        assert_eq!(error.location, MeasurementLocation::Deck);
        assert!(error.message.contains("positive integer"), "{error}");
    }
    let plan = peitho_core::export::measured::test_support::capture_plan(
        validate_measurement(&deck, &measured).unwrap(),
        2.0,
    )
    .unwrap();
    assert_eq!(plan.device_scale(), 2.0);
    let mut results = capture_results(&plan);
    for background in results.backgrounds.values_mut() {
        background.png = capture_png(2560, 1440, false);
    }
    plan.complete(results).unwrap();
}

#[test]
fn export_measurement_document_sets_the_deck_language_on_html() {
    let deck = render("---\nlang: zh-CN\n---\n# Probe\n");
    let output = tempfile::tempdir().unwrap();
    let html =
        peitho_core::render_export_measure_document(&deck.check_stylesheet_imports(output.path()))
            .unwrap();
    assert!(html.contains("<html lang=\"zh-CN\">"));
}

#[test]
fn export_capture_font_probes_include_table_and_page_number_characters_per_family() {
    let deck = render(RICH);
    let mut value = serde_json::to_value(rich()).unwrap();
    value["pages"][0]["slots"][0]["fragments"][0]["content"]["paragraphs"][0]["runs"][0]["style"]
        ["fontFamily"] = json!("Title, serif");
    value["pages"][0]["slots"][1]["fragments"][2]["content"]["rows"][0]["cells"][0]["paragraphs"]
        [0]["runs"][0]["style"]["fontFamily"] = json!("Table, sans-serif");
    value["pages"][0]["pageNumber"]["style"]["fontFamily"] = json!("Number, monospace");
    value["pages"][0]["pageNumber"]["style"]["italic"] = json!(true);
    value["pages"][0]["slots"][1]["fragments"][2]["content"]["rows"][0]["cells"][0]["paragraphs"]
        [0]["runs"][0]["style"]["bold"] = json!(true);
    let measured = serde_json::from_value(value).unwrap();
    let plan = peitho_core::export::measured::test_support::capture_plan(
        validate_measurement(&deck, &measured).unwrap(),
        1.0,
    )
    .unwrap();
    let probes = plan
        .operations()
        .filter_map(|op| {
            if let CaptureOperation::Probe(probe) = op {
                Some(probe)
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    assert_eq!(probes.len(), 4);
    assert!(probes[2].id.variant.bold);
    assert!(probes[3].id.variant.italic);
    assert_eq!(
        probes
            .iter()
            .map(|probe| probe.id.css_family.as_str())
            .collect::<Vec<_>>(),
        [
            "Title, serif",
            "Inter, sans-serif",
            "Table, sans-serif",
            "Number, monospace"
        ]
    );
    for (index, text) in [(0, "rich"), (2, "Head"), (3, "1 / 1")] {
        assert_eq!(
            probes[index]
                .characters
                .chars()
                .collect::<std::collections::BTreeSet<_>>(),
            text.chars().collect()
        );
        assert_eq!(probes[index].id.script, FontScript::Latin);
    }
    assert_eq!(
        probes[2].id.location,
        at_fragment("rich", 0, "body", "body:2", Some(10))
    );
    assert_eq!(
        probes[3].id.location,
        MeasurementLocation::PageNumber {
            key: "rich".into(),
            step: 0
        }
    );
    let results = capture_results(&plan);
    let captured = plan.complete(results).unwrap();
    let peitho_core::export::measured::measure::FontResolvedContent::Text(title) = captured
        .measurement()
        .pages()
        .next()
        .unwrap()
        .slots()
        .next()
        .unwrap()
        .fragments()
        .next()
        .unwrap()
        .content()
    else {
        panic!("title")
    };
    assert!(title
        .paragraphs()
        .next()
        .unwrap()
        .runs()
        .next()
        .unwrap()
        .font()
        .east_asian
        .is_none());
    assert_eq!(
        captured
            .diagnostics()
            .iter()
            .filter(|d| matches!(d.kind, DiagnosticKind::CustomFont { .. }))
            .count(),
        1
    );
}

#[test]
fn export_capture_never_guesses_a_font_for_empty_or_zero_glyph_reports() {
    let deck = render(BASELINE);
    let measured = baseline();
    for zero_count in [false, true] {
        let plan = peitho_core::export::measured::test_support::capture_plan(
            validate_measurement(&deck, &measured).unwrap(),
            1.0,
        )
        .unwrap();
        let mut results = capture_results(&plan);
        for report in results.fonts.values_mut() {
            if zero_count {
                for usage in &mut report.fonts {
                    usage.glyph_count = 0;
                }
            } else {
                report.fonts.clear();
            }
        }
        let error = plan.complete(results).unwrap_err();
        assert!(error.message.contains("no drawn glyphs"), "{error}");
        assert_eq!(
            error.location,
            at_fragment("intro", 0, "title", "title:0", Some(1))
        );
    }
}

#[test]
fn export_font_resolution_uses_the_largest_reported_platform_font() {
    let deck = render(BASELINE);
    let measured = baseline();
    let plan = peitho_core::export::measured::test_support::capture_plan(
        validate_measurement(&deck, &measured).unwrap(),
        1.0,
    )
    .unwrap();
    let mut results = capture_results(&plan);
    let report = results.fonts.values_mut().next().unwrap();
    let reported_font = |family, custom, glyph_count| FontUsage {
        font: peitho_core::export::measured::font_names::ReportedFont::new(family, custom),
        glyph_count,
    };
    report.fonts = vec![
        reported_font("Repeated family", true, 3),
        reported_font("Repeated family", false, 3),
        reported_font("Majority font", false, 5),
    ];
    let completed = plan.complete(results).unwrap();
    let primary = completed
        .diagnostics()
        .iter()
        .find_map(|d| {
            if let DiagnosticKind::FontFallback {
                selected, others, ..
            } = &d.kind
            {
                Some((selected, others))
            } else {
                None
            }
        })
        .unwrap();
    assert_eq!(primary.0.family().as_str(), "Majority font");
    assert!(!primary.0.is_custom());
    assert_eq!(primary.1.len(), 2);
    assert!(!completed.diagnostics().iter().any(
        |d| matches!(&d.kind,DiagnosticKind::CustomFont{family} if family == "Repeated family")
    ));
}

#[test]
fn export_family_resolution_sums_deck_occurrences_across_variants_per_script() {
    let deck = render(
        "# Coverage\n\naaaaaa漢漢漢漢漢漢 bbbbbb字字字字字字 cccccccccc語語語語語語語語語語\n",
    );
    let mut p = paragraph("");
    p["runs"] = json!([
        run("aaaaaa漢漢漢漢漢漢 "),
        run("bbbbbb字字字字字字 "),
        run("cccccccccc語語語語語語語語語語")
    ]);
    p["runs"][1]["style"]["italic"] = json!(true);
    p["runs"][2]["style"]["bold"] = json!(true);
    let mut page = page(
        "coverage",
        0,
        vec![fragment("body:0", json!({"kind":"text", "paragraphs":[p]}))],
        vec![],
    );
    page["slots"][0]["fragments"][0]["content"]["paragraphs"][0]["runs"][0]["style"]
        ["fontFamily"] = json!("Title, serif");
    let measured = measurement(vec![page]);
    let plan = peitho_core::export::measured::test_support::capture_plan(
        validate_measurement(&deck, &measured).unwrap(),
        1.0,
    )
    .unwrap();
    let mut results = capture_results(&plan);
    for (id, report) in &mut results.fonts {
        if id.css_family == "Title, serif" {
            continue;
        }
        let family = match id.script {
            FontScript::Latin if id.variant.bold => "Largest variant",
            FontScript::Latin => "Combined family",
            FontScript::EastAsian if id.variant.italic => "CJK minority",
            FontScript::EastAsian => "CJK majority",
        };
        report.fonts = vec![FontUsage {
            font: peitho_core::export::measured::font_names::ReportedFont::new(
                family,
                id.variant.italic,
            ),
            glyph_count: if id.variant.bold { 100 } else { 1 },
        }];
    }
    let completed = plan.complete(results).unwrap();
    let peitho_core::export::measured::measure::FontResolvedContent::Text(body) = completed
        .measurement()
        .pages()
        .next()
        .unwrap()
        .slots()
        .nth(1)
        .unwrap()
        .fragments()
        .next()
        .unwrap()
        .content()
    else {
        panic!("body")
    };
    let font = body
        .paragraphs()
        .next()
        .unwrap()
        .runs()
        .next()
        .unwrap()
        .font();
    assert_eq!(font.latin.family().as_str(), "Combined family");
    assert!(
        font.latin.is_custom(),
        "custom provenance survives family aggregation"
    );
    assert_eq!(
        font.east_asian.as_ref().unwrap().family().as_str(),
        "CJK majority"
    );
    let differences = completed
        .diagnostics()
        .iter()
        .filter(|d| matches!(d.kind, DiagnosticKind::FontVariant { .. }))
        .collect::<Vec<_>>();
    assert_eq!(differences.len(), 2, "{differences:?}");
}

#[test]
fn export_family_resolution_breaks_equal_deck_coverage_by_actual_family_name() {
    let deck = render("# Tie\n\naaaa漢漢漢漢bbbb字字字字\n");
    let mut p = paragraph("");
    p["runs"] = json!([run("aaaa漢漢漢漢"), run("bbbb字字字字")]);
    p["runs"][1]["style"]["bold"] = json!(true);
    let mut page = page(
        "tie",
        0,
        vec![fragment("body:0", json!({"kind":"text", "paragraphs":[p]}))],
        vec![],
    );
    page["slots"][0]["fragments"][0]["content"]["paragraphs"][0]["runs"][0]["style"]
        ["fontFamily"] = json!("Title, serif");
    let measured = measurement(vec![page]);
    let plan = peitho_core::export::measured::test_support::capture_plan(
        validate_measurement(&deck, &measured).unwrap(),
        1.0,
    )
    .unwrap();
    let mut results = capture_results(&plan);
    for (id, report) in &mut results.fonts {
        report.fonts[0].font.family = (if id.variant.bold {
            "A family"
        } else {
            "Z family"
        })
        .into();
    }
    let completed = plan.complete(results).unwrap();
    let peitho_core::export::measured::measure::FontResolvedContent::Text(body) = completed
        .measurement()
        .pages()
        .next()
        .unwrap()
        .slots()
        .nth(1)
        .unwrap()
        .fragments()
        .next()
        .unwrap()
        .content()
    else {
        panic!("body")
    };
    let font = body
        .paragraphs()
        .next()
        .unwrap()
        .runs()
        .next()
        .unwrap()
        .font();
    assert_eq!(font.latin.family().as_str(), "A family");
    assert_eq!(
        font.east_asian.as_ref().unwrap().family().as_str(),
        "A family"
    );
}

#[test]
fn export_font_notes_report_each_variant_once_at_its_first_location() {
    let deck = render("# Notes\n\nplain bold\n\nplain bold\n\n---\n\n# Again\n\nplain bold\n");
    let mut p = paragraph("");
    p["runs"] = json!([run("plain "), run("bold")]);
    p["runs"][1]["style"]["bold"] = json!(true);
    let content = json!({"kind":"text", "paragraphs":[p]});
    let measured = measurement(vec![
        page(
            "notes",
            0,
            vec![
                fragment("body:0", content.clone()),
                fragment("body:1", content.clone()),
            ],
            vec![],
        ),
        page("again", 0, vec![fragment("body:0", content)], vec![]),
    ]);
    let plan = peitho_core::export::measured::test_support::capture_plan(
        validate_measurement(&deck, &measured).unwrap(),
        1.0,
    )
    .unwrap();
    let mut results = capture_results(&plan);
    for (id, report) in &mut results.fonts {
        report.fonts = [
            (
                if id.variant.bold {
                    "Bold actual"
                } else {
                    "Regular actual"
                },
                5,
            ),
            ("Fallback", 1),
        ]
        .into_iter()
        .map(|(family, glyph_count)| FontUsage {
            font: peitho_core::export::measured::font_names::ReportedFont::new(family, false),
            glyph_count,
        })
        .collect();
    }
    let completed = plan.complete(results).unwrap();
    let fallbacks = completed
        .diagnostics()
        .iter()
        .filter(|d| matches!(d.kind, DiagnosticKind::FontFallback { .. }))
        .collect::<Vec<_>>();
    assert_eq!(
        fallbacks.len(),
        2,
        "one fallback note per variant: {fallbacks:?}"
    );
    let fallback_variants = fallbacks
        .iter()
        .map(|diagnostic| {
            let DiagnosticKind::FontFallback { variant, .. } = diagnostic.kind else {
                unreachable!()
            };
            variant
        })
        .collect::<Vec<_>>();
    assert_eq!(
        fallback_variants,
        [
            FontVariant::default(),
            FontVariant {
                bold: true,
                italic: false
            }
        ]
    );
    assert_eq!(
        fallbacks[0].location,
        at_fragment("notes", 0, "title", "title:0", Some(1))
    );
    assert_eq!(
        fallbacks[1].location,
        at_fragment("notes", 0, "body", "body:0", Some(3))
    );
    let variants = completed
        .diagnostics()
        .iter()
        .filter(|d| matches!(d.kind, DiagnosticKind::FontVariant { .. }))
        .collect::<Vec<_>>();
    assert_eq!(
        variants.len(),
        1,
        "one note for the differing bold variant: {variants:?}"
    );
    assert_eq!(
        variants[0].location,
        at_fragment("notes", 0, "body", "body:0", Some(3))
    );
}

#[test]
fn export_text_end_is_required_finite_and_dominates_all_paragraph_offsets() {
    let deck = render("# End\n\n> First\n>\n> Second\n");
    let make = || {
        let mut first = paragraph("First");
        first["spaceBeforePx"] = json!(10.0);
        let mut second = paragraph("Second");
        second["spaceBeforePx"] = json!(20.0);
        measurement(vec![page(
            "end",
            0,
            vec![fragment(
                "body:0",
                json!({"kind":"text","textEndPx":100.0,"paragraphs":[first,second]}),
            )],
            vec![],
        )])
    };
    validate_measurement(&deck, &make()).unwrap();
    for end in [
        -1.0,
        9.0,
        29.99,
        90.60,
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
    ] {
        let mut measured = make();
        let MeasuredContent::Text { text_end_px, .. } =
            &mut measured.pages[0].slots[1].fragments[0].content
        else {
            unreachable!()
        };
        *text_end_px = end;
        reject(
            &deck,
            &measured,
            at_fragment("end", 0, "body", "body:0", Some(3)),
            "text end",
        );
    }
    let mut measured = make();
    let MeasuredContent::Text {
        text_end_px,
        paragraphs,
    } = &mut measured.pages[0].slots[1].fragments[0].content
    else {
        unreachable!()
    };
    *text_end_px = f64::MAX;
    for paragraph in paragraphs {
        paragraph.space_before_px = f64::MAX;
    }
    reject(
        &deck,
        &measured,
        at_fragment("end", 0, "body", "body:0", Some(3)),
        "text end",
    );
    let mut json = serde_json::to_value(make()).unwrap();
    json["pages"][0]["slots"][1]["fragments"][0]["content"]
        .as_object_mut()
        .unwrap()
        .remove("textEndPx");
    assert!(serde_json::from_value::<ExportMeasurement>(json)
        .unwrap_err()
        .to_string()
        .contains("textEndPx"));
}

#[test]
fn export_text_end_allows_one_chrome_layout_unit_of_rounding() {
    let deck = render("# Transform\n\nText.\n");
    for deficit in [f64::EPSILON * 64.0, 1.0 / 64.0, 1.0 / 32.0] {
        let mut measured = measurement(vec![page(
            "transform",
            0,
            vec![fragment("body:0", text("Text."))],
            vec![],
        )]);
        let MeasuredContent::Text {
            text_end_px,
            paragraphs,
        } = &mut measured.pages[0].slots[1].fragments[0].content
        else {
            unreachable!()
        };
        paragraphs[0].space_before_px = 0.1;
        paragraphs[0].line_pitch_px = 30.0;
        *text_end_px = 30.1 - deficit;
        assert_eq!(
            validate_measurement(&deck, &measured).is_ok(),
            deficit <= 1.0 / 64.0
        );
    }
}

#[test]
fn export_frameless_text_rejects_paragraph_positions_and_text_end() {
    let deck = render("# \n");
    let mut measured = measurement(vec![page("slide-1", 0, vec![], vec![])]);
    let fragment = &mut measured.pages[0].slots[0].fragments[0];
    fragment.rect = None;
    let MeasuredContent::Text {
        text_end_px,
        paragraphs,
    } = &mut fragment.content
    else {
        unreachable!()
    };
    paragraphs[0].runs.clear();
    *text_end_px = 0.0;
    assert!(validate_measurement(&deck, &measured)
        .unwrap_err()
        .message
        .contains("frameless"));
    let MeasuredContent::Text {
        text_end_px,
        paragraphs,
    } = &mut measured.pages[0].slots[0].fragments[0].content
    else {
        unreachable!()
    };
    paragraphs.clear();
    *text_end_px = 1.0;
    assert!(validate_measurement(&deck, &measured)
        .unwrap_err()
        .message
        .contains("frameless"));
    let MeasuredContent::Text { text_end_px, .. } =
        &mut measured.pages[0].slots[0].fragments[0].content
    else {
        unreachable!()
    };
    *text_end_px = 0.0;
    let validated = validate_measurement(&deck, &measured).unwrap();
    assert!(matches!(
        validated
            .pages()
            .next()
            .unwrap()
            .slots()
            .next()
            .unwrap()
            .fragments()
            .next()
            .unwrap()
            .content(),
        peitho_core::export::measured::measure::ValidatedContent::FramelessText
    ));
}

#[test]
fn export_picture_crop_fractions_are_validated_at_the_wire_boundary() {
    let deck = render(RICH);
    let mut value = serde_json::to_value(rich()).unwrap();
    let content = &mut value["pages"][0]["slots"][3]["fragments"][0]["content"];
    content["crop"] = json!({"l":0.125,"t":0.0,"r":0.375,"b":0.0});
    content["cornerRadius"] = json!({"px":4.0});
    let measured: ExportMeasurement = serde_json::from_value(value.clone()).unwrap();
    validate_measurement(&deck, &measured).unwrap();
    for crop in [
        json!({"l":-0.1,"t":0,"r":0,"b":0}),
        json!({"l":1,"t":0,"r":0,"b":0}),
        json!({"l":0.5,"t":0,"r":0.5,"b":0}),
        json!({"l":0,"t":0.6,"r":0,"b":0.4}),
    ] {
        let mut bad = value.clone();
        bad["pages"][0]["slots"][3]["fragments"][0]["content"]["crop"] = crop;
        let measured: ExportMeasurement = serde_json::from_value(bad).unwrap();
        let error = validate_measurement(&deck, &measured).unwrap_err();
        assert!(error.to_string().contains("crop"), "{error}");
        assert!(error.to_string().contains("image:0"), "{error}");
    }
}

#[test]
fn export_crop_rejects_nonfinite_and_out_of_bounds_fractions_on_every_side() {
    let deck = render(RICH);
    for side in 0..4 {
        for value in [-0.001, 1.0, f64::NAN, f64::INFINITY] {
            let mut measured = rich();
            let mut crop = peitho_core::export::measured::measure::MeasuredSourceCrop {
                l: 0.0,
                t: 0.0,
                r: 0.0,
                b: 0.0,
            };
            match side {
                0 => crop.l = value,
                1 => crop.t = value,
                2 => crop.r = value,
                _ => crop.b = value,
            }
            let MeasuredContent::Picture { crop: target, .. } =
                &mut measured.pages[0].slots[3].fragments[0].content
            else {
                panic!("picture")
            };
            *target = Some(crop);
            let error = validate_measurement(&deck, &measured).unwrap_err();
            assert!(error.message.contains("crop fractions"), "{error}");
            assert!(error.location.to_string().contains("image:0"), "{error}");
        }
    }
}

#[test]
fn export_table_sums_share_the_chrome_layout_tolerance() {
    let deck = render(MIXED);
    for delta in [1.0 / 64.0, -(1.0 / 64.0), 1.0 / 64.0 + 0.001] {
        let mut measured = mixed();
        measured.pages[0].slots[1].fragments[1]
            .rect
            .as_mut()
            .unwrap()
            .w += delta;
        let result = validate_measurement(&deck, &measured);
        assert_eq!(result.is_ok(), delta.abs() <= 1.0 / 64.0);
    }
}

#[test]
fn export_native_tables_must_tile_their_frame() {
    let deck = render(MIXED);
    for dimension in ["w", "h"] {
        let mut measured = mixed();
        let rect = measured.pages[0].slots[1].fragments[1]
            .rect
            .as_mut()
            .unwrap();
        if dimension == "w" {
            rect.w += 2.0;
        } else {
            rect.h += 2.0;
        }
        let error = validate_measurement(&deck, &measured).unwrap_err();
        assert!(error.to_string().contains("tile"), "{error}");
        assert!(error.to_string().contains("body:1"), "{error}");
    }
}

#[test]
fn export_native_nontext_payload_cannot_masquerade_as_hidden_content() {
    let deck = render(MIXED);
    for (slot, index) in [(1, 1), (1, 3), (3, 0), (3, 3)] {
        let mut measured = mixed();
        let fragment = &mut measured.pages[0].slots[slot].fragments[index];
        let id = fragment.id.clone();
        fragment.rect = None;
        let error = validate_measurement(&deck, &measured).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("CSS-hidden content must report kind hidden"),
            "{error}"
        );
        assert!(error.to_string().contains(&id), "{error}");
    }
}

#[test]
fn export_table_raster_notes_keep_each_typed_reason_once_per_logical_fragment() {
    use peitho_core::export::measured::measure::TableRasterReason;
    for reason in [
        TableRasterReason::NonTilingCells,
        TableRasterReason::ClippedOrTransformed,
        TableRasterReason::ConflictingCellBorders,
        TableRasterReason::SeparateCellBorders,
    ] {
        let source = RICH
            .replacen("---\n", "---\npublic_reveal: steps\n", 1)
            .replace("# Rich", "# Rich\n\n::: {reveal}\n\nLater.\n\n:::");
        let deck = render(&source);
        let mut measured = rich();
        let mut first = measured.pages[0].clone();
        first.step = 0;
        first.slots[1].fragments[2].content = MeasuredContent::Raster {
            reason: Some(peitho_core::export::measured::measure::RasterReason::Table(
                reason,
            )),
        };
        let mut final_page = first.clone();
        final_page.step = 1;
        // The revealed paragraph is the first body fragment in the retained IR.
        for fragment in &mut first.slots[1].fragments {
            let index = fragment
                .id
                .split(':')
                .nth(1)
                .unwrap()
                .parse::<usize>()
                .unwrap();
            fragment.id = format!("body:{}", index + 1);
        }
        for fragment in &mut final_page.slots[1].fragments {
            let index = fragment
                .id
                .split(':')
                .nth(1)
                .unwrap()
                .parse::<usize>()
                .unwrap();
            fragment.id = format!("body:{}", index + 1);
        }
        let mut revealed = fragment("body:0", text("Later."));
        revealed["content"]["textEndPx"] = json!(30.31);
        let revealed = serde_json::from_value(revealed).unwrap();
        final_page.slots[1].fragments.insert(0, revealed);
        measured.pages = vec![first, final_page];
        let plan = peitho_core::export::measured::test_support::capture_plan(
            validate_measurement(&deck, &measured).unwrap(),
            1.0,
        )
        .unwrap();
        let mut results = capture_results(&plan);
        for background in results.backgrounds.values_mut() {
            background.diagnostics.clear();
        }
        let completed = plan.complete(results).unwrap();
        let notes: Vec<_> = completed
            .diagnostics()
            .iter()
            .filter(|d| matches!(d.kind, DiagnosticKind::RasterizedTable { .. }))
            .collect();
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].kind, DiagnosticKind::RasterizedTable { reason });
        assert_eq!(
            notes[0].severity(),
            peitho_core::export::measured::capture::DiagnosticSeverity::Note
        );
        assert!(notes[0].location.to_string().contains("body:3"));
    }
}

#[test]
fn export_empty_cells_allow_zero_content_size_and_reject_padding_beyond_the_cell() {
    let deck = render(RICH);
    for horizontal in [true, false] {
        let mut measured = rich();
        let MeasuredContent::Table { rows, .. } =
            &mut measured.pages[0].slots[1].fragments[2].content
        else {
            panic!("table")
        };
        let cell = &mut rows[1].cells[1];
        if horizontal {
            cell.padding.l = cell.rect.w + 1.0;
        } else {
            cell.padding.t = cell.rect.h + 1.0;
        }
        let error = validate_measurement(&deck, &measured).unwrap_err();
        assert!(
            error.message.contains("cell padding exceeds its frame"),
            "{error}"
        );
    }
}

#[test]
fn export_native_table_frame_is_the_cell_grid_including_collapsed_outer_edges() {
    use peitho_core::export::measured::measure::ValidatedContent;
    let source = "# Grid\n\n| A | B | C |\n| --- | --- | --- |\n| D | E | F |\n| G | H | I |\n";
    let deck = render(source);
    for (left, bottom) in [(1.0, 1.0), (2.0, 4.0)] {
        let columns = [362.031, 340.094, 432.875];
        let rows: Vec<_> = ["ABC", "DEF", "GHI"].iter().enumerate().map(|(r, text)| {
            let mut x = 72.5;
            let cells: Vec<_> = text.chars().enumerate().map(|(c, text)| {
                let borders: Vec<_> = [if c == 0 { left } else { 1.0 }, 1.0, 1.0, if r == 2 { bottom } else { 1.0 }]
                    .into_iter().map(|width| json!({"widthPx":width,"color":color(69,103,137,1.0)})).collect();
                let cell = json!({"rect":{"x":x,"y":155.297+r as f64*57.5,"w":columns[c],"h":57.5},
                    "padding":{"l":12,"t":8,"r":12,"b":8},"fill":null,"borders":borders,
                    "paragraphs":[paragraph(&text.to_string())]});
                x += columns[c];
                cell
            }).collect();
            json!({"heightPx":57.5,"cells":cells})
        }).collect();
        let mut table = fragment(
            "body:0",
            json!({"kind":"table","columns":columns,"rows":rows}),
        );
        table["rect"] = json!({"x":72.5,"y":155.297,"w":1135,"h":172.5});
        let measured = measurement(vec![page("grid", 0, vec![table], vec![])]);
        let validated = validate_measurement(&deck, &measured).unwrap();
        let table = validated
            .pages()
            .next()
            .unwrap()
            .slots()
            .find(|s| s.name().as_str() == "body")
            .unwrap()
            .fragments()
            .next()
            .unwrap();
        let ValidatedContent::Table { rect, .. } = table.content() else {
            panic!("native table")
        };
        assert_eq!(Some(*rect), table.rect());
        assert_eq!(
            (rect.x, rect.y, rect.w, rect.h),
            (72.5, 155.297, 1135.0, 172.5)
        );
        // The collapsed CSS border box is never the native frame, even though
        // each outer line extends half its width beyond the cell grid.
        for side in ["left", "top", "right", "bottom"] {
            let mut border_box = measured.clone();
            let frame = border_box.pages[0].slots[1].fragments[0]
                .rect
                .as_mut()
                .unwrap();
            match side {
                "left" => {
                    frame.x -= left / 2.0;
                    frame.w += left / 2.0;
                }
                "top" => {
                    frame.y -= 0.5;
                    frame.h += 0.5;
                }
                "right" => frame.w += 0.5,
                "bottom" => frame.h += bottom / 2.0,
                _ => unreachable!(),
            }
            let error = validate_measurement(&deck, &border_box).unwrap_err();
            assert!(error.to_string().contains("body:0"), "{error}");
            assert!(error.to_string().contains("tile"), "{error}");
        }
    }
}

#[test]
fn export_native_table_frame_must_equal_the_cell_union_with_one_shared_tolerance() {
    let deck = render(MIXED);
    let mut measured = mixed();
    let MeasuredContent::Table { rows, .. } = &mut measured.pages[0].slots[1].fragments[1].content
    else {
        panic!("table")
    };
    // Each local check is within 1/64px, but their combined outer-edge error
    // exceeds it. The frame must still equal the actual union of all cells.
    rows[1].cells[1].rect.y += 0.01;
    rows[1].cells[1].rect.h += 0.01;
    let error = validate_measurement(&deck, &measured).unwrap_err();
    assert!(error.to_string().contains("body:1"), "{error}");
    assert!(error.to_string().contains("cell grid"), "{error}");
}

#[test]
fn export_native_table_cells_tile_their_columns_rows_and_accumulated_origins() {
    let deck = render(MIXED);
    for field in ["x", "y", "w", "h"] {
        for delta in [1.0 / 64.0, -(1.0 / 64.0), 1.0 / 64.0 + 0.001] {
            let mut measured = mixed();
            let MeasuredContent::Table { rows, .. } =
                &mut measured.pages[0].slots[1].fragments[1].content
            else {
                panic!("table")
            };
            let rect = &mut rows[1].cells[1].rect;
            match field {
                "x" => rect.x += delta,
                "y" => rect.y += delta,
                "w" => rect.w += delta,
                "h" => rect.h += delta,
                _ => unreachable!(),
            }
            let result = validate_measurement(&deck, &measured);
            assert_eq!(
                result.is_ok(),
                delta.abs() <= 1.0 / 64.0,
                "{field}: {delta}: {result:?}"
            );
            if let Err(error) = result {
                assert!(error.to_string().contains("body:1"), "{error}");
                assert!(error.to_string().contains("tile"), "{error}");
            }
        }
    }
}

#[test]
fn export_native_table_cell_width_rounding_cannot_accumulate_past_the_frame() {
    let deck = render(MIXED);
    let mut measured = mixed();
    let MeasuredContent::Table { rows, .. } = &mut measured.pages[0].slots[1].fragments[1].content
    else {
        panic!("table")
    };
    rows[0].cells[0].rect.w += 0.01;
    rows[0].cells[1].rect.x += 0.01;
    rows[0].cells[1].rect.w += 0.01;
    let error = validate_measurement(&deck, &measured).unwrap_err();
    assert!(error.to_string().contains("body:1"), "{error}");
    assert!(error.to_string().contains("tile"), "{error}");
}

#[test]
fn export_native_tables_reject_conflicting_facing_borders() {
    let deck = render(MIXED);
    for horizontal in [true, false] {
        for difference in ["width", "color", "alpha"] {
            let mut measured = mixed();
            let MeasuredContent::Table { rows, .. } =
                &mut measured.pages[0].slots[1].fragments[1].content
            else {
                panic!("table")
            };
            let line = rows[0].cells[0].borders[0].clone().unwrap();
            for row in rows.iter_mut() {
                for cell in &mut row.cells {
                    cell.borders = [None, None, None, None];
                }
            }
            rows[0].cells[0].borders[if horizontal { 2 } else { 3 }] = Some(line.clone());
            let mut conflicting = line;
            match difference {
                "width" => conflicting.width_px += 1.0,
                "color" => conflicting.color.r += 1,
                "alpha" => conflicting.color.a = 0.5,
                _ => unreachable!(),
            }
            if horizontal {
                rows[0].cells[1].borders[0] = Some(conflicting);
            } else {
                rows[1].cells[0].borders[1] = Some(conflicting);
            }
            let error = validate_measurement(&deck, &measured).unwrap_err();
            assert!(
                error.message.contains("facing cell borders"),
                "{horizontal} {difference}: {error}"
            );
            assert!(error.location.to_string().contains("body:1"), "{error}");
        }
    }
}

#[test]
fn export_table_raster_reasons_are_required_and_reserved_for_tables() {
    let deck = render(MIXED);
    for (slot, fragment, reason, valid) in [
        (1, 1, None, false),
        (1, 1, Some("nonTilingCells"), true),
        (1, 1, Some("clippedOrTransformed"), true),
        (1, 1, Some("conflictingCellBorders"), true),
        (1, 1, Some("separateCellBorders"), true),
        (1, 1, Some("unsupportedCellBorders"), true),
        (3, 0, Some("clippedOrTransformed"), false),
        (1, 3, Some("nonTilingCells"), false),
    ] {
        let mut value = serde_json::to_value(mixed()).unwrap();
        let mut raster = json!({"kind":"raster"});
        if let Some(reason) = reason {
            raster["reason"] = json!({"kind":"table","reason":reason});
        }
        value["pages"][0]["slots"][slot]["fragments"][fragment]["content"] = raster;
        let measured = serde_json::from_value(value).expect("typed table reason must deserialize");
        let result = validate_measurement(&deck, &measured);
        assert_eq!(
            result.is_ok(),
            valid,
            "{slot}/{fragment} {reason:?}: {result:?}"
        );
    }
}

#[test]
fn export_text_raster_reasons_are_checked_against_ir_kind() {
    let deck = render(RICH);
    for reason in [
        json!({"kind":"rightToLeft"}),
        json!({"kind":"unsupportedAlignment","value":"match-parent"}),
        json!({"kind":"textAlignLast","value":"center"}),
        json!({"kind":"partiallyHidden"}),
        json!({"kind":"flexOrGrid"}),
        json!({"kind":"multiColumn"}),
        json!({"kind":"unrepresentableInlineContent"}),
    ] {
        for (slot, fragment, valid) in [
            (0, 0, false),
            (1, 0, true),
            (1, 2, true),
            (2, 0, true),
            (3, 0, false),
            (3, 1, false),
        ] {
            let mut value = serde_json::to_value(rich()).unwrap();
            value["pages"][0]["slots"][slot]["fragments"][fragment]["content"] =
                json!({"kind":"raster","reason":{"kind":"fragment","reason":reason}});
            let measured: ExportMeasurement = serde_json::from_value(value).unwrap();
            assert_eq!(
                validate_measurement(&deck, &measured).is_ok(),
                valid,
                "{reason:?} in slot {slot}"
            );
        }
    }
}

#[test]
fn export_first_paragraph_above_box_reason_requires_text_ir() {
    let deck = render(RICH);
    for (slot, index, valid) in [
        (0, 0, false),
        (1, 0, true),
        (1, 2, false),
        (2, 0, true),
        (3, 0, false),
        (3, 1, false),
    ] {
        let mut value = serde_json::to_value(rich()).unwrap();
        value["pages"][0]["slots"][slot]["fragments"][index]["content"] = json!({"kind":"raster",
            "reason":{"kind":"fragment","reason":{"kind":"firstParagraphAboveBox"}}});
        let measured: ExportMeasurement = serde_json::from_value(value).unwrap();
        assert_eq!(
            validate_measurement(&deck, &measured).is_ok(),
            valid,
            "{slot}/{index}"
        );
    }
}

#[test]
fn export_non_stacked_paragraph_reason_requires_text_ir() {
    let deck = render(RICH);
    for (slot, index, valid) in [
        (0, 0, false),
        (1, 0, true),
        (1, 2, false),
        (2, 0, true),
        (3, 0, false),
        (3, 1, false),
    ] {
        let mut value = serde_json::to_value(rich()).unwrap();
        value["pages"][0]["slots"][slot]["fragments"][index]["content"] = json!({"kind":"raster",
            "reason":{"kind":"fragment","reason":{"kind":"nonStackedParagraphs"}}});
        let measured: ExportMeasurement = serde_json::from_value(value).unwrap();
        assert_eq!(
            validate_measurement(&deck, &measured).is_ok(),
            valid,
            "{slot}/{index}"
        );
    }
}

#[test]
fn export_embedded_elements_accept_script_replaced_pictures_but_not_table_contract_violations() {
    let deck = render(RICH);
    for (slot, index, tag, valid) in [
        (1, 0, "table", true),
        (1, 0, "svg", true),
        (1, 2, "table", false),
        (1, 2, "svg", true),
        (3, 0, "canvas", true),
        (3, 0, "img", true),
    ] {
        let mut value = serde_json::to_value(rich()).unwrap();
        value["pages"][0]["slots"][slot]["fragments"][index]["content"] = json!({"kind":"raster",
            "reason":{"kind":"fragment","reason":{"kind":"embeddedElement","tag":tag}}});
        let measured = serde_json::from_value(value).unwrap();
        assert_eq!(
            validate_measurement(&deck, &measured).is_ok(),
            valid,
            "{slot}/{index}/{tag}"
        );
    }
}

#[test]
fn export_conservative_raster_is_trimmed_before_placement_and_transparency_is_located() {
    use peitho_core::export::measured::capture::RasterPng;
    let deck = render(RICH);
    let measured = rich();
    for (trim, scale) in [(false, 1), (true, 1), (true, 2)] {
        let plan = peitho_core::export::measured::test_support::capture_plan(
            validate_measurement(&deck, &measured).unwrap(),
            f64::from(scale),
        )
        .unwrap();
        let mut results = capture_results(&plan);
        for (id, raster) in &mut results.rasters {
            let clip = raster.clip();
            *raster = raster_png(
                id,
                clip,
                capture_png(clip.width as u32 * scale, clip.height as u32 * scale, true),
            );
        }
        for background in results.backgrounds.values_mut() {
            background.png = capture_png(
                background.clip.width as u32 * scale,
                background.clip.height as u32 * scale,
                false,
            );
        }
        let (id, raster) = results.rasters.first_key_value().unwrap();
        let id = id.clone();
        let clip = raster.clip();
        let mut pixels = vec![0; (620 * 120 * 4 * scale * scale) as usize];
        for y in 26 * scale..28 * scale {
            for x in 14 * scale..18 * scale {
                let index = ((y * 620 * scale + x) * 4) as usize;
                pixels[index..index + 4].copy_from_slice(&[17, 34, 51, 128]);
            }
        }
        let mut bytes = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut bytes, 620 * scale, 120 * scale);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            encoder
                .write_header()
                .unwrap()
                .write_image_data(&pixels)
                .unwrap();
        }
        let mut preparation = raster_preparation(&id, clip);
        preparation.trim = trim;
        results.rasters.insert(
            id.clone(),
            RasterPng::from_capture(&preparation, bytes.clone()).unwrap(),
        );
        let completed = plan.complete(results).unwrap();
        let image = &completed.images().rasters()[&id];
        if trim {
            assert_eq!(
                image.placement(),
                peitho_core::export::measured::measure::Rect {
                    x: clip.x + 14.0,
                    y: clip.y + 26.0,
                    w: 4.0,
                    h: 2.0
                }
            );
            assert_eq!(
                (image.png().width(), image.png().height()),
                (4 * scale, 2 * scale)
            );
        } else {
            assert_eq!(image.png().bytes(), bytes);
            assert_eq!(image.clip(), clip);
        }
    }
    let plan = peitho_core::export::measured::test_support::capture_plan(
        validate_measurement(&deck, &measured).unwrap(),
        1.0,
    )
    .unwrap();
    let mut results = capture_results(&plan);
    let (id, raster) = results.rasters.first_key_value().unwrap();
    let id = id.clone();
    let transparent = capture_png_color(
        raster.clip().width as u32,
        raster.clip().height as u32,
        true,
        [1, 2, 3, 0],
    );
    let mut preparation = raster_preparation(&id, raster.clip());
    preparation.trim = true;
    results.rasters.insert(
        id.clone(),
        RasterPng::from_capture(&preparation, transparent.bytes().to_vec()).unwrap(),
    );
    let error = plan.complete(results).unwrap_err();
    assert!(error.message.contains("fully transparent"), "{error}");
    assert!(error.location.to_string().contains(&id.fragment), "{error}");
}

#[test]
fn export_hidden_is_an_explicit_state_with_no_geometry_or_native_payload() {
    let deck = render(RICH);
    for (slot, index) in [(0, 0), (1, 0), (1, 2), (2, 0), (3, 0), (3, 1)] {
        let mut value = serde_json::to_value(rich()).unwrap();
        let fragment = &mut value["pages"][0]["slots"][slot]["fragments"][index];
        fragment["content"] = json!({"kind":"hidden"});
        fragment["rect"] = Value::Null;
        fragment["box"] = json!({"fill":null,"border":null,"radiusPx":0,"ownership":"shape"});
        fragment["decorations"] = json!([]);
        let measured: ExportMeasurement = serde_json::from_value(value.clone()).unwrap();
        validate_measurement(&deck, &measured).unwrap();
        value["pages"][0]["slots"][slot]["fragments"][index]["rect"] = rect();
        let measured: ExportMeasurement = serde_json::from_value(value).unwrap();
        assert!(validate_measurement(&deck, &measured).is_err());
    }
}

#[test]
fn export_raster_reason_payloads_cannot_claim_native_features_or_the_wrong_ir_kind() {
    let deck = render(RICH);
    for (slot, index, reason) in [
        (0, 0, json!({"kind":"embeddedElement","tag":"span"})),
        (0, 0, json!({"kind":"unsupportedAlignment","value":"left"})),
        (0, 0, json!({"kind":"textAlignLast","value":"auto"})),
        (3, 0, json!({"kind":"rightToLeft"})),
        (3, 0, json!({"kind":"multiColumn"})),
        (3, 0, json!({"kind":"partiallyHidden"})),
        (1, 0, json!({"kind":"inlineMidLineWrap"})),
        (1, 2, json!({"kind":"embeddedElement","tag":"table"})),
    ] {
        let mut value = serde_json::to_value(rich()).unwrap();
        value["pages"][0]["slots"][slot]["fragments"][index]["content"] =
            json!({"kind":"raster","reason":{"kind":"fragment","reason":reason}});
        let measured: ExportMeasurement = serde_json::from_value(value).unwrap();
        assert!(
            validate_measurement(&deck, &measured).is_err(),
            "accepted {reason}"
        );
    }
    let mut value = serde_json::to_value(rich()).unwrap();
    value["pages"][0]["slots"][1]["fragments"][2]["content"] =
        json!({"kind":"raster","tableReason":"nonTilingCells","reason":{"kind":"rightToLeft"}});
    assert!(serde_json::from_value::<ExportMeasurement>(value).is_err());
}

#[test]
fn export_picture_geometry_reasons_require_native_picture_ir_and_a_known_property() {
    let deck = render(RICH);
    for (slot, index, property, valid) in [
        (3, 0, "object-position", true),
        (0, 0, "object-position", false),
        (3, 1, "object-position", false),
        (1, 2, "object-position", false),
        (3, 0, "color", false),
    ] {
        let mut value = serde_json::to_value(rich()).unwrap();
        value["pages"][0]["slots"][slot]["fragments"][index]["content"] = json!({"kind":"raster",
            "reason":{"kind":"fragment","reason":{"kind":"unsupportedPictureGeometry","property":property,"value":"min(10px, 20%) 50%"}}});
        let measured: ExportMeasurement = serde_json::from_value(value).unwrap();
        assert_eq!(validate_measurement(&deck, &measured).is_ok(), valid);
    }
}

#[test]
fn export_orientation_reasons_require_matching_metadata_and_cannot_be_omitted() {
    use peitho_core::export::measured::measure::MeasuredContent;
    for (bytes, expected_reason) in [
        (
            include_bytes!("fixtures/exif-jpeg/rot.jpg").as_slice(),
            Some("exifOrientation"),
        ),
        (
            include_bytes!("fixtures/exif-jpeg/rot.png").as_slice(),
            Some("exifOrientation"),
        ),
        (
            &include_bytes!("fixtures/exif-jpeg/rot.jpg")[..24],
            Some("unreliableImageOrientation"),
        ),
        (include_bytes!("fixtures/exif-jpeg/up.jpg").as_slice(), None),
        (include_bytes!("fixtures/exif-jpeg/up.png").as_slice(), None),
        (
            include_bytes!("fixtures/exif-jpeg/one.png").as_slice(),
            None,
        ),
        (include_bytes!("fixtures/exif-jpeg/o0.jpg").as_slice(), None),
        (
            include_bytes!("fixtures/exif-jpeg/long6.jpg").as_slice(),
            None,
        ),
    ] {
        let deck = render_with_images(RICH, &[("native.png", bytes)]);
        let raster = |reason| json!({"kind":"raster", "reason":{"kind":"fragment","reason":{"kind":reason}}});
        let mut baseline = rich();
        if let MeasuredContent::Picture { src, .. } =
            &mut baseline.pages[0].slots[3].fragments[0].content
        {
            *src = peitho_core::ResolvedImagePath::from_hashed_asset("native.png", bytes)
                .unwrap()
                .as_str()
                .to_owned();
        }
        for candidate in ["exifOrientation", "unreliableImageOrientation"] {
            for (slot, fragment) in [(0, 0), (1, 0), (1, 2), (2, 0), (3, 0), (3, 1)] {
                let mut value = serde_json::to_value(&baseline).unwrap();
                if let Some(expected) = expected_reason {
                    value["pages"][0]["slots"][3]["fragments"][0]["content"] = raster(expected);
                }
                value["pages"][0]["slots"][slot]["fragments"][fragment]["content"] =
                    raster(candidate);
                let measured: ExportMeasurement = serde_json::from_value(value).unwrap();
                assert_eq!(validate_measurement(&deck, &measured).is_ok(),
                    expected_reason == Some(candidate) && slot == 3 && fragment == 0,
                    "expected={expected_reason:?}, candidate={candidate}, slot={slot}, fragment={fragment}");
            }
        }
        for (content, native_valid) in [
            (
                serde_json::to_value(&baseline.pages[0].slots[3].fragments[0].content).unwrap(),
                true,
            ),
            (json!({"kind":"raster"}), false),
            (raster("unsupportedPicturePainting"), true),
        ] {
            let mut value = serde_json::to_value(&baseline).unwrap();
            value["pages"][0]["slots"][3]["fragments"][0]["content"] = content.clone();
            let measured: ExportMeasurement = serde_json::from_value(value).unwrap();
            assert_eq!(
                validate_measurement(&deck, &measured).is_ok(),
                expected_reason.is_none() && native_valid,
                "expected={expected_reason:?}, content={content}"
            );
        }
    }
}

#[test]
fn export_raster_wire_has_one_discriminated_reason() {
    for reason in [
        json!({"kind":"table","reason":"nonTilingCells"}),
        json!({"kind":"fragment","reason":{"kind":"flexOrGrid"}}),
    ] {
        let wire = json!({"kind":"raster","reason":reason});
        let measured: MeasuredContent = serde_json::from_value(wire.clone()).unwrap();
        assert_eq!(serde_json::to_value(measured).unwrap(), wire);
    }
    for wire in [
        json!({"kind":"raster","tableReason":"nonTilingCells","reason":{"kind":"rightToLeft"}}),
        json!({"kind":"raster","reason":{"kind":"table","reason":"nonTilingCells","fragment":{"kind":"rightToLeft"}}}),
    ] {
        assert!(serde_json::from_value::<MeasuredContent>(wire).is_err());
    }
}

#[test]
fn export_raster_missing_geometry_keeps_source_location_and_author_help() {
    let deck = render(BASELINE);
    let content =
        json!({"kind":"raster","reason":{"kind":"fragment","reason":{"kind":"boxlessRoot"}}});
    let mut value = serde_json::to_value(baseline()).unwrap();
    let fragment = &mut value["pages"][0]["slots"][1]["fragments"][0];
    fragment["rect"] = Value::Null;
    fragment["box"] = json!({"fill":null,"border":null,"radiusPx":0,"ownership":"shape"});
    fragment["decorations"] = json!([]);
    fragment["content"] = content;
    let measured = serde_json::from_value(value).unwrap();
    let error = validate_measurement(&deck, &measured).unwrap_err();
    assert!(error.location.to_string().contains("body:0"));
    assert!(
        error
            .help
            .as_ref()
            .is_some_and(|help| help.contains("layout's CSS")),
        "{error:?}"
    );
}

#[test]
fn inline_slot_raster_validation_is_total_and_all_or_none() {
    let source = "::: {slot=title}\n\n# First\n\n## Second\n\n:::\n";
    let inline = render_with_layout_sources(
        source,
        "",
        &[(
            "inline",
            r#"<section><h1><slot name="title" accepts="inline" arity="1..*"></slot></h1></section>"#,
        )],
    );
    let mut value = json!({"canvas":{"w":1280,"h":720},"pages":[{"key":"slide-1","step":0,"rootStyle":root_style(),"pageNumber":null,
        "slots":[slot("title",vec![fragment("title:0",json!({"kind":"slotRaster"})),fragment("title:1",json!({"kind":"slotRaster"}))])]}]});
    let slot = &mut value["pages"][0]["slots"][0];
    slot["raster"] = json!({"rect":rect(),"reasons":[{"fragment":"title:1","reason":{"kind":"inlineMidLineWrap"}}]});
    for fragment in slot["fragments"].as_array_mut().unwrap() {
        fragment["rect"] = Value::Null;
    }
    let measured: ExportMeasurement = serde_json::from_value(value.clone()).unwrap();
    let validated = validate_measurement(&inline, &measured).unwrap();
    let mut with_box = value.clone();
    with_box["pages"][0]["slots"][0]["raster"]["box"] =
        with_box["pages"][0]["slots"][0]["fragments"][0]["box"].clone();
    assert!(
        serde_json::from_value::<ExportMeasurement>(with_box).is_err(),
        "a slot picture has no native box"
    );
    let validated_slot = validated.pages().next().unwrap().slots().next().unwrap();
    assert_eq!(validated_slot.fragments().len(), 0);
    assert_eq!(validated_slot.raster().unwrap().fragments.len(), 2);
    let plan = peitho_core::export::measured::test_support::capture_plan(validated, 2.0).unwrap();
    let rasters: Vec<_> = plan
        .operations()
        .filter_map(|operation| {
            if let CaptureOperation::Raster(raster) = operation {
                Some(raster)
            } else {
                None
            }
        })
        .collect();
    assert_eq!(rasters.len(), 1);
    assert_eq!(rasters[0].id.fragment, "title");
    let mut native = text("First");
    native["textEndPx"] = json!(30.31);
    for (pointer, replacement, message) in [
        (
            "/pages/0/slots/0/raster",
            Value::Null,
            "requires a slot raster",
        ),
        (
            "/pages/0/slots/0/raster/reasons",
            json!([]),
            "triggering reason",
        ),
        (
            "/pages/0/slots/0/raster/reasons/0/fragment",
            json!("title:9"),
            "unknown slot raster triggering fragment",
        ),
        (
            "/pages/0/slots/0/fragments/0/content",
            native.clone(),
            "all painted fragments",
        ),
        (
            "/pages/0/slots/0/fragments/0/content",
            json!({"kind":"raster","reason":{"kind":"fragment","reason":{"kind":"rightToLeft"}}}),
            "all painted fragments",
        ),
        (
            "/pages/0/slots/0/fragments/1/content",
            json!({"kind":"hidden"}),
            "trigger must belong to painted",
        ),
        (
            "/pages/0/slots/0/fragments/0/rect",
            rect(),
            "independent geometry",
        ),
        (
            "/pages/0/slots/0/fragments/0/box/fill",
            color(1, 2, 3, 1.0),
            "independent geometry",
        ),
        (
            "/pages/0/slots/0/fragments/0/id",
            json!("title:1"),
            "duplicate fragment",
        ),
    ] {
        let mut invalid = value.clone();
        *invalid.pointer_mut(pointer).unwrap() = replacement;
        let invalid: ExportMeasurement = serde_json::from_value(invalid).unwrap();
        let error = validate_measurement(&inline, &invalid).unwrap_err();
        assert!(error.message.contains(message), "{pointer}: {error}");
    }
    let mut missing = value.clone();
    missing["pages"][0]["slots"][0]["fragments"]
        .as_array_mut()
        .unwrap()
        .pop();
    let missing: ExportMeasurement = serde_json::from_value(missing).unwrap();
    assert!(validate_measurement(&inline, &missing)
        .unwrap_err()
        .message
        .contains("missing fragment"));
    let mut invalid_reason = value.clone();
    invalid_reason["pages"][0]["slots"][0]["raster"]["reasons"][0]["reason"] =
        json!({"kind":"table","reason":"nonTilingCells"});
    assert!(serde_json::from_value::<ExportMeasurement>(invalid_reason).is_err());
    let blocks = render_with_layout_sources(
        source,
        "",
        &[(
            "blocks",
            r#"<section><slot name="title" accepts="blocks" arity="1..*"></slot></section>"#,
        )],
    );
    assert!(validate_measurement(&blocks, &measured)
        .unwrap_err()
        .message
        .contains("requires an inline slot"));
    let mut mixed = value;
    mixed["pages"][0]["slots"][0]
        .as_object_mut()
        .unwrap()
        .remove("raster");
    mixed["pages"][0]["slots"][0]["fragments"][0] = fragment("title:0", native);
    mixed["pages"][0]["slots"][0]["fragments"][1] = fragment(
        "title:1",
        json!({"kind":"raster","reason":{"kind":"fragment","reason":{"kind":"inlineMidLineWrap"}}}),
    );
    let mixed: ExportMeasurement = serde_json::from_value(mixed).unwrap();
    assert!(validate_measurement(&inline, &mixed)
        .unwrap_err()
        .message
        .contains("inline fallback requires a slot raster"));
}

#[test]
fn raster_preparation_owns_decoding_and_has_one_default_false_wire_flag() {
    use peitho_core::export::measured::capture::{ExportRasterPreparation, RasterPng};
    let wire = json!({"key":"rich", "step":0, "fragment":"body:3",
        "clip":{"x":16.0,"y":32.0,"width":620.0,"height":120.0},
        "rect":{"x":16.0,"y":32.0,"width":620.0,"height":120.0},"overflow":[]});
    let preparation: ExportRasterPreparation = serde_json::from_value(wire.clone()).unwrap();
    assert!(!preparation.trim);
    assert_eq!(serde_json::to_value(&preparation).unwrap(), wire);
    let mut flagged = wire.clone();
    flagged["trim"] = json!(true);
    let preparation: ExportRasterPreparation = serde_json::from_value(flagged).unwrap();
    assert!(preparation.trim);
    let bytes = capture_png_color(620, 120, true, [0, 0, 0, 0])
        .bytes()
        .to_vec();
    let raster = RasterPng::from_capture(&preparation, bytes).unwrap();
    let deck = render(RICH);
    let measured = rich();
    let plan = peitho_core::export::measured::test_support::capture_plan(
        validate_measurement(&deck, &measured).unwrap(),
        1.0,
    )
    .unwrap();
    let mut results = capture_results(&plan);
    let id = results.rasters.keys().next().unwrap().clone();
    results.rasters.insert(id, raster);
    assert!(plan
        .complete(results)
        .unwrap_err()
        .message
        .contains("fully transparent"));
    let mut null = wire;
    null["trim"] = Value::Null;
    assert!(serde_json::from_value::<ExportRasterPreparation>(null).is_err());
}

#[test]
fn measured_theme_canvas_mismatch_remains_located_and_has_help() {
    let deck = render(RICH);
    let measured = rich();
    for (width, height) in [(960.0, 540.0), (1280.0, 0.0)] {
        let plan = peitho_core::export::measured::test_support::capture_plan(
            validate_measurement(&deck, &measured).unwrap(),
            1.0,
        )
        .unwrap();
        let mut results = capture_results(&plan);
        let background = results.backgrounds.values_mut().next().unwrap();
        background.clip.x = 160.0;
        background.clip.y = 40.0;
        background.clip.width = width;
        background.clip.height = height;
        let error = plan.complete(results).unwrap_err();
        assert_eq!(error.location, at_page("rich", 0));
        assert_eq!(
            error.message,
            "background PNG clip differs from the logical canvas"
        );
        assert!(error
            .help
            .unwrap()
            .contains("width: var(--peitho-canvas-width)"));
    }
}
