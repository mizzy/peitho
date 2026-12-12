use super::*;
use peitho_core::export::measured::test_support::PlannedCaptureTestExt;

#[test]
#[ignore = "requires real Chrome; checks repeated export captures separated by 300 ms"]
fn export_capture_in_viewport_keeps_tiles_painted() {
    use peitho_core::export::measured::{
        capture::{CaptureOperation, ExportBackgroundPreparation, PngImage},
        measure::{validate_measurement, ExportMeasurement, MeasuredContent},
    };

    let chrome = chrome_test_util::test_chrome_path().expect("real Chrome is required");
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let source = tempfile::tempdir().unwrap();
    // Use the pictures fixture and its local dependencies from the acceptance builder.
    for (from, to) in [
        ("scripts/keyx-acceptance/decks/pictures/deck.md", "deck.md"),
        (
            "scripts/keyx-acceptance/decks/pictures/img/grid.png",
            "img/grid.png",
        ),
        (
            "scripts/keyx-acceptance/decks/pictures/css/z-crop.css",
            "css/z-crop.css",
        ),
        (
            "crates/peitho-core/tests/fixtures/exif-jpeg/rot.jpg",
            "img/rot.jpg",
        ),
        (
            "crates/peitho-core/tests/fixtures/exif-jpeg/rot.png",
            "img/rot.png",
        ),
        (
            "examples/image-showcase/layouts/visual.html",
            "layouts/visual.html",
        ),
        ("examples/image-showcase/css/base.css", "css/base.css"),
    ] {
        let target = source.path().join(to);
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::copy(root.join(from), target).unwrap();
    }
    let artifacts =
        build_cli_artifacts(&source.path().join("deck.md"), BuildTarget::Public).unwrap();
    let mut pairs = 0;
    let mut mismatches = Vec::new();
    for session in 1..=5 {
        let workspace = tempfile::tempdir().unwrap();
        write_export_workspace(
            &test_output_root(workspace.path(), &artifacts),
            &artifacts,
            "index.html",
            |imports| core(peitho_core::render_export_measure_document(imports)),
        )
        .unwrap();
        let profile = tempfile::tempdir().unwrap();
        let url = file_url(&workspace.path().join("index.html")).unwrap();
        run_chrome_cdp_with_timeout(
            &chrome,
            KeptWorkspace::for_test(profile.path()),
            CHROME_ONE_SHOT_TIMEOUT,
            CdpExportKind::Pptx,
            |client, deadline| {
                println!("Session {session}, Chrome: {}", client.browser_version(deadline)?);
                let settled = prepare_export_measurement(
                    client, &url, &artifacts, deadline, CHROME_ONE_SHOT_TIMEOUT,
                    MeasuredExportKind::PowerPoint,
                )?;
                let json = cdp::measure_export(
                    settled, cdp::export_operation_deadline(CHROME_ONE_SHOT_TIMEOUT),
                )?;
                let measured: ExportMeasurement = serde_json::from_str(&json).into_diagnostic()?;
                let validated = validate_measurement(&artifacts.rendered, &measured)
                    .map_err(cdp::measurement_error)?;
                assert_eq!(measured.pages.len(), 4);
                let raster_pages = measured.pages.iter().filter(|page| {
                    page.slots.iter().any(|slot| slot.raster.is_some() ||
                        slot.fragments.iter().any(|fragment| matches!(
                            fragment.content, MeasuredContent::Raster { .. } | MeasuredContent::SlotRaster
                        )))
                }).count();
                assert!(raster_pages >= 2, "pictures fixture must exercise raster capture on at least two pages; got {raster_pages}");
                let plan = peitho_core::export::measured::test_support::capture_plan(validated, 2.0)
                    .map_err(cdp::measurement_error)?;
                // Finish every raster in the executor's order before any terminal background preparation.
                for operation in plan.operations() {
                    if let CaptureOperation::Raster(raster) = operation {
                        capture_export_raster(
                            client, &raster.id, cdp::export_operation_deadline(CHROME_ONE_SHOT_TIMEOUT),
                        )?;
                    }
                }
                for page in &measured.pages {
                    let identity = serde_json::json!({"key": page.key, "step": page.step});
                    let json: String = client.evaluate_json(
                        &format!("document[Symbol.for('peitho.export.measure')].prepareBackground({identity})"),
                        cdp::export_operation_deadline(CHROME_ONE_SHOT_TIMEOUT),
                    )?;
                    let background: ExportBackgroundPreparation = serde_json::from_str(&json).into_diagnostic()?;
                    let clip = background.clip;
                    let clip = cdp::ScreenshotClip::new(clip.x, clip.y, clip.width, clip.height)?;
                    let first = client.capture_in_viewport(
                        cdp::PngCaptureRequest::fast(clip),
                        cdp::export_operation_deadline(CHROME_ONE_SHOT_TIMEOUT),
                    )?;
                    let first = PngImage::decode(first.as_ref().to_vec()).into_diagnostic()?;
                    // The test owns the delay and makes no DOM changes between captures.
                    thread::sleep(Duration::from_millis(300));
                    let second = client.capture_in_viewport(
                        cdp::PngCaptureRequest::new(clip),
                        cdp::export_operation_deadline(CHROME_ONE_SHOT_TIMEOUT),
                    )?;
                    let second = PngImage::decode(second.as_ref().to_vec()).into_diagnostic()?;
                    pairs += 1;
                    if first.pixel_hash() != second.pixel_hash() {
                        mismatches.push(format!(
                            "session {session} page '{}' step {}: {:?} != {:?}",
                            page.key, page.step, first.pixel_hash(), second.pixel_hash(),
                        ));
                    }
                }
                Ok(())
            },
        )
        .unwrap();
    }
    println!("{pairs} pairs, {} pixel mismatches", mismatches.len());
    assert!(
        mismatches.is_empty(),
        "delayed export captures changed pixels:\n{}",
        mismatches.join("\n")
    );
}

fn exif_image_deck(name: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let workspace = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    for (source, target) in [
        (
            "examples/image-showcase/layouts/visual.html".to_owned(),
            "layouts/visual.html",
        ),
        (
            "examples/image-showcase/css/base.css".to_owned(),
            "css/base.css",
        ),
    ] {
        let target = dir.path().join(target);
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::copy(workspace.join(source), target).unwrap();
    }
    fs::copy(
        workspace
            .join("crates/peitho-core/tests/fixtures/exif-jpeg")
            .join(name),
        dir.path().join(name),
    )
    .unwrap();
    fs::write(
        dir.path().join("deck.md"),
        format!("# EXIF orientation\n\n![Measured image]({name})\n"),
    )
    .unwrap();
    dir
}

#[test]
fn export_resolved_image_orientation_controls_measurement_classification() {
    for (name, capture) in [
        ("rot.jpg", true),
        ("up.jpg", false),
        ("o0.jpg", false),
        ("long6.jpg", false),
        ("rot.png", true),
        ("one.png", false),
        ("up.png", false),
    ] {
        let dir = exif_image_deck(name);
        let artifacts =
            build_cli_artifacts(&dir.path().join("deck.md"), BuildTarget::Public).unwrap();
        let workspace = tempfile::tempdir().unwrap();
        let html = peitho_core::render_export_measure_document(
            &artifacts
                .rendered
                .check_stylesheet_imports(workspace.path()),
        )
        .unwrap();
        let image = html
            .split("data-peitho-frag=\"hero:0\"")
            .nth(1)
            .unwrap()
            .split('>')
            .next()
            .unwrap();
        assert_eq!(
            image.contains("data-peitho-export-raster"),
            capture,
            "{name}: {image}"
        );
        assert_eq!(
            image.contains("exifOrientation"),
            capture,
            "{name}: {image}"
        );
    }
}

