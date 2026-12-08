//! Raw package construction for probes, unavailable in production builds.
//!
//! A generative scope: neither this package nor any handle can escape it.
//!
//! A valid probe uses only handles minted inside the same build:
//!
//! ```
//! use peitho_core::keyx::test_support::{Package, SizePt};
//! let bytes = Package::build(SizePt::new(960.0, 540.0).unwrap(), |mut p| {
//!     let layout = p.add_layout("minimal").unwrap();
//!     p.add_slide(layout);
//!     p.finish()
//! }).unwrap();
//! assert!(bytes.starts_with(b"PK"));
//! ```
//!
//! A foreign-package layout is a compile error even if its ordinal matches:
//!
//! ```compile_fail
//! use peitho_core::keyx::test_support::{Package, SizePt};
//! let size = SizePt::new(960.0, 540.0).unwrap();
//! Package::build(size, |mut first| {
//!     let foreign = first.add_layout("first").unwrap();
//!     Package::build(size, |mut second| {
//!         second.add_slide(foreign);
//!     });
//! });
//! ```
//!
//! A text-box preset cannot stand in for a paragraph preset:
//!
//! ```compile_fail
//! use peitho_core::keyx::test_support::{Package, ParagraphStyle, RgbColor, SizePt, TextLayout};
//! Package::build(SizePt::new(960.0, 540.0).unwrap(), |mut p| {
//!     let ink = RgbColor::new(0.09, 0.09, 0.09).unwrap();
//!     let paragraph = p.add_paragraph_preset(ParagraphStyle::new("Helvetica-Bold", 42.0, true, ink).unwrap());
//!     let textbox = p.add_textbox_preset(paragraph, TextLayout::new(0.0, false).unwrap());
//!     p.add_textbox_preset(textbox, TextLayout::new(0.0, false).unwrap());
//! });
//! ```

pub use super::layout::LayoutError;
pub use super::model::{FramePt, InvalidValue, ParagraphStyle, RgbColor, SizePt, TextLayout};
pub use super::package::{
    DataRef, LayoutRef, MediaKind, Package, PackageError, ParagraphPreset, PlaceholderRef,
    PresetRef, SlideWriter, TextboxPreset,
};

use std::{fmt, sync::Arc};

use crate::pptx::{
    capture::CaptureDiagnostic,
    design::{PngBytes, TextStyle},
    layout::{ContentOverrides, PageOverrides, PicturePlacement, SlotGeometry, SlotGroup},
    measure::MeasurementLocation,
    ImageBytes, NativeImage,
};

use super::{
    layout::{self, BoundLayout},
    model::Text,
    text::{self, TextPresets},
};

#[derive(Debug)]
pub struct ProbeOutput {
    pub bytes: Vec<u8>,
    pub diagnostics: Vec<CaptureDiagnostic>,
}

#[derive(Debug)]
pub enum ProbeError {
    Package(PackageError),
    Layout(LayoutError),
    Fill {
        location: MeasurementLocation,
        source: Box<PackageError>,
    },
    MissingFrame {
        location: MeasurementLocation,
    },
    UnsupportedContent {
        location: MeasurementLocation,
        content: &'static str,
    },
}

impl fmt::Display for ProbeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Package(error) => error.fmt(f),
            Self::Layout(error) => error.fmt(f),
            Self::Fill { location, source } => write!(f, "{location}: {source}"),
            Self::MissingFrame { location } => write!(f, "{location}: text has no shape frame"),
            Self::UnsupportedContent { location, content } => write!(
                f,
                "{location}: {content} is outside the layout attachment probe"
            ),
        }
    }
}

impl std::error::Error for ProbeError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Package(error) => Some(error),
            Self::Layout(error) => Some(error),
            Self::Fill { source, .. } => Some(source.as_ref()),
            _ => None,
        }
    }
}

impl From<PackageError> for ProbeError {
    fn from(error: PackageError) -> Self {
        Self::Package(error)
    }
}
impl From<InvalidValue> for ProbeError {
    fn from(error: InvalidValue) -> Self {
        Self::Package(error.into())
    }
}

impl From<LayoutError> for ProbeError {
    fn from(error: LayoutError) -> Self {
        Self::Layout(error)
    }
}

