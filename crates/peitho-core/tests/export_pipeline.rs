#![allow(clippy::result_large_err)]

#[path = "support/export_measure.rs"]
mod m;

use peitho_core::export::measured::{
    capture::{
        BackgroundCapture, BackgroundPng, CaptureExecutionError, CaptureExecutor, FontProbe,
        FontProbeReport, PlannedCapture, RasterCapture, RasterPng,
    },
    measure::{validate_measurement, ExportMeasurement, MeasuredContent, MeasurementLocation},
    test_support::{CapturePlanTestExt, CaptureResults},
    ImageBytes, ImageLoadError, InvalidImageBytes,
};
use serde_json::json;

fn mixed_deck() -> (peitho_core::Deck<peitho_core::Rendered>, ExportMeasurement) {
    let source = format!(
        "---\npublic_reveal: steps\npage_numbers: current_of_total\n---\n<!-- {{\"layout\":\"first\"}} -->\n{}\n::: {{reveal}}\n\nLater.\n\n:::\n\n<!-- Speaker notes. -->\n\n---\n<!-- {{\"layout\":\"second\"}} -->\n# Closing\n\nDone.\n",
        m::MIXED.replace("Before.", "[Before.](../talk.md)")
    );
    let deck = m::render_with_layouts(&source, "", &["first", "second"]);
    let mut first = m::mixed().pages.remove(0);
    if let MeasuredContent::Text { paragraphs, .. } = &mut first.slots[1].fragments[0].content {
        paragraphs[0].runs[0].href = Some("../talk.md".into());
    } else {
        panic!("text fixture");
    }
    if let MeasuredContent::Table { rows, .. } = &mut first.slots[1].fragments[1].content {
        rows[0].cells[0].paragraphs[0].runs[0].href = Some("https://example.com/cell".into());
    } else {
        panic!("table fixture");
    }
    let number = json!({"rect":m::rect(), "text":{"prefix":"", "number":"1", "suffix":" / 2"},
        "style":m::style(), "align":"right", "linePitchPx":23.25,"softWrapped":false});
    first.page_number = Some(serde_json::from_value(number.clone()).unwrap());
    let mut last = first.clone();
    last.step = 1;
    let later = m::measurement(vec![m::page(
        "later",
        0,
        vec![m::fragment("body:5", m::text("Later."))],
        vec![],
    )]);
    let mut later = later.pages[0].slots[1].fragments[0].clone();
    later.rect.as_mut().unwrap().y = 500.0;
    last.slots[1].fragments.push(later);
    let mut closing = m::page(
        "closing",
        0,
        vec![m::fragment("body:0", m::text("Done."))],
        vec![],
    );
    closing["pageNumber"] = number;
    closing["pageNumber"]["text"]["number"] = json!("2");
    let closing = m::measurement(vec![closing]).pages.remove(0);
    (
        deck,
        ExportMeasurement {
            canvas: m::mixed().canvas,
            pages: vec![first, last, closing],
        },
    )
}

fn captured<'a>(
    deck: &'a peitho_core::Deck<peitho_core::Rendered>,
    measured: &'a ExportMeasurement,
    mutate: impl FnOnce(&mut CaptureResults),
) -> Result<PlannedCapture<'a>, peitho_core::export::measured::measure::InvalidMeasurement> {
    let plan = peitho_core::export::measured::test_support::capture_plan(
        validate_measurement(deck, measured)?,
        1.0,
    )?;
    let mut results = m::capture_results(&plan);
    mutate(&mut results);
    plan.complete(results)
}

struct FixtureCapture {
    results: CaptureResults,
    phases: Vec<u8>,
}
impl CaptureExecutor for FixtureCapture {
    type Error = std::io::Error;
    fn probe(&mut self, probe: &FontProbe) -> Result<FontProbeReport, Self::Error> {
        self.phases.push(0);
        self.results
            .fonts
            .remove(&probe.id)
            .ok_or_else(|| std::io::Error::other("missing probe"))
    }
    fn raster(&mut self, raster: &RasterCapture) -> Result<RasterPng, Self::Error> {
        self.phases.push(1);
        self.results
            .rasters
            .remove(&raster.id)
            .ok_or_else(|| std::io::Error::other("missing raster"))
    }
    fn background(&mut self, background: &BackgroundCapture) -> Result<BackgroundPng, Self::Error> {
        self.phases.push(2);
        self.results
            .backgrounds
            .remove(&background.id)
            .ok_or_else(|| std::io::Error::other("missing background"))
    }
}

