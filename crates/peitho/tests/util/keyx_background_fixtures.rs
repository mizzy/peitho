//! Captured backgrounds pass through the same sealed derivation as pictures.

use super::*;
use crate::source_support as m;

pub const BACKGROUND_PROBES: [&str; 10] = [
    "b1-image-layout-inherits",
    "b2-image-slide-override",
    "b3-solid-layout-inherits",
    "b4-solid-slide-over-image-layout",
    "b5-natural-size-960x540",
    "b6-scale-to-fill-960x540",
    "b7-scale-to-fit-960x540",
    "b8-tile-960x540",
    "b9-stretch-1920x1080",
    "b10-stretch-480x270",
];

pub struct BackgroundFixture {
    pub output: ProbeOutput,
    pub derived: peitho_core::export::measured::layout::DerivedLayouts,
    pub captures: Vec<Vec<u8>>,
}

pub fn backgrounds_fixture() -> Result<BackgroundFixture> {
    use peitho_core::export::measured::{
        measure::validate_measurement, test_support::CapturePlanTestExt, ImageBytes,
    };

    const LAYOUT: &str = r#"<section>
<span class="static">Static layout text</span>
<slot name="title" accepts="inline" arity="1"></slot>
<slot name="body" accepts="blocks" arity="1"></slot>
<slot name="image" accepts="image" arity="1"></slot>
</section>"#;
    let captures = vec![
        background_png(false, [238, 246, 255, 255])?,
        background_png(true, [238, 246, 255, 255])?,
        background_png(false, [255, 236, 210, 255])?,
        background_png(false, [255, 236, 210, 255])?,
    ];
    let image = m::image_src("native.png");
    let mut source = String::new();
    let mut pages = Vec::new();
    for (index, (layout, key)) in [
        ("captured", "background-first"),
        ("captured", "background-equivalent"),
        ("captured", "background-override"),
        ("other", "background-other"),
    ]
    .into_iter()
    .enumerate()
    {
        if index > 0 {
            source.push_str("\n---\n\n");
        }
        source.push_str(&format!("<!-- {{\"layout\":\"{layout}\",\"key\":\"{key}\"}} -->\n# {key}\n\nEditable content.\n\n![Native picture](native.png)\n"));
        let mut title = m::fragment("title:0", m::text(key));
        title["rect"] = json!({"x":40,"y":100,"w":800,"h":50});
        let mut text = m::fragment("body:0", m::text("Editable content."));
        text["rect"] = json!({"x":40,"y":220,"w":600,"h":60});
        // This paint is native and must stay below its text.
        text["box"]["fill"] = m::color(255, 255, 255, 1.0);
        text["decorations"] = json!([{"radiusPx":0,"rect":{"x":40,"y":275,"w":600,"h":2},
            "fill":m::color(0,100,180,1.0),"border":null}]);
        let mut picture = m::fragment(
            "image:0",
            json!({"kind":"picture","src":image,
            "crop":null,"cornerRadius":{"px":0},"opacity":1.0}),
        );
        picture["rect"] = json!({"x":900,"y":400,"w":320,"h":180});
        // The capture already owns the picture border and shadow.
        picture["box"] = json!({"fill":null,"border":{"color":m::color(0,0,0,1.0),
            "widthPx":4},"radiusPx":0,"ownership":"background"});
        let slot = |name, fragment: Value| {
            let frame = fragment["rect"].clone();
            let mut slot = m::slot(name, vec![fragment]);
            slot["frame"] = frame;
            slot
        };
        pages.push(
            json!({"key":key,"step":0,"pageNumber":null,"rootStyle":m::root_style(),
            "slots":[slot("title",title),slot("body",text),slot("image",picture)]}),
        );
    }
    let deck = m::render_with_layout_sources(&source,
        ".static { position: absolute; top: 20px; } img { border: 4px solid black; box-shadow: 8px 8px 4px #777; }",
        &[("captured", LAYOUT), ("other", LAYOUT)]);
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
    for (index, key) in [
        "background-first",
        "background-equivalent",
        "background-override",
        "background-other",
    ]
    .into_iter()
    .enumerate()
    {
        let background = results
            .backgrounds
            .iter_mut()
            .find(|(id, _)| id.key == key)
            .unwrap()
            .1;
        background.png =
            peitho_core::export::measured::capture::PngImage::decode(captures[index].clone())?;
        background.diagnostics.clear();
    }
    let captured = plan.complete(results)?;
    let (derived, _) = peitho_core::export::measured::test_support::derive(&captured)?;
    let images = ImageBytes::load(&captured, m::read_image_bytes)?;
    Ok(BackgroundFixture {
        output: text_package_from(&images)?,
        derived,
        captures,
    })
}