impl From<text::UnsupportedContent> for ProbeError {
    fn from(error: text::UnsupportedContent) -> Self {
        Self::UnsupportedContent {
            location: error.location,
            content: error.content,
        }
    }
}

/// Task 4 attachment probe over one sealed derivation. It is deliberately not
/// the production exporter; unsupported content fails with its source location.
pub fn layout_probe(
    images: &ImageBytes,
    placeholder_png: &PngBytes,
) -> Result<ProbeOutput, ProbeError> {
    let (bytes, diagnostics) = layout::emit(
        images,
        placeholder_png,
        |mut package, design, pages| -> Result<_, ProbeError> {
            let mut root_preset = None;
            for (layout, page) in pages {
                emit_layout_probe(
                    &mut package,
                    layout,
                    page,
                    design.root_style(),
                    &mut root_preset,
                )?;
            }
            Ok((package.finish()?, Vec::new()))
        },
    )?;
    Ok(ProbeOutput { bytes, diagnostics })
}

/// Isolated Measurement 1 inputs. This raw construction seam is feature-gated,
/// and is never an alternate product export path or a source of derived values.
pub fn text_property_probe() -> Result<Vec<u8>, ProbeError> {
    use super::model::{
        Finite, ParagraphLineSpacing, PlaceholderDefinition, PlaceholderInfo, PlaceholderKind,
    };
    use std::io::{Cursor, Write};

    use serde_json::Value;
    use zip::{write::SimpleFileOptions, ZipArchive, ZipWriter};

    // These alternatives describe wire mutations of measurement controls,
    // never construction options for production text objects.
    #[derive(Clone, Copy, serde::Serialize)]
    #[serde(rename_all = "snake_case")]
    enum ProbeVerticalAlignment {
        Top,
        Center,
        Bottom,
    }

    #[derive(Clone, Copy)]
    enum ProbeGeometry {
        RepeatLayout,
        Override(FramePt),
        Omitted,
    }
    #[derive(Clone, Copy)]
    enum ProbeText {
        Common,
        Separated(char),
        Bold,
        Size,
        Font,
        Mixed,
        Hanging,
        Tracking,
        Wrapping,
        Aligned,
    }
    use crate::pptx::design::{
        Bullet, FontPair, FontSize, LetterSpacing, LineSpacing, ParagraphIndent, TextAlignment,
        TextSpacing, Typeface,
    };

    #[derive(Clone)]
    struct Case {
        name: &'static str,
        padding: [f64; 4],
        vertical: ProbeVerticalAlignment,
        shrink: bool,
        space_before: u32,
        second_space_before: Option<u32>,
        line_pitch: u32,
        width: f64,
        height: f64,
        family: &'static str,
        bold: bool,
        italic: bool,
        alignment: TextAlignment,
        tracking: Option<Finite>,
        right_indent: Option<Finite>,
        layout_frame: Option<FramePt>,
        slide_geometry: ProbeGeometry,
        user: bool,
        relative_line_spacing: Option<f64>,
        text: ProbeText,
    }
    let base = Case {
        name: "baseline",
        padding: [0.0; 4],
        vertical: ProbeVerticalAlignment::Top,
        shrink: false,
        space_before: 0,
        second_space_before: None,
        line_pitch: 3000,
        width: 852.0,
        height: 240.0,
        family: "Helvetica",
        bold: false,
        italic: false,
        alignment: TextAlignment::Left,
        tracking: None,
        right_indent: None,
        layout_frame: None,
        slide_geometry: ProbeGeometry::RepeatLayout,
        user: false,
        relative_line_spacing: None,
        text: ProbeText::Common,
    };
    let mut cases = vec![base.clone()];
    for (edge, name) in [
        "padding-left-12",
        "padding-top-12",
        "padding-right-12",
        "padding-bottom-12",
    ]
    .into_iter()
    .enumerate()
    {
        let mut case = Case {
            name,
            ..base.clone()
        };
        case.padding[edge] = 12.0;
        cases.push(case);
    }
    for (name, vertical) in [
        ("vertical-center", ProbeVerticalAlignment::Center),
        ("vertical-bottom", ProbeVerticalAlignment::Bottom),
    ] {
        cases.push(Case {
            name,
            vertical,
            ..base.clone()
        });
    }
    cases.extend([
        Case {
            name: "shrink-on",
            shrink: true,
            ..base.clone()
        },
        Case {
            name: "space-before-18",
            space_before: 1800,
            ..base.clone()
        },
        Case {
            name: "space-before-second-18",
            second_space_before: Some(1800),
            ..base.clone()
        },
        Case {
            name: "line-pitch-48",
            line_pitch: 4800,
            ..base.clone()
        },
        Case {
            name: "wrapped-width-240",
            width: 240.0,
            ..base.clone()
        },
        Case {
            name: "too-small-shrink-off",
            height: 24.0,
            ..base.clone()
        },
        Case {
            name: "too-small-shrink-on",
            height: 24.0,
            shrink: true,
            ..base.clone()
        },
    ]);
    for (family, names) in [
        (
            "Helvetica",
            [
                "helvetica-regular",
                "helvetica-bold",
                "helvetica-italic",
                "helvetica-bold-italic",
            ],
        ),
        (
            "Hiragino Sans",
            [
                "hiragino-regular",
                "hiragino-bold",
                "hiragino-italic",
                "hiragino-bold-italic",
            ],
        ),
    ] {
        for (name, (bold, italic)) in
            names
                .into_iter()
                .zip([(false, false), (true, false), (false, true), (true, true)])
        {
            cases.push(Case {
                name,
                family,
                bold,
                italic,
                ..base.clone()
            });
        }
    }
    // Keep the original 22 cases in their measured order. The new cases use
    // 24 pt boxes unless the requested probe explicitly supplies another height.
    let small = Case {
        height: 24.0,
        ..base.clone()
    };
    let small_valid = FramePt::new(54.0, 96.0, 852.0, 24.0)?
        .with_width_valid(true)
        .with_height_valid(true);
    let small_invalid = small_valid.with_height_valid(false);
    let full_valid = FramePt::new(54.0, 96.0, 852.0, 240.0)?
        .with_width_valid(true)
        .with_height_valid(true);
    let width_invalid = FramePt::new(54.0, 96.0, 240.0, 240.0)?
        .with_width_valid(false)
        .with_height_valid(true);
    cases.extend([
        Case {
            name: "small-height-invalid",
            layout_frame: Some(full_valid),
            slide_geometry: ProbeGeometry::Override(small_invalid),
            ..small.clone()
        },
        Case {
            name: "small-height-invalid-layout-too",
            layout_frame: Some(small_invalid),
            ..small.clone()
        },
        Case {
            name: "small-height-invalid-center",
            layout_frame: Some(small_invalid),
            vertical: ProbeVerticalAlignment::Center,
            ..small.clone()
        },
        Case {
            name: "small-height-invalid-bottom",
            layout_frame: Some(small_invalid),
            vertical: ProbeVerticalAlignment::Bottom,
            ..small.clone()
        },
        Case {
            name: "small-user-height-invalid",
            layout_frame: Some(small_invalid),
            user: true,
            ..small.clone()
        },
        Case {
            name: "inherit-geometry",
            layout_frame: Some(small_valid),
            slide_geometry: ProbeGeometry::Omitted,
            ..small.clone()
        },
        Case {
            name: "inherit-geometry-layout-invalid",
            layout_frame: Some(small_invalid),
            slide_geometry: ProbeGeometry::Omitted,
            ..small.clone()
        },
        Case {
            name: "width-invalid",
            layout_frame: Some(width_invalid),
            width: 240.0,
            height: 240.0,
            ..small.clone()
        },
        Case {
            name: "padding-right-12-wrapped",
            width: 240.0,
            layout_frame: Some(FramePt::new(54.0, 96.0, 240.0, 240.0)?.with_height_valid(true)),
            padding: [0.0, 0.0, 12.0, 0.0],
            ..small.clone()
        },
        Case {
            name: "padding-bottom-12-bottom",
            layout_frame: Some(FramePt::new(54.0, 96.0, 852.0, 240.0)?.with_height_valid(true)),
            vertical: ProbeVerticalAlignment::Bottom,
            padding: [0.0, 0.0, 0.0, 12.0],
            ..small.clone()
        },
        Case {
            name: "para-override-with-preset",
            layout_frame: Some(FramePt::new(54.0, 96.0, 852.0, 240.0)?.with_height_valid(true)),
            second_space_before: Some(1800),
            ..small.clone()
        },
        Case {
            name: "relative-line-spacing-1",
            layout_frame: Some(FramePt::new(54.0, 96.0, 852.0, 240.0)?.with_height_valid(true)),
            relative_line_spacing: Some(1.0),
            ..small.clone()
        },
        Case {
            name: "relative-line-spacing-1.25",
            layout_frame: Some(FramePt::new(54.0, 96.0, 852.0, 240.0)?.with_height_valid(true)),
            relative_line_spacing: Some(1.25),
            ..small
        },
    ]);
    cases.extend([
        Case {
            name: "family-times-new-roman",
            family: "Times New Roman",
            ..base.clone()
        },
        Case {
            name: "family-times-new-roman-bold",
            family: "Times New Roman",
            bold: true,
            ..base.clone()
        },
        Case {
            name: "family-times-new-roman-italic",
            family: "Times New Roman",
            italic: true,
            ..base.clone()
        },
        Case {
            name: "family-courier-new-bold",
            family: "Courier New",
            bold: true,
            ..base.clone()
        },
        Case {
            name: "family-hiragino-mincho-bold",
            family: "Hiragino Mincho ProN",
            bold: true,
            ..base.clone()
        },
        Case {
            name: "family-missing",
            family: "Peitho Missing Family",
            ..base.clone()
        },
        Case {
            name: "run-newline",
            space_before: 1800,
            text: ProbeText::Separated('\n'),
            ..base.clone()
        },
        Case {
            name: "run-sparse-bold",
            text: ProbeText::Bold,
            ..base.clone()
        },
        Case {
            name: "run-sparse-size",
            text: ProbeText::Size,
            ..base.clone()
        },
        Case {
            name: "run-sparse-font",
            text: ProbeText::Font,
            ..base.clone()
        },
        Case {
            name: "mixed-script-helvetica",
            text: ProbeText::Mixed,
            ..base.clone()
        },
        Case {
            name: "list-free-hanging",
            width: 240.0,
            text: ProbeText::Hanging,
            ..base.clone()
        },
        Case {
            name: "run-line-separator",
            space_before: 1800,
            text: ProbeText::Separated('\u{2028}'),
            ..base.clone()
        },
        Case {
            name: "run-vertical-tab",
            space_before: 1800,
            text: ProbeText::Separated('\u{000B}'),
            ..base.clone()
        },
        Case {
            name: "tracking-0.1",
            tracking: Some(Finite::hundredths(10)),
            text: ProbeText::Tracking,
            ..base.clone()
        },
        Case {
            name: "right-indent-100",
            right_indent: Some(Finite::hundredths(10000)),
            text: ProbeText::Wrapping,
            ..base.clone()
        },
        Case {
            name: "align-center",
            alignment: TextAlignment::Center,
            text: ProbeText::Aligned,
            ..base.clone()
        },
        Case {
            name: "align-right",
            alignment: TextAlignment::Right,
            text: ProbeText::Aligned,
            ..base.clone()
        },
        Case {
            name: "align-justified",
            alignment: TextAlignment::Justify,
            text: ProbeText::Wrapping,
            ..base
        },
    ]);
    let probe_cases = cases.clone();
    let mut paragraph_properties = Vec::new();
    let bytes = Package::build(
        SizePt::new(960.0, 540.0)?,
        |mut package| -> Result<_, ProbeError> {
            for (index, case) in cases.into_iter().enumerate() {
                let fonts = FontPair {
                    latin: Typeface::new(case.family).expect("fixed probe family"),
                    east_asian: Typeface::new(case.family).expect("fixed probe family"),
                };
                let style = TextStyle {
                    fonts,
                    font_size: FontSize::new(2400).expect("24 pt probe"),
                    letter_spacing: LetterSpacing::new(0).expect("zero probe tracking"),
                    color: crate::pptx::design::RgbColor::new(17, 34, 51),
                    bold: case.bold,
                    italic: case.italic,
                    alignment: case.alignment,
                    line_spacing: LineSpacing::new(case.line_pitch).expect("fixed probe pitch"),
                    space_before: TextSpacing::new(case.space_before).expect("fixed probe spacing"),
                    indent: ParagraphIndent::default(),
                    bullet: Bullet::None,
                    bullet_color: None,
                };
                let mut paragraph_style = text::paragraph_style(&style);
                if let Some(tracking) = case.tracking {
                    paragraph_style
                        .character_properties
                        .as_mut()
                        .expect("probe character properties")
                        .tracking = tracking.into();
                }
                paragraph_style.right_indent = case.right_indent.into();
                if let Some(multiplier) = case.relative_line_spacing {
                    paragraph_style.line_spacing =
                        ParagraphLineSpacing::relative(multiplier)?.into();
                }
                paragraph_properties.push(paragraph_style.clone());
                let paragraph = package.add_paragraph_preset(paragraph_style);
                let textbox = package.add_textbox_preset(
                    paragraph,
                    TextLayout::with_edges(case.padding, case.shrink)?,
                );
                let layout = package.add_layout(case.name)?;
                let frame =
                    case.layout_frame
                        .unwrap_or(FramePt::new(54.0, 96.0, case.width, case.height)?);
                let sample = "Agjp WXYZ 0123456789 / 日本語 あいうえお 漢字";
                let contents = if index < 22 {
                    Text::paragraphs(
                        textbox,
                        [
                            format!("{}\n{sample}", case.name),
                            format!("Second paragraph: {sample}"),
                        ],
                    )
                } else {
                    Text::paragraphs(
                        textbox,
                        [
                            case.name.to_owned(),
                            sample.to_owned(),
                            format!("Second paragraph: {sample}"),
                        ],
                    )
                };
                if case.user {
                    package.add_slide(layout).add_textbox(frame, contents);
                } else {
                    let placeholder = package.add_text_placeholder(
                        layout,
                        textbox,
                        frame,
                        PlaceholderInfo::Defined(PlaceholderDefinition {
                            kind: PlaceholderKind::Title,
                        }),
                        case.name,
                    )?;
                    package.add_slide(layout).fill_text_at(
                        placeholder,
                        match case.slide_geometry {
                            ProbeGeometry::Override(frame) => Some(frame),
                            ProbeGeometry::RepeatLayout | ProbeGeometry::Omitted => None,
                        },
                        contents,
                    )?;
                }
            }
            Ok(package.finish()?)
        },
    )?;

    fn restore_probe_controls(
        bytes: &[u8],
        cases: &[Case],
        paragraph_properties: &[ParagraphStyle],
    ) -> Result<Vec<u8>, PackageError> {
        const WRAPPING_TEXT: &str = concat!(
            "Letters and words keep this paragraph long enough to wrap in the measured text column. ",
            "Its repeated sentences make alignment, justification and the right margin visible on several lines. ",
            "The quick brown fox jumps over the lazy dog while another line continues across the slide. ",
            "The final sentence leaves a short last line so the alignment difference remains easy to see."
        );
        let mut archive = ZipArchive::new(Cursor::new(bytes))?;
        let mut main: Value = serde_json::from_reader(archive.by_name("main.json")?)?;
        let mut presets: Value = serde_json::from_reader(archive.by_name("presets.json")?)?;
        for (index, case) in cases.iter().enumerate() {
            let frame =
                case.layout_frame
                    .unwrap_or(FramePt::new(54.0, 96.0, case.width, case.height)?);
            let textbox = &mut main["slides"][index]["contents"][0]["object"]["textbox"];
            let box_id = textbox["preset_identifier"].clone();
            // Preserve fixed-height and width-invalid controls. Missing geometry
            // is deliberately created only by this test-side wire mutation.
            match case.slide_geometry {
                ProbeGeometry::RepeatLayout => textbox["geometry"] = serde_json::to_value(frame)?,
                ProbeGeometry::Override(frame) => {
                    textbox["geometry"] = serde_json::to_value(frame)?
                }
                ProbeGeometry::Omitted => {
                    textbox
                        .as_object_mut()
                        .expect("probe textbox")
                        .remove("geometry");
                }
            }
            if !case.user {
                main["theme"]["slide_layouts"][index]["contents"][0]["object"]["textbox"]
                    ["geometry"] = serde_json::to_value(frame)?;
            }
            let presets = presets.as_array_mut().expect("registered probe presets");
            let box_preset = presets
                .iter_mut()
                .find(|p| p["identifier"] == box_id)
                .expect("registered box preset");
            let paragraph_id =
                box_preset["properties"]["paragraph_properties"]["preset_identifier"].clone();
            if let Some(space) = case.second_space_before {
                main["slides"][index]["contents"][0]["object"]["textbox"]["text"]["paragraphs"]
                    [1]["style"] = serde_json::json!({"preset_identifier":paragraph_id,"space_before":Finite::hundredths(space)});
            }
            let run = |string: &str| serde_json::json!({"run":{"string":string}});
            let paragraphs = match case.text {
                ProbeText::Common => None,
                ProbeText::Separated(separator) => {
                    let first = format!("first line{separator}second line");
                    Some(serde_json::json!([
                        {"contents":[run(&first)]},
                        {"contents":[run("third paragraph")]}
                    ]))
                }
                ProbeText::Bold | ProbeText::Size => {
                    let delta = match case.text {
                        ProbeText::Bold => serde_json::json!({"bold":true}),
                        _ => serde_json::json!({"font_size":36.0}),
                    };
                    Some(
                        serde_json::json!([{"contents":[run("plain "),{"run":{"string":"bold","style":delta}},run(" plain")]}]),
                    )
                }
                ProbeText::Font => Some(
                    serde_json::json!([{"contents":[run("Latin "),{"run":{"string":"日本語","style":{"font_name":"Hiragino Mincho ProN"}}}]}]),
                ),
                ProbeText::Mixed => {
                    Some(serde_json::json!([{"contents":[run("Latin 日本語 Latin")]}]))
                }
                ProbeText::Hanging => Some(serde_json::json!([{
                    "contents":[run("A list-free hanging paragraph wraps across several lines so its first line starts at 6 pt and following lines start at 18 pt, without any list marker.")],
                    "style":{"preset_identifier":paragraph_id,"left_indent":18.0,"first_line_indent":6.0}
                }])),
                ProbeText::Tracking => Some(serde_json::json!([
                    {"contents":[run("Tracking AAAAAAAAAA")]},
                    {"contents":[{"run":{"string":"Tracking AAAAAAAAAA","style":{"tracking":0.0}}}]}
                ])),
                ProbeText::Wrapping => Some(serde_json::json!([
                    {"contents":[run(&format!("{}: {WRAPPING_TEXT}", case.name))]}
                ])),
                ProbeText::Aligned => Some(serde_json::json!([
                    {"contents":[run(&format!("{}: short line", case.name))]},
                    {"contents":[run(&format!("{}: {WRAPPING_TEXT}", case.name))]}
                ])),
            };
            if let Some(paragraphs) = paragraphs {
                main["slides"][index]["contents"][0]["object"]["textbox"]["text"]["paragraphs"] =
                    paragraphs;
            }
            box_preset["properties"]["layout_properties"]["vertical_alignment"] =
                serde_json::to_value(case.vertical)?;
            // Keep the typed values when editing preset JSON: parsing and
            // reserializing a color must not round the measured control's RGB.
            let paragraph = presets
                .iter_mut()
                .find(|p| p["identifier"] == paragraph_id)
                .expect("registered paragraph preset");
            paragraph["properties"] = serde_json::to_value(&paragraph_properties[index])?;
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
                    std::io::copy(&mut entry, &mut output).map_err(zip::result::ZipError::Io)?;
                }
            }
        }
        output.flush().map_err(zip::result::ZipError::Io)?;
        Ok(output.finish()?.into_inner())
    }

    Ok(restore_probe_controls(
        &bytes,
        &probe_cases,
        &paragraph_properties,
    )?)
}

