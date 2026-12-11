//! Check shared script classification against shared capture planning and derivation.

use crate::export_measure_test_support as m;

use peitho_core::export::measured::{
    measure::validate_measurement,
    test_support::{CapturePlanTestExt, PlannedCaptureTestExt},
};

#[test]
fn native_bullets_are_not_east_asian() -> Result<(), Box<dyn std::error::Error>> {
    use crate::export::measured::script::east_asian;
    use peitho_core::export::measured::{
        design::Bullet, measure::ListMarkerKind, test_support::derive,
    };
    let color = serde_json::from_value(m::color(0, 0, 0, 1.0))?;
    let deck = m::render("# native-bullets\n\n- Item\n");
    for marker in [
        ListMarkerKind::None {},
        ListMarkerKind::Disc { color },
        ListMarkerKind::Circle { color },
        ListMarkerKind::Square { color },
        ListMarkerKind::Decimal { color },
        ListMarkerKind::LowerAlpha { color },
        ListMarkerKind::UpperAlpha { color },
        ListMarkerKind::LowerRoman { color },
        ListMarkerKind::UpperRoman { color },
    ] {
        // A new measured marker must explicitly decide whether it contributes
        // a native character bullet, and therefore which script it uses.
        let character = match marker {
            ListMarkerKind::Disc { .. } => Some('•'),
            ListMarkerKind::Circle { .. } => Some('◦'),
            ListMarkerKind::Square { .. } => Some('▪'),
            ListMarkerKind::None {}
            | ListMarkerKind::Decimal { .. }
            | ListMarkerKind::LowerAlpha { .. }
            | ListMarkerKind::UpperAlpha { .. }
            | ListMarkerKind::LowerRoman { .. }
            | ListMarkerKind::UpperRoman { .. } => None,
        };
        let Some(character) = character else {
            continue;
        };
        let mut item = m::item("Item", 0, false, None);
        item["list"]["marker"] = serde_json::to_value(&marker)?;
        let measured = m::measurement(vec![m::page(
            "native-bullets",
            0,
            vec![m::fragment(
                "body:0",
                serde_json::json!({"kind":"text","paragraphs":[item]}),
            )],
            vec![],
        )]);
        let plan = peitho_core::export::measured::test_support::capture_plan(
            validate_measurement(&deck, &measured)?,
            1.0,
        )?;
        let results = m::capture_results(&plan);
        let captured = plan.complete(results)?;
        let (derived, _) = derive(&captured)?;
        let base = derived
            .design()
            .first_layout()
            .placeholders()
            .iter()
            .find(|p| p.name.as_str() == "body")
            .unwrap()
            .content
            .text_styles()
            .unwrap()
            .first()
            .bullet;
        let paragraphs: Vec<_> = derived.pages()[0]
            .slots()
            .iter()
            .find(|s| s.name().as_str() == "body")
            .unwrap()
            .paragraphs()
            .collect();
        assert_eq!(paragraphs.len(), 1, "{marker:?}");
        for paragraph in paragraphs {
            let Bullet::Character(c) = paragraph.style().bullet().unwrap_or(base) else {
                panic!("{marker:?} must derive a character bullet");
            };
            assert_eq!(c.get(), character, "{marker:?}");
            assert!(!east_asian(c.get()), "{marker:?} derived {c:?}");
        }
    }
    Ok(())
}

#[test]
fn script_neutrals_match_real_powerpoint_font_probes() -> Result<(), Box<dyn std::error::Error>> {
    // Enumerate every skipped code point independently of the shared helper.
    let neutrals: String = (0xfe00..=0xfe0f)
        .chain(0xe0100..=0xe01ef)
        .chain([0x200c, 0x200d])
        .map(|code| char::from_u32(code).unwrap())
        .collect();
    let ordinary = "Aaé葛飾カ한・〇";
    let boundaries = "\u{200b}\u{200e}\u{fdff}\u{fe10}\u{e00ff}\u{e01f0}";
    let text = format!("{ordinary}{neutrals}{boundaries}");
    let deck = m::render(&format!("# script-neutral\n\n{text}\n"));
    let measured = m::measurement(vec![m::page(
        "script-neutral",
        0,
        vec![m::fragment("body:0", m::text(&text))],
        vec![],
    )]);
    let plan = peitho_core::export::measured::test_support::capture_plan(
        validate_measurement(&deck, &measured)?,
        1.0,
    )?;
    let results = m::capture_results(&plan);
    let captured = plan.complete(results)?;
    let characters: String = captured
        .probe_reports()
        .iter()
        .map(|(probe, _)| probe.characters.as_str())
        .collect();
    for character in neutrals.chars() {
        assert!(
            super::script_neutral(character),
            "U+{:04X}",
            character as u32
        );
        assert!(
            !characters.contains(character),
            "probe retained U+{:04X}",
            character as u32
        );
    }
    for character in ordinary.chars() {
        assert!(!super::script_neutral(character), "{character:?}");
        assert!(
            characters.contains(character),
            "probe dropped {character:?}"
        );
    }
    for character in boundaries.chars() {
        assert!(
            !super::script_neutral(character),
            "U+{:04X}",
            character as u32
        );
        assert!(
            characters.contains(character),
            "probe dropped boundary U+{:04X}",
            character as u32
        );
    }
    Ok(())
}