pub(super) fn paragraph_columns_fixture_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/export-paragraph-columns/deck.md")
}

#[test]
fn export_paragraph_columns_fixture_builds_with_system_fonts() {
    let artifacts =
        build_cli_artifacts(&paragraph_columns_fixture_path(), BuildTarget::Public).unwrap();
    let workspace = tempfile::tempdir().unwrap();
    let html = peitho_core::render_export_measure_document(
        &artifacts
            .rendered
            .check_stylesheet_imports(workspace.path()),
    )
    .unwrap();
    assert_eq!(html.matches(" peitho-slide\"").count(), 14);
    for layout in [
        "flex-title",
        "flex-body",
        "max-wrapper",
        "narrow-column",
        "grid-items",
        "off-centre",
        "left-overflow",
        "mixed-alignments",
        "aligned-list",
        "justify",
    ] {
        assert!(
            html.contains(&format!("class=\"{layout} peitho-slide\"")),
            "{layout}"
        );
    }
}

/// (alignment, first-line anchor in slide-relative EMU), in page/slot/paragraph order.
pub(super) fn mixed_slots_fixture_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/export-mixed-slots/deck.md")
}

#[test]
fn export_mixed_slots_fixture_builds_with_system_fonts() {
    let artifacts = build_cli_artifacts(&mixed_slots_fixture_path(), BuildTarget::Public).unwrap();
    let workspace = tempfile::tempdir().unwrap();
    let html = peitho_core::render_export_measure_document(
        &artifacts
            .rendered
            .check_stylesheet_imports(workspace.path()),
    )
    .unwrap();
    for identity in [
        "body:0",
        "body:1",
        "body:2",
        "body:3",
        "body:4",
        "code:0",
        "code:1",
        "png:0",
        "svg:0",
        "columns:0",
        "columns:1",
        "geometry:0",
        "geometry:1",
        "geometry:2",
        "spaced:0",
        "clipped:0",
        "circle:0",
        "rounded:0",
        "conflicting:0",
        "dashed:0",
        "row-border:0",
    ] {
        assert!(
            html.contains(&format!("data-peitho-frag=\"{identity}\"")),
            "{identity}"
        );
    }
    assert_eq!(html.matches(" data-peitho-export-raster>").count(), 2);
}

// Background page indexes follow measurement order, including reveal copies.
// PEITHO_EXPORT_MEASURE_DECK=/absolute/deck.md \
// PEITHO_EXPORT_MEASURE_OUT=/tmp/export-plan cargo test -p peitho \
// --bin peitho tests::export_capture_tests::export_plan_dump -- --ignored --exact --nocapture
#[test]
#[ignore = "manual Chrome export capture plan dump; requires PEITHO_EXPORT_MEASURE_DECK and PEITHO_EXPORT_MEASURE_OUT"]
fn export_plan_dump() {
    use peitho_core::export::measured::{
        capture::{ExportCaptureClip, ExportPageIdentity, PngImage},
        measure::{FontResolution, FontResolvedContent, ResolvedFont},
    };

    let (Some(deck), Some(out)) = (
        std::env::var_os("PEITHO_EXPORT_MEASURE_DECK"),
        std::env::var_os("PEITHO_EXPORT_MEASURE_OUT"),
    ) else {
        eprintln!(
            "Skipping export_plan_dump: set PEITHO_EXPORT_MEASURE_DECK and PEITHO_EXPORT_MEASURE_OUT"
        );
        return;
    };
    let chrome =
        chrome_test_util::test_chrome_path().expect("Chrome is required for export_plan_dump");
    let (deck, out) = (PathBuf::from(deck), PathBuf::from(out));
    let artifacts = build_cli_artifacts(&deck, BuildTarget::Public).unwrap();
    write_export_workspace(
        &test_output_root(&out, &artifacts),
        &artifacts,
        "index.html",
        |imports| core(peitho_core::render_export_measure_document(imports)),
    )
    .unwrap();
    let font_files = read_export_fonts(&out);
    let profile = tempfile::tempdir().unwrap();
    let url = file_url(&out.join("index.html")).unwrap();
    run_chrome_cdp_with_timeout(
        &chrome,
        KeptWorkspace::for_test(profile.path()),
        CHROME_ONE_SHOT_TIMEOUT,
        CdpExportKind::Pptx,
        |client, deadline| {
            with_export_capture(
                client,
                &url,
                &artifacts,
                ExportCaptureOptions {
                    font_files,
                    kind: MeasuredExportKind::PowerPoint,
                    readiness_deadline: deadline,
                    operation_timeout: CHROME_ONE_SHOT_TIMEOUT,
                    background_mode: export_background_capture_mode_from_env(),
                },
                |json| fs::write(out.join("measurement.json"), json).into_diagnostic(),
                |_, captured| {
                    let font_json = |font: &ResolvedFont| {
                        serde_json::json!({"family": font.family().as_str(), "custom": font.is_custom()})
                    };
                    let mut fonts = BTreeMap::new();
                    let mut record_font = |font: &FontResolution| {
                        fonts.insert(
                            font.css_family.clone(),
                            serde_json::json!({
                                "latin": font_json(&font.latin),
                                "eastAsian": font.east_asian.as_ref().map(font_json),
                            }),
                        );
                    };
                    for page in captured.measurement().pages() {
                        for slot in page.slots() {
                            for fragment in slot.fragments() {
                                let paragraphs: Vec<_> = match fragment.content() {
                                    FontResolvedContent::Text(text) => text.paragraphs().collect(),
                                    FontResolvedContent::Table(table) => table
                                        .rows()
                                        .flat_map(|row| row.cells())
                                        .flat_map(|cell| cell.paragraphs())
                                        .collect(),
                                    FontResolvedContent::Hidden
                                    | FontResolvedContent::FramelessText
                                    | FontResolvedContent::Picture { .. }
                                    | FontResolvedContent::Raster { .. } => Vec::new(),
                                };
                                for paragraph in paragraphs {
                                    for run in paragraph.runs() {
                                        record_font(run.font());
                                    }
                                }
                            }
                        }
                        if let Some(number) = page.page_number() {
                            record_font(number.font());
                        }
                    }
                    fs::write(
                        out.join("fonts.json"),
                        serde_json::to_vec_pretty(&fonts).into_diagnostic()?,
                    )
                    .into_diagnostic()?;
                    let mut diagnostics =
                        fs::File::create(out.join("diagnostics.txt")).into_diagnostic()?;
                    for diagnostic in captured.diagnostics() {
                        let line =
                            peitho::labels::render_pptx_diagnostic(diagnostic, LabelStyle::PLAIN);
                        writeln!(
                            diagnostics,
                            "{}",
                            line.replace('\r', "\\r").replace('\n', "\\n")
                        )
                        .into_diagnostic()?;
                    }

                    let mut images = Vec::new();
                    let mut write_png = |file: String,
                                         identity: serde_json::Value,
                                         clip: ExportCaptureClip,
                                         png: &PngImage|
                     -> miette::Result<()> {
                        fs::write(out.join(&file), png.bytes()).into_diagnostic()?;
                        images.push(serde_json::json!({
                            "file": file,
                            "identity": identity,
                            "clip": clip,
                            "pixelHash": format!("{:?}", png.pixel_hash()),
                            "width": png.width(),
                            "height": png.height(),
                        }));
                        Ok(())
                    };
                    for (index, (identity, raster)) in captured.images().rasters().iter().enumerate() {
                        write_png(
                            format!("raster-{index}.png"),
                            serde_json::to_value(identity).into_diagnostic()?,
                            raster.clip(),
                            raster.png(),
                        )?;
                    }
                    for (page_index, page) in captured.measurement().pages().enumerate() {
                        let identity = ExportPageIdentity {
                            key: page.slide().key().as_str().into(),
                            step: page.step(),
                        };
                        let background = &captured.images().backgrounds()[&identity];
                        write_png(
                            format!("background-{page_index}.png"),
                            serde_json::to_value(&identity).into_diagnostic()?,
                            background.clip,
                            &background.png,
                        )?;
                    }
                    fs::write(
                        out.join("images.json"),
                        serde_json::to_vec_pretty(&images).into_diagnostic()?,
                    )
                    .into_diagnostic()?;
                    println!("Wrote export capture plan artifacts to {}", out.display());
                    Ok(())
                },
            )
        },
    )
    .unwrap();
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Deserialize)]
pub(super) struct ExportTestClip {
    pub(super) x: f64,
    pub(super) y: f64,
    pub(super) width: f64,
    pub(super) height: f64,
}