enum ProbeObject<'package> {
    Text {
        placeholder: Option<PlaceholderRef<'package>>,
        frame: Option<FramePt>,
        text: Text<'package>,
    },
    Image {
        placeholder: Option<PlaceholderRef<'package>>,
        frame: Option<FramePt>,
        data: DataRef<'package>,
    },
}

fn text_frame(
    geometry: SlotGeometry,
    location: &MeasurementLocation,
) -> Result<Option<FramePt>, ProbeError> {
    match geometry {
        SlotGeometry::Inherited => Ok(None),
        SlotGeometry::Override(rect) => Ok(Some(layout::frame(rect)?)),
        SlotGeometry::NoFrame | SlotGeometry::NoPlaceholder | SlotGeometry::Content => {
            Err(ProbeError::MissingFrame {
                location: location.clone(),
            })
        }
    }
}

fn emit_layout_probe<'package>(
    package: &mut Package<'package>,
    layout: &BoundLayout<'package>,
    page: &PageOverrides<Arc<NativeImage>>,
    root_style: &TextStyle,
    root_preset: &mut Option<TextPresets<'package>>,
) -> Result<(), ProbeError> {
    for (unsupported, content) in [
        (page.background().is_some(), "page background overrides"),
        (page.page_number().is_some(), "page numbers"),
        (page.notes().is_some(), "speaker notes"),
    ] {
        if unsupported {
            return Err(ProbeError::UnsupportedContent {
                location: page.page().location(),
                content,
            });
        }
    }
    // Match the PPTX decoration walk before any group can be skipped or emitted.
    for slot in page.slots() {
        for group in slot.groups() {
            for fragment in group.text_fragments() {
                text::ensure_fragment_supported(fragment)?;
            }
            if let Some(fragment) = group.content_fragment() {
                text::ensure_fragment_supported(fragment)?;
            }
        }
    }
    let mut objects = Vec::new();
    for slot in page.slots() {
        let location = MeasurementLocation::Slot {
            key: page.page().key.clone(),
            step: page.page().step,
            slot: slot.name().as_str().into(),
        };
        for group in slot.groups() {
            match group {
                SlotGroup::Placeholder { fragments } => {
                    if fragments
                        .iter()
                        .all(|fragment| fragment.content().paragraphs().is_empty())
                        && slot.geometry() == SlotGeometry::NoPlaceholder
                    {
                        continue;
                    }
                    let frame = text_frame(slot.geometry(), &location)?;
                    let (placeholder, presets) = layout.text_placeholder(slot.name(), &location)?;
                    objects.push((
                        location.clone(),
                        ProbeObject::Text {
                            placeholder: Some(placeholder),
                            frame,
                            text: text::emit(package, presets, fragments)?,
                        },
                    ));
                }
                SlotGroup::TextBox { fragments, frame } => {
                    if root_preset.is_none() {
                        *root_preset = Some(TextPresets::root(package, root_style));
                    }
                    objects.push((
                        location.clone(),
                        ProbeObject::Text {
                            placeholder: None,
                            frame: Some(layout::frame(*frame)?),
                            text: text::emit(
                                package,
                                root_preset
                                    .as_ref()
                                    .expect("free text registered its root style"),
                                fragments,
                            )?,
                        },
                    ));
                }
                SlotGroup::EmptyText { .. } => (), // Explicit, positionless IR accounting.
                SlotGroup::Content { fragment } => match fragment.content() {
                    ContentOverrides::Picture {
                        src,
                        opacity,
                        crop,
                        corner,
                        picture,
                        ..
                    } => {
                        if opacity.get() != 100000 || crop.is_some() || corner.get() != 0 {
                            return Err(ProbeError::UnsupportedContent {
                                location: fragment.location().clone(),
                                content: "picture painting",
                            });
                        }
                        let (placeholder, rect) = match picture {
                            PicturePlacement::Placeholder { transform, .. } => (
                                Some(layout.placeholder(slot.name(), &location)?),
                                *transform,
                            ),
                            PicturePlacement::Free { frame, .. } => (None, Some(*frame)),
                        };
                        let kind = match src.kind() {
                            crate::pptx::package::MediaKind::Png => MediaKind::Png,
                            crate::pptx::package::MediaKind::Jpeg => MediaKind::Jpeg,
                            crate::pptx::package::MediaKind::Gif => MediaKind::Gif,
                        };
                        let data = package.add_data_resource(kind, src.bytes().to_vec());
                        objects.push((
                            fragment.location().clone(),
                            ProbeObject::Image {
                                placeholder,
                                frame: rect.map(layout::frame).transpose()?,
                                data,
                            },
                        ));
                    }
                    ContentOverrides::Table { .. } | ContentOverrides::Raster { .. } => {
                        return Err(ProbeError::UnsupportedContent {
                            location: fragment.location().clone(),
                            content: "table/raster content",
                        });
                    }
                },
            }
        }
    }
    let mut slide = package.add_slide(layout.reference());
    for (location, object) in objects {
        fill_probe_object(&mut slide, &location, object)?;
    }
    Ok(())
}

