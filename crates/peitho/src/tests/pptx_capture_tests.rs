use super::*;

fn pptx_image_bytes<'a>(
    root: &Path,
    derived: &'a peitho_core::pptx::layout::DerivedLayouts,
) -> miette::Result<peitho_core::pptx::ImageBytes<'a>> {
    peitho_core::pptx::ImageBytes::load(derived, |src| fs::read(root.join(src.as_str())))
        .into_diagnostic()
}

#[allow(dead_code)]
#[path = "../../../peitho-core/tests/support/pptx_package.rs"]
mod pptx_package_support;

fn paragraph_columns_fixture_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/pptx-paragraph-columns/deck.md")
}

#[test]
fn pptx_paragraph_columns_fixture_builds_with_system_fonts() {
    let artifacts =
        build_cli_artifacts(&paragraph_columns_fixture_path(), BuildTarget::Public).unwrap();
    let html = peitho_core::render_pptx_measure_document(&artifacts.rendered).unwrap();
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
fn chrome_paragraph_anchors(
    client: &mut cdp::CdpClient,
    deadline: Instant,
) -> miette::Result<Vec<Vec<(String, i64)>>> {
    client.evaluate_json(r#"(() => Array.from(document.querySelectorAll('section.peitho-slide'), slide => {
        const origin = slide.getBoundingClientRect().left;
        return Array.from(slide.querySelectorAll('[data-peitho-slot]')).flatMap(slot => {
            const paragraphs = slot.dataset.peithoAccepts === 'inline' ? [slot] : Array.from(slot.querySelectorAll('p,li'));
            return paragraphs.map(paragraph => {
                const range = document.createRange();
                range.selectNodeContents(paragraph);
                const rects = Array.from(range.getClientRects()).filter(rect => rect.width > 0 && rect.height > 0);
                if (!rects.length) throw new Error('Fixture paragraph has no text rects');
                const firstLine = rects.filter(rect => rect.top === rects[0].top);
                const left = Math.min(...firstLine.map(rect => rect.left));
                const right = Math.max(...firstLine.map(rect => rect.right));
                const computed = getComputedStyle(paragraph).textAlign;
                const alignment = computed === 'start' ? 'left' : computed === 'end' ? 'right' : computed;
                const anchor = alignment === 'right' ? right : alignment === 'center' ? (left + right) / 2 : left;
                return [alignment, Math.round((anchor - origin) * 9525)];
            });
        });
    }))()"#, deadline)
}

const PPTX_ANCHOR_TOLERANCE_EMU: i64 = 2;

fn xml_inherited_shape<'a>(
    shape: roxmltree::Node<'_, '_>,
    layout: &'a roxmltree::Document<'a>,
) -> Option<roxmltree::Node<'a, 'a>> {
    let reference = shape.descendants().find(|n| n.has_tag_name("ph"))?;
    layout.descendants().find(|n| {
        n.has_tag_name("sp")
            && n.descendants().any(|p| {
                p.has_tag_name("ph")
                    && p.attribute("type") == reference.attribute("type")
                    && p.attribute("idx").unwrap_or("0")
                        == reference.attribute("idx").unwrap_or("0")
            })
    })
}

fn xml_shape_frame(shape: roxmltree::Node<'_, '_>, layout: &roxmltree::Document<'_>) -> [i64; 4] {
    let frame = shape
        .descendants()
        .find(|n| n.has_tag_name("xfrm"))
        .or_else(|| {
            xml_inherited_shape(shape, layout)?
                .descendants()
                .find(|n| n.has_tag_name("xfrm"))
        })
        .unwrap();
    let off = frame.children().find(|n| n.has_tag_name("off")).unwrap();
    let ext = frame.children().find(|n| n.has_tag_name("ext")).unwrap();
    [
        off.attribute("x").unwrap(),
        off.attribute("y").unwrap(),
        ext.attribute("cx").unwrap(),
        ext.attribute("cy").unwrap(),
    ]
    .map(|value| value.parse().unwrap())
}

fn xml_horizontal_anchor(
    paragraph: roxmltree::Node<'_, '_>,
    defaults: roxmltree::Node<'_, '_>,
    frame: [i64; 4],
) -> (String, i64) {
    let properties = paragraph.children().find(|n| n.has_tag_name("pPr"));
    let property = |name| {
        properties
            .and_then(|p| p.attribute(name))
            .or_else(|| defaults.attribute(name))
    };
    let left = frame[0] + property("marL").unwrap_or("0").parse::<i64>().unwrap();
    let right = frame[0] + frame[2] - property("marR").unwrap_or("0").parse::<i64>().unwrap();
    let (alignment, anchor) = match property("algn").unwrap_or("l") {
        "l" => ("left", left),
        "r" => ("right", right),
        "ctr" => ("center", (left + right) / 2),
        "just" => ("justify", left),
        other => panic!("unexpected paragraph alignment {other}"),
    };
    (alignment.into(), anchor)
}

/// Resolve placeholder inheritance and the master's other/default style for a
/// plain text box. Shared by the paragraph-column and mixed-content fixtures.
fn xml_paragraph_anchors(slide: &str, layout: &str, master: &str) -> Vec<(String, i64)> {
    let slide = roxmltree::Document::parse(slide).unwrap();
    let layout = roxmltree::Document::parse(layout).unwrap();
    let master = roxmltree::Document::parse(master).unwrap();
    let other = master
        .descendants()
        .find(|n| n.has_tag_name("otherStyle"))
        .unwrap();
    let mut anchors = Vec::new();
    for shape in slide.descendants().filter(|n| n.has_tag_name("sp")) {
        let Some(body) = shape.children().find(|n| n.has_tag_name("txBody")) else {
            continue;
        };
        let inherited = xml_inherited_shape(shape, &layout).unwrap_or(other);
        let frame = xml_shape_frame(shape, &layout);
        for paragraph in body.children().filter(|n| n.has_tag_name("p")) {
            let level = paragraph
                .children()
                .find(|n| n.has_tag_name("pPr"))
                .and_then(|n| n.attribute("lvl"))
                .unwrap_or("0")
                .parse::<usize>()
                .unwrap()
                + 1;
            let tag = format!("lvl{level}pPr");
            let defaults = inherited
                .descendants()
                .find(|n| n.has_tag_name(tag.as_str()))
                .unwrap();
            anchors.push(xml_horizontal_anchor(paragraph, defaults, frame));
        }
    }
    anchors
}

#[test]
#[ignore = "requires real Chrome; verifies paragraph anchors in intrinsic flex/grid containers"]
fn pptx_paragraph_columns_preserve_chrome_anchors() {
    // Rounding bounds: right <= 1.5 EMU, centre <= 1.25 EMU plus integer division.
    use peitho_core::pptx::{
        build,
        capture::CapturePlan,
        layout,
        measure::{
            validate_measurement, ListMarkerKind, MeasuredContent, PptxMeasurement, TextAlign,
        },
    };
    use std::io::Read;

    let chrome = chrome_test_util::test_chrome_path()
        .expect("Chrome is required for the paragraph anchor test");
    let artifacts =
        build_cli_artifacts(&paragraph_columns_fixture_path(), BuildTarget::Public).unwrap();
    let html = peitho_core::render_pptx_measure_document(&artifacts.rendered).unwrap();
    let workspace = tempfile::tempdir().unwrap();
    write_export_workspace(
        &test_output_root(workspace.path(), &artifacts),
        &artifacts,
        "index.html",
        &html,
    )
    .unwrap();
    let url = file_url(&workspace.path().join("index.html")).unwrap();
    let profile = tempfile::tempdir().unwrap();
    run_chrome_cdp_with_timeout(
        &chrome,
        profile.path(),
        CHROME_ONE_SHOT_TIMEOUT,
        CdpExportKind::Pptx,
        |client, deadline| {
            let ratio = artifacts.rendered.settings().aspect_ratio();
            client.set_device_metrics(
                cdp::DeviceMetrics::new(ratio.width(), ratio.height(), 1.0)?,
                deadline,
            )?;
            client.page_enable(deadline)?;
            client.page_navigate(&url, deadline)?;
            client.wait_for_attribute_ready(
                "data-peitho-pptx-ready",
                "PPTX paragraph columns",
                deadline,
            )?;
            let json: String = client.evaluate_json(
                "document[Symbol.for('peitho.pptx.measure')]({timeoutMs:30000})",
                deadline,
            )?;
            let measured: PptxMeasurement = serde_json::from_str(&json).into_diagnostic()?;
            let chrome_anchors = chrome_paragraph_anchors(client, deadline)?;
            assert_eq!(measured.pages.len(), 14);
            assert_eq!(chrome_anchors.len(), measured.pages.len());
            let mut wrapped = Vec::new();
            for (page, expected) in measured.pages.iter().zip(&chrome_anchors) {
                let mut facts = Vec::new();
                for slot in &page.slots {
                    let frame = slot.frame.unwrap();
                    for fragment in &slot.fragments {
                        let MeasuredContent::Text { paragraphs, .. } = &fragment.content else {
                            panic!("fixture has text only")
                        };
                        for (index, p) in paragraphs.iter().enumerate() {
                            if ["centred-list", "right-list"].contains(&page.key.as_str()) {
                                if let Some(list) = &p.list {
                                    assert!(matches!(list.marker, ListMarkerKind::None {}));
                                    assert_eq!(list.start, None);
                                }
                            }
                            if p.soft_wrapped {
                                wrapped.push((page.key.as_str(), fragment.id.as_str(), index));
                            }
                            let l = frame.x + p.margin_left_px;
                            let r = frame.x + frame.w - p.margin_right_px;
                            let (align, anchor) = match p.align {
                                TextAlign::Left => ("left", l),
                                TextAlign::Right => ("right", r),
                                TextAlign::Center => ("center", (l + r) / 2.0),
                                TextAlign::Justify => ("justify", l),
                            };
                            facts.push((align.to_string(), (anchor * 9525.0).round() as i64));
                        }
                    }
                }
                assert_eq!(facts.len(), expected.len(), "{}", page.key);
                for (fact, chrome) in facts.iter().zip(expected) {
                    assert_eq!(fact.0, chrome.0, "{}", page.key);
                    assert!(
                        (fact.1 - chrome.1).abs() <= PPTX_ANCHOR_TOLERANCE_EMU,
                        "{} measurement: {fact:?} vs Chrome {chrome:?}",
                        page.key
                    );
                }
            }
            assert_eq!(wrapped, [("narrow-column", "body:0", 0)]);
            for pair in [(0, 1), (2, 3), (4, 5)] {
                let frames = |index: usize| {
                    measured.pages[index]
                        .slots
                        .iter()
                        .map(|s| s.frame)
                        .collect::<Vec<_>>()
                };
                assert_eq!(
                    frames(pair.0),
                    frames(pair.1),
                    "content length changed slot frames for {pair:?}"
                );
            }
            let plan = CapturePlan::new(
                validate_measurement(&artifacts.rendered, &measured)
                    .map_err(cdp::measurement_error)?,
                1.0,
            )
            .map_err(cdp::measurement_error)?;
            let captured = cdp::execute_pptx_capture(client, plan, deadline)?;
            let (derived, _) =
                layout::derive(&captured).map_err(|error| miette::miette!("{error}"))?;
            let output = build(&pptx_image_bytes(workspace.path(), &derived)?)
                .map_err(|error| miette::miette!("{error}"))?;
            pptx_package_support::assert_package_structure(&output.bytes)
                .map_err(|error| miette::miette!("{error}"))?;
            let mut zip = zip::ZipArchive::new(io::Cursor::new(&output.bytes)).into_diagnostic()?;
            let mut read_part = |name: &str| {
                let mut text = String::new();
                zip.by_name(name)
                    .unwrap()
                    .read_to_string(&mut text)
                    .unwrap();
                text
            };
            let master = read_part("ppt/slideMasters/slideMaster1.xml");
            for (index, expected) in chrome_anchors.iter().enumerate() {
                let slide = read_part(&format!("ppt/slides/slide{}.xml", index + 1));
                let rels = read_part(&format!("ppt/slides/_rels/slide{}.xml.rels", index + 1));
                let rels = roxmltree::Document::parse(&rels).unwrap();
                let target = rels
                    .descendants()
                    .find(|n| {
                        n.attribute("Type")
                            .is_some_and(|t| t.ends_with("/slideLayout"))
                    })
                    .unwrap()
                    .attribute("Target")
                    .unwrap();
                let layout = read_part(&format!("ppt/{}", target.strip_prefix("../").unwrap()));
                let anchors = xml_paragraph_anchors(&slide, &layout, &master);
                assert_eq!(anchors.len(), expected.len(), "slide {}", index + 1);
                for (xml, chrome) in anchors.iter().zip(expected) {
                    assert_eq!(xml.0, chrome.0);
                    assert!(
                        (xml.1 - chrome.1).abs() <= PPTX_ANCHOR_TOLERANCE_EMU,
                        "slide {}: XML {xml:?} vs Chrome {chrome:?}",
                        index + 1
                    );
                }
                if index < 6 {
                    let doc = roxmltree::Document::parse(&slide).unwrap();
                    assert!(
                        !doc.descendants().any(|n| n.has_tag_name("sp")
                            && n.descendants().any(|n| n.has_tag_name("xfrm"))),
                        "slide {} overrides a shared placeholder frame",
                        index + 1
                    );
                }
            }
            Ok(())
        },
    )
    .unwrap();
}

