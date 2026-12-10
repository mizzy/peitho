//! Raw package construction for probes, unavailable in production builds.
//!
//! A generative scope: neither this package nor any handle can escape it.
//!
//! A valid probe uses only handles minted inside the same build:
//!
//! ```
//! use peitho_core::keyx::test_support::{Package, SizePt};
//! let bytes = Package::build(SizePt::new(960.0, 540.0).unwrap(), |mut p| {
//!     let layout = p.add_probe_layout("minimal").unwrap();
//!     p.add_slide(layout)?;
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
//!     let foreign = first.add_probe_layout("first").unwrap();
//!     Package::build(size, |mut second| {
//!         second.add_slide(foreign).unwrap();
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

pub use super::diagnostic::{
    AutomaticNumberingLostReason, CellPaddingRaise, CellPaddingRaisedToMinimum, CellSide,
    KeynoteDiagnostic, KeynoteDiagnosticKind,
};
pub use super::layout::LayoutError;
pub use super::model::{FramePt, InvalidValue, ParagraphStyle, RgbColor, SizePt, TextLayout};
pub use super::package::{
    DataRef, LayoutRef, MediaKind, Package, PackageError, ParagraphPreset, PlaceholderRef,
    PresetRef, Registrations, SlideWriter, TextboxPreset,
};
pub use super::slide::PageEmissionError as ProbeError;

/// Edit probe JSON while raw-copying every entry except main and changed presets.
pub fn edit_probe_json<E>(
    bytes: &[u8],
    edit: impl FnOnce(&mut serde_json::Value, &mut serde_json::Value) -> Result<(), E>,
) -> Result<Vec<u8>, E>
where
    E: From<PackageError>,
{
    use serde_json::Value;
    use std::io::Cursor;
    use zip::{write::SimpleFileOptions, ZipArchive, ZipWriter};

    let mut archive = ZipArchive::new(Cursor::new(bytes)).map_err(PackageError::from)?;
    let mut main: Value =
        serde_json::from_reader(archive.by_name("main.json").map_err(PackageError::from)?)
            .map_err(PackageError::from)?;
    let mut presets: Value = serde_json::from_reader(
        archive
            .by_name("presets.json")
            .map_err(PackageError::from)?,
    )
    .map_err(PackageError::from)?;
    let original_presets = presets.clone();
    edit(&mut main, &mut presets)?;
    let mut output = ZipWriter::new(Cursor::new(Vec::new()));
    for index in 0..archive.len() {
        let entry = archive.by_index(index).map_err(PackageError::from)?;
        let document = match entry.name() {
            "main.json" => Some(&main),
            "presets.json" if presets != original_presets => Some(&presets),
            _ => None,
        };
        if let Some(document) = document {
            output
                .start_file(
                    entry.name(),
                    SimpleFileOptions::default()
                        .compression_method(entry.compression())
                        .last_modified_time(entry.last_modified().unwrap_or_default())
                        .unix_permissions(entry.unix_mode().unwrap_or(0o644)),
                )
                .map_err(PackageError::from)?;
            serde_json::to_writer(&mut output, document).map_err(PackageError::from)?;
        } else {
            output.raw_copy_file(entry).map_err(PackageError::from)?;
        }
    }
    Ok(output.finish().map_err(PackageError::from)?.into_inner())
}

/// Isolated background controls use the completed typed model and registry.
/// Their arbitrary PNG sizes are independent of capture's integer device scale.
pub fn background_property_probe(
    pngs: [crate::pptx::design::PngBytes; 4],
) -> Result<Vec<u8>, PackageError> {
    use super::model::SlideBackground;
    Package::build(SizePt::new(960.0, 540.0)?, |mut package| {
        let [normal, alternate, large, small] =
            pngs.map(|png| package.registrations().add_png_resource(&png));
        let image_layout =
            package.add_layout("background-image-probe", SlideBackground::image(normal))?;
        let solid_layout = package.add_layout(
            "background-solid-probe",
            SlideBackground::solid(RgbColor::new(0.2, 0.4, 0.6)?),
        )?;
        for index in 0..10 {
            let mut slide = package.add_slide(if index == 2 {
                solid_layout
            } else {
                image_layout
            })?;
            match index {
                0 | 2 => {}
                1 => slide.set_background(alternate),
                3 => slide.set_solid_background_for_probe(RgbColor::new(0.9, 0.6, 0.2)?),
                4..=7 => slide.set_background(normal),
                8 => slide.set_background(large),
                9 => slide.set_background(small),
                _ => unreachable!("ten background controls"),
            }
        }
        package.finish()
    })
}