fn fill_probe_object<'package>(
    slide: &mut SlideWriter<'_, 'package>,
    location: &MeasurementLocation,
    object: ProbeObject<'package>,
) -> Result<(), ProbeError> {
    let located = |source| ProbeError::Fill {
        location: location.clone(),
        source: Box::new(source),
    };
    match object {
        ProbeObject::Text {
            placeholder: Some(placeholder),
            frame,
            text,
        } => slide
            .fill_text_at(placeholder, frame, text)
            .map_err(located)?,
        ProbeObject::Text {
            placeholder: None,
            frame,
            text,
        } => slide.add_textbox(
            frame.ok_or_else(|| ProbeError::MissingFrame {
                location: location.clone(),
            })?,
            text,
        ),
        ProbeObject::Image {
            placeholder: Some(placeholder),
            frame,
            data,
        } => slide
            .fill_image(placeholder, frame, data)
            .map_err(located)?,
        ProbeObject::Image {
            placeholder: None,
            frame,
            data,
        } => slide.add_image(
            frame.ok_or_else(|| ProbeError::MissingFrame {
                location: location.clone(),
            })?,
            data,
        ),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyx_probe_fill_failures_keep_fragment_context() {
        use super::super::model::PlaceholderInfo;
        let location = MeasurementLocation::Fragment {
            key: "slide".into(),
            step: 2,
            slot: "image".into(),
            fragment: "image:0".into(),
            line: Some(12),
        };
        Package::build(SizePt::new(960.0, 540.0).unwrap(), |mut package| {
            let first = package.add_layout("first").unwrap();
            let other = package.add_layout("other").unwrap();
            let data = package.add_data_resource(MediaKind::Png, Vec::new());
            let placeholder = package
                .add_image_placeholder(
                    first,
                    FramePt::new(10.0, 20.0, 30.0, 40.0).unwrap(),
                    data,
                    PlaceholderInfo::Tagged("image".into()),
                )
                .unwrap();
            let paragraph = package.add_paragraph_preset(ParagraphStyle::default());
            let text_preset = package.add_textbox_preset(paragraph, TextLayout::measured());
            let image = || ProbeObject::Image {
                placeholder: Some(placeholder),
                frame: None,
                data,
            };
            let mut foreign = package.add_slide(other);
            let error = fill_probe_object(&mut foreign, &location, image()).unwrap_err();
            assert!(
                matches!(&error, ProbeError::Fill { location: actual, source } if actual == &location && matches!(source.as_ref(), PackageError::ForeignLayoutPlaceholder))
            );
            assert!(error.to_string().starts_with(&format!("{location}: ")));
            let mut own = package.add_slide(first);
            let wrong = ProbeObject::Text {
                placeholder: Some(placeholder),
                frame: None,
                text: Text::single(text_preset, "wrong kind"),
            };
            let error = fill_probe_object(&mut own, &location, wrong).unwrap_err();
            assert!(
                matches!(&error, ProbeError::Fill { location: actual, source } if actual == &location && matches!(source.as_ref(), PackageError::WrongPlaceholderKind))
            );
            fill_probe_object(&mut own, &location, image()).unwrap();
            let error = fill_probe_object(&mut own, &location, image()).unwrap_err();
            assert!(
                matches!(&error, ProbeError::Fill { location: actual, source } if actual == &location && matches!(source.as_ref(), PackageError::PlaceholderAlreadyFilled))
            );
            assert_eq!(
                error.to_string(),
                format!("{location}: the slide's placeholder is already filled")
            );
        });
    }

    #[test]
    fn keyx_missing_text_frame_retains_the_slot_location() {
        let location = MeasurementLocation::Slot {
            key: "slide".into(),
            step: 2,
            slot: "zeta".into(),
        };
        for geometry in [
            SlotGeometry::NoFrame,
            SlotGeometry::NoPlaceholder,
            SlotGeometry::Content,
        ] {
            let error = text_frame(geometry, &location).unwrap_err();
            assert!(
                matches!(&error, ProbeError::MissingFrame { location: actual } if actual == &location)
            );
            assert_eq!(
                error.to_string(),
                "slide 'slide' step 2, slot 'zeta': text has no shape frame"
            );
        }
    }
}