pub(super) struct ExportTestPixels {
    pub(super) width: u32,
    pub(super) height: u32,
    rgba: Vec<[u8; 4]>,
}

impl ExportTestPixels {
    pub(super) fn decode(bytes: &[u8]) -> miette::Result<Self> {
        let mut decoder = png::Decoder::new(io::Cursor::new(bytes));
        decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
        let mut reader = decoder.read_info().into_diagnostic()?;
        let mut pixels = vec![
            0;
            reader
                .output_buffer_size()
                .ok_or_else(|| miette::miette!("PNG is too large"))?
        ];
        let info = reader.next_frame(&mut pixels).into_diagnostic()?;
        let rgba = pixels[..info.buffer_size()]
            .chunks_exact(info.color_type.samples())
            .map(|pixel| match info.color_type {
                png::ColorType::Rgba => [pixel[0], pixel[1], pixel[2], pixel[3]],
                png::ColorType::Rgb => [pixel[0], pixel[1], pixel[2], 255],
                png::ColorType::GrayscaleAlpha => [pixel[0], pixel[0], pixel[0], pixel[1]],
                png::ColorType::Grayscale => [pixel[0], pixel[0], pixel[0], 255],
                png::ColorType::Indexed => unreachable!("EXPAND removes indexed colour"),
            })
            .collect();
        Ok(Self {
            width: info.width,
            height: info.height,
            rgba,
        })
    }

    pub(super) fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        assert!(
            x < self.width && y < self.height,
            "pixel {x},{y} outside {}x{}",
            self.width,
            self.height
        );
        self.rgba[(y * self.width + x) as usize]
    }

    fn at_css(&self, x: f64, y: f64, clip: ExportTestClip) -> [u8; 4] {
        self.pixel(
            ((x - clip.x) * 2.0).floor() as u32,
            ((y - clip.y) * 2.0).floor() as u32,
        )
    }
}

fn export_capture_fixture_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/export-capture/deck.md")
}

#[test]
fn export_capture_pixel_fixture_builds_with_system_fonts() {
    let artifacts =
        build_cli_artifacts(&export_capture_fixture_path(), BuildTarget::Public).unwrap();
    let workspace = tempfile::tempdir().unwrap();
    let html = peitho_core::render_export_measure_document(
        &artifacts
            .rendered
            .check_stylesheet_imports(workspace.path()),
    )
    .unwrap();
    assert!(html.contains("data-slide-key=\"pixels\""));
    assert!(html.contains("data-peitho-export-raster"));
    assert!(html.contains("peitho-frag title:0"));
    assert!(html.contains("data-peitho-frag=\"body:1\""));
    let css = fs::read_to_string(
        export_capture_fixture_path()
            .parent()
            .unwrap()
            .join("css/base.css"),
    )
    .unwrap();
    assert!(!css.contains("@font-face"));
}

// CI's e2e job runs all ignored Chrome tests. No server or network is required.
pub(super) fn run_pixels() {
    let Some(chrome) = chrome_test_util::test_chrome_path() else {
        eprintln!("Skipping export_capture_pixels: Chrome is unavailable");
        return;
    };
    let artifacts =
        build_cli_artifacts(&export_capture_fixture_path(), BuildTarget::Public).unwrap();
    let workspace = tempfile::tempdir().unwrap();
    write_export_workspace(
        &test_output_root(workspace.path(), &artifacts),
        &artifacts,
        "index.html",
        |imports| core(peitho_core::render_export_measure_document(imports)),
    )
    .unwrap();
    let profile = tempfile::tempdir().unwrap();
    let url = file_url(&workspace.path().join("index.html")).unwrap();
    run_chrome_cdp_with_timeout(
        &chrome,
        KeptWorkspace::for_test(profile.path()),
        CHROME_ONE_SHOT_TIMEOUT,
        CdpExportKind::Pptx,
        |client, deadline| capture_pixels(client, deadline, &artifacts, &url),
    )
    .unwrap();
}