use crate::pptx::{capture::CaptureDiagnostic, design::TextStyle, ImageBytes};

use super::{model::Text, text};

/// The exhaustive production mapping includes this variant, which derivation's
/// measured marker vocabulary does not currently produce. Probe it explicitly.
pub fn decimal_paren_right_number_format() -> serde_json::Value {
    serde_json::to_value(text::list_number_format(
        crate::pptx::design::NumberingScheme::DecimalParenRight,
    ))
    .expect("number format contains only enum and boolean fields")
}

/// Exercise the production slide callback's capabilities from compile tests.
/// Registration and writing the current slide are allowed:
///
/// ```
/// use peitho_core::keyx::test_support::{with_slide, Package, SizePt, ParagraphStyle, TextLayout, FramePt, MediaKind};
/// Package::build(SizePt::new(960.0, 540.0).unwrap(), |mut p| {
///     let paragraph = p.add_paragraph_preset(ParagraphStyle::default());
///     let textbox = p.add_textbox_preset(paragraph, TextLayout::measured());
///     let layout = p.add_probe_layout("scoped").unwrap();
///     let title = p.add_title_placeholder(layout, textbox, FramePt::new(10.0, 20.0, 300.0, 80.0).unwrap()).unwrap();
///     with_slide(&mut p, layout, |registrations, slide| {
///         let paragraph = registrations.add_paragraph_preset(ParagraphStyle::default());
///         registrations.add_textbox_preset(paragraph, TextLayout::measured());
///         registrations.add_data_resource(MediaKind::Png, Vec::new());
///         slide.fill_text(title, "Text")
///     }).unwrap();
/// });
/// ```
///
/// A callback cannot add a layout:
///
/// ```compile_fail
/// use peitho_core::keyx::test_support::{with_slide, Package, PackageError, SizePt};
/// Package::build(SizePt::new(960.0, 540.0).unwrap(), |mut p| {
///     let layout = p.add_probe_layout("scoped").unwrap();
///     with_slide(&mut p, layout, |registrations, _| {
///         registrations.add_probe_layout("late")?;
///         Ok::<_, PackageError>(())
///     }).unwrap();
/// });
/// ```
///
/// A callback cannot add a placeholder after its snapshot was taken:
///
/// ```compile_fail
/// use peitho_core::keyx::test_support::{with_slide, Package, PackageError, SizePt, ParagraphStyle, TextLayout, FramePt};
/// Package::build(SizePt::new(960.0, 540.0).unwrap(), |mut p| {
///     let layout = p.add_probe_layout("scoped").unwrap();
///     with_slide(&mut p, layout, |registrations, _| {
///         let paragraph = registrations.add_paragraph_preset(ParagraphStyle::default());
///         let textbox = registrations.add_textbox_preset(paragraph, TextLayout::measured());
///         registrations.add_title_placeholder(layout, textbox, FramePt::new(10.0, 20.0, 300.0, 80.0).unwrap())?;
///         Ok::<_, PackageError>(())
///     }).unwrap();
/// });
/// ```
///
/// A callback cannot append another slide:
///
/// ```compile_fail
/// use peitho_core::keyx::test_support::{with_slide, Package, PackageError, SizePt};
/// Package::build(SizePt::new(960.0, 540.0).unwrap(), |mut p| {
///     let layout = p.add_probe_layout("scoped").unwrap();
///     with_slide(&mut p, layout, |registrations, _| {
///         registrations.add_slide(layout)?;
///         Ok::<_, PackageError>(())
///     }).unwrap();
/// });
/// ```
///
/// Nor can it recursively open another slide callback:
///
/// ```compile_fail
/// use peitho_core::keyx::test_support::{with_slide, Package, PackageError, SizePt};
/// Package::build(SizePt::new(960.0, 540.0).unwrap(), |mut p| {
///     let layout = p.add_probe_layout("scoped").unwrap();
///     with_slide(&mut p, layout, |registrations, _| {
///         with_slide(registrations, layout, |_, _| Ok::<_, PackageError>(()))
///     }).unwrap();
/// });
/// ```
pub fn with_slide<'package, E: From<PackageError>>(
    package: &mut Package<'package>,
    layout: LayoutRef<'package>,
    emit: impl FnOnce(&mut Registrations<'package>, &mut SlideWriter<'_, 'package>) -> Result<(), E>,
) -> Result<(), E> {
    package.with_slide(layout, emit)
}

