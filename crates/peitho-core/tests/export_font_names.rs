#![allow(clippy::result_large_err)]

#[path = "support/export_measure.rs"]
mod m;

use peitho_core::export::measured::{
    capture::{
        BackgroundCapture, BackgroundPng, CaptureExecutor, CapturePlan, FontProbe, FontProbeReport,
        RasterCapture, RasterPng,
    },
    measure::validate_measurement,
    test_support::{CapturePlanTestExt, CaptureResults},
    ImageBytes,
};
use sha2::{Digest, Sha256};

struct FixtureExecutor(CaptureResults);

impl CaptureExecutor for FixtureExecutor {
    type Error = std::convert::Infallible;

    fn probe(&mut self, probe: &FontProbe) -> Result<FontProbeReport, Self::Error> {
        Ok(self.0.fonts.remove(&probe.id).unwrap())
    }

    fn raster(&mut self, raster: &RasterCapture) -> Result<RasterPng, Self::Error> {
        Ok(self.0.rasters.remove(&raster.id).unwrap())
    }

    fn background(&mut self, background: &BackgroundCapture) -> Result<BackgroundPng, Self::Error> {
        Ok(self.0.backgrounds.remove(&background.id).unwrap())
    }
}

fn hash(bytes: impl AsRef<[u8]>) -> String {
    Sha256::digest(bytes.as_ref())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

#[test]
fn unaffected_font_packages_and_diagnostics_keep_their_baseline() {
    for custom in [false, true] {
        let deck = m::render(m::BASELINE);
        let measurement = m::baseline();
        let plan = peitho_core::export::measured::test_support::capture_plan(
            validate_measurement(&deck, &measurement).unwrap(),
            1.0,
        )
        .unwrap();
        let mut results = m::capture_results(&plan);
        for report in results.fonts.values_mut() {
            for usage in &mut report.fonts {
                usage.font.family = ("Unchanged Family").into();
                usage.font.custom = custom;
            }
        }
        let capture = plan.complete(results).unwrap();
        let images = ImageBytes::load(&capture, m::read_image_bytes).unwrap();
        let pptx = peitho_core::pptx::build(&images).unwrap();
        let keyx = peitho_core::keyx::build(&images).unwrap();
        let actual = [
            hash(&pptx.bytes),
            hash(format!("{:?}", pptx.diagnostics)),
            hash(&keyx.bytes),
            hash(format!("{:?}", keyx.diagnostics)),
        ];
        let expected = if custom {
            [
                "d40b1a348ef16e1e6e3ad54f6c1bc6e0f357673e3d015bae9d338a863090fd07",
                "04aaa50822b785a85f4578c438624354bc46c06793c866e98afec292c02c36f9",
                "8c1665e4f905497e92d5d00f59649485a3a885108ff3513d5832721bd26cfde1",
                "8451c5c2648718aa4936816e0c7292eb0e69462397de2f953a337e5b20a26551",
            ]
        } else {
            [
                "d40b1a348ef16e1e6e3ad54f6c1bc6e0f357673e3d015bae9d338a863090fd07",
                "7dfb007d6dea7814f2f6724573916253c137150b9dfd157e33f49dfb7eb48624",
                "8c1665e4f905497e92d5d00f59649485a3a885108ff3513d5832721bd26cfde1",
                "83a758b43348c76399155f43d8ef6ed84ff7e1a0a2913f6918518a44987b9de6",
            ]
        };
        assert_eq!(actual, expected);
    }
}

#[test]
fn webfont_names_are_decided_before_ranking_and_reach_both_emitters() {
    use peitho_core::export::measured::{
        capture::{DiagnosticKind, FontUsage},
        font_names::ReportedFont,
        test_support::font_file,
    };
    let deck = m::render(m::BASELINE);
    let measurement = m::baseline();
    let plan = CapturePlan::new(
        validate_measurement(&deck, &measurement).unwrap(),
        1.0,
        || {
            vec![(
                "fonts/z.bin".into(),
                font_file(&[(1, "Z Thin"), (16, "A Family")]),
            )]
        },
    )
    .unwrap();
    let mut results = m::capture_results(&plan);
    for report in results.fonts.values_mut() {
        report.fonts = vec![
            FontUsage {
                font: ReportedFont {
                    family: "Z Thin".into(),
                    custom: true,
                },
                glyph_count: 12,
            },
            FontUsage {
                font: ReportedFont {
                    family: "B Installed".into(),
                    custom: false,
                },
                glyph_count: 12,
            },
        ];
    }
    let captured = plan.execute(&mut FixtureExecutor(results)).unwrap();
    let images = ImageBytes::load(&captured, m::read_image_bytes).unwrap();
    let pptx = peitho_core::pptx::build(&images).unwrap();
    let keyx = peitho_core::keyx::build(&images).unwrap();
    assert!(pptx
        .diagnostics
        .iter()
        .any(|d| matches!(&d.kind,DiagnosticKind::CustomFont{family} if family=="A Family")));
    for bytes in [&pptx.bytes, &keyx.bytes] {
        let mut package = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        let mut text = String::new();
        for i in 0..package.len() {
            let mut part = package.by_index(i).unwrap();
            if part.name().ends_with(".xml") || part.name().ends_with(".json") {
                std::io::Read::read_to_string(&mut part, &mut text).unwrap();
            }
        }
        assert!(text.contains("A Family"));
        assert!(!text.contains("Z Thin"));
    }
}

#[test]
fn corrected_families_merge_glyph_counts_before_ranking_and_fallback_notes() {
    use peitho_core::export::measured::{
        capture::{DiagnosticKind, FontUsage},
        font_names::ReportedFont,
        test_support::font_file,
    };
    for other_count in [8, 12] {
        let deck = m::render(m::BASELINE);
        let measurement = m::baseline();
        let plan = CapturePlan::new(
            validate_measurement(&deck, &measurement).unwrap(),
            1.0,
            || {
                vec![(
                    "fonts/foo".into(),
                    font_file(&[(1, "Foo Thin"), (16, "Foo")]),
                )]
            },
        )
        .unwrap();
        let mut results = m::capture_results(&plan);
        for report in results.fonts.values_mut() {
            report.fonts = [
                ("Foo Thin", true, 5),
                ("Foo", true, 4),
                ("Other", false, other_count),
            ]
            .into_iter()
            .map(|(family, custom, glyph_count)| FontUsage {
                font: ReportedFont::new(family, custom),
                glyph_count,
            })
            .collect();
        }
        let captured = plan.execute(&mut FixtureExecutor(results)).unwrap();
        let images = ImageBytes::load(&captured, m::read_image_bytes).unwrap();
        let pptx = peitho_core::pptx::build(&images).unwrap();
        let keyx = peitho_core::keyx::build(&images).unwrap();
        let mut checked = 0;
        for diagnostic in &pptx.diagnostics {
            if let DiagnosticKind::FontFallback {
                selected, others, ..
            } = &diagnostic.kind
            {
                let (winner, fallback) = if other_count == 8 {
                    ("Foo", "Other")
                } else {
                    ("Other", "Foo")
                };
                assert_eq!(selected.family().as_str(), winner);
                assert_eq!(selected.is_custom(), winner == "Foo");
                assert_eq!(others.len(), 1);
                assert_eq!(others[0].family().as_str(), fallback);
                assert_eq!(others[0].is_custom(), fallback == "Foo");
                assert!(keyx
                    .diagnostics
                    .contains(&peitho_core::keyx::KeyxDiagnostic::Shared(
                        diagnostic.clone()
                    )));
                checked += 1;
            }
        }
        assert!(checked > 0, "the ranked fallback must be diagnosed");
    }
}

#[test]
fn uncorrected_custom_and_installed_names_keep_separate_platform_rankings() {
    use peitho_core::export::measured::{
        capture::{DiagnosticKind, FontUsage},
        font_names::ReportedFont,
    };
    for fonts in [
        [("X", true, 3), ("X", false, 3), ("Majority", false, 5)],
        [("X", true, 3), ("X", false, 3), ("Majority", false, 2)],
    ] {
        let deck = m::render(m::BASELINE);
        let measured = m::baseline();
        let plan = CapturePlan::new(
            validate_measurement(&deck, &measured).unwrap(),
            1.0,
            Vec::new,
        )
        .unwrap();
        let mut results = m::capture_results(&plan);
        for report in results.fonts.values_mut() {
            report.fonts = fonts
                .into_iter()
                .map(|(family, custom, glyph_count)| FontUsage {
                    font: ReportedFont::new(family, custom),
                    glyph_count,
                })
                .collect();
        }
        let captured = plan.execute(&mut FixtureExecutor(results)).unwrap();
        let images = ImageBytes::load(&captured, m::read_image_bytes).unwrap();
        let output = peitho_core::pptx::build(&images).unwrap();
        let fallback = output
            .diagnostics
            .iter()
            .find_map(|diagnostic| match &diagnostic.kind {
                DiagnosticKind::FontFallback {
                    selected, others, ..
                } => Some((selected, others)),
                _ => None,
            })
            .unwrap();
        if fonts[2].2 == 5 {
            assert_eq!(fallback.0.family().as_str(), "Majority");
            assert!(!fallback.0.is_custom());
            assert_eq!(
                fallback
                    .1
                    .iter()
                    .map(|font| (font.family().as_str(), font.is_custom()))
                    .collect::<Vec<_>>(),
                [("X", true), ("X", false)]
            );
        } else {
            assert_eq!(fallback.0.family().as_str(), "X");
            assert!(
                fallback.0.is_custom(),
                "main's custom-first tie break still matters"
            );
            assert_eq!(
                fallback
                    .1
                    .iter()
                    .map(|font| (font.family().as_str(), font.is_custom()))
                    .collect::<Vec<_>>(),
                [("X", false), ("Majority", false)]
            );
        }
    }
}

#[test]
fn invalid_reported_family_is_a_located_core_error_when_the_plan_completes() {
    use peitho_core::export::measured::{
        capture::{CaptureExecutionError, CaptureOperation},
        measure::{MeasuredContent, MeasurementLocation},
    };
    for custom in [false, true] {
        let deck = m::render(m::BASELINE);
        let mut measurement = m::baseline();
        let MeasuredContent::Text { paragraphs, .. } =
            &mut measurement.pages[0].slots[0].fragments[0].content
        else {
            panic!("title text fixture")
        };
        paragraphs[0].runs[0].style.font_family = "First probe, serif".into();
        let plan = CapturePlan::new(
            validate_measurement(&deck, &measurement).unwrap(),
            1.0,
            Vec::new,
        )
        .unwrap();
        let probe = plan
            .operations()
            .find_map(|operation| match operation {
                CaptureOperation::Probe(probe) => Some(probe),
                _ => None,
            })
            .unwrap();
        let mut results = m::capture_results(&plan);
        assert!(results.fonts.len() > 1, "remaining probes must still run");
        for usage in &mut results.fonts.get_mut(&probe.id).unwrap().fonts {
            usage.font.family = "+theme".into();
            usage.font.custom = custom;
        }
        let mut executor = FixtureExecutor(results);
        let CaptureExecutionError::Measurement(error) = plan.execute(&mut executor).unwrap_err();
        assert_eq!(
            error.location,
            MeasurementLocation::Fragment {
                key: "intro".into(),
                step: 0,
                slot: "title".into(),
                fragment: "title:0".into(),
                line: Some(1),
            }
        );
        assert_eq!(
            error.message,
            "invalid actual font family: typeface \"+theme\" is a DrawingML theme-font reference; use a resolved typeface"
        );
        // Validation belongs to sealing, after the ordered plan; no sealed
        // capture is returned on this error and no executor work follows it.
        assert!(executor.0.fonts.is_empty());
        assert!(executor.0.rasters.is_empty());
        assert!(executor.0.backgrounds.is_empty());
    }
}

#[test]
fn webfont_unconfirmed_notes_keep_first_location_and_both_emitter_streams() {
    use peitho_core::export::measured::{
        capture::{DiagnosticKind, DiagnosticSeverity},
        font_names::FontNameReason,
        test_support::font_file,
    };
    for (files, reason) in [
        (vec![], FontNameReason::NoReadableMatch),
        (
            vec![b"wOF2broken".to_vec()],
            FontNameReason::NoReadableMatch,
        ),
        (
            vec![font_file(&[(1, "Family Thin"), (17, "Mismatch")])],
            FontNameReason::InapplicableNames,
        ),
        (
            vec![
                font_file(&[(1, "Family Thin"), (17, "Thin")]),
                font_file(&[(1, "Family Thin"), (16, "Other")]),
            ],
            FontNameReason::ConflictingResults,
        ),
    ] {
        let deck = m::render(m::BASELINE);
        let measurement = m::baseline();
        let plan = CapturePlan::new(
            validate_measurement(&deck, &measurement).unwrap(),
            1.0,
            || {
                files
                    .into_iter()
                    .enumerate()
                    .map(|(i, bytes)| (format!("fonts/{i}").into(), bytes))
                    .collect()
            },
        )
        .unwrap();
        let mut results = m::capture_results(&plan);
        let first_location = plan
            .operations()
            .find_map(|operation| match operation {
                peitho_core::export::measured::capture::CaptureOperation::Probe(probe) => {
                    Some(probe.id.location.clone())
                }
                _ => None,
            })
            .unwrap();
        for report in results.fonts.values_mut() {
            for usage in &mut report.fonts {
                usage.font.family = "Family Thin".into();
                usage.font.custom = true;
            }
        }
        let captured = plan.execute(&mut FixtureExecutor(results)).unwrap();
        let images = ImageBytes::load(&captured, m::read_image_bytes).unwrap();
        let pptx = peitho_core::pptx::build(&images).unwrap();
        let keyx = peitho_core::keyx::build(&images).unwrap();
        let notes = pptx
            .diagnostics
            .iter()
            .filter(|d| matches!(d.kind, DiagnosticKind::UnconfirmedWebfontFamily { .. }))
            .collect::<Vec<_>>();
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].location, first_location);
        assert_eq!(notes[0].severity(), DiagnosticSeverity::Note);
        assert!(
            matches!(&notes[0].kind,DiagnosticKind::UnconfirmedWebfontFamily{family,reason:r} if family=="Family Thin" && *r==reason)
        );
        let shared = keyx
            .diagnostics
            .iter()
            .filter_map(|d| {
                if let peitho_core::keyx::KeyxDiagnostic::Shared(d) = d {
                    Some(d)
                } else {
                    None
                }
            })
            .filter(|d| matches!(d.kind, DiagnosticKind::UnconfirmedWebfontFamily { .. }))
            .collect::<Vec<_>>();
        assert_eq!(shared, notes);
    }
}