fn capture_pixels(
    client: &mut cdp::CdpClient,
    deadline: Instant,
    artifacts: &BuildArtifacts,
    url: &str,
) -> miette::Result<()> {
    let ratio = artifacts.rendered.settings().aspect_ratio();
    client.set_device_metrics(
        cdp::DeviceMetrics::new(ratio.width(), ratio.height(), 2.0)?,
        deadline,
    )?;
    client.page_enable(deadline)?;
    let mut tracking = client.enable_network_tracking(deadline)?;
    tracking.page_navigate(url, deadline)?;
    cdp::wait_for_export_measure_ready(&mut tracking, deadline)?;
    tracking.ensure_status_succeeded(
        "document.documentElement.getAttribute('data-peitho-export-error')",
        "export measurement initialization",
        deadline,
    )?;
    let json: String = cdp::measure_export(
        tracking.wait_for_idle(cdp::export_operation_deadline(CHROME_ONE_SHOT_TIMEOUT))?,
        cdp::export_operation_deadline(CHROME_ONE_SHOT_TIMEOUT),
    )?;
    let measurement: peitho_core::export::measured::measure::ExportMeasurement =
        serde_json::from_str(&json).into_diagnostic()?;
    peitho_core::export::measured::measure::validate_measurement(&artifacts.rendered, &measurement)
        .map_err(|error| miette::miette!("{error}"))?;
    assert_eq!(measurement.pages.len(), 1);
    let page = &measurement.pages[0];
    assert!(client.evaluate_json::<bool>(
        "(() => { const slot = document.querySelector('.slot-image'); return getComputedStyle(slot).display === 'contents' && slot.getClientRects().length === 0; })()",
        deadline,
    )?);
    let image_slot = page.slots.iter().find(|slot| slot.name == "image").unwrap();
    let image_rect = image_slot.fragments[0].rect.unwrap();
    assert!(image_rect.w > 0.0 && image_rect.h > 0.0);
    let wrapper_content: peitho_core::export::measured::measure::Rect = client.evaluate_json(
        r#"(() => {
            const wrapper = document.querySelector('.slot-image').parentElement;
            const r = wrapper.getBoundingClientRect();
            const origin = document.querySelector('section.peitho-slide').getBoundingClientRect();
            const s = getComputedStyle(wrapper);
            const inset = side => parseFloat(s[`border${side}Width`]) + parseFloat(s[`padding${side}`]);
            return {x:r.left-origin.left+inset('Left'), y:r.top-origin.top+inset('Top'),
                w:r.width-inset('Left')-inset('Right'), h:r.height-inset('Top')-inset('Bottom')};
        })()"#,
        deadline,
    )?;
    assert_eq!(image_slot.frame, Some(wrapper_content));
    #[derive(serde::Deserialize)]
    struct Geometry {
        clip: ExportTestClip,
        underline: ExportTestClip,
        link: ExportTestClip,
        generated: ExportTestClip,
        first_letter: ExportTestClip,
        lists: Vec<ListGeometry>,
    }
    #[derive(serde::Deserialize)]
    struct ListGeometry {
        text: String,
        rect: ExportTestClip,
    }
    let geometry: Geometry = client.evaluate_json(
        r#"(() => {
            const rect = node => { const r = node.getBoundingClientRect();
                return {x:r.left+scrollX,y:r.top+scrollY,width:r.width,height:r.height}; };
            const textRect = node => {
                const range = document.createRange();
                range.selectNodeContents(node);
                return rect(range);
            };
            const anchor = document.querySelector('a');
            const link = textRect(anchor.firstChild);
            const whole = rect(anchor);
            const generated = {x:link.x+link.width,y:link.y,
                width:whole.x+whole.width-link.x-link.width,height:link.height};
            const lists = Array.from(document.querySelectorAll('li'), item => {
                const walker = document.createTreeWalker(item, NodeFilter.SHOW_TEXT);
                let node;
                while ((node = walker.nextNode())) {
                    if (node.textContent.trim() && node.parentElement.closest('li') === item) break;
                }
                if (!node) throw new Error('List pixel fixture has no item text');
                return {text:node.textContent.trim(),rect:textRect(node)};
            });
            return {clip:rect(document.querySelector('section.peitho-slide')),
                underline:rect(document.querySelector('strong')),link,generated,lists,
                first_letter:rect(document.querySelector('p:nth-of-type(4)'))};
        })()"#,
        deadline,
    )?;
    assert_eq!(geometry.lists.len(), 12);
    let identity = serde_json::json!({"key":page.key,"step":page.step});
    let rasters: Vec<_> = page
        .slots
        .iter()
        .flat_map(|slot| &slot.fragments)
        .filter(|fragment| {
            matches!(
                fragment.content,
                peitho_core::export::measured::measure::MeasuredContent::Raster { .. }
            )
        })
        .collect();
    assert_eq!(rasters.len(), 1);
    let raster_identity =
        serde_json::json!({"key":page.key,"step":page.step,"fragment":rasters[0].id});
    let raster_json: String = client.evaluate_json(
        &format!("document[Symbol.for('peitho.export.measure')].isolateRaster({raster_identity})"),
        deadline,
    )?;
    let raster: GeometryClip = serde_json::from_str(&raster_json).into_diagnostic()?;
    client.set_transparent_capture_background(true, deadline)?;
    let png = client.capture_in_viewport(
        cdp::PngCaptureRequest::new(cdp::ScreenshotClip::new(
            raster.clip.x,
            raster.clip.y,
            raster.clip.width,
            raster.clip.height,
        )?),
        deadline,
    )?;
    let pixels = ExportTestPixels::decode(png.as_ref())?;
    println!(
        "Raster PNG: {}x{}; clip: {:?}; clip × 2: {}x{}",
        pixels.width,
        pixels.height,
        raster.clip,
        raster.clip.width * 2.0,
        raster.clip.height * 2.0
    );
    for (actual, css) in [
        (pixels.width, raster.clip.width),
        (pixels.height, raster.clip.height),
    ] {
        assert_eq!(
            f64::from(actual),
            css * 2.0,
            "PNG size {actual}, CSS size {css} at scale 2"
        );
    }
    for (x, y) in [
        (0, 0),
        (pixels.width - 1, 0),
        (0, pixels.height - 1),
        (pixels.width - 1, pixels.height - 1),
    ] {
        assert_eq!(
            pixels.pixel(x, y)[3],
            0,
            "raster corner {x},{y} must be transparent"
        );
    }
    assert_eq!(
        pixels.pixel(pixels.width / 2, pixels.height / 2),
        [255, 255, 255, 255],
        "SVG inversion belongs to its raster"
    );
    client.evaluate_json::<serde_json::Value>(
        "document[Symbol.for('peitho.export.measure')].restoreRaster()",
        deadline,
    )?;
    client.set_transparent_capture_background(false, deadline)?;
    let request = cdp::PngCaptureRequest::new(cdp::ScreenshotClip::new(
        geometry.clip.x,
        geometry.clip.y,
        geometry.clip.width,
        geometry.clip.height,
    )?);
    let before = ExportTestPixels::decode(client.capture_in_viewport(request, deadline)?.as_ref())?;
    let background_json: String = client.evaluate_json(
        &format!("document[Symbol.for('peitho.export.measure')].prepareBackground({identity})"),
        deadline,
    )?;
    let background: GeometryClip = serde_json::from_str(&background_json).into_diagnostic()?;
    assert_eq!(background.clip, geometry.clip);
    let after = ExportTestPixels::decode(client.capture_in_viewport(request, deadline)?.as_ref())?;
    assert_eq!((before.width, before.height), (after.width, after.height));
    let fragment = |slot: &str, index: usize| {
        page.slots
            .iter()
            .find(|entry| entry.name == slot)
            .unwrap()
            .fragments[index]
            .rect
            .unwrap()
    };
    let bg = [20, 30, 40, 255];
    for (label, rect) in [
        ("title", fragment("title", 0)),
        ("paragraph", fragment("body", 0)),
    ] {
        let mut ink_before = 0;
        let mut checked = 0;
        for y in
            ((rect.y + 1.0) * 2.0).ceil() as u32..((rect.y + rect.h - 1.0) * 2.0).floor() as u32
        {
            for x in
                ((rect.x + 1.0) * 2.0).ceil() as u32..((rect.x + rect.w - 1.0) * 2.0).floor() as u32
            {
                let (doc_x, doc_y) = (
                    geometry.clip.x + f64::from(x) / 2.0,
                    geometry.clip.y + f64::from(y) / 2.0,
                );
                // The known 3px gradient strip is retained; exclude its boundary pixels too.
                let underline = geometry.underline;
                if doc_x >= underline.x - 1.0
                    && doc_x <= underline.x + underline.width + 1.0
                    && doc_y >= underline.y + underline.height - 4.0
                    && doc_y <= underline.y + underline.height + 1.0
                {
                    continue;
                }
                checked += 1;
                ink_before += usize::from(before.pixel(x, y) != bg);
                assert_eq!(
                    after.pixel(x, y),
                    bg,
                    "{label} ink survived at device pixel {x},{y}"
                );
            }
        }
        assert!(
            checked > 0 && ink_before > 0,
            "{label} assertion must cover text ink before hiding"
        );
    }
    let bar = (geometry.clip.x + 120.0, geometry.clip.y + 127.0);
    for image in [&before, &after] {
        assert_eq!(
            image.at_css(bar.0, bar.1, geometry.clip),
            [220, 50, 70, 255],
            "generated bar"
        );
    }
    let underline = geometry.underline;
    let point = (
        underline.x + underline.width / 2.0,
        underline.y + underline.height - 1.5,
    );
    assert_eq!(
        before.at_css(point.0, point.1, geometry.clip),
        [90, 180, 220, 255]
    );
    assert_eq!(
        after.at_css(point.0, point.1, geometry.clip),
        before.at_css(point.0, point.1, geometry.clip),
        "currentColor gradient"
    );
    // The glyph mask survives transparent foreground fill, unlike ordinary ink.
    let gradient = fragment("body", 1);
    let mut gradient_ink = 0;
    for y in ((gradient.y + 1.0) * 2.0).ceil() as u32
        ..((gradient.y + gradient.h - 1.0) * 2.0).floor() as u32
    {
        for x in ((gradient.x + 1.0) * 2.0).ceil() as u32
            ..((gradient.x + gradient.w - 1.0) * 2.0).floor() as u32
        {
            gradient_ink += usize::from(before.pixel(x, y) != bg);
            assert_eq!(
                after.pixel(x, y),
                before.pixel(x, y),
                "clip-text glyph changed at {x},{y}"
            );
        }
    }
    assert!(gradient_ink > 0);
    assert!(background_json.contains("clip-text"));
    assert_region(
        &before,
        &after,
        geometry.link,
        geometry.clip,
        false,
        "link text",
    );
    assert_region(
        &before,
        &after,
        geometry.generated,
        geometry.clip,
        true,
        "link generated glyphs",
    );
    assert_region_contains_colour(
        &before,
        geometry.first_letter,
        geometry.clip,
        [204, 0, 0, 255],
        "non-list first-letter color",
    );
    assert_region_contains_colour(
        &before,
        geometry.first_letter,
        geometry.clip,
        [255, 0, 0, 255],
        "non-list first-letter shadow",
    );
    assert_region(
        &before,
        &after,
        geometry.first_letter,
        geometry.clip,
        false,
        "non-list first-letter text and shadow",
    );
    for item in &geometry.lists {
        let (slot, paragraph) = page
            .slots
            .iter()
            .flat_map(|slot| slot.fragments.iter().map(move |fragment| (slot, fragment)))
            .filter_map(|(slot, fragment)| match &fragment.content {
                peitho_core::export::measured::measure::MeasuredContent::Text {
                    paragraphs,
                    ..
                } => Some((slot, paragraphs)),
                _ => None,
            })
            .flat_map(|(slot, paragraphs)| {
                paragraphs.iter().map(move |paragraph| (slot, paragraph))
            })
            .find(|(_, paragraph)| {
                paragraph
                    .runs
                    .iter()
                    .map(|run| run.text.as_str())
                    .collect::<String>()
                    .trim()
                    == item.text
            })
            .unwrap_or_else(|| panic!("no measured list paragraph for {}", item.text));
        let marker = paragraph.list.as_ref().expect("list paragraph marker");
        let expected = match item.text.as_str() {
            "Disc marker" | "Coloured marker" | "Text fill marker" => "disc",
            "Nested circle marker" => "circle",
            "Nested square marker" => "square",
            "Lower alpha marker" => "lower-alpha",
            "Authored marker"
            | "Image marker"
            | "Hiragana marker"
            | "String marker"
            | "First letter colour"
            | "First line colour" => "none",
            text => panic!("unknown list pixel fixture item {text}"),
        };
        let wire = serde_json::to_value(&marker.marker).into_diagnostic()?;
        assert_eq!(wire["style"], expected, "{}", item.text);
        if item.text == "Coloured marker" {
            assert_eq!(
                wire["color"],
                serde_json::json!({"r":70,"g":220,"b":130,"a":1.0})
            );
        }
        if item.text == "Text fill marker" {
            assert_eq!(
                wire["color"],
                serde_json::json!({"r":204,"g":0,"b":0,"a":1.0}),
                "the wire colour must be marker text fill, not computed color"
            );
        }
        assert_eq!(marker.start, (expected == "lower-alpha").then_some(1));
        // The wire paragraph start is relative to the text body box (the owning
        // slot frame); the hanging indent bounds the marker region.
        // Its vertical extent comes from the item's text Range, never a guessed
        // glyph position or baseline tied to one platform's font metrics.
        let start =
            geometry.clip.x + slot.frame.expect("list text body box").x + paragraph.margin_left_px;
        let marker_region = ExportTestClip {
            x: start - marker.hanging_px,
            y: item.rect.y,
            width: marker.hanging_px - 0.5,
            height: item.rect.height,
        };
        if item.text == "Text fill marker" {
            assert_region_contains_colour(
                &before,
                marker_region,
                geometry.clip,
                [204, 0, 0, 255],
                "text-fill marker",
            );
        }
        if matches!(
            item.text.as_str(),
            "First letter colour" | "First line colour"
        ) {
            assert_region_contains_colour(
                &before,
                item.rect,
                geometry.clip,
                [204, 0, 0, 255],
                &item.text,
            );
        }
        assert_region(
            &before,
            &after,
            marker_region,
            geometry.clip,
            expected == "none",
            &item.text,
        );
        assert_region(
            &before,
            &after,
            item.rect,
            geometry.clip,
            false,
            &format!("{} text", item.text),
        );
    }
    assert!(background_json.contains("list-image"));
    Ok(())
}