#[derive(Debug)]
pub struct ProbeOutput {
    pub bytes: Vec<u8>,
    pub diagnostics: Vec<CaptureDiagnostic>,
    pub keynote_diagnostics: Vec<KeynoteDiagnostic>,
    /// Ordinals from the production paragraph planner, before wire formatting.
    pub numbered_ordinals: std::collections::BTreeMap<String, Vec<u32>>,
}

/// Exercise the shared cell emitter with sealed list paragraphs. Captured
/// source table cells currently accept only one plain paragraph.
pub fn list_scope_probe(
    style: &TextStyle,
    sources: [&[crate::pptx::layout::ParagraphOverrides]; 3],
    location: &crate::pptx::measure::MeasurementLocation,
) -> Result<serde_json::Value, ProbeError> {
    Package::build(SizePt::new(960.0, 540.0).unwrap(), |mut package| {
        let presets = text::TextPresets::cells(package.registrations(), style);
        let mut diagnostics = Vec::new();
        let mut cells = Vec::new();
        for source in &sources[..2] {
            let cell = text::emit_cell_paragraphs(
                package.registrations(),
                &presets,
                source,
                location,
                &mut diagnostics,
            )?;
            cells.push(serde_json::to_value(cell).map_err(PackageError::from)?);
        }
        let paragraphs = text::emit_paragraphs_observed(
            package.registrations(),
            &presets,
            sources[2].iter().map(|p| (p, location)),
            &mut diagnostics,
            |_| {},
        )?;
        let textbox = Text::new(presets.textbox(package.registrations()), paragraphs);
        Ok(serde_json::json!({"cells":cells,"textbox":textbox}))
    })
}

fn planned_numbered_ordinals(
    images: &ImageBytes,
) -> Result<std::collections::BTreeMap<String, Vec<u32>>, ProbeError> {
    use crate::pptx::layout::{ContentOverrides, SlotGroup};
    let input = images.emission_input();
    let size = input.design().slide_size();
    Package::build(
        SizePt::new(
            text::points_from_emu(size.width()),
            text::points_from_emu(size.height()),
        )?,
        |mut package| {
            let layouts = super::layout::LayoutBindings::register(
                &mut package,
                input.design(),
                &input.pages().collect::<Vec<_>>(),
            )?;
            let root =
                text::TextPresets::root(package.registrations(), input.design().root_style());
            let mut ordinals = std::collections::BTreeMap::<String, Vec<u32>>::new();
            for (layout_id, page) in input.pages() {
                let numbers = ordinals.entry(page.page().key.clone()).or_default();
                for slot in page.slots() {
                    let location = crate::pptx::measure::MeasurementLocation::Slot {
                        key: page.page().key.clone(),
                        step: page.page().step,
                        slot: slot.name().as_str().into(),
                    };
                    for group in slot.groups() {
                        if group.content_fragment().is_none()
                            && group
                                .text_fragments()
                                .iter()
                                .all(|fragment| fragment.content().paragraphs().is_empty())
                        {
                            continue;
                        }
                        let presets = if matches!(group, SlotGroup::Placeholder { .. }) {
                            layouts
                                .get(layout_id)
                                .text_placeholder(slot.name(), &location)?
                                .1
                        } else {
                            &root
                        };
                        let mut record = |plan: &text::ListPlan<'_>| {
                            numbers.extend(plan.ordinal());
                        };
                        if let Some(fragment) = group.content_fragment() {
                            if let ContentOverrides::Table { table, .. } = fragment.content() {
                                for cell in table.rows().iter().flat_map(|row| row.cells()) {
                                    text::emit_paragraphs_observed(
                                        package.registrations(),
                                        presets,
                                        cell.paragraphs().iter().map(|p| (p, fragment.location())),
                                        &mut Vec::new(),
                                        &mut record,
                                    )?;
                                }
                            }
                        } else {
                            text::emit_paragraphs_observed(
                                package.registrations(),
                                presets,
                                group.text_fragments().iter().flat_map(|fragment| {
                                    fragment
                                        .content()
                                        .paragraphs()
                                        .iter()
                                        .map(|p| (p, fragment.location()))
                                }),
                                &mut Vec::new(),
                                &mut record,
                            )?;
                        }
                    }
                }
            }
            Ok(ordinals)
        },
    )
}