fn mixed_slots_fixture_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/pptx-mixed-slots/deck.md")
}

#[test]
fn pptx_mixed_slots_fixture_builds_with_system_fonts() {
    let artifacts = build_cli_artifacts(&mixed_slots_fixture_path(), BuildTarget::Public).unwrap();
    let html = peitho_core::render_pptx_measure_document(&artifacts.rendered).unwrap();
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
    assert_eq!(html.matches(" data-peitho-pptx-raster>").count(), 2);
}

#[derive(Debug, serde::Deserialize)]
struct ChromeMixedShape {
    kind: String,
    fragment: String,
    text: String,
    frame: [i64; 4],
    anchor: Option<(String, i64, i64)>,
    columns: Vec<i64>,
    rows: Vec<i64>,
    cells: Vec<Option<(String, i64, i64)>>,
    borders: Vec<Vec<ChromeCellBorder>>,
    crop: Option<[i64; 4]>,
    corner: Option<i64>,
}
#[derive(Debug, serde::Deserialize)]
struct ChromeCellBorder {
    width: i64,
    color: String,
}

fn chrome_mixed_shapes(
    client: &mut cdp::CdpClient,
    deadline: Instant,
    measured: &peitho_core::pptx::measure::PptxMeasurement,
) -> miette::Result<Vec<ChromeMixedShape>> {
    client.evaluate_json(&r#"((measured) => {
        const slide = document.querySelector('section.peitho-slide');
        const origin = slide.getBoundingClientRect();
        const emu = px => Math.round(px * 9525);
        const frame = element => { const r = element.getBoundingClientRect();
            return [emu(r.left-origin.left),emu(r.top-origin.top),emu(r.width),emu(r.height)]; };
        // Read horizontal ink before inserting a probe, as in the shared
        // paragraph-column fixture. An out-of-flow inline probe reads the
        // line-box top, including vertical-align:middle inside a table cell.
        const anchor = element => {
            if (!element.textContent.trim()) return null;
            const range = document.createRange(); range.selectNodeContents(element);
            const rects = Array.from(range.getClientRects()).filter(r => r.width>0 && r.height>0);
            const line = rects.filter(r => r.top === rects[0].top);
            const l = Math.min(...line.map(r=>r.left)), r = Math.max(...line.map(r=>r.right));
            const computed = getComputedStyle(element).textAlign;
            const align = computed === 'start' ? 'left' : computed === 'end' ? 'right' : computed;
            const x = align === 'right' ? r : align === 'center' ? (l+r)/2 : l;
            const probe = document.createElement('span');
            probe.style.cssText = 'all:initial!important;position:absolute!important;display:inline!important;width:0!important;height:0!important;margin:0!important;padding:0!important;border:0!important;visibility:hidden!important';
            element.prepend(probe);
            const y = probe.getBoundingClientRect().top;
            probe.remove();
            return [align,emu(x-origin.left),emu(y-origin.top)];
        };
        const facts = [];
        const api = document[Symbol.for('peitho.pptx.measure')];
        const slots = Array.from(slide.querySelectorAll('[data-peitho-slot]'));
        const seen = new Set();
        for (const slot of slots) {
            const name = slot.dataset.peithoSlot;
            if (seen.has(name)) continue;
            seen.add(name);
            const inline = slot.dataset.peithoAccepts === 'inline';
            const roots = inline ? [slot] : slots.filter(s=>s.dataset.peithoSlot === name)
                .flatMap(s=>s.matches('[data-peitho-frag]') ? [s] : Array.from(s.querySelectorAll('[data-peitho-frag]')));
            let firstText = true;
            for (const root of roots) {
                const fragment = inline ? `${slot.dataset.peithoSlot}:0` : root.dataset.peithoFrag;
                const fact = {kind:'',fragment,text:root.textContent.trim(),frame:frame(root),anchor:null,columns:[],rows:[],cells:[],borders:[],crop:null,corner:null};
                const decision = measured.pages[0].slots.flatMap(s=>s.fragments).find(f=>f.id===fragment).content;
                if (decision.kind === 'raster') {
                    const captured = JSON.parse(api.isolateRaster({key:slide.dataset.slideKey,step:Number(slide.dataset.peithoStep),fragment}));
                    fact.frame = [emu(captured.clip.x-origin.left),emu(captured.clip.y-origin.top),emu(captured.clip.width),emu(captured.clip.height)];
                    api.restoreRaster();
                    fact.kind = 'pic';
                } else if (root.matches('table')) {
                    fact.kind = 'graphicFrame';
                    const cells = Array.from(root.rows).flatMap(row=>Array.from(row.cells,c=>c.getBoundingClientRect()));
                    const l = Math.min(...cells.map(c=>c.left)), t = Math.min(...cells.map(c=>c.top));
                    const r = Math.max(...cells.map(c=>c.right)), b = Math.max(...cells.map(c=>c.bottom));
                    fact.frame = [emu(l-origin.left),emu(t-origin.top),emu(r-l),emu(b-t)];
                    fact.columns = Array.from(root.rows[0].cells,c=>emu(c.getBoundingClientRect().width));
                    fact.rows = Array.from(root.rows,r=>emu(r.getBoundingClientRect().height));
                    fact.cells = Array.from(root.rows).flatMap(r=>Array.from(r.cells,c=>anchor(c)));
                    fact.borders = Array.from(root.rows).flatMap(row=>Array.from(row.cells,cell=> {
                        const style = getComputedStyle(cell);
                        return ['Left','Top','Right','Bottom'].map(side=>({width:emu(parseFloat(style[`border${side}Width`])),
                            color:style[`border${side}Color`].match(/\d+/g).slice(0,3).map(n=>Number(n).toString(16).padStart(2,'0')).join('').toUpperCase()}));
                    }));
                } else if (slot.dataset.peithoAccepts === 'image') {
                    fact.kind = 'pic';
                    const image = root.matches('img') ? root : root.querySelector('img');
                    const style = getComputedStyle(image), r = image.getBoundingClientRect();
                    const inset = ['Left','Top','Right','Bottom'].map(side=>parseFloat(style[`border${side}Width`])+parseFloat(style[`padding${side}`]));
                    const x = r.left+inset[0], y = r.top+inset[1];
                    const w = r.width-inset[0]-inset[2], h = r.height-inset[1]-inset[3];
                    fact.frame = [emu(x-origin.left),emu(y-origin.top),emu(w),emu(h)];
                    const radius = style.borderTopLeftRadius.endsWith('%')
                        ? parseFloat(style.borderTopLeftRadius)/100*r.width : parseFloat(style.borderTopLeftRadius);
                    fact.corner = Math.round(Math.min(Math.min(w,h)/2,Math.max(0,radius-inset[0]))/Math.min(w,h)*100000);
                    if (style.objectFit === 'cover') {
                        // Fixture: a 400x200 source in a 100x100 content clip at
                        // 25% 75%. Chrome supplies the actual content box/size.
                        const scale = Math.max(w/image.naturalWidth,h/image.naturalHeight);
                        const sourceW = image.naturalWidth*scale, sourceH = image.naturalHeight*scale;
                        const [px,py] = style.objectPosition.split(' ').map(v=>parseFloat(v)/100);
                        fact.crop = [Math.round((sourceW-w)*px/sourceW*100000),
                            Math.round((sourceH-h)*py/sourceH*100000),
                            Math.round((sourceW-w)*(1-px)/sourceW*100000),
                            Math.round((sourceH-h)*(1-py)/sourceH*100000)];
                    }
                } else {
                    fact.kind = firstText ? 'placeholder' : 'textbox'; firstText = false;
                    fact.anchor = anchor(root.matches('pre') ? root.querySelector('code') : root);
                }
                facts.push(fact);
            }
        }
        return facts;
    })(__MEASUREMENT__)"#.replace("__MEASUREMENT__", &serde_json::to_string(measured).into_diagnostic()?), deadline)
}

fn assert_emu_near(actual: i64, expected: i64, context: &str) {
    // Each emitted value is rounded once; adding two coordinates or resolving
    // a centre introduces at most 2 EMU of error (the paragraph-column bound).
    assert!(
        (actual - expected).abs() <= PPTX_ANCHOR_TOLERANCE_EMU,
        "{context}: XML {actual} vs Chrome {expected}"
    );
}