pub fn step_backgrounds_fixture() -> Result<BackgroundFixture> {
    use peitho_core::export::measured::{
        capture::PngImage, measure::validate_measurement, test_support::CapturePlanTestExt,
        ImageBytes,
    };

    let deck = m::render(
        "---\npublic_reveal: steps\n---\n# Background steps\n\nBase.\n\n::: {reveal}\n\nFirst.\n\n:::\n\n::: {reveal}\n\nSecond.\n\n:::\n",
    );
    let pages = (0..=2)
        .map(|step| {
            let body = ["Base.", "First.", "Second."][..=step]
                .iter()
                .enumerate()
                .map(|(index, text)| m::fragment(&format!("body:{index}"), m::text(text)))
                .collect();
            m::page("background-steps", step, body, vec![])
        })
        .collect();
    let captures = vec![
        m::capture_png_color(1280, 720, false, [255, 236, 210, 255])
            .bytes()
            .to_vec(),
        m::capture_png_color(1280, 720, false, [238, 246, 255, 255])
            .bytes()
            .to_vec(),
    ];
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
    for (id, background) in &mut results.backgrounds {
        background.png = PngImage::decode(captures[usize::from(id.step > 0)].clone())?;
        background.diagnostics.clear();
    }
    let captured = plan.complete(results)?;
    let (derived, _) = peitho_core::export::measured::test_support::derive(&captured)?;
    let images = ImageBytes::load(&captured, m::read_image_bytes)?;
    Ok(BackgroundFixture {
        output: text_package_from(&images)?,
        derived,
        captures,
    })
}

fn background_png(rgba: bool, color: [u8; 4]) -> Result<Vec<u8>> {
    let channels = if rgba { 4 } else { 3 };
    let mut pixels = color[..channels].repeat(1280 * 720);
    let mut rect = |x: usize, y: usize, w: usize, h: usize, color: [u8; 3]| {
        for y in y..y + h {
            for x in x..x + w {
                pixels[(y * 1280 + x) * channels..(y * 1280 + x) * channels + 3]
                    .copy_from_slice(&color);
            }
        }
    };
    // A small bitmap STATIC label is part of the capture, never editable text.
    for (column, glyph) in [
        [14, 16, 16, 14, 1, 1, 30],
        [31, 4, 4, 4, 4, 4, 4],
        [14, 17, 17, 31, 17, 17, 17],
        [31, 4, 4, 4, 4, 4, 4],
        [14, 4, 4, 4, 4, 4, 14],
        [14, 17, 16, 16, 16, 17, 14],
    ]
    .into_iter()
    .enumerate()
    {
        for (row, bits) in glyph.into_iter().enumerate() {
            for bit in 0..5 {
                if bits & (1 << (4 - bit)) != 0 {
                    rect(40 + column * 36 + bit * 6, 20 + row * 6, 6, 6, [20, 40, 60]);
                }
            }
        }
    }
    // Border and shadow only: the editable image itself is absent from capture.
    rect(904, 404, 328, 188, [119; 3]);
    rect(896, 396, 328, 188, [0; 3]);
    rect(900, 400, 320, 180, color[..3].try_into()?);
    let mut bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut bytes, 1280, 720);
        encoder.set_color(if rgba {
            png::ColorType::Rgba
        } else {
            png::ColorType::Rgb
        });
        encoder.set_depth(png::BitDepth::Eight);
        encoder.write_header()?.write_image_data(&pixels)?;
    }
    Ok(bytes)
}

fn background_grid_png(width: u32, height: u32, alternate: bool) -> Result<Vec<u8>> {
    let mut pixels = Vec::with_capacity((width * height * 3) as usize);
    for y in 0..height {
        for x in 0..width {
            let sx = x * 960 / width;
            let sy = y * 540 / height;
            let cell = (sy * 4 / 540) * 8 + sx * 8 / 960;
            let color = if sx < 4 || sy < 4 || sx >= 956 || sy >= 536 {
                [0, 0, 0]
            } else if sx < 80 && sy < 80 {
                [255, 0, 0]
            } else if sx >= 880 && sy < 80 {
                [0, 255, 0]
            } else if sx < 80 && sy >= 460 {
                [0, 0, 255]
            } else if sx >= 880 && sy >= 460 {
                [255, 255, 0]
            } else {
                [
                    ((cell * 73 + 40) % 256) as u8,
                    ((cell * 109 + 80) % 256) as u8,
                    ((cell * 151 + 120) % 256) as u8,
                ]
            };
            pixels.extend_from_slice(&if alternate {
                [color[2], color[0], color[1]]
            } else {
                color
            });
        }
    }
    let mut bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut bytes, width, height);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.write_header()?.write_image_data(&pixels)?;
    }
    Ok(bytes)
}