/// Construct an expected fact from caller-authored half-EMU increases, without
/// running a content emitter or the cell-padding compensation.
pub fn cell_padding_diagnostic(
    location: crate::pptx::measure::MeasurementLocation,
    row: usize,
    column: usize,
    sides: &[(CellSide, u64)],
) -> KeynoteDiagnostic {
    let mut facts = Vec::new();
    super::diagnostic::CellPaddingCollector::new(&location, &mut facts).record(
        row,
        column,
        sides
            .iter()
            .map(|(side, amount)| CellPaddingRaise::from_twice_emu(*side, *amount))
            .collect(),
    );
    facts
        .pop()
        .expect("a padding expectation needs at least one side")
}

/// Measurement 5 starts with the production number model and registration.
/// Further controls change only schema-supported properties in probe JSON.
pub fn number_property_probe() -> Result<Vec<u8>, PackageError> {
    use super::model::{Alignment, ParagraphLineSpacing, SlideBackground, SlideNumber};
    use crate::pptx::design::{BodyWrap, LineSpacing};
    Package::build(SizePt::new(960.0, 540.0)?, |mut package| {
        let label_paragraph = package.add_paragraph_preset(ParagraphStyle::new(
            "Helvetica",
            24.0,
            false,
            RgbColor::new(0.0, 0.0, 0.0)?,
        )?);
        let label_box = package.add_textbox_preset(label_paragraph, TextLayout::measured());
        let mut style =
            ParagraphStyle::new("Helvetica", 14.0, false, RgbColor::new(0.8, 0.1, 0.2)?)?;
        style.alignment = Alignment::Right.into();
        style.line_spacing =
            ParagraphLineSpacing::exact(LineSpacing::new(1800).expect("18 pt pitch")).into();
        let paragraph = package.add_paragraph_preset(style);
        let textbox = package.add_textbox_preset(paragraph, TextLayout::measured());
        let layout = package.add_layout(
            "m5-number-visible",
            SlideBackground::solid(RgbColor::new(1.0, 1.0, 1.0)?),
        )?;
        let frame = FramePt::new(860.0, 500.0, 80.0, 24.0)?;
        let reference = package.add_slide_number_placeholder(
            layout,
            SlideNumber::new(frame, BodyWrap::Square, text::number_prompt(textbox)),
        )?;
        for (label, visible) in [("m5-number-visible-a", true), ("m5-number-hidden", false)] {
            let mut slide = package.add_slide(layout)?;
            slide.add_textbox(
                FramePt::new(54.0, 48.0, 852.0, 44.0)?,
                Text::single(label_box, label)?,
            );
            let number = if visible {
                SlideNumber::new(frame, BodyWrap::Square, text::number_prompt(textbox))
            } else {
                SlideNumber::hidden_for_probe(frame, BodyWrap::Square, text::number_prompt(textbox))
            };
            slide.fill_slide_number(reference, number)?;
        }
        let mut literal = package.add_slide(layout)?;
        literal.add_textbox(
            FramePt::new(54.0, 48.0, 852.0, 44.0)?,
            Text::single(label_box, "m5-number-literal-7")?,
        );
        literal.fill_slide_number(
            reference,
            SlideNumber::hidden_for_probe(frame, BodyWrap::Square, text::number_prompt(textbox)),
        )?;
        literal.add_literal_number(
            frame,
            BodyWrap::NoWrap,
            text::literal_number_for_probe(Text::single(textbox, "7")?),
        );
        package.finish()
    })
}