#[test]
#[ignore = "requires real Chrome; verifies native tables, pictures and mixed-slot anchors"]
fn pptx_mixed_slots_preserve_chrome_frames_anchors_and_source_order() {
    use peitho_core::domain::FragmentKind;
    use peitho_core::pptx::{
        build,
        capture::CapturePlan,
        layout,
        measure::{validate_measurement, PptxMeasurement},
    };
    use std::io::Read;
    let chrome =
        chrome_test_util::test_chrome_path().expect("Chrome is required for the mixed-slot test");
    let artifacts = build_cli_artifacts(&mixed_slots_fixture_path(), BuildTarget::Public).unwrap();
    let html = peitho_core::render_pptx_measure_document(&artifacts.rendered).unwrap();
    let workspace = tempfile::tempdir().unwrap();
    write_export_workspace(
        &test_output_root(workspace.path(), &artifacts),
        &artifacts,
        "index.html",
        &html,
    )
    .unwrap();
    let profile = tempfile::tempdir().unwrap();
    let url = file_url(&workspace.path().join("index.html")).unwrap();
    run_chrome_cdp_with_timeout(
        &chrome,
        profile.path(),
        CHROME_ONE_SHOT_TIMEOUT,
        CdpExportKind::Pptx,
        |client, deadline| {
            let ratio = artifacts.rendered.settings().aspect_ratio();
            client.set_device_metrics(
                cdp::DeviceMetrics::new(ratio.width(), ratio.height(), 1.0)?,
                deadline,
            )?;
            client.page_enable(deadline)?;
            client.page_navigate(&url, deadline)?;
            client.wait_for_attribute_ready(
                "data-peitho-pptx-ready",
                "PPTX mixed slots",
                deadline,
            )?;
            let json: String = client.evaluate_json(
                "document[Symbol.for('peitho.pptx.measure')]({timeoutMs:30000})",
                deadline,
            )?;
            let measured: PptxMeasurement = serde_json::from_str(&json).into_diagnostic()?;
            let fitted = measured.pages[0]
                .slots
                .iter()
                .flat_map(|slot| &slot.fragments)
                .find(|fragment| fragment.id == "geometry:2")
                .unwrap();
            assert!(
                matches!(
                    &fitted.content,
                    peitho_core::pptx::measure::MeasuredContent::Picture {
                        crop: None,
                        corner_radius,
                        ..
                    } if corner_radius.px == 9.0
                ),
                "fractional contain must remain a native rounded picture: {fitted:?}"
            );
            for id in ["spaced:0", "clipped:0", "rounded:0", "conflicting:0"] {
                let fragment = measured.pages[0].slots.iter().flat_map(|s| &s.fragments).find(|f| f.id == id).unwrap();
                assert!(matches!(fragment.content, peitho_core::pptx::measure::MeasuredContent::Raster { .. }), "{id}: {fragment:?}");
            }
            let circle = measured.pages[0].slots.iter().flat_map(|s| &s.fragments).find(|f| f.id == "circle:0").unwrap();
            assert!(matches!(&circle.content, peitho_core::pptx::measure::MeasuredContent::Picture { corner_radius, .. } if corner_radius.px == 4.5));
            let facts = chrome_mixed_shapes(client, deadline, &measured)?;
            assert_eq!(
                facts
                    .iter()
                    .map(|f| f.fragment.as_str())
                    .collect::<Vec<_>>(),
                [
                    "title:0",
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
                    "row-border:0"
                ]
            );
            assert!(!facts[4].text.is_empty(), "math fixture must have DOM text");
            for id in ["dashed:0", "row-border:0"] {
                let content = &measured.pages[0].slots.iter().flat_map(|s| &s.fragments)
                    .find(|f| f.id == id).unwrap().content;
                assert_eq!(serde_json::to_value(content).unwrap(),
                    serde_json::json!({"kind":"raster", "tableReason":"unsupportedCellBorders"}), "{id}");
            }
            let table = &facts[2];
            assert!(
                table.rows[1] > table.rows[0],
                "fixture needs a taller neighbour for the middle cell"
            );
            assert!(
                table.cells[2].as_ref().unwrap().2 > table.cells[3].as_ref().unwrap().2,
                "middle alignment was not measured"
            );
            assert!(
                table.cells.last().unwrap().is_none(),
                "fixture needs an empty cell"
            );
            assert_eq!(
                facts[10].anchor.as_ref().unwrap().2,
                facts[11].anchor.as_ref().unwrap().2,
                "column fragments must overlap vertically"
            );
            let plan = CapturePlan::new(
                validate_measurement(&artifacts.rendered, &measured)
                    .map_err(cdp::measurement_error)?,
                1.0,
            )
            .map_err(cdp::measurement_error)?;
            let captured = cdp::execute_pptx_capture(client, plan, deadline)?;
            let (derived, derivation_diagnostics) =
                layout::derive(&captured).map_err(|error| miette::miette!("{error}"))?;
            let output = build(&pptx_image_bytes(workspace.path(), &derived)?)
                .map_err(|error| miette::miette!("{error}"))?;
            for (id, cause) in [
                ("spaced:0", "its cells do not tile the table box"),
                ("rounded:0", "the table is clipped or transformed by CSS"),
                ("conflicting:0", "adjacent cells draw different borders on one edge"),
                ("dashed:0", "its borders cannot be represented as table cell borders"),
                ("row-border:0", "its borders cannot be represented as table cell borders"),
            ] {
                let table_notes: Vec<_> = captured.diagnostics.iter().chain(&derivation_diagnostics).chain(&output.diagnostics)
                    .filter(|diagnostic| matches!(&diagnostic.location, peitho_core::pptx::measure::MeasurementLocation::Fragment { fragment, .. } if fragment == id))
                    .map(|diagnostic| peitho::labels::render_pptx_diagnostic(diagnostic, LabelStyle::PLAIN)).collect();
                assert_eq!(table_notes.len(), 1, "{id}: {table_notes:?}");
                assert_eq!(table_notes[0].matches("note:").count(), 1);
                assert!(table_notes[0].ends_with(&format!("table was exported as an image because {cause}")), "{id}: {table_notes:?}");
            }
            pptx_package_support::assert_package_valid(&output.bytes)
                .map_err(|error| miette::miette!("{error}"))?;
            let mut zip = zip::ZipArchive::new(io::Cursor::new(&output.bytes)).into_diagnostic()?;
            let mut read = |name: &str| {
                let mut text = String::new();
                zip.by_name(name)
                    .unwrap()
                    .read_to_string(&mut text)
                    .unwrap();
                text
            };
            let slide = read("ppt/slides/slide1.xml");
            let layout_xml = read("ppt/slideLayouts/slideLayout1.xml");
            let master_xml = read("ppt/slideMasters/slideMaster1.xml");
            let doc = roxmltree::Document::parse(&slide).unwrap();
            let layout_doc = roxmltree::Document::parse(&layout_xml).unwrap();
            let master = roxmltree::Document::parse(&master_xml).unwrap();
            let defaults = master
                .descendants()
                .find(|n| n.has_tag_name("otherStyle"))
                .unwrap()
                .descendants()
                .find(|n| n.has_tag_name("lvl1pPr"))
                .unwrap();
            let tree = doc
                .descendants()
                .find(|n| n.has_tag_name("spTree"))
                .unwrap();
            let shapes: Vec<_> = tree
                .children()
                .filter(|n| {
                    n.has_tag_name("pic")
                        || n.has_tag_name("graphicFrame")
                        || (n.has_tag_name("sp") && n.children().any(|c| c.has_tag_name("txBody")))
                })
                .collect();
            assert_eq!(shapes.len(), facts.len());
            let horizontal = xml_paragraph_anchors(&slide, &layout_xml, &master_xml);
            let expected_horizontal: Vec<_> =
                facts.iter().filter_map(|f| f.anchor.as_ref()).collect();
            assert_eq!(horizontal.len(), expected_horizontal.len());
            for (actual, expected) in horizontal.iter().zip(expected_horizontal) {
                assert_eq!(actual.0, expected.0);
                assert_emu_near(actual.1, expected.1, "text horizontal anchor");
            }
            let source_page = captured.measurement.pages().next().unwrap();
            for (shape, fact) in shapes.iter().zip(&facts) {
                let kind = if shape.has_tag_name("sp") {
                    if shape
                        .descendants()
                        .any(|n| n.attribute("txBox") == Some("1"))
                    {
                        "textbox"
                    } else {
                        "placeholder"
                    }
                } else {
                    shape.tag_name().name()
                };
                assert_eq!(kind, fact.kind, "{} source order", fact.fragment);
                let frame = xml_shape_frame(*shape, &layout_doc);
                if let Some(anchor) = &fact.anchor {
                    let text: String = shape
                        .descendants()
                        .filter(|n| n.has_tag_name("t"))
                        .filter_map(|n| n.text())
                        .collect();
                    assert_eq!(
                        text.trim(),
                        fact.text.trim(),
                        "{} source text",
                        fact.fragment
                    );
                    assert_emu_near(frame[1], anchor.2, &format!("{} first line", fact.fragment));
                } else {
                    for (actual, expected) in frame.iter().zip(fact.frame) {
                        assert_emu_near(*actual, expected, &format!("{} frame", fact.fragment));
                    }
                }
                if fact.fragment == "body:0" {
                    let own_transform = shape.children().find(|n| n.has_tag_name("spPr")).unwrap()
                        .children().find(|n| n.has_tag_name("xfrm")).expect("mixed body placeholder needs its own transform");
                    let first = &measured.pages[0].slots.iter().find(|s| s.name == "body").unwrap().fragments[0];
                    let peitho_core::pptx::measure::MeasuredContent::Text { paragraphs, text_end_px } = &first.content else { panic!("text") };
                    let height = ((text_end_px - paragraphs[0].space_before_px) * 9525.0).round() as i64;
                    assert_eq!(own_transform.children().find(|n| n.has_tag_name("ext")).unwrap().attribute("cy").unwrap().parse::<i64>().unwrap(), height);
                    assert!(frame[1]+frame[3] <= facts[2].frame[1], "placeholder overlaps its following table");
                }
                if fact.fragment == "spaced:0" {
                    assert_eq!(kind, "pic");
                    assert!(!shape.descendants().any(|n| n.has_tag_name("ph")), "non-tiling table must be a free raster");
                }
                if fact.fragment == "circle:0" {
                    assert!(shape.descendants().any(|n| n.has_tag_name("prstGeom") && n.attribute("prst") == Some("roundRect")));
                    assert!(shape.descendants().any(|n| n.attribute("name") == Some("adj") && n.attribute("fmla") == Some("val 50000")));
                }
                if kind == "graphicFrame" {
                    let columns: Vec<_> = shape
                        .descendants()
                        .filter(|n| n.has_tag_name("gridCol"))
                        .map(|n| n.attribute("w").unwrap().parse::<i64>().unwrap())
                        .collect();
                    let rows: Vec<_> = shape
                        .descendants()
                        .filter(|n| n.has_tag_name("tr"))
                        .collect();
                    assert_eq!(columns.len(), fact.columns.len());
                    assert_eq!(rows.len(), fact.rows.len());
                    assert_eq!(columns.iter().sum::<i64>(), frame[2], "table columns must fill the graphic frame exactly");
                    assert_eq!(rows.iter().map(|row| row.attribute("h").unwrap().parse::<i64>().unwrap()).sum::<i64>(), frame[3], "table rows must fill the graphic frame exactly");
                    for (a, b) in columns.iter().zip(&fact.columns) {
                        assert_emu_near(*a, *b, "table column");
                    }
                    let mut y = frame[1];
                    let mut cell_index = 0;
                    for (row, expected_height) in rows.iter().zip(&fact.rows) {
                        let height = row.attribute("h").unwrap().parse::<i64>().unwrap();
                        assert_emu_near(height, *expected_height, "table row");
                        let mut x = frame[0];
                        for (cell, width) in row
                            .children()
                            .filter(|n| n.has_tag_name("tc"))
                            .zip(&columns)
                        {
                            let pr = cell.children().find(|n| n.has_tag_name("tcPr")).unwrap();
                            assert_eq!(pr.attribute("anchor"), Some("t"));
                            let margin = |name| pr.attribute(name).unwrap().parse::<i64>().unwrap();
                            for (tag, side) in [("lnL", 0), ("lnR", 2), ("lnT", 1), ("lnB", 3)] {
                                let own = &fact.borders[cell_index][side];
                                let columns = fact.columns.len();
                                let adjacent = match side {
                                    0 if cell_index % columns > 0 => Some((cell_index - 1, 2)),
                                    2 if cell_index % columns + 1 < columns => Some((cell_index + 1, 0)),
                                    1 if cell_index >= columns => Some((cell_index - columns, 3)),
                                    3 if cell_index + columns < fact.cells.len() => Some((cell_index + columns, 1)),
                                    _ => None,
                                };
                                // Chrome paints the one-sided header/row rule. Both
                                // facing DrawingML sides must carry that same rule.
                                let expected = if own.width > 0 { own } else {
                                    adjacent.map_or(own, |(cell, side)| &fact.borders[cell][side])
                                };
                                let line = pr.children().find(|n| n.has_tag_name(tag)).unwrap();
                                if expected.width == 0 {
                                    assert!(line.children().any(|n| n.has_tag_name("noFill")));
                                } else {
                                    assert_emu_near(line.attribute("w").unwrap().parse().unwrap(), expected.width,
                                        &format!("cell {cell_index} border side {side}"));
                                    assert_eq!(line.descendants().find(|n| n.has_tag_name("srgbClr")).unwrap().attribute("val"), Some(expected.color.as_str()));
                                }
                            }
                            if let Some(expected) = &fact.cells[cell_index] {
                                let paragraph =
                                    cell.descendants().find(|n| n.has_tag_name("p")).unwrap();
                                let anchor = xml_horizontal_anchor(
                                    paragraph,
                                    defaults,
                                    [
                                        x + margin("marL"),
                                        y + margin("marT"),
                                        width - margin("marL") - margin("marR"),
                                        height,
                                    ],
                                );
                                assert_eq!(anchor.0, expected.0);
                                assert_emu_near(anchor.1, expected.1, "cell horizontal anchor");
                                assert_emu_near(y + margin("marT"), expected.2, "cell first line");
                            } else {
                                assert!(cell
                                    .descendants()
                                    .filter(|n| n.has_tag_name("p"))
                                    .all(|p| !p.children().any(|n| n.is_element())));
                            }
                            cell_index += 1;
                            x += width;
                        }
                        y += height;
                    }
                    assert_eq!(cell_index, fact.cells.len());
                }
                if kind == "pic" {
                    let placeholder = shape
                        .descendants()
                        .any(|n| n.has_tag_name("ph") && n.attribute("type") == Some("pic"));
                    assert_eq!(
                        placeholder,
                        ["png:0", "svg:0", "geometry:0", "clipped:0", "circle:0"].contains(&fact.fragment.as_str())
                    );
                    let source = source_page
                        .slots()
                        .flat_map(|slot| slot.fragments())
                        .find(|fragment| fragment.id() == fact.fragment)
                        .unwrap()
                        .source()
                        .kind();
                    let descr = shape
                        .descendants()
                        .find(|n| n.has_tag_name("cNvPr"))
                        .unwrap()
                        .attribute("descr");
                    match source {
                        FragmentKind::Image { alt, .. } => assert_eq!(
                            descr,
                            Some(alt.as_str()),
                            "{} IR image alt text",
                            fact.fragment
                        ),
                        FragmentKind::Table
                        | FragmentKind::Math { .. }
                        | FragmentKind::EmbedCard { .. }
                        | FragmentKind::GenericEmbedCard { .. } => assert_eq!(
                            descr,
                            Some(""),
                            "{} raster has no IR alt text",
                            fact.fragment
                        ),
                        other => panic!("{} unexpected picture source: {other:?}", fact.fragment),
                    }
                }
                if let Some(corner) = fact.corner {
                    let geometry = shape
                        .descendants()
                        .find(|n| n.has_tag_name("prstGeom"))
                        .unwrap();
                    assert_eq!(
                        geometry.attribute("prst"),
                        Some(if corner == 0 { "rect" } else { "roundRect" })
                    );
                    if corner > 0 {
                        let adj = geometry
                            .descendants()
                            .find(|n| n.attribute("name") == Some("adj"))
                            .unwrap()
                            .attribute("fmla")
                            .unwrap()
                            .strip_prefix("val ")
                            .unwrap()
                            .parse()
                            .unwrap();
                        assert_emu_near(adj, corner, "picture radius adjustment");
                    }
                    let crop = shape.descendants().find(|n| n.has_tag_name("srcRect"));
                    match fact.crop {
                        Some(expected) => {
                            let crop = crop.expect("cover image requires source crop");
                            for (side, expected) in ["l", "t", "r", "b"].iter().zip(expected) {
                                assert_emu_near(
                                    crop.attribute(*side).unwrap().parse().unwrap(),
                                    expected,
                                    "picture source crop",
                                );
                            }
                            assert_eq!(expected, [12500, 0, 37500, 0], "known fixture source crop");
                        }
                        None => assert!(crop.is_none(), "no source crop on a fitted image"),
                    }
                }
            }
            Ok(())
        },
    )
    .unwrap();
}