fn assert_region_contains_colour(
    image: &ExportTestPixels,
    region: ExportTestClip,
    clip: ExportTestClip,
    colour: [u8; 4],
    label: &str,
) {
    assert!(
        (((region.y - clip.y) * 2.0).ceil() as u32
            ..((region.y + region.height - clip.y) * 2.0).floor() as u32)
            .any(|y| {
                (((region.x - clip.x) * 2.0).ceil() as u32
                    ..((region.x + region.width - clip.x) * 2.0).floor() as u32)
                    .any(|x| image.pixel(x, y) == colour)
            }),
        "{label} must paint {colour:?} before hiding: {region:?}"
    );
}

fn assert_region(
    before: &ExportTestPixels,
    after: &ExportTestPixels,
    region: ExportTestClip,
    clip: ExportTestClip,
    retained: bool,
    label: &str,
) {
    let bg = [20, 30, 40, 255];
    let mut ink = 0;
    for y in ((region.y - clip.y) * 2.0).ceil() as u32
        ..((region.y + region.height - clip.y) * 2.0).floor() as u32
    {
        for x in ((region.x - clip.x) * 2.0).ceil() as u32
            ..((region.x + region.width - clip.x) * 2.0).floor() as u32
        {
            let original = before.pixel(x, y);
            ink += usize::from(original != bg);
            assert_eq!(
                after.pixel(x, y),
                if retained { original } else { bg },
                "{label} at {x},{y}"
            );
        }
    }
    assert!(
        ink > 0,
        "{label} region must contain ink before hiding: {region:?}"
    );
}