/// Measurement 2 only. Start with the typed production table, then omit or
/// alter fields that the production emitter and strict checker forbid.
pub fn table_property_probe() -> Result<Vec<u8>, ProbeError> {
    use super::diagnostic::CellPaddingCollector;
    use super::model::{
        CellText, CharacterFill, Color, Finite, Paragraph, ParagraphFormatting,
        ParagraphLineSpacing, Stroke, Table, TableCell,
    };
    use crate::pptx::measure::MeasurementLocation;
    use serde_json::{json, Value};
    use std::io::{Cursor, Write};
    use zip::{write::SimpleFileOptions, ZipArchive, ZipWriter};

    fn style(size: f64, color: RgbColor) -> Result<ParagraphStyle, InvalidValue> {
        let mut style = ParagraphStyle::new("Helvetica", size, false, color)?;
        let characters = style.character_properties.as_mut().expect("explicit font");
        characters.italic = false.into();
        characters.tracking = Finite::hundredths(0).into();
        style.line_spacing = ParagraphLineSpacing::exact(
            crate::pptx::design::LineSpacing::new(3000).expect("30 pt"),
        )
        .into();
        style.space_before = Finite::hundredths(0).into();
        style.left_indent = Finite::hundredths(0).into();
        style.first_line_indent = Finite::hundredths(0).into();
        style.right_indent = Finite::hundredths(0).into();
        Ok(style)
    }
    const NAMES: [&str; 13] = [
        "t1-baseline",
        "t2-row-heights",
        "t3-small-row",
        "t4-wrapping",
        "t5-padding",
        "t6-strokes",
        "t7-fills",
        "t8-empty",
        "t9-text-sizes",
        "t10-geometry-size",
        "t11-absent-outer-strokes",
        "t11-empty-outer-strokes",
        "t12-vertical-alignment",
    ];
    let bytes = Package::build(
        SizePt::new(960.0, 540.0)?,
        |mut package| -> Result<_, ProbeError> {
            let black = RgbColor::new(0.0, 0.0, 0.0)?;
            let white = RgbColor::new(1.0, 1.0, 1.0)?;
            let base = package.add_paragraph_preset(style(24.0, black)?);
            let small = package.add_paragraph_preset(style(12.0, black)?);
            let large = package.add_paragraph_preset(style(48.0, black)?);
            let light = package.add_paragraph_preset(style(24.0, white)?);
            let label = package.add_textbox_preset(small, TextLayout::measured());
            for (probe, name) in NAMES.into_iter().enumerate() {
                let location = MeasurementLocation::Fragment {
                    key: name.into(),
                    step: 0,
                    slot: "body".into(),
                    fragment: "body:0".into(),
                    line: None,
                };
                // Raw controls overwrite compensated padding below, so this
                // probe explicitly discards the cell-construction facts.
                let mut discarded_padding_facts = Vec::new();
                let mut discard_padding =
                    CellPaddingCollector::new(&location, &mut discarded_padding_facts);
                let heights = match probe {
                    1 => [30.0, 60.0, 90.0],
                    2 => [40.0, 10.0, 40.0],
                    12 => [90.0, 40.0, 40.0],
                    _ => [40.0; 3],
                };
                let mut rows = Vec::new();
                for (r, height) in heights.into_iter().enumerate() {
                    let mut cells = Vec::new();
                    for c in 0..3 {
                        let center = r == 1 && c == 1;
                        let value = if probe == 7 && (r == 1 || (r == 0 && c == 1)) {
                            String::new()
                        } else if probe == 3 && center {
                            "Wrapping text alpha beta gamma delta epsilon zeta eta theta iota kappa lambda mu.".into()
                        } else {
                            format!("r{}c{}", r + 1, c + 1)
                        };
                        let paragraphs = if value.is_empty() {
                            vec![Paragraph::empty()]
                        } else {
                            Text::single(label, value)?.paragraphs
                        };
                        let paragraph = if probe == 6 && r == 0 {
                            light
                        } else if probe == 8 && r == 0 && c == 0 {
                            small
                        } else if probe == 8 && r == 0 && c == 1 {
                            large
                        } else {
                            base
                        };
                        let fill = if probe == 6 {
                            if r == 0 {
                                RgbColor::new(0.0, 0.0, 1.0)?
                            } else if (r + c) % 2 == 0 {
                                RgbColor::new(0.85, 1.0, 1.0)?
                            } else {
                                RgbColor::new(1.0, 1.0, 0.75)?
                            }
                        } else {
                            white
                        };
                        let mut strokes = [
                            Stroke::probe_line(1.0, black)?,
                            Stroke::probe_line(1.0, black)?,
                            Stroke::probe_line(1.0, black)?,
                            Stroke::probe_line(1.0, black)?,
                        ];
                        if probe == 5 && center {
                            strokes = [
                                Stroke::probe_line(3.0, RgbColor::new(1.0, 0.5, 0.0)?)?,
                                Stroke::probe_line(1.0, RgbColor::new(1.0, 0.0, 0.0)?)?,
                                Stroke::probe_line(3.0, RgbColor::new(0.0, 1.0, 0.0)?)?,
                                Stroke::probe_line(6.0, RgbColor::new(0.0, 0.0, 1.0)?)?,
                            ];
                        }
                        cells.push(TableCell::new(
                            CellText::from_paragraphs(
                                paragraphs,
                                ParagraphFormatting::probe_base(paragraph),
                            ),
                            [crate::pptx::design::CellMargin::new(0).expect("zero margin"); 4],
                            Some(CharacterFill {
                                color: Color::Rgba(fill),
                            }),
                            strokes,
                            r + 1,
                            c + 1,
                            &mut discard_padding,
                        ));
                    }
                    rows.push((height, cells));
                }
                let (width, height) = if probe == 9 {
                    (500.0, 200.0)
                } else {
                    (400.0, heights.into_iter().sum())
                };
                let table = Table::new(
                    FramePt::new(54.0, 100.0, width, height)?,
                    vec![120.0, 200.0, 80.0],
                    rows,
                )?;
                let layout = package.add_probe_layout(name)?;
                let mut slide = package.add_slide(layout)?;
                slide.add_textbox(
                    FramePt::new(54.0, 30.0, 852.0, 30.0)?,
                    Text::single(label, name)?,
                );
                slide.add_table(table);
            }
            Ok(package.finish()?)
        },
    )?;
    let mut archive = ZipArchive::new(Cursor::new(&bytes)).map_err(PackageError::from)?;
    let mut main: Value =
        serde_json::from_reader(archive.by_name("main.json").map_err(PackageError::from)?)
            .map_err(PackageError::from)?;
    // Preserve the original Measurement 2 controls byte-for-byte as production
    // gains compensated padding and mandatory inline paragraph styles.
    for (probe, slide) in main["slides"]
        .as_array_mut()
        .expect("probe slides")
        .iter_mut()
        .enumerate()
    {
        for (r, row) in slide["contents"][1]["object"]["table"]["content"]
            .as_array_mut()
            .expect("probe rows")
            .iter_mut()
            .enumerate()
        {
            for (c, cell) in row["cells"]
                .as_array_mut()
                .expect("probe cells")
                .iter_mut()
                .enumerate()
            {
                let [left, top, right, bottom] = if probe == 4 && r == 1 && c == 1 {
                    [20.0, 10.0, 5.0, 0.0]
                } else {
                    [0.0; 4]
                };
                cell["cell_properties"]["padding"] =
                    json!({"left":left,"top":top,"right":right,"bottom":bottom});
                for paragraph in cell["unformatted_value"]["rich_text"]["paragraphs"]
                    .as_array_mut()
                    .expect("probe paragraphs")
                {
                    paragraph
                        .as_object_mut()
                        .expect("probe paragraph")
                        .remove("style");
                }
            }
        }
    }
    for layout in main["theme"]["slide_layouts"]
        .as_array_mut()
        .expect("probe layouts")
    {
        layout["background"] = json!({"standard":{"color":{"rgba":{"color_space":"srgb","red":1.0,"green":1.0,"blue":1.0,"alpha":1.0}}}});
    }
    main["slides"][6]["contents"][1]["object"]["table"]["content"][1]["cells"][1]
        ["cell_properties"]
        .as_object_mut()
        .expect("cell properties")
        .remove("fill");
    for probe in [10, 11] {
        let table = &mut main["slides"][probe]["contents"][1]["object"]["table"];
        for r in 0..3 {
            for c in 0..3 {
                for (edge, outer) in [
                    ("top", r == 0),
                    ("bottom", r == 2),
                    ("left", c == 0),
                    ("right", c == 2),
                ] {
                    if outer {
                        let strokes = &mut table["content"][r]["cells"][c]["strokes"];
                        if probe == 10 {
                            strokes.as_object_mut().expect("cell strokes").remove(edge);
                        } else {
                            strokes[edge] = json!("empty");
                        }
                    }
                }
            }
        }
        if probe == 10 {
            let strokes = table["visual_properties"]["body_stroke_properties"]
                .as_object_mut()
                .expect("body strokes");
            for field in [
                "horizontal_border_stroke",
                "vertical_border_stroke",
                "border_strokes_visible",
            ] {
                strokes.remove(field);
            }
        }
    }
    for (c, alignment) in ["top", "center", "bottom"].into_iter().enumerate() {
        main["slides"][12]["contents"][1]["object"]["table"]["content"][0]["cells"][c]
            ["cell_properties"]["vertical_alignment"] = json!(alignment);
    }
    let mut output = ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(PackageError::from)?;
        output
            .start_file(
                entry.name(),
                SimpleFileOptions::default()
                    .compression_method(entry.compression())
                    .last_modified_time(entry.last_modified().unwrap_or_default())
                    .unix_permissions(0o644),
            )
            .map_err(PackageError::from)?;
        if entry.name() == "main.json" {
            serde_json::to_writer(&mut output, &main).map_err(PackageError::from)?;
        } else {
            std::io::copy(&mut entry, &mut output)
                .map_err(zip::result::ZipError::Io)
                .map_err(PackageError::from)?;
        }
    }
    output
        .flush()
        .map_err(zip::result::ZipError::Io)
        .map_err(PackageError::from)?;
    Ok(output.finish().map_err(PackageError::from)?.into_inner())
}