#[test]
fn export_capture_keys_preserve_each_fragments_pixels_and_clip_across_pages_and_steps() {
    use peitho_core::export::measured::{
        capture::{ExportCaptureClip, ExportPageIdentity, ExportRasterIdentity},
        design,
        layout::ContentOverrides,
        measure::Rect,
        test_support,
    };
    use std::collections::BTreeMap;

    // Deck order deliberately differs from the identity maps' lexical order.
    let deck = m::render(
        "---\npublic_reveal: steps\n---\n# Zebra\n\n```math\na^2\n```\n\n```math\nb^2\n```\n\n::: {reveal}\n\nLater.\n\n:::\n\n---\n# Alpha\n\n```math\nc^2\n```\n",
    );
    let body = vec![
        m::fragment("body:0", json!({"kind":"raster"})),
        m::fragment("body:1", json!({"kind":"raster"})),
    ];
    let mut step_body = body.clone();
    step_body.push(m::fragment("body:2", m::text("Later.")));
    let measured = m::measurement(vec![
        m::page("zebra", 0, body, vec![]),
        m::page("zebra", 1, step_body, vec![]),
        m::page(
            "alpha",
            0,
            vec![m::fragment("body:0", json!({"kind":"raster"}))],
            vec![],
        ),
    ]);
    let clip = |[x, y, width, height]: [f64; 4]| ExportCaptureClip {
        x,
        y,
        width,
        height,
    };
    let rasters: BTreeMap<_, _> = [
        (
            "zebra",
            0,
            "body:0",
            [31.0, 120.0, 11.0, 7.0],
            [255, 0, 0, 255],
        ),
        (
            "zebra",
            0,
            "body:1",
            [47.0, 150.0, 13.0, 9.0],
            [0, 255, 0, 255],
        ),
        (
            "zebra",
            1,
            "body:0",
            [53.0, 1030.0, 17.0, 11.0],
            [0, 0, 255, 255],
        ),
        (
            "zebra",
            1,
            "body:1",
            [79.0, 1070.0, 19.0, 13.0],
            [255, 255, 0, 255],
        ),
        (
            "alpha",
            0,
            "body:0",
            [97.0, 2050.0, 23.0, 17.0],
            [255, 0, 255, 255],
        ),
    ]
    .into_iter()
    .map(|(key, step, fragment, geometry, color)| {
        let clip = clip(geometry);
        (
            ExportRasterIdentity {
                key: key.into(),
                step,
                fragment: fragment.into(),
            },
            (
                clip,
                m::capture_png_color(clip.width as u32, clip.height as u32, true, color),
            ),
        )
    })
    .collect();
    let backgrounds: BTreeMap<_, _> = [
        ("zebra", 0, [20.0, 100.0, 1280.0, 720.0], [10, 20, 30, 255]),
        ("zebra", 1, [40.0, 1000.0, 1280.0, 720.0], [40, 50, 60, 255]),
        ("alpha", 0, [60.0, 2000.0, 1280.0, 720.0], [70, 80, 90, 255]),
    ]
    .into_iter()
    .map(|(key, step, geometry, color)| {
        (
            ExportPageIdentity {
                key: key.into(),
                step,
            },
            BackgroundPng {
                clip: clip(geometry),
                png: m::capture_png_color(1280, 720, false, color),
                diagnostics: vec![],
            },
        )
    })
    .collect();
    let plan = peitho_core::export::measured::test_support::capture_plan(
        validate_measurement(&deck, &measured).unwrap(),
        1.0,
    )
    .unwrap();
    let mut executor = FixtureCapture {
        results: m::capture_results_with(
            &plan,
            |raster| {
                let (clip, png) = &rasters[&raster.id];
                m::raster_png(&raster.id, *clip, png.clone())
            },
            |background| backgrounds[&background.id].clone(),
        ),
        phases: vec![],
    };
    let capture = plan.execute(&mut executor).unwrap();
    let (derived, _) = test_support::derive(&capture).unwrap();
    let layout = derived.design().layouts().next().unwrap();
    let mut remaining = rasters.clone();
    for page in derived.pages() {
        let background = &backgrounds[page.page()];
        assert_eq!(
            page.background()
                .or_else(|| layout.background_png())
                .unwrap()
                .as_slice(),
            background.png.bytes(),
            "{:?} background",
            page.page(),
        );
        for fragment in page
            .slots()
            .iter()
            .flat_map(|slot| slot.content_fragments())
        {
            let ContentOverrides::Raster {
                id, png, placement, ..
            } = fragment.content()
            else {
                panic!("unexpected content: {fragment:?}");
            };
            assert_eq!(id.page(), *page.page());
            assert_eq!(id.fragment, fragment.id());
            let expected = remaining
                .remove(id)
                .expect("each raster identity occurs once");
            let (expected_clip, expected_png) = expected;
            assert_eq!(png.as_slice(), expected_png.bytes(), "{id:?} pixels");
            assert_eq!(
                capture.images().rasters()[id].clip(),
                expected_clip,
                "{id:?} clip"
            );
            assert_eq!(
                *placement,
                design::Rect::from_px(Rect {
                    x: expected_clip.x - background.clip.x,
                    y: expected_clip.y - background.clip.y,
                    w: expected_clip.width,
                    h: expected_clip.height,
                })
                .unwrap(),
                "{id:?} placement",
            );
        }
    }
    assert!(
        remaining.is_empty(),
        "missing derived rasters: {remaining:?}"
    );
    assert!(executor.results.rasters.is_empty());
    assert!(executor.results.backgrounds.is_empty());
}