pub fn background_probe_package() -> Result<Vec<u8>> {
    use peitho_core::export::measured::design::PngBytes;

    Ok(peitho_core::keyx::test_support::background_property_probe(
        [
            PngBytes::new(background_grid_png(960, 540, false)?)?,
            PngBytes::new(background_grid_png(960, 540, true)?)?,
            PngBytes::new(background_grid_png(1920, 1080, false)?)?,
            PngBytes::new(background_grid_png(480, 270, false)?)?,
        ],
    )?)
}

pub fn append_background_probes(bytes: &[u8]) -> Result<Vec<u8>> {
    use std::collections::BTreeMap;
    let output = background_probe_package()?;
    let production = KeyxPackage::read(&output)?;
    let mut archive = ZipArchive::new(Cursor::new(bytes))?;
    let mut main: Value = serde_json::from_reader(archive.by_name("main.json")?)?;
    let mut resources = ZipArchive::new(Cursor::new(&output))?;
    let mut names = BTreeMap::new();
    let mut data = BTreeMap::new();
    for index in 0..resources.len() {
        let mut entry = resources.by_index(index)?;
        if let Some(filename) = entry.name().strip_prefix("Data/") {
            let imported = format!("background-probe-{filename}");
            names.insert(filename.to_owned(), imported.clone());
            let mut bytes = Vec::new();
            entry.read_to_end(&mut bytes)?;
            data.insert(format!("Data/{imported}"), bytes);
        }
    }
    let image_layout = "background-probe-image-layout";
    let solid_layout = "background-probe-solid-layout";
    let mut image_background =
        production.layout_named("background-image-probe")?["background"].clone();
    pictures::rebase_resources(&mut image_background, &names)?;
    let solid = production.layout_named("background-solid-probe")?["background"].clone();
    for (identifier, name, background) in [
        (image_layout, "background-probe-image", &image_background),
        (solid_layout, "background-probe-solid", &solid),
    ] {
        main["theme"]["slide_layouts"].as_array_mut().unwrap().push(
            json!({"identifier":identifier,"name":name,"background":background,"contents":[]}),
        );
    }
    // Reuse an existing label preset so presets.json remains byte-identical.
    let template = main["slides"][128]["contents"][0].clone();
    for (index, name) in BACKGROUND_PROBES.into_iter().enumerate() {
        let mut label = template.clone();
        label["object"]["textbox"]["text"]["paragraphs"][0]["contents"][0]["run"]["string"] =
            json!(name);
        let mut slide = json!({"identifier":format!("background-probe-slide-{}",160+index),
            "layout":if index == 2 {solid_layout} else {image_layout},"contents":[label]});
        if let Some(background) = production.main["slides"][index].get("background") {
            let mut background = background.clone();
            pictures::rebase_resources(&mut background, &names)?;
            slide["background"] = background;
        }
        if (4..8).contains(&index) {
            let mut background = image_background.clone();
            let technique = ["natural_size", "scale_to_fill", "scale_to_fit", "tile"][index - 4];
            background["standard"]["image"]["technique"] = json!(technique);
            if matches!(technique, "natural_size" | "tile") {
                background["standard"]["image"]["scale_percent"] = json!(100);
            }
            slide["background"] = background;
        }
        main["slides"].as_array_mut().unwrap().push(slide);
    }
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for index in 0..archive.len() {
        let entry = archive.by_index(index)?;
        if entry.name() == "main.json" {
            let options = SimpleFileOptions::default()
                .compression_method(entry.compression())
                .last_modified_time(entry.last_modified().unwrap_or_default())
                .unix_permissions(entry.unix_mode().unwrap_or(0o644));
            zip.start_file(entry.name(), options)?;
            serde_json::to_writer(&mut zip, &main)?;
        } else {
            zip.raw_copy_file(entry)?;
        }
    }
    for (name, bytes) in data {
        zip.start_file(
            name,
            SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated)
                .compression_level(Some(6))
                .last_modified_time(zip::DateTime::default())
                .unix_permissions(0o644),
        )?;
        zip.write_all(&bytes)?;
    }
    Ok(zip.finish()?.into_inner())
}