#[test]
#[ignore = "requires real Chrome; verifies the tour's collapsed header rule"]
fn pptx_tour_collapsed_header_rule_stays_native_on_both_facing_sides() {
    use peitho_core::pptx::{
        build,
        capture::CapturePlan,
        layout,
        measure::{validate_measurement, MeasuredContent, PptxMeasurement},
    };
    let chrome =
        chrome_test_util::test_chrome_path().expect("Chrome is required for the tour test");
    let deck = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/peitho-tour/deck.md");
    let artifacts = build_cli_artifacts(&deck, BuildTarget::Public).unwrap();
    let html = peitho_core::render_pptx_measure_document(&artifacts.rendered).unwrap();
    let workspace = tempfile::tempdir().unwrap();
    write_export_workspace(
        &test_output_root(workspace.path(), &artifacts),
        &artifacts,
        "index.html",
        &html,
    )
    .unwrap();
    let profile = tempfile::tempdir().unwrap();
    let url = file_url(&workspace.path().join("index.html")).unwrap();
    run_chrome_cdp_with_timeout(
        &chrome,
        profile.path(),
        CHROME_ONE_SHOT_TIMEOUT,
        CdpExportKind::Pptx,
        |client, deadline| {
            let ratio = artifacts.rendered.settings().aspect_ratio();
            client.set_device_metrics(
                cdp::DeviceMetrics::new(ratio.width(), ratio.height(), 1.0)?,
                deadline,
            )?;
            client.page_enable(deadline)?;
            client.page_navigate(&url, deadline)?;
            client.wait_for_attribute_ready(
                "data-peitho-pptx-ready",
                "PPTX tour table",
                deadline,
            )?;
            let json: String = client.evaluate_json(
                "document[Symbol.for('peitho.pptx.measure')]({timeoutMs:30000})",
                deadline,
            )?;
            let measured: PptxMeasurement = serde_json::from_str(&json).into_diagnostic()?;
            let index = measured
                .pages
                .iter()
                .position(|p| p.key == "gfm-body")
                .unwrap();
            assert_eq!(index, 6, "the regression covers the tour's actual slide 7");
            let table = measured.pages[index]
                .slots
                .iter()
                .flat_map(|s| &s.fragments)
                .find(|f| f.id == "body:0")
                .unwrap();
            let MeasuredContent::Table { rows, .. } = &table.content else {
                panic!("tour table must stay native: {table:?}")
            };
            let rule = rows[0].cells[0].borders[3]
                .as_ref()
                .expect("header bottom rule");
            assert_eq!(rule.width_px, 2.0);
            assert!(
                rows[1].cells[0].borders[1].is_none(),
                "the next row has no authored top rule"
            );
            let plan = CapturePlan::new(
                validate_measurement(&artifacts.rendered, &measured)
                    .map_err(cdp::measurement_error)?,
                1.0,
            )
            .map_err(cdp::measurement_error)?;
            let captured = cdp::execute_pptx_capture(client, plan, deadline)?;
            let (derived, _) = layout::derive(&captured).map_err(|e| miette::miette!("{e}"))?;
            let output = build(&pptx_image_bytes(workspace.path(), &derived)?)
                .map_err(|e| miette::miette!("{e}"))?;
            let mut zip = zip::ZipArchive::new(io::Cursor::new(output.bytes)).into_diagnostic()?;
            let mut xml = String::new();
            zip.by_name("ppt/slides/slide7.xml")
                .unwrap()
                .read_to_string(&mut xml)
                .unwrap();
            let doc = roxmltree::Document::parse(&xml).unwrap();
            let cells: Vec<_> = doc
                .descendants()
                .filter(|n| n.has_tag_name("tcPr"))
                .collect();
            assert_eq!(cells.len(), 8);
            for column in 0..2 {
                for (cell, side) in [(column, "lnB"), (column + 2, "lnT")] {
                    let line = cells[cell]
                        .children()
                        .find(|n| n.has_tag_name(side))
                        .unwrap();
                    assert_eq!(line.attribute("w"), Some("19050"));
                    assert_eq!(
                        line.descendants()
                            .find(|n| n.has_tag_name("srgbClr"))
                            .unwrap()
                            .attribute("val"),
                        Some("38BDF8")
                    );
                    assert_eq!(
                        line.descendants()
                            .find(|n| n.has_tag_name("alpha"))
                            .unwrap()
                            .attribute("val")
                            .unwrap()
                            .parse::<u32>()
                            .unwrap(),
                        (rule.color.a * 100_000.0).round() as u32
                    );
                }
            }
            Ok(())
        },
    )
    .unwrap();
}