#[test]
fn export_public_pipeline_owns_capture_order_and_locates_executor_failures() {
    let (deck, measured) = mixed_deck();
    let plan = peitho_core::export::measured::test_support::capture_plan(
        validate_measurement(&deck, &measured).unwrap(),
        1.0,
    )
    .unwrap();
    let mut executor = FixtureCapture {
        results: m::capture_results(&plan),
        phases: vec![],
    };
    let captured = plan.execute(&mut executor).unwrap();
    assert!(executor.phases.windows(2).all(|pair| pair[0] <= pair[1]));
    assert_eq!(executor.phases.iter().filter(|&&p| p == 1).count(), 6);
    assert_eq!(executor.phases.iter().filter(|&&p| p == 2).count(), 3);
    let _ = ImageBytes::load(&captured, m::read_image_bytes).unwrap();

    let plan = peitho_core::export::measured::test_support::capture_plan(
        validate_measurement(&deck, &measured).unwrap(),
        1.0,
    )
    .unwrap();
    let mut executor = FixtureCapture {
        results: m::capture_results(&plan),
        phases: vec![],
    };
    executor.results.rasters.clear();
    let error = plan.execute(&mut executor).unwrap_err();
    assert!(
        matches!(error, CaptureExecutionError::Capture {location:MeasurementLocation::Fragment {key,step:0,slot,fragment,line:Some(_)},source} if key=="mixed" && slot=="body" && fragment=="body:3" && source.to_string()=="missing raster")
    );
    assert!(!executor.phases.contains(&2));
}

#[test]
fn export_pipeline_preserves_located_validation_and_loading_failures() {
    let (deck, measured) = mixed_deck();
    let capture = captured(&deck, &measured, |_| {}).unwrap();
    for (part, expected) in [
        (
            "page",
            MeasurementLocation::Page {
                key: "mixed".into(),
                step: 0,
            },
        ),
        (
            "slot",
            MeasurementLocation::Slot {
                key: "mixed".into(),
                step: 0,
                slot: "body".into(),
            },
        ),
        (
            "fragment",
            MeasurementLocation::Fragment {
                key: "mixed".into(),
                step: 0,
                slot: "body".into(),
                fragment: "body:0".into(),
                line: Some(8),
            },
        ),
    ] {
        let mut missing = measured.clone();
        match part {
            "page" => {
                missing.pages.remove(0);
            }
            "slot" => {
                missing.pages[0].slots.remove(1);
            }
            "fragment" => {
                missing.pages[0].slots[1].fragments.remove(0);
            }
            other => panic!("unknown mutation {other}"),
        }
        let error = captured(&deck, &missing, |_| {}).unwrap_err();
        assert_eq!(error.location, expected, "{part}: {error}");
        assert_eq!(error.message, format!("missing {part}"));
    }
    for part in ["raster", "background", "extra"] {
        let error = captured(&deck, &measured, |results| match part {
            "raster" => {
                results.rasters.retain(|id, _| {
                    !(id.key == "mixed" && id.step == 0 && id.fragment == "body:3")
                });
            }
            "background" => {
                results
                    .backgrounds
                    .retain(|id, _| !(id.key == "mixed" && id.step == 0));
            }
            "extra" => {
                let (id, image) = results.backgrounds.first_key_value().unwrap();
                let mut id = id.clone();
                id.key = "unexpected".into();
                results.backgrounds.insert(id, image.clone());
            }
            other => panic!("unknown mutation {other}"),
        })
        .unwrap_err();
        match part {
            "raster" => {
                assert!(
                    matches!(&error.location, MeasurementLocation::Fragment {key, step:0, slot, fragment, line:Some(16)} if key=="mixed" && slot=="body" && fragment=="body:3")
                );
                assert_eq!(error.message, "missing raster PNG");
            }
            "background" => {
                assert_eq!(
                    error.location,
                    MeasurementLocation::Page {
                        key: "mixed".into(),
                        step: 0
                    }
                );
                assert_eq!(error.message, "missing background PNG");
            }
            "extra" => {
                assert_eq!(
                    error.location,
                    MeasurementLocation::Page {
                        key: "unexpected".into(),
                        step: 0
                    }
                );
                assert_eq!(error.message, "extra background PNG");
            }
            other => panic!("unknown mutation {other}"),
        }
    }
    let error = ImageBytes::load(&capture, |src| {
        if src.as_str().ends_with("native.jpg") {
            Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "removed native image",
            ))
        } else {
            m::read_image_bytes(src)
        }
    })
    .unwrap_err();
    assert!(
        matches!(error, ImageLoadError::Image(InvalidImageBytes::Read {location:MeasurementLocation::Fragment {key,step:0,slot,fragment,line:Some(32)},..}) if key=="mixed" && slot=="image" && fragment=="image:1")
    );
}