fn webfont_family_fixture() -> tempfile::TempDir {
    let source = tempfile::tempdir().unwrap();
    fs::create_dir(source.path().join("fonts")).unwrap();
    let bytes = peitho_core::export::measured::test_support::tiny_true_type_font();
    assert!(bytes.len() < 2048, "the A-and-space fixture stays small");
    fs::write(source.path().join("fonts/fixture.bin"), bytes).unwrap();
    fs::write(source.path().join("layout.html"),r#"<section class="slide"><h1><slot name="title" accepts="inline" arity="1"></slot></h1><div><slot name="body" accepts="blocks" arity="1..*"></slot></div></section>"#).unwrap();
    fs::write(source.path().join("theme.css"),r#"@font-face { font-family:'Peitho Export Fixture';src:url('fonts/fixture.bin') format('truetype');font-weight:400 700; } .peitho-slide {width:1280px;height:720px;box-sizing:border-box;padding:80px;background:white;color:black;font:400 32px/1.5 'Peitho Export Fixture';} h1 {font-weight:400;}"#).unwrap();
    fs::write(
        source.path().join("deck.md"),
        "---\nlayouts: layout.html\ncss: theme.css\n---\n<!-- {\"key\":\"font-first\"} -->\n# A\n\nA **A**\n\n---\n<!-- {\"key\":\"font-second\"} -->\n# A\n\nA **A**\n",
    )
    .unwrap();
    source
}

#[test]
fn webfont_family_fixture_builds_with_distinct_slide_keys() {
    let source = webfont_family_fixture();
    let artifacts = build_artifacts(&source.path().join("deck.md")).unwrap();
    assert_eq!(
        artifacts
            .rendered
            .slides()
            .iter()
            .map(|slide| slide.key().as_str())
            .collect::<Vec<_>>(),
        ["font-first", "font-second"]
    );
}

#[test]
#[ignore = "requires real Chrome; verifies font-file family correction in both editable exports"]
fn webfont_family_real_chrome_both_emitters() {
    use peitho_core::export::measured::{
        capture::DiagnosticKind, test_support::PlannedCaptureTestExt, ImageBytes,
    };
    let chrome = chrome_test_util::test_chrome_path().expect("real Chrome is required");
    let source = webfont_family_fixture();
    let artifacts = build_artifacts(&source.path().join("deck.md")).unwrap();
    let workspace = tempfile::tempdir().unwrap();
    write_export_workspace(
        &test_output_root(workspace.path(), &artifacts),
        &artifacts,
        "export-measure.html",
        |imports| core(peitho_core::render_export_measure_document(imports)),
    )
    .unwrap();
    let font_files = read_export_fonts(workspace.path());
    let url = file_url(&workspace.path().join("export-measure.html")).unwrap();
    let profile = tempfile::tempdir().unwrap();
    run_chrome_cdp_with_timeout(
        &chrome,
        KeptWorkspace::for_test(profile.path()),
        CHROME_ONE_SHOT_TIMEOUT,
        MeasuredExportKind::PowerPoint.into(),
        |client, deadline| {
            with_export_capture(
                client,
                &url,
                &artifacts,
                ExportCaptureOptions {
                    font_files,
                    kind: MeasuredExportKind::PowerPoint,
                    readiness_deadline: deadline,
                    operation_timeout: CHROME_ONE_SHOT_TIMEOUT,
                    background_mode: cdp::BackgroundCaptureMode::ProbeThenCapture,
                },
                |_| Ok(()),
                |_, captured| {
                    let is_fixture_family = |family: &str| {
                        family.trim_matches(['\'', '"']) == "Peitho Export Fixture"
                    };
                    let mut variants = std::collections::BTreeSet::new();
                    for (probe, report) in captured.probe_reports() {
                        if !is_fixture_family(&probe.id.css_family) {
                            continue;
                        }
                        let font = report
                            .fonts
                            .iter()
                            .find(|usage| usage.font.family == "Peitho Export Fixture Thin"
                                && usage.glyph_count > 0)
                            .expect("the fixture family must draw this probe");
                        assert!(font.font.custom, "Chrome must accept the synthesized font");
                        assert!(
                            report.fonts.iter().filter(|usage| usage.font.family != font.font.family)
                                .all(|usage| usage.glyph_count < font.glyph_count),
                            "the fixture must win every fixture-family probe without a glyph-count tie: {probe:?} {report:?}"
                        );
                        variants.insert(probe.id.variant.bold);
                    }
                    assert_eq!(variants, std::collections::BTreeSet::from([false, true]));
                    assert!(!captured.diagnostics().iter().any(|diagnostic| matches!(
                        &diagnostic.kind,
                        DiagnosticKind::FontFallback { css_family, .. }
                            | DiagnosticKind::FontVariant { css_family, .. }
                            if is_fixture_family(css_family)
                    )), "every fixture-family probe must select the fixture");
                    let images = ImageBytes::load(captured, |src| {
                        read_export_asset(workspace.path(), &artifacts.image_assets, src)
                    })
                    .unwrap();
                    let pptx = peitho_core::pptx::build(&images).unwrap();
                    let keyx = peitho_core::keyx::build(&images).unwrap();
                    assert!(!pptx.diagnostics.iter().any(|d| matches!(
                        &d.kind,
                        DiagnosticKind::UnconfirmedWebfontFamily { family, .. }
                            if matches!(family.as_str(), "Peitho Export Fixture" | "Peitho Export Fixture Thin")
                    )));
                    let plain = LabelStyle::PLAIN;
                    let pptx_lines = pptx
                        .diagnostics
                        .iter()
                        .map(|d| peitho::labels::render_pptx_diagnostic(d, plain))
                        .collect::<Vec<_>>();
                    let keyx_lines = keyx
                        .diagnostics
                        .iter()
                        .map(|d| peitho::labels::render_keyx_diagnostic(d, plain))
                        .collect::<Vec<_>>();
                    for lines in [&pptx_lines, &keyx_lines] {
                        assert_eq!(
                            lines
                                .iter()
                                .filter(|line| line
                                    .contains("font \"Peitho Export Fixture\" is not embedded"))
                                .count(),
                            1
                        );
                        assert!(!lines.iter().any(|line| line.contains("Peitho Export Fixture")
                            && line.contains("keeps Chrome's")));
                    }
                    for bytes in [&pptx.bytes, &keyx.bytes] {
                        let mut zip = zip::ZipArchive::new(io::Cursor::new(bytes)).unwrap();
                        let mut text = String::new();
                        for i in 0..zip.len() {
                            let mut part = zip.by_index(i).unwrap();
                            if part.name().ends_with(".xml") || part.name().ends_with(".json") {
                                part.read_to_string(&mut text).unwrap();
                            }
                        }
                        assert!(text.contains("Peitho Export Fixture"));
                        assert!(!text.contains("Peitho Export Fixture Thin"));
                        assert!(
                            text.contains("b=\"1\"")
                                || text.contains("\"bold\":true")
                                || text.contains("\"bold\": true")
                        );
                    }
                    Ok(())
                },
            )
            .map(|_| ())
        },
    )
    .unwrap();
}

#[derive(serde::Deserialize)]
struct GeometryClip {
    clip: ExportTestClip,
}

pub(super) fn run_capture_plan() {
    use peitho_core::export::measured::{
        capture::DiagnosticKind,
        measure::{validate_measurement, ExportMeasurement, FontResolvedContent},
    };
    let Some(chrome) = chrome_test_util::test_chrome_path() else {
        eprintln!("Skipping export_capture_plan_executor: Chrome is unavailable");
        return;
    };
    let artifacts =
        build_cli_artifacts(&export_capture_fixture_path(), BuildTarget::Public).unwrap();
    let workspace = tempfile::tempdir().unwrap();
    write_export_workspace(
        &test_output_root(workspace.path(), &artifacts),
        &artifacts,
        "index.html",
        |imports| core(peitho_core::render_export_measure_document(imports)),
    )
    .unwrap();
    let font = base64::engine::general_purpose::STANDARD.encode(include_bytes!(
        "../../../../examples/custom-fonts/fonts/playfair-display-latin.woff2"
    ));
    let url = file_url(&workspace.path().join("index.html")).unwrap();
    let profile = tempfile::tempdir().unwrap();
    run_chrome_cdp_with_timeout(&chrome, KeptWorkspace::for_test(profile.path()), CHROME_ONE_SHOT_TIMEOUT, CdpExportKind::Pptx, |client, deadline| {
        let ratio = artifacts.rendered.settings().aspect_ratio();
        let device_scale = 2.0;
        client.set_device_metrics(cdp::DeviceMetrics::new(ratio.width(), ratio.height(), device_scale)?, deadline)?;
        client.page_enable(deadline)?;
        let mut tracking = client.enable_network_tracking(deadline)?;
        tracking.page_navigate(&url, deadline)?;
        cdp::wait_for_export_measure_ready(&mut tracking, deadline)?;
        // The pixel fixture remains independent of font downloads. This test
        // adds the same local web font as Task 9, before measuring the deck.
        let css = serde_json::to_string(&format!("@font-face {{ font-family: 'Playfair Display'; src: url(data:font/woff2;base64,{font}) format('woff2'); }} .capture-pixels {{ font-family: 'Missing Capture Family', 'Playfair Display', sans-serif !important; font-size:24px; line-height:33.5px; text-align:center; }} .capture-pixels::after {{ content:attr(data-peitho-page-number); position:absolute; left:1100px; top:650px; width:80px; height:40px; box-sizing:border-box; padding:5px 11px 3px 7px; border:2px solid; font-size:18px; line-height:23.5px; text-align:right; }}")).unwrap();
        tracking.evaluate_json::<bool>(&format!(r#"(async () => {{ const style = document.createElement('style'); style.textContent = {css}; document.head.append(style); await document.fonts.load('24px "Playfair Display"'); await document.fonts.ready; return true; }})()"#), deadline)?;
        let json: String = cdp::measure_export(tracking.wait_for_idle(cdp::export_operation_deadline(CHROME_ONE_SHOT_TIMEOUT))?, cdp::export_operation_deadline(CHROME_ONE_SHOT_TIMEOUT))?;
        let measured: ExportMeasurement = serde_json::from_str(&json).into_diagnostic()?;
        let root = &measured.pages[0].root_style;
        assert!(root.style.font_family.contains("Playfair Display"));
        assert_eq!(root.style.size_px,24.0);
        assert_eq!(root.align,peitho_core::export::measured::measure::TextAlign::Center);
        assert_eq!(root.line_pitch_px,33.5);
        let number = measured.pages[0].page_number.as_ref().expect("root pseudo is measured");
        assert_eq!(number.align,peitho_core::export::measured::measure::TextAlign::Right);
        assert_eq!(number.line_pitch_px,23.5);
        for (actual,expected) in [(number.rect.x,1109.0),(number.rect.y,657.0),(number.rect.w,58.0),(number.rect.h,28.0)] {
            assert!((actual-expected).abs()<0.02,"page-number content geometry: {actual} vs {expected}");
        }
        let plan = peitho_core::export::measured::test_support::capture_plan(validate_measurement(&artifacts.rendered, &measured).map_err(cdp::measurement_error)?, device_scale).map_err(cdp::measurement_error)?;
        let captured = cdp::execute_export_capture(client, plan, CHROME_ONE_SHOT_TIMEOUT, cdp::BackgroundCaptureMode::ProbeThenCapture)?;
        assert_eq!(captured.images().backgrounds().len(), measured.pages.len());
        assert_eq!(captured.images().rasters().len(), 1);
        for raster in captured.images().rasters().values() {
            assert_eq!(f64::from(raster.png().width()), raster.clip().width * 2.0);
            assert_eq!(f64::from(raster.png().height()), raster.clip().height * 2.0);
            let pixels = ExportTestPixels::decode(raster.png().bytes())?;
            assert_eq!(pixels.pixel(0, 0)[3], 0, "raster corner is transparent");
        }
        let title = captured.measurement().pages().next().unwrap().slots().next().unwrap().fragments().next().unwrap();
        let FontResolvedContent::Text(text) = title.content() else { panic!("title is text") };
        let font = text.paragraphs().next().unwrap().runs().next().unwrap().font();
        assert_eq!(font.latin.family().as_str(), "Playfair Display");
        assert!(font.latin.is_custom(), "font used through fallback preserves custom");
        let japanese = font.east_asian.as_ref().expect("Japanese uses a separate probe");
        assert_ne!(japanese.family(), font.latin.family());
        assert!(!japanese.is_custom());
        assert!(captured.diagnostics().iter().any(|d| matches!(d.kind, DiagnosticKind::RasterizedFragment { .. })));
        assert!(captured.diagnostics().iter().any(|d| matches!(d.kind, DiagnosticKind::Decoration {..})));
        assert!(captured.diagnostics().iter().any(|d| matches!(&d.kind, DiagnosticKind::CustomFont {family} if family == "Playfair Display")));
        let discarded: String = client.evaluate_json("location.href", deadline)?;
        assert_eq!(discarded, "about:blank");
        Ok(())
    }).unwrap();
}

// Uses the real bootstrap, including its terminal window-error listener. A
// missing file is intentional and needs neither a server nor network access.
pub(super) fn run_unloadable_font_probe() {
    use peitho_core::export::measured::{
        capture::FontScript,
        measure::{validate_measurement, ExportMeasurement, FontResolvedContent},
    };
    let Some(chrome) = chrome_test_util::test_chrome_path() else {
        eprintln!("Skipping export_font_probe_unloadable_face_falls_back: Chrome is unavailable");
        return;
    };
    let artifacts =
        build_cli_artifacts(&export_capture_fixture_path(), BuildTarget::Public).unwrap();
    let workspace = tempfile::tempdir().unwrap();
    write_export_workspace(
        &test_output_root(workspace.path(), &artifacts),
        &artifacts,
        "index.html",
        |imports| {
            let html = core(peitho_core::render_export_measure_document(imports))?.replacen(
                "<html lang=\"en\">",
                "<html lang=\"zh-CN\">",
                1,
            );
            assert!(html.contains("<html lang=\"zh-CN\">"));
            Ok(html)
        },
    )
    .unwrap();
    let url = file_url(&workspace.path().join("index.html")).unwrap();
    let profile = tempfile::tempdir().unwrap();
    run_chrome_cdp_with_timeout(&chrome, KeptWorkspace::for_test(profile.path()), CHROME_ONE_SHOT_TIMEOUT, CdpExportKind::Pptx, |client, deadline| {
        let ratio = artifacts.rendered.settings().aspect_ratio();
        let device_scale = 2.0;
        client.set_device_metrics(cdp::DeviceMetrics::new(ratio.width(), ratio.height(), device_scale)?, deadline)?;
        for slide_language in [None, Some("ja")] {
            client.page_enable(deadline)?;
            let mut tracking = client.enable_network_tracking(deadline)?;
            tracking.page_navigate(&url, deadline)?;
            cdp::wait_for_export_measure_ready(&mut tracking, deadline)?;
            let language = serde_json::to_string(&slide_language).unwrap();
            let setup: serde_json::Value = tracking.evaluate_json(&format!(r#"(async () => {{
                const slide = document.querySelector('section.peitho-slide');
                if ({language} !== null) slide.setAttribute('lang', {language});
                const style = document.createElement('style');
                style.textContent = `@font-face {{ font-family: 'Unloadable Probe'; src: url('./intentionally-absent.woff2') format('woff2'); }}
                    .capture-pixels, .capture-pixels * {{ font-family: 'Unloadable Probe', sans-serif !important; }}
                    body > span {{ display: none !important; visibility: hidden !important; content-visibility: hidden !important; opacity: 0 !important; }}`;
                document.head.append(style);
                let loadError = null;
                try {{ await document.fonts.load('32px "Unloadable Probe", sans-serif', '漢'); }}
                catch (error) {{ loadError = error.name; }}
                await document.fonts.ready;
                await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
                window.exportProbeStyles = [];
                window.name = "[]";
                new MutationObserver(records => {{
                    for (const record of records) for (const node of record.addedNodes) {{
                        if (node.id !== 'peitho-export-font-probe') continue;
                        const computed = getComputedStyle(node);
                        window.exportProbeStyles.push({{
                            locale: computed.getPropertyValue('-webkit-locale'),
                            weight: computed.fontWeight, italic: computed.fontStyle,
                            family: computed.fontFamily, text: node.textContent,
                            display: computed.display, visibility: computed.visibility,
                            contentVisibility: computed.contentVisibility, opacity: computed.opacity
                        }});
                        window.name = JSON.stringify(window.exportProbeStyles);
                    }}
                }}).observe(document.body, {{childList:true}});
                return {{loadError, locale: getComputedStyle(slide).getPropertyValue('-webkit-locale'),
                    terminalError: document.documentElement.getAttribute('data-peitho-export-error')}};
            }})()"#), deadline)?;
            assert_eq!(setup["loadError"], "NetworkError", "{setup}");
            assert_eq!(setup["terminalError"], serde_json::Value::Null, "the unloadable font tripped the terminal window-error listener: {setup}");
            assert_ne!(setup["locale"], "auto", "{setup}");
            let json: String = cdp::measure_export(tracking.wait_for_idle(cdp::export_operation_deadline(CHROME_ONE_SHOT_TIMEOUT))?, cdp::export_operation_deadline(CHROME_ONE_SHOT_TIMEOUT))?;
            let measured: ExportMeasurement = serde_json::from_str(&json).into_diagnostic()?;
            let plan = peitho_core::export::measured::test_support::capture_plan(validate_measurement(&artifacts.rendered, &measured).map_err(cdp::measurement_error)?, device_scale).map_err(cdp::measurement_error)?;
            client.dom_enable(deadline)?;
            client.css_enable(deadline)?;
            let root = client.dom_document(deadline)?;
            let japanese = client.dom_query_selector(root, r#"[data-peitho-frag="body:6"]"#, deadline)?;
            let deck_fonts = client.platform_fonts_for_node(japanese, deadline)?;
            client.ensure_status_succeeded("document.documentElement.getAttribute('data-peitho-export-error')", "export measurement unloadable font probe", deadline)?;
            let captured = cdp::execute_export_capture(client, plan, CHROME_ONE_SHOT_TIMEOUT, cdp::BackgroundCaptureMode::ProbeThenCapture)?;
            let mut variants = Vec::new();
            for (probe, report) in captured.probe_reports() {
                    assert!(!report.fonts.is_empty());
                    assert!(report.fonts.iter().all(|usage| !usage.font.custom && usage.font.family.as_str() != "Unloadable Probe"));
                    if probe.id.script == FontScript::EastAsian {
                        assert!(report.fonts.iter().all(|usage| deck_fonts.fonts().iter().any(|font| font.family_name == usage.font.family.as_str())), "the probe must draw the same Han fallback as the original paragraph");
                    }
                    variants.push(probe.id.variant);
            }
            let snapshots: Vec<serde_json::Value> = client.evaluate_json("JSON.parse(window.name)", deadline)?;
            assert_eq!(snapshots.len(), variants.len());
            for (snapshot, variant) in snapshots.iter().zip(variants) {
                assert_eq!(snapshot["locale"], setup["locale"], "probe and slide must have the same locale: {snapshot}");
                assert_eq!(snapshot["weight"], if variant.bold { "700" } else { "400" });
                assert_eq!(snapshot["italic"], if variant.italic { "italic" } else { "normal" });
                assert!(snapshot["family"].as_str().unwrap().contains("Unloadable Probe"));
                assert_eq!(snapshot["display"], "block");
                assert_eq!(snapshot["visibility"], "visible");
                assert_eq!(snapshot["contentVisibility"], "visible");
                assert_eq!(snapshot["opacity"], "1");
            }
            let title = captured.measurement().pages().next().unwrap().slots().next().unwrap().fragments().next().unwrap();
            let FontResolvedContent::Text(text) = title.content() else { panic!("title is text") };
            let resolution = text.paragraphs().next().unwrap().runs().next().unwrap().font();
            for actual in std::iter::once(&resolution.latin).chain(resolution.east_asian.iter()) {
                assert!(!actual.is_custom(), "the failed face must resolve to a system fallback");
                assert_ne!(actual.family().as_str(), "Unloadable Probe");
            }
        }
        Ok(())
    }).unwrap();
}

pub(super) fn links_numbers_notes_fixture_path(final_mode: bool) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/export-links-numbers-notes")
        .join(if final_mode {
            "deck-final.md"
        } else {
            "deck.md"
        })
}

#[test]
fn export_links_numbers_notes_fixture_builds_with_system_fonts() {
    for final_mode in [false, true] {
        let path = links_numbers_notes_fixture_path(final_mode);
        let artifacts = build_cli_artifacts(&path, BuildTarget::Public).unwrap();
        let workspace = tempfile::tempdir().unwrap();
        let html = peitho_core::render_export_measure_document(
            &artifacts
                .rendered
                .check_stylesheet_imports(workspace.path()),
        )
        .unwrap();
        // Pulldown escapes brackets in hrefs, preserving percent signs and hashes.
        for href in [
            "https://example.com/a%5B1%5D?q=%5Bx%5D",
            "https://example.com/%zz",
            "https://example.com/#a#b",
        ] {
            assert!(
                html.contains(&format!("href=\"{href}\"")),
                "missing rendered href {href}"
            );
        }
        assert!(!html.contains("Speaker line one."));
        assert_eq!(
            artifacts.rendered.slides()[0].notes(),
            Some("Speaker line one.\n\nSpeaker line three.")
        );
        assert!(artifacts.rendered.slides()[1].page_number_hidden());
        assert_eq!(artifacts.rendered.slides()[0].reveal_steps(), 1);
        assert_eq!(artifacts.rendered.slides().len(), 3);
        assert!(!html.contains("fonts.googleapis.com"));
    }
    let steps = fs::read_to_string(links_numbers_notes_fixture_path(false)).unwrap();
    let final_source = fs::read_to_string(links_numbers_notes_fixture_path(true)).unwrap();
    assert_eq!(
        steps.replacen("public_reveal: steps", "public_reveal: final", 1),
        final_source
    );
}