/// Assemble completed text, table and picture emitters over one sealed derivation.
pub fn text_probe(images: &ImageBytes) -> Result<ProbeOutput, ProbeError> {
    let output = super::build(images)?;
    let numbered_ordinals = planned_numbered_ordinals(images)?;
    let mut diagnostics = Vec::new();
    let mut keynote_diagnostics = Vec::new();
    for fact in output.diagnostics {
        match fact {
            super::KeyxDiagnostic::Shared(fact) => diagnostics.push(fact),
            super::KeyxDiagnostic::Keynote(fact) => keynote_diagnostics.push(fact),
        }
    }
    Ok(ProbeOutput {
        bytes: output.bytes,
        diagnostics,
        keynote_diagnostics,
        numbered_ordinals,
    })
}

pub const NOTE_PROBES: [&str; 8] = [
    "n1-one-paragraph",
    "n2-three-paragraphs-empty-middle",
    "n3-spaces-and-tab",
    "n4-cjk-emoji-combining",
    "n5-explicit-Helvetica-24pt",
    "n6-default-note-style",
    "n7-empty-zero-paragraphs",
    "n8-empty-one-paragraph",
];

/// Note controls use the real splitter and preset registry. The
/// unreachable empty-note inputs and zero-paragraph form exist only here.
pub fn note_property_probe() -> Result<Vec<u8>, ProbeError> {
    use super::model::ParagraphFormatting;

    let (bytes, default_style, explicit_style) =
        Package::build(SizePt::new(960.0, 540.0)?, |mut package| {
            let label = package.add_paragraph_preset(ParagraphStyle::new(
                "Helvetica",
                24.0,
                false,
                RgbColor::new(0.0, 0.0, 0.0)?,
            )?);
            let label = package.add_textbox_preset(label, TextLayout::new(0.0, false)?);
            let layout = package.add_probe_layout("notes-probe")?;
            let explicit = package.add_paragraph_preset(ParagraphStyle::new(
                "Helvetica",
                24.0,
                false,
                RgbColor::new(0.0, 0.0, 0.0)?,
            )?);
            let mut presets = Some(text::NotePresets::register(package.registrations()));
            let defaults = package.add_paragraph_preset(ParagraphStyle::default());
            let default_style = serde_json::to_value(ParagraphFormatting::probe_base(defaults))
                .map_err(PackageError::from)?;
            let explicit_style = serde_json::to_value(ParagraphFormatting::probe_base(explicit))
                .map_err(PackageError::from)?;
            for (index, (name, body)) in NOTE_PROBES
                .into_iter()
                .zip([
                    "One paragraph.",
                    "First\n\nThird",
                    "  leading\tand trailing  ",
                    "日本語 😀 e\u{301}",
                    "Same note style sample.",
                    "Same note style sample.",
                    "",
                    "",
                ])
                .enumerate()
            {
                package.with_slide(layout, |registrations, slide| -> Result<(), ProbeError> {
                    slide.add_textbox(
                        FramePt::new(54.0, 48.0, 852.0, 44.0)?,
                        Text::single(label, name)?,
                    );
                    let note = text::emit_note(registrations, &mut presets, body);
                    slide.set_note(if index == 6 {
                        note.without_paragraphs_for_probe()
                    } else {
                        note
                    });
                    Ok(())
                })?;
            }
            Ok::<_, ProbeError>((package.finish()?, default_style, explicit_style))
        })?;

    // Keep the measured controls byte-identical while production omits style.
    // These paragraph presets and wire edits exist only in this probe seam.
    edit_probe_json(&bytes, |main, _| {
        for (index, slide) in main["slides"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .enumerate()
        {
            for paragraph in slide["note"]["paragraphs"].as_array_mut().unwrap() {
                // Preserve field order as well as values for the retained package.
                *paragraph = serde_json::json!({
                    "contents":paragraph["contents"],
                    "style":if index == 4 { &explicit_style } else { &default_style },
                    "list_style":paragraph["list_style"],
                    "list_level":paragraph["list_level"],
                });
            }
        }
        Ok(())
    })
}

/// Isolated Measurement 1 inputs. This raw construction seam is feature-gated,
/// and is never an alternate product export path or a source of derived values.
pub fn text_property_probe() -> Result<Vec<u8>, ProbeError> {
    use super::model::{Finite, ParagraphLineSpacing, PlaceholderDefinition, PlaceholderInfo};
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
                let layout = package.add_probe_layout(case.name)?;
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
                    package.add_slide(layout)?.add_textbox(frame, contents);
                } else {
                    let placeholder = package.add_text_placeholder(
                        layout,
                        textbox,
                        frame,
                        PlaceholderInfo::Defined(PlaceholderDefinition::title()),
                        case.name,
                    )?;
                    package.add_slide(layout)?.fill_text_at(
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