// Background page indexes follow measurement order, including reveal copies.
// PEITHO_PPTX_MEASURE_DECK=/absolute/deck.md \
// PEITHO_PPTX_MEASURE_OUT=/tmp/pptx-plan cargo test -p peitho \
// --bin peitho tests::pptx_capture_tests::pptx_plan_dump -- --ignored --exact --nocapture
#[test]
#[ignore = "manual PPTX capture plan dump; requires PEITHO_PPTX_MEASURE_DECK and PEITHO_PPTX_MEASURE_OUT"]
fn pptx_plan_dump() {
    use peitho_core::pptx::{
        capture::{CapturePlan, PngImage, PptxCaptureClip, PptxPageIdentity},
        measure::{
            validate_measurement, FontResolution, FontResolvedContent, PptxMeasurement,
            ResolvedFont,
        },
    };

    let (Some(deck), Some(out)) = (
        std::env::var_os("PEITHO_PPTX_MEASURE_DECK"),
        std::env::var_os("PEITHO_PPTX_MEASURE_OUT"),
    ) else {
        eprintln!(
            "Skipping pptx_plan_dump: set PEITHO_PPTX_MEASURE_DECK and PEITHO_PPTX_MEASURE_OUT"
        );
        return;
    };
    let chrome =
        chrome_test_util::test_chrome_path().expect("Chrome is required for pptx_plan_dump");
    let (deck, out) = (PathBuf::from(deck), PathBuf::from(out));
    let artifacts = build_cli_artifacts(&deck, BuildTarget::Public).unwrap();
    let html = peitho_core::render_pptx_measure_document(&artifacts.rendered).unwrap();
    write_export_workspace(
        &test_output_root(&out, &artifacts),
        &artifacts,
        "index.html",
        &html,
    )
    .unwrap();
    let profile = tempfile::tempdir().unwrap();
    let url = file_url(&out.join("index.html")).unwrap();
    run_chrome_cdp_with_timeout(
        &chrome,
        profile.path(),
        CHROME_ONE_SHOT_TIMEOUT,
        CdpExportKind::Pptx,
        |client, deadline| {
            let ratio = artifacts.rendered.settings().aspect_ratio();
            let device_scale = 2.0;
            client.set_device_metrics(
                cdp::DeviceMetrics::new(ratio.width(), ratio.height(), device_scale)?,
                deadline,
            )?;
            client.page_enable(deadline)?;
            client.page_navigate(&url, deadline)?;
            client.wait_for_attribute_ready(
                "data-peitho-pptx-ready",
                "PPTX measurement",
                deadline,
            )?;
            client.ensure_status_succeeded(
                "document.documentElement.getAttribute('data-peitho-pptx-error')",
                "PPTX initialization",
                deadline,
            )?;
            let json: String = client.evaluate_json(
                "document[Symbol.for('peitho.pptx.measure')]({ timeoutMs: 30000 })",
                deadline,
            )?;
            fs::write(out.join("measurement.json"), &json).into_diagnostic()?;
            let measured: PptxMeasurement =
                serde_json::from_str(&json).into_diagnostic()?;
            let validated = validate_measurement(&artifacts.rendered, &measured)
                .map_err(cdp::measurement_error)?;
            let plan = CapturePlan::new(validated, device_scale)
                .map_err(cdp::measurement_error)?;
            let captured = cdp::execute_pptx_capture(client, plan, deadline)?;

            let font_json = |font: &ResolvedFont| {
                serde_json::json!({"family": font.family.as_str(), "custom": font.custom})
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
            for page in captured.measurement.pages() {
                for slot in page.slots() {
                    for fragment in slot.fragments() {
                        let paragraphs: Vec<_> = match fragment.content() {
                            FontResolvedContent::Text(text) => text.paragraphs().collect(),
                            FontResolvedContent::Table(table) => table
                                .rows()
                                .flat_map(|row| row.cells())
                                .flat_map(|cell| cell.paragraphs())
                                .collect(),
                            FontResolvedContent::FramelessText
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
            let mut diagnostics = fs::File::create(out.join("diagnostics.txt"))
                .into_diagnostic()?;
            for diagnostic in &captured.diagnostics {
                let line = peitho::labels::render_pptx_diagnostic(diagnostic, LabelStyle::PLAIN);
                writeln!(diagnostics, "{}", line.replace('\r', "\\r").replace('\n', "\\n"))
                    .into_diagnostic()?;
            }

            let mut images = Vec::new();
            let mut write_png = |file: String,
                                 identity: serde_json::Value,
                                 clip: PptxCaptureClip,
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
            for (index, (identity, raster)) in captured.images.rasters().iter().enumerate() {
                write_png(
                    format!("raster-{index}.png"),
                    serde_json::to_value(identity).into_diagnostic()?,
                    raster.clip(),
                    raster.png(),
                )?;
            }
            for (page_index, page) in captured.measurement.pages().enumerate() {
                let identity = PptxPageIdentity {
                    key: page.slide().key().as_str().into(),
                    step: page.step(),
                };
                let background = &captured.images.backgrounds()[&identity];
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
            println!("Wrote PPTX capture plan artifacts to {}", out.display());
            Ok(())
        },
    )
    .unwrap();
}

#[test]
#[ignore = "manual editable PPTX package; requires PEITHO_PPTX_MEASURE_DECK and PEITHO_PPTX_MEASURE_OUT"]
fn pptx_package_dump() {
    use peitho_core::pptx::{
        build,
        capture::CapturePlan,
        layout,
        measure::{validate_measurement, PptxMeasurement},
    };

    let (Some(deck), Some(out)) = (
        std::env::var_os("PEITHO_PPTX_MEASURE_DECK"),
        std::env::var_os("PEITHO_PPTX_MEASURE_OUT"),
    ) else {
        eprintln!(
            "Skipping pptx_package_dump: set PEITHO_PPTX_MEASURE_DECK and PEITHO_PPTX_MEASURE_OUT"
        );
        return;
    };
    let chrome =
        chrome_test_util::test_chrome_path().expect("Chrome is required for pptx_package_dump");
    let (deck, out) = (PathBuf::from(deck), PathBuf::from(out));
    let artifacts = build_cli_artifacts(&deck, BuildTarget::Public).unwrap();
    let html = peitho_core::render_pptx_measure_document(&artifacts.rendered).unwrap();
    write_export_workspace(
        &test_output_root(&out, &artifacts),
        &artifacts,
        "index.html",
        &html,
    )
    .unwrap();
    let profile = tempfile::tempdir().unwrap();
    let url = file_url(&out.join("index.html")).unwrap();
    run_chrome_cdp_with_timeout(
        &chrome,
        profile.path(),
        CHROME_ONE_SHOT_TIMEOUT,
        CdpExportKind::Pptx,
        |client, deadline| {
            let ratio = artifacts.rendered.settings().aspect_ratio();
            let scale = 2.0;
            client.set_device_metrics(
                cdp::DeviceMetrics::new(ratio.width(), ratio.height(), scale)?,
                deadline,
            )?;
            client.page_enable(deadline)?;
            client.page_navigate(&url, deadline)?;
            client.wait_for_attribute_ready("data-peitho-pptx-ready", "PPTX package", deadline)?;
            client.ensure_status_succeeded(
                "document.documentElement.getAttribute('data-peitho-pptx-error')",
                "PPTX initialization",
                deadline,
            )?;
            let json: String = client.evaluate_json(
                "document[Symbol.for('peitho.pptx.measure')]({timeoutMs:30000})",
                deadline,
            )?;
            let measured: PptxMeasurement = serde_json::from_str(&json).into_diagnostic()?;
            let validated = validate_measurement(&artifacts.rendered, &measured)
                .map_err(|error| miette::miette!("{error}"))?;
            let plan =
                CapturePlan::new(validated, scale).map_err(|error| miette::miette!("{error}"))?;
            let captured = cdp::execute_pptx_capture(client, plan, deadline)?;
            let (derived, derivation_diagnostics) =
                layout::derive(&captured).map_err(|error| miette::miette!("{error}"))?;
            // Loading keeps each page's retained IR notes attached to its assets.
            let loaded_pages = pptx_image_bytes(&out, &derived)?;
            let output = build(&loaded_pages).map_err(|error| miette::miette!("{error}"))?;
            let (bytes, emission_diagnostics) = (output.bytes, output.diagnostics);
            fs::write(out.join("deck.pptx"), bytes).into_diagnostic()?;
            for diagnostic in captured
                .diagnostics
                .iter()
                .chain(&derivation_diagnostics)
                .chain(&emission_diagnostics)
            {
                eprintln!(
                    "{}",
                    peitho::labels::render_pptx_diagnostic(diagnostic, LabelStyle::PLAIN)
                );
            }
            Ok(())
        },
    )
    .unwrap();
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Deserialize)]
struct PptxTestClip {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

pub(super) struct PptxTestPixels {
    pub(super) width: u32,
    pub(super) height: u32,
    rgba: Vec<[u8; 4]>,
}

impl PptxTestPixels {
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

    fn at_css(&self, x: f64, y: f64, clip: PptxTestClip) -> [u8; 4] {
        self.pixel(
            ((x - clip.x) * 2.0).floor() as u32,
            ((y - clip.y) * 2.0).floor() as u32,
        )
    }
}

fn pptx_capture_fixture_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/pptx-capture/deck.md")
}

#[test]
fn pptx_capture_pixel_fixture_builds_with_system_fonts() {
    let artifacts = build_cli_artifacts(&pptx_capture_fixture_path(), BuildTarget::Public).unwrap();
    let html = peitho_core::render_pptx_measure_document(&artifacts.rendered).unwrap();
    assert!(html.contains("data-slide-key=\"pixels\""));
    assert!(html.contains("data-peitho-pptx-raster"));
    assert!(html.contains("peitho-frag title:0"));
    assert!(html.contains("data-peitho-frag=\"body:1\""));
    let css = fs::read_to_string(
        pptx_capture_fixture_path()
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
        eprintln!("Skipping pptx_capture_pixels: Chrome is unavailable");
        return;
    };
    let artifacts = build_cli_artifacts(&pptx_capture_fixture_path(), BuildTarget::Public).unwrap();
    let html = peitho_core::render_pptx_measure_document(&artifacts.rendered).unwrap();
    let workspace = tempfile::tempdir().unwrap();
    write_export_workspace(
        &test_output_root(workspace.path(), &artifacts),
        &artifacts,
        "index.html",
        &html,
    )
    .unwrap();
    let profile = tempfile::tempdir().unwrap();
    let url = file_url(&workspace.path().join("index.html")).unwrap();
    run_chrome_cdp_with_timeout(
        &chrome,
        profile.path(),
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
    client.page_navigate(url, deadline)?;
    client.wait_for_attribute_ready("data-peitho-pptx-ready", "PPTX pixel regression", deadline)?;
    client.ensure_status_succeeded(
        "document.documentElement.getAttribute('data-peitho-pptx-error')",
        "PPTX initialization",
        deadline,
    )?;
    let json: String = client.evaluate_json(
        "document[Symbol.for('peitho.pptx.measure')]({timeoutMs:30000})",
        deadline,
    )?;
    let measurement: peitho_core::pptx::measure::PptxMeasurement =
        serde_json::from_str(&json).into_diagnostic()?;
    peitho_core::pptx::measure::validate_measurement(&artifacts.rendered, &measurement)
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
    let wrapper_content: peitho_core::pptx::measure::Rect = client.evaluate_json(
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
        clip: PptxTestClip,
        underline: PptxTestClip,
        link: PptxTestClip,
        generated: PptxTestClip,
        first_letter: PptxTestClip,
        lists: Vec<ListGeometry>,
    }
    #[derive(serde::Deserialize)]
    struct ListGeometry {
        text: String,
        rect: PptxTestClip,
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
                peitho_core::pptx::measure::MeasuredContent::Raster { .. }
            )
        })
        .collect();
    assert_eq!(rasters.len(), 1);
    let raster_identity =
        serde_json::json!({"key":page.key,"step":page.step,"fragment":rasters[0].id});
    let raster_json: String = client.evaluate_json(
        &format!("document[Symbol.for('peitho.pptx.measure')].isolateRaster({raster_identity})"),
        deadline,
    )?;
    let raster: GeometryClip = serde_json::from_str(&raster_json).into_diagnostic()?;
    client.set_transparent_capture_background(true, deadline)?;
    let png = client.page_capture_screenshot(
        cdp::PngCaptureRequest::new(cdp::ScreenshotClip::new(
            raster.clip.x,
            raster.clip.y,
            raster.clip.width,
            raster.clip.height,
        )?),
        deadline,
    )?;
    let pixels = PptxTestPixels::decode(png.as_ref())?;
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
        "document[Symbol.for('peitho.pptx.measure')].restoreRaster()",
        deadline,
    )?;
    client.set_transparent_capture_background(false, deadline)?;
    let request = cdp::PngCaptureRequest::new(cdp::ScreenshotClip::new(
        geometry.clip.x,
        geometry.clip.y,
        geometry.clip.width,
        geometry.clip.height,
    )?);
    let before =
        PptxTestPixels::decode(client.page_capture_screenshot(request, deadline)?.as_ref())?;
    let background_json: String = client.evaluate_json(
        &format!("document[Symbol.for('peitho.pptx.measure')].prepareBackground({identity})"),
        deadline,
    )?;
    let background: GeometryClip = serde_json::from_str(&background_json).into_diagnostic()?;
    assert_eq!(background.clip, geometry.clip);
    let after =
        PptxTestPixels::decode(client.page_capture_screenshot(request, deadline)?.as_ref())?;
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
                peitho_core::pptx::measure::MeasuredContent::Text { paragraphs, .. } => {
                    Some((slot, paragraphs))
                }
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
        let marker_region = PptxTestClip {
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
    image: &PptxTestPixels,
    region: PptxTestClip,
    clip: PptxTestClip,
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
    before: &PptxTestPixels,
    after: &PptxTestPixels,
    region: PptxTestClip,
    clip: PptxTestClip,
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

#[derive(serde::Deserialize)]
struct GeometryClip {
    clip: PptxTestClip,
}

pub(super) fn run_capture_plan() {
    use peitho_core::pptx::{
        capture::{CapturePlan, DiagnosticKind},
        measure::{validate_measurement, FontResolvedContent, PptxMeasurement},
    };
    let Some(chrome) = chrome_test_util::test_chrome_path() else {
        eprintln!("Skipping pptx_capture_plan_executor: Chrome is unavailable");
        return;
    };
    let artifacts = build_cli_artifacts(&pptx_capture_fixture_path(), BuildTarget::Public).unwrap();
    let html = peitho_core::render_pptx_measure_document(&artifacts.rendered).unwrap();
    let workspace = tempfile::tempdir().unwrap();
    write_export_workspace(
        &test_output_root(workspace.path(), &artifacts),
        &artifacts,
        "index.html",
        &html,
    )
    .unwrap();
    let font = base64::engine::general_purpose::STANDARD.encode(include_bytes!(
        "../../../../examples/custom-fonts/fonts/playfair-display-latin.woff2"
    ));
    let url = file_url(&workspace.path().join("index.html")).unwrap();
    let profile = tempfile::tempdir().unwrap();
    run_chrome_cdp_with_timeout(&chrome, profile.path(), CHROME_ONE_SHOT_TIMEOUT, CdpExportKind::Pptx, |client, deadline| {
        let ratio = artifacts.rendered.settings().aspect_ratio();
        let device_scale = 2.0;
        client.set_device_metrics(cdp::DeviceMetrics::new(ratio.width(), ratio.height(), device_scale)?, deadline)?;
        client.page_enable(deadline)?;
        client.page_navigate(&url, deadline)?;
        client.wait_for_attribute_ready("data-peitho-pptx-ready", "PPTX executor fixture", deadline)?;
        // The pixel fixture remains independent of font downloads. This test
        // adds the same local web font as Task 9, before measuring the deck.
        let css = serde_json::to_string(&format!("@font-face {{ font-family: 'Playfair Display'; src: url(data:font/woff2;base64,{font}) format('woff2'); }} .capture-pixels {{ font-family: 'Missing Capture Family', 'Playfair Display', sans-serif !important; font-size:24px; line-height:33.5px; text-align:center; }} .capture-pixels::after {{ content:attr(data-peitho-page-number); position:absolute; left:1100px; top:650px; width:80px; height:40px; box-sizing:border-box; padding:5px 11px 3px 7px; border:2px solid; font-size:18px; line-height:23.5px; text-align:right; }}")).unwrap();
        client.evaluate_json::<bool>(&format!(r#"(async () => {{ const style = document.createElement('style'); style.textContent = {css}; document.head.append(style); await document.fonts.load('24px "Playfair Display"'); await document.fonts.ready; return true; }})()"#), deadline)?;
        let json: String = client.evaluate_json("document[Symbol.for('peitho.pptx.measure')]({timeoutMs:30000})", deadline)?;
        let measured: PptxMeasurement = serde_json::from_str(&json).into_diagnostic()?;
        let root = &measured.pages[0].root_style;
        assert!(root.style.font_family.contains("Playfair Display"));
        assert_eq!(root.style.size_px,24.0);
        assert_eq!(root.align,peitho_core::pptx::measure::TextAlign::Center);
        assert_eq!(root.line_pitch_px,33.5);
        let number = measured.pages[0].page_number.as_ref().expect("root pseudo is measured");
        assert_eq!(number.align,peitho_core::pptx::measure::TextAlign::Right);
        assert_eq!(number.line_pitch_px,23.5);
        for (actual,expected) in [(number.rect.x,1109.0),(number.rect.y,657.0),(number.rect.w,58.0),(number.rect.h,28.0)] {
            assert!((actual-expected).abs()<0.02,"page-number content geometry: {actual} vs {expected}");
        }
        let plan = CapturePlan::new(validate_measurement(&artifacts.rendered, &measured).map_err(cdp::measurement_error)?, device_scale).map_err(cdp::measurement_error)?;
        let captured = cdp::execute_pptx_capture(client, plan, deadline)?;
        assert_eq!(captured.images.backgrounds().len(), measured.pages.len());
        assert_eq!(captured.images.rasters().len(), 1);
        for raster in captured.images.rasters().values() {
            assert_eq!(f64::from(raster.png().width()), raster.clip().width * 2.0);
            assert_eq!(f64::from(raster.png().height()), raster.clip().height * 2.0);
            let pixels = PptxTestPixels::decode(raster.png().bytes())?;
            assert_eq!(pixels.pixel(0, 0)[3], 0, "raster corner is transparent");
        }
        let title = captured.measurement.pages().next().unwrap().slots().next().unwrap().fragments().next().unwrap();
        let FontResolvedContent::Text(text) = title.content() else { panic!("title is text") };
        let font = text.paragraphs().next().unwrap().runs().next().unwrap().font();
        assert_eq!(font.latin.family.as_str(), "Playfair Display");
        assert!(font.latin.custom, "font used through fallback preserves custom");
        let japanese = font.east_asian.as_ref().expect("Japanese uses a separate probe");
        assert_ne!(japanese.family, font.latin.family);
        assert!(!japanese.custom);
        assert!(captured.diagnostics.iter().any(|d| matches!(d.kind, DiagnosticKind::RasterizedFragment)));
        assert!(captured.diagnostics.iter().any(|d| matches!(d.kind, DiagnosticKind::Decoration {..})));
        assert!(captured.diagnostics.iter().any(|d| matches!(&d.kind, DiagnosticKind::CustomFont {family} if family == "Playfair Display")));
        let discarded: String = client.evaluate_json("location.href", deadline)?;
        assert_eq!(discarded, "about:blank");
        Ok(())
    }).unwrap();
}

// Uses the real bootstrap, including its terminal window-error listener. A
// missing file is intentional and needs neither a server nor network access.
pub(super) fn run_unloadable_font_probe() {
    use peitho_core::pptx::{
        capture::{CaptureOperation, CapturePlan, FontScript},
        measure::{validate_measurement, FontResolvedContent, PptxMeasurement},
    };
    let Some(chrome) = chrome_test_util::test_chrome_path() else {
        eprintln!("Skipping pptx_font_probe_unloadable_face_falls_back: Chrome is unavailable");
        return;
    };
    let artifacts = build_cli_artifacts(&pptx_capture_fixture_path(), BuildTarget::Public).unwrap();
    let html = peitho_core::render_pptx_measure_document(&artifacts.rendered)
        .unwrap()
        .replacen("<html lang=\"en\">", "<html lang=\"zh-CN\">", 1);
    assert!(html.contains("<html lang=\"zh-CN\">"));
    let workspace = tempfile::tempdir().unwrap();
    write_export_workspace(
        &test_output_root(workspace.path(), &artifacts),
        &artifacts,
        "index.html",
        &html,
    )
    .unwrap();
    let url = file_url(&workspace.path().join("index.html")).unwrap();
    let profile = tempfile::tempdir().unwrap();
    run_chrome_cdp_with_timeout(&chrome, profile.path(), CHROME_ONE_SHOT_TIMEOUT, CdpExportKind::Pptx, |client, deadline| {
        let ratio = artifacts.rendered.settings().aspect_ratio();
        let device_scale = 2.0;
        client.set_device_metrics(cdp::DeviceMetrics::new(ratio.width(), ratio.height(), device_scale)?, deadline)?;
        for slide_language in [None, Some("ja")] {
            client.page_enable(deadline)?;
            client.page_navigate(&url, deadline)?;
            client.wait_for_attribute_ready("data-peitho-pptx-ready", "PPTX unloadable font fixture", deadline)?;
            let language = serde_json::to_string(&slide_language).unwrap();
            let setup: serde_json::Value = client.evaluate_json(&format!(r#"(async () => {{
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
                window.pptxProbeStyles = [];
                new MutationObserver(records => {{
                    for (const record of records) for (const node of record.addedNodes) {{
                        if (node.id !== 'peitho-pptx-font-probe') continue;
                        const computed = getComputedStyle(node);
                        window.pptxProbeStyles.push({{
                            locale: computed.getPropertyValue('-webkit-locale'),
                            weight: computed.fontWeight, italic: computed.fontStyle,
                            family: computed.fontFamily, text: node.textContent,
                            display: computed.display, visibility: computed.visibility,
                            contentVisibility: computed.contentVisibility, opacity: computed.opacity
                        }});
                    }}
                }}).observe(document.body, {{childList:true}});
                return {{loadError, locale: getComputedStyle(slide).getPropertyValue('-webkit-locale'),
                    terminalError: document.documentElement.getAttribute('data-peitho-pptx-error')}};
            }})()"#), deadline)?;
            assert_eq!(setup["loadError"], "NetworkError", "{setup}");
            assert_eq!(setup["terminalError"], serde_json::Value::Null, "the unloadable font tripped the terminal window-error listener: {setup}");
            assert_ne!(setup["locale"], "auto", "{setup}");
            let json: String = client.evaluate_json("document[Symbol.for('peitho.pptx.measure')]({timeoutMs:30000})", deadline)?;
            let measured: PptxMeasurement = serde_json::from_str(&json).into_diagnostic()?;
            let plan = CapturePlan::new(validate_measurement(&artifacts.rendered, &measured).map_err(cdp::measurement_error)?, device_scale).map_err(cdp::measurement_error)?;
            client.dom_enable(deadline)?;
            client.css_enable(deadline)?;
            let root = client.dom_document(deadline)?;
            let japanese = client.dom_query_selector(root, r#"[data-peitho-frag="body:6"]"#, deadline)?;
            let deck_fonts = client.platform_fonts_for_node(japanese, deadline)?;
            let mut variants = Vec::new();
            for operation in plan.operations() {
                if let CaptureOperation::Probe(probe) = operation {
                    let report = cdp::probe_pptx_font(client, root, probe, deadline)?;
                    assert!(!report.fonts.is_empty());
                    assert!(report.fonts.iter().all(|usage| !usage.font.custom && usage.font.family.as_str() != "Unloadable Probe"));
                    if probe.id.script == FontScript::EastAsian {
                        assert!(report.fonts.iter().all(|usage| deck_fonts.fonts().iter().any(|font| font.family_name == usage.font.family.as_str())), "the probe must draw the same Han fallback as the original paragraph");
                    }
                    variants.push(probe.id.variant);
                }
            }
            let snapshots: Vec<serde_json::Value> = client.evaluate_json("window.pptxProbeStyles", deadline)?;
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
            client.ensure_status_succeeded("document.documentElement.getAttribute('data-peitho-pptx-error')", "PPTX unloadable font probe", deadline)?;
            let captured = cdp::execute_pptx_capture(client, plan, deadline)?;
            let title = captured.measurement.pages().next().unwrap().slots().next().unwrap().fragments().next().unwrap();
            let FontResolvedContent::Text(text) = title.content() else { panic!("title is text") };
            let resolution = text.paragraphs().next().unwrap().runs().next().unwrap().font();
            for actual in std::iter::once(&resolution.latin).chain(resolution.east_asian.iter()) {
                assert!(!actual.custom, "the failed face must resolve to a system fallback");
                assert_ne!(actual.family.as_str(), "Unloadable Probe");
            }
        }
        Ok(())
    }).unwrap();
}

fn links_numbers_notes_fixture_path(final_mode: bool) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/pptx-links-numbers-notes")
        .join(if final_mode {
            "deck-final.md"
        } else {
            "deck.md"
        })
}

#[derive(Debug, serde::Deserialize)]
struct ChromeTableGrid {
    key: String,
    step: usize,
    frame: [i64; 4],
    paint: PptxTestClip,
    before_end: i64,
    after_top: i64,
}

#[test]
fn pptx_links_numbers_notes_fixture_builds_with_system_fonts() {
    for final_mode in [false, true] {
        let path = links_numbers_notes_fixture_path(final_mode);
        let artifacts = build_cli_artifacts(&path, BuildTarget::Public).unwrap();
        let html = peitho_core::render_pptx_measure_document(&artifacts.rendered).unwrap();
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

#[test]
#[ignore = "requires real Chrome; verifies links, page-number geometry, and IR notes in steps and final modes"]
fn pptx_links_numbers_notes_preserve_chrome_facts_in_both_modes() {
    use peitho_core::pptx::{
        build,
        capture::{CapturePlan, DiagnosticKind},
        layout,
        measure::{validate_measurement, MeasurementLocation, PptxMeasurement},
    };
    use std::io::Read;
    const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    let chrome =
        chrome_test_util::test_chrome_path().expect("Chrome is required for links/numbers/notes");
    for final_mode in [false, true] {
        let artifacts = build_cli_artifacts(
            &links_numbers_notes_fixture_path(final_mode),
            BuildTarget::Public,
        )
        .unwrap();
        let html = peitho_core::render_pptx_measure_document(&artifacts.rendered).unwrap();
        assert!(!html.contains("Speaker line one."));
        let workspace = tempfile::tempdir().unwrap();
        write_export_workspace(
            &test_output_root(workspace.path(), &artifacts),
            &artifacts,
            "index.html",
            &html,
        )
        .unwrap();
        let profile = tempfile::tempdir().unwrap();
        let url = file_url(&workspace.path().join("index.html")).unwrap();
        run_chrome_cdp_with_timeout(&chrome,profile.path(),CHROME_ONE_SHOT_TIMEOUT,CdpExportKind::Pptx,|client,deadline| {
            let ratio = artifacts.rendered.settings().aspect_ratio();
            client.set_device_metrics(cdp::DeviceMetrics::new(ratio.width(),ratio.height(),1.0)?,deadline)?;
            client.page_enable(deadline)?;
            client.page_navigate(&url,deadline)?;
            client.wait_for_attribute_ready("data-peitho-pptx-ready","PPTX links/numbers/notes",deadline)?;
            let json: String = client.evaluate_json("document[Symbol.for('peitho.pptx.measure')]({timeoutMs:30000})",deadline)?;
            let measured: PptxMeasurement = serde_json::from_str(&json).into_diagnostic()?;
            // Independent DOM facts: native geometry comes from the cell union,
            // while the whole table paint (including the half-border outside it)
            // must disappear from the background PNG.
            let table_facts: Vec<ChromeTableGrid> = client.evaluate_json(r#"Array.from(document.querySelectorAll('section.peitho-slide[data-slide-key="links"]')).map(slide => {
                const table = slide.querySelector('table[data-peitho-frag="body:2"]');
                const origin = slide.getBoundingClientRect(), box = table.getBoundingClientRect();
                const cells = Array.from(table.rows).flatMap(row=>Array.from(row.cells,c=>c.getBoundingClientRect()));
                const l = Math.min(...cells.map(c=>c.left)), t = Math.min(...cells.map(c=>c.top));
                const r = Math.max(...cells.map(c=>c.right)), b = Math.max(...cells.map(c=>c.bottom));
                return {key:slide.dataset.slideKey,step:Number(slide.dataset.peithoStep),
                    frame:[l-origin.left,t-origin.top,r-l,b-t].map(px=>Math.round(px*9525)),
                    paint:{x:box.left-origin.left,y:box.top-origin.top,width:box.width,height:box.height},
                    before_end:Math.round((table.previousElementSibling.getBoundingClientRect().bottom-origin.top)*9525),
                    after_top:Math.round((table.nextElementSibling.getBoundingClientRect().top-origin.top)*9525)};
            })"#,deadline)?;
            assert_eq!(table_facts.len(),if final_mode {1} else {2});
            for page in measured.pages.iter().filter(|page| page.key == "links") {
                let table = page.slots.iter().flat_map(|slot| &slot.fragments).find(|fragment| fragment.id == "body:2").expect("links table fragment");
                let peitho_core::pptx::measure::MeasuredContent::Table { rows, .. } = &table.content else {
                    panic!("links table must stay native at step {}: {:?}", page.step, table.content);
                };
                assert!(rows[0].cells.iter().all(|cell| cell.fill.as_ref().is_some_and(|fill| (fill.r,fill.g,fill.b,fill.a)==(238,243,248,1.0))), "filled header must stay native");
                let fact = table_facts.iter().find(|f| f.key==page.key && f.step==page.step).unwrap();
                let rect = table.rect.unwrap();
                for (actual,expected) in [rect.x,rect.y,rect.w,rect.h].map(|px|(px*9525.0).round() as i64).into_iter().zip(fact.frame) {
                    assert_emu_near(actual,expected,"measured table cell grid");
                }
                assert_eq!(rect.x-fact.paint.x,0.5,"collapsed left half-border");
                assert_eq!(rect.y-fact.paint.y,0.5,"collapsed top half-border");
                assert_eq!(fact.paint.width-rect.w,1.0,"collapsed horizontal half-borders");
                assert_eq!(fact.paint.height-rect.h,1.0,"collapsed vertical half-borders");
            }
            // Independent pseudo-style facts before capture hides the numbers.
            let facts: Vec<(String,usize,Option<[i64;4]>)> = client.evaluate_json(r#"Array.from(document.querySelectorAll('section.peitho-slide')).map(slide => {
                const key = slide.dataset.slideKey;
                const step = Number(slide.dataset.peithoStep);
                if (!slide.hasAttribute('data-peitho-page-number')) return [key,step,null];
                const s = getComputedStyle(slide,'::after');
                const root = getComputedStyle(slide);
                const px = value => parseFloat(value);
                const l = px(s.paddingLeft) + px(s.borderLeftWidth);
                const r = px(s.paddingRight) + px(s.borderRightWidth);
                const t = px(s.paddingTop) + px(s.borderTopWidth);
                const b = px(s.paddingBottom) + px(s.borderBottomWidth);
                return [key,step,[px(root.borderLeftWidth)+px(s.left)+px(s.marginLeft)+l,
                    px(root.borderTopWidth)+px(s.top)+px(s.marginTop)+t,
                    px(s.width)-l-r,px(s.height)-t-b].map(value=>Math.round(value*9525))];
            })"#,deadline)?;
            assert_eq!(measured.pages.len(),if final_mode {3} else {4});
            assert_eq!(facts.len(),measured.pages.len());
            for (page,(key,step,fact)) in measured.pages.iter().zip(&facts) {
                assert_eq!((&page.key,page.step),(key,*step));
                assert_eq!(page.page_number.is_some(),fact.is_some());
                if let (Some(number),Some(fact)) = (&page.page_number,fact) {
                    let logical = if key == "links" { "1" } else { "3" };
                    assert_eq!(number.text.prefix, format!("Day {logical} · "));
                    assert_eq!(number.text.number, logical);
                    assert_eq!(number.text.suffix, "");
                    let rect = number.rect;
                    for (actual,expected) in [rect.x,rect.y,rect.w,rect.h].map(|px|(px*9525.0).round() as i64).into_iter().zip(fact) {
                        assert!((actual-expected).abs()<=PPTX_ANCHOR_TOLERANCE_EMU,"{key} step {step}: measured {actual}, Chrome {expected}");
                    }
                }
            }
            let plan = CapturePlan::new(validate_measurement(&artifacts.rendered,&measured).map_err(cdp::measurement_error)?,1.0).map_err(cdp::measurement_error)?;
            let captured = cdp::execute_pptx_capture(client,plan,deadline)?;
            for fact in &table_facts {
                let (_,background) = captured.images.backgrounds().iter().find(|(id,_)| id.key==fact.key && id.step==fact.step).unwrap();
                let pixels = PptxTestPixels::decode(background.png.bytes())?;
                let scale = f64::from(pixels.width)/measured.canvas.w;
                // One extra pixel includes antialiasing beyond every outer edge.
                // This checks every cell border and the header fill, not just ink
                // inside the smaller native frame.
                for y in (fact.paint.y*scale).floor() as u32-1..((fact.paint.y+fact.paint.height)*scale).ceil() as u32+1 {
                    for x in (fact.paint.x*scale).floor() as u32-1..((fact.paint.x+fact.paint.width)*scale).ceil() as u32+1 {
                        assert_eq!(pixels.pixel(x,y),[255,255,255,255],"table paint remains in background: {} step {} at {x},{y}",fact.key,fact.step);
                    }
                }
            }
            let plain: Vec<_> = captured.diagnostics.iter().filter(|d|matches!(d.kind,DiagnosticKind::PlainTextLink{..})).collect();
            assert_eq!(plain.len(),7,"{plain:?}");
            for expected in ["../table", "#table"] {
                assert!(plain.iter().any(|diagnostic| {
                    matches!(&diagnostic.location, MeasurementLocation::Fragment { key, slot, fragment, .. } if key == "links" && slot == "body" && fragment == "body:2")
                        && matches!(&diagnostic.kind, DiagnosticKind::PlainTextLink { href, .. } if href == expected)
                }), "missing table link diagnostic for {expected}: {plain:?}");
            }
            for (i,diagnostic) in plain.iter().enumerate() {
                let DiagnosticKind::PlainTextLink{href,reason} = &diagnostic.kind else {panic!("plain link")};
                let MeasurementLocation::Fragment{key,slot,fragment,..} = &diagnostic.location else {panic!("fragment location")};
                assert_eq!(key,"links");
                assert!(plain.iter().skip(i+1).all(|other| {
                    let same_fragment = matches!(&other.location,MeasurementLocation::Fragment{key:k,slot:s,fragment:f,..} if k==key && s==slot && f==fragment);
                    !same_fragment || other.kind != (DiagnosticKind::PlainTextLink{href:href.clone(),reason:*reason})
                }));
                assert!(peitho::labels::render_pptx_diagnostic(diagnostic,LabelStyle::PLAIN).contains("note:"));
            }
            let (derived,_) = layout::derive(&captured).map_err(|e|miette::miette!("{e}"))?;
            let loaded_pages = pptx_image_bytes(workspace.path(),&derived)?;
            let output = build(&loaded_pages).map_err(|e|miette::miette!("{e}"))?;
            pptx_package_support::assert_package_valid(&output.bytes).map_err(|e|miette::miette!("{e}"))?;
            let mut zip = zip::ZipArchive::new(io::Cursor::new(&output.bytes)).into_diagnostic()?;
            let mut read = |name: &str| {
                let mut text = String::new();
                zip.by_name(name).unwrap().read_to_string(&mut text).unwrap();
                text
            };
            let layout = read("ppt/slideLayouts/slideLayout1.xml");
            let layout = roxmltree::Document::parse(&layout).unwrap();
            let mut note_index = 0;
            for (i,(page,(_,_,fact))) in measured.pages.iter().zip(&facts).enumerate() {
                let physical = i+1;
                let slide = read(&format!("ppt/slides/slide{physical}.xml"));
                let doc = roxmltree::Document::parse(&slide).unwrap();
                let number = doc.descendants().find(|n|n.has_tag_name("sp") && n.descendants().any(|n|n.has_tag_name("ph") && n.attribute("type")==Some("sldNum")));
                assert_eq!(number.is_some(),page.key!="hidden");
                if let Some(number) = number {
                    assert_eq!(number.descendants().any(|n|n.has_tag_name("fld")),final_mode);
                    let text: String = number.descendants().filter(|n|n.has_tag_name("t")).filter_map(|n|n.text()).collect();
                    let logical = if page.key=="links" {"1"} else {"3"};
                    assert_eq!(text,format!("Day {logical} · {logical}"));
                    if final_mode {
                        let field = number.descendants().find(|n|n.has_tag_name("fld")).unwrap();
                        assert_eq!(field.descendants().find(|n|n.has_tag_name("t")).unwrap().text(),Some(logical));
                        let children: Vec<_> = field.parent().unwrap().children().filter(|n|n.has_tag_name("r") || n.has_tag_name("fld")).collect();
                        assert!(children[0].has_tag_name("r"));
                        assert_eq!(children[0].descendants().find(|n|n.has_tag_name("t")).unwrap().text(),Some(format!("Day {logical} · ").as_str()));
                        assert_eq!(children[1],field);
                    }
                    for (actual,expected) in xml_shape_frame(number,&layout).into_iter().zip(fact.unwrap()) {
                        assert!((actual-expected).abs()<=PPTX_ANCHOR_TOLERANCE_EMU,"{page:?}: emitted {actual}, Chrome {expected}");
                    }
                }
                let relationships = read(&format!("ppt/slides/_rels/slide{physical}.xml.rels"));
                let rels = roxmltree::Document::parse(&relationships).unwrap();
                if page.key=="links" {
                    let targets: Vec<_> = rels.descendants().filter(|n|n.attribute("Type")==Some(&format!("{R}/hyperlink"))).map(|n| {assert_eq!(n.attribute("TargetMode"),Some("External")); n.attribute("Target").unwrap()}).collect();
                    for expected in ["https://example.com/body","mailto:speaker@example.com","https://example.com/cell","mailto:cell@example.com","tel:+1234",
                        "https://example.com/a%5B1%5D?q=%5Bx%5D","https://example.com/%25zz","https://example.com/#a%23b"] { assert!(targets.contains(&expected),"missing {expected}"); }
                    assert!(targets.iter().all(|t|t.starts_with("https:") || t.starts_with("mailto:") || t.starts_with("tel:")));
                    let links: Vec<_> = doc.descendants().filter(|n|n.has_tag_name("hlinkClick")).collect();
                    assert!(links.len()>=8);
                    for link in links {
                        assert!(link.attribute((R,"id")).is_some_and(|id|!id.is_empty()));
                        assert!(link.descendants().any(|n|n.has_tag_name(("http://schemas.microsoft.com/office/drawing/2018/hyperlinkcolor","hlinkClr")) && n.attribute("val")==Some("tx")));
                    }
                    let table = doc.descendants().find(|n|n.has_tag_name("tbl")).unwrap();
                    assert_eq!(table.descendants().filter(|n|n.has_tag_name("hlinkClick")).count(),2);
                    let graphic = table.ancestors().find(|n|n.has_tag_name("graphicFrame")).unwrap();
                    let frame = xml_shape_frame(graphic,&layout);
                    let fact = table_facts.iter().find(|f|f.key==page.key && f.step==page.step).unwrap();
                    for (actual,expected) in frame.into_iter().zip(fact.frame) {
                        assert_emu_near(actual,expected,"emitted table cell grid");
                    }
                    let sum = |tag: &str,attr: &str| table.descendants().filter(|n|n.has_tag_name(tag))
                        .map(|n|n.attribute(attr).unwrap().parse::<i64>().unwrap()).sum::<i64>();
                    assert_eq!(sum("gridCol","w"),frame[2],"grid columns must fill the frame");
                    assert_eq!(sum("tr","h"),frame[3],"grid rows must fill the frame");
                    let before = graphic.prev_siblings().find(|n|n.has_tag_name("sp")).unwrap();
                    let after = graphic.next_siblings().find(|n|n.has_tag_name("sp")).unwrap();
                    let before = xml_shape_frame(before,&layout);
                    let after = xml_shape_frame(after,&layout);
                    assert_emu_near(frame[1]-before[1]-before[3],fact.frame[1]-fact.before_end,"text end to table grid gap");
                    assert_emu_near(after[1]-frame[1]-frame[3],fact.after_top-fact.frame[1]-fact.frame[3],"table grid to following text gap");
                    // DrawingML centres these outer cell strokes on the grid edge.
                    for cell in table.descendants().filter(|n|n.has_tag_name("tc")) {
                        for tag in ["lnL","lnT","lnR","lnB"] {
                            let line = cell.descendants().find(|n|n.has_tag_name(tag)).unwrap();
                            assert_emu_near(line.attribute("w").unwrap().parse().unwrap(),9525,"cell border width");
                        }
                    }
                    if page.step==1 {
                        let later = doc.descendants().find(|n|n.has_tag_name("sp") && n.descendants().any(|n|n.has_tag_name("t") && n.text()==Some("Later"))).unwrap();
                        assert!(later.descendants().any(|n|n.has_tag_name("hlinkClick")));
                    }
                }
                let notes_rel = rels.descendants().find(|n|n.attribute("Type")==Some(&format!("{R}/notesSlide")));
                if page.key=="closing" {assert!(notes_rel.is_none()); continue;}
                note_index+=1;
                assert_eq!(notes_rel.unwrap().attribute("Target"),Some(format!("../notesSlides/notesSlide{note_index}.xml").as_str()));
                let notes = read(&format!("ppt/notesSlides/notesSlide{note_index}.xml"));
                let notes_doc = roxmltree::Document::parse(&notes).unwrap();
                let paragraphs: Vec<_> = notes_doc.descendants().filter(|n|n.has_tag_name("p")).map(|p|p.descendants().filter(|n|n.has_tag_name("t")).filter_map(|n|n.text()).collect::<String>()).collect();
                assert_eq!(paragraphs,if page.key=="links" {vec!["Speaker line one.","","Speaker line three."]} else {vec!["Hidden notes."]});
                let notes_rels = read(&format!("ppt/notesSlides/_rels/notesSlide{note_index}.xml.rels"));
                assert!(notes_rels.contains("../notesMasters/notesMaster1.xml"));
                assert!(notes_rels.contains(&format!("../slides/slide{physical}.xml")));
            }
            assert_eq!(note_index,if final_mode {2} else {3});
            if let Some(directory) = std::env::var_os("PPTX_ARTIFACT_DIR") {
                fs::create_dir_all(&directory).into_diagnostic()?;
                fs::write(PathBuf::from(directory).join(if final_mode {"chrome-links-numbers-notes-final.pptx"} else {"chrome-links-numbers-notes-steps.pptx"}),&output.bytes).into_diagnostic()?;
            }
            Ok(())
        }).unwrap();
    }
}
