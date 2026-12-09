//! Emit one audited page: paint first, then every checked group in derivation order.

use std::{fmt, sync::Arc};

use crate::pptx::{
    capture::CaptureDiagnostic,
    design::DesignInput,
    layout::{
        ContentOverrides, FragmentOverrides, PageNumberContent, PageNumberOverrides, PageOverrides,
        PicturePlacement, SlotGeometry, SlotGroup,
    },
    measure::{DecorationOwnership, MeasurementLocation},
    NativeImage,
};

use super::{
    diagnostic::{AutomaticNumberingLostReason, CellPaddingCollector, KeynoteDiagnostic},
    layout::{self, BoundLayout, LayoutError},
    media::ImageMediaError,
    model::{
        CharacterFill, Color, FramePt, InvalidValue, PaintShape, Picture, PictureEffects, RgbColor,
        ShapePath, SlideNumber, Stroke, Table, TableCell, Text,
    },
    package::{MediaKind, Package, PackageError, PlaceholderRef, SlideWriter},
    text::{self, NotePresets, TextPresets, UnsupportedContent},
};

pub(super) type Emission = (Vec<u8>, Vec<CaptureDiagnostic>, Vec<KeynoteDiagnostic>);

/// A read-only projection of the sealed derivation, also permitting direct
/// policy tests for counters that upstream currently rejects before emission.
enum NumberInput<'number> {
    Field {
        prefix: &'number str,
        current: &'number str,
        suffix: &'number str,
    },
    Literal,
}

impl<'number> From<&'number PageNumberOverrides> for NumberInput<'number> {
    fn from(number: &'number PageNumberOverrides) -> Self {
        match number.content() {
            PageNumberContent::Field(parts) => Self::Field {
                prefix: parts.prefix(),
                current: parts.current(),
                suffix: parts.suffix(),
            },
            PageNumberContent::Literal(_) => Self::Literal,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum NumberEmission<'number> {
    Omit,
    Placeholder {
        suffix: &'number str,
    },
    Literal {
        reason: Option<AutomaticNumberingLostReason>,
    },
}

/// Measurement 5, Keynote 16: slide-local predefined placeholders prepend the
/// physical field to their authored text. Layout text is ignored; omission hides.
/// P1/P2 (slides 223/224) confirm that a slide-local textbox preset styles both
/// the field and its suffix, so style overrides preserve automatic numbering.
fn number_emission(
    number: Option<NumberInput<'_>>,
    physical_position: usize,
) -> NumberEmission<'_> {
    let Some(number) = number else {
        return NumberEmission::Omit;
    };
    let reason = match number {
        NumberInput::Literal => None,
        NumberInput::Field { prefix, .. } if !prefix.is_empty() => {
            Some(AutomaticNumberingLostReason::Prefix)
        }
        NumberInput::Field { current, .. } if current != physical_position.to_string() => {
            Some(AutomaticNumberingLostReason::NotPhysicalNumber {
                current: current.into(),
                physical_position,
            })
        }
        NumberInput::Field { suffix, .. } => return NumberEmission::Placeholder { suffix },
    };
    NumberEmission::Literal { reason }
}

#[derive(Debug)]
pub enum PageEmissionError {
    Package(PackageError),
    Layout(LayoutError),
    Fill {
        location: MeasurementLocation,
        source: Box<PackageError>,
    },
    MissingFrame {
        location: MeasurementLocation,
    },
    Image {
        location: MeasurementLocation,
        source: ImageMediaError,
    },
    UnsupportedContent {
        location: MeasurementLocation,
        content: String,
    },
}

impl fmt::Display for PageEmissionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Package(error) => error.fmt(f),
            Self::Layout(error) => error.fmt(f),
            Self::Fill { location, source } => write!(f, "{location}: {source}"),
            Self::MissingFrame { location } => write!(f, "{location}: text has no shape frame"),
            Self::Image { location, source } => write!(f, "{location}: {source}"),
            Self::UnsupportedContent { location, content } => write!(
                f,
                "{location}: {content} is not supported by the completed Keynote emitters"
            ),
        }
    }
}

impl std::error::Error for PageEmissionError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Package(error) => Some(error),
            Self::Layout(error) => Some(error),
            Self::Fill { source, .. } => Some(source.as_ref()),
            Self::Image { source, .. } => Some(source),
            _ => None,
        }
    }
}

impl From<PackageError> for PageEmissionError {
    fn from(error: PackageError) -> Self {
        Self::Package(error)
    }
}
impl From<InvalidValue> for PageEmissionError {
    fn from(error: InvalidValue) -> Self {
        Self::Package(error.into())
    }
}

impl From<LayoutError> for PageEmissionError {
    fn from(error: LayoutError) -> Self {
        Self::Layout(error)
    }
}

impl From<text::UnsupportedContent> for PageEmissionError {
    fn from(error: text::UnsupportedContent) -> Self {
        Self::UnsupportedContent {
            location: error.location,
            content: error.content,
        }
    }
}

/// Append each box before its in-content decorations. The page audit collects
/// all of them before any editable content, in the same order as pptx.
pub(super) fn fragment_shapes<C>(
    fragment: &FragmentOverrides<C>,
    shapes: &mut Vec<PaintShape>,
) -> Result<(), UnsupportedContent> {
    let reject = |content: &str| UnsupportedContent {
        location: fragment.location().clone(),
        content: content.to_owned(),
    };
    let color = |color| CharacterFill {
        color: Color::Rgba(RgbColor::from_checked(color)),
    };
    let box_style = fragment.box_style();
    // Location carries identity, paint is independent of code status, and corner_adjustment already encodes radius.
    if box_style.ownership() == DecorationOwnership::Shape
        && (box_style.fill().is_some() || box_style.border().is_some())
    {
        // Validate paint even for positionless EmptyText: no shape may lose a
        // requested border or fill simply because its content emits nothing.
        let stroke = Stroke::from_border(box_style.border())
            .map_err(|_| reject("box border width outside Keynote's 0.25..=100 point range"))?;
        let frame = box_style
            .frame()
            .ok_or_else(|| reject("box fill/border without a frame"))?;
        shapes.push(PaintShape {
            geometry: layout::frame(frame).map_err(|_| reject("box geometry"))?,
            fill: box_style.fill().map(color),
            stroke,
            path: ShapePath::rounded(frame, box_style.corner_adjustment()),
        });
    }
    for decoration in fragment.decorations() {
        shapes.push(PaintShape {
            geometry: layout::frame(decoration.frame())
                .map_err(|_| reject("decoration geometry"))?,
            fill: decoration.fill().map(color),
            stroke: Stroke::from_border(decoration.border()).map_err(|_| {
                reject("decoration border width outside Keynote's 0.25..=100 point range")
            })?,
            path: None,
        });
    }
    Ok(())
}

enum PageObject<'package> {
    Table(Table<'package>),
    Text {
        placeholder: Option<PlaceholderRef<'package>>,
        frame: Option<FramePt>,
        text: Text<'package>,
    },
    Picture {
        placeholder: Option<PlaceholderRef<'package>>,
        picture: Picture<'package>,
    },
}

fn text_frame(
    geometry: SlotGeometry,
    location: &MeasurementLocation,
) -> Result<Option<FramePt>, PageEmissionError> {
    match geometry {
        SlotGeometry::Inherited => Ok(None),
        SlotGeometry::Override(rect) => Ok(Some(layout::frame(rect)?)),
        SlotGeometry::NoFrame | SlotGeometry::NoPlaceholder | SlotGeometry::Content => {
            Err(PageEmissionError::MissingFrame {
                location: location.clone(),
            })
        }
    }
}

/// One package owns one design and one lazily registered root preset. Page
/// callers receive no package accessor or root-style/cache arguments.
pub(super) struct DeckEmitter<'design, 'package> {
    package: Package<'package>,
    design: &'design DesignInput,
    root_preset: Option<TextPresets<'package>>,
    note_presets: Option<NotePresets<'package>>,
    diagnostics: Vec<CaptureDiagnostic>,
    keynote_diagnostics: Vec<KeynoteDiagnostic>,
}

impl<'design, 'package> DeckEmitter<'design, 'package> {
    pub(super) fn new(package: Package<'package>, design: &'design DesignInput) -> Self {
        Self {
            package,
            design,
            root_preset: None,
            note_presets: None,
            diagnostics: Vec::new(),
            keynote_diagnostics: Vec::new(),
        }
    }

    pub(super) fn take_keynote_diagnostics(&mut self) -> Vec<KeynoteDiagnostic> {
        // Task 15 wraps shared facts in KeyxDiagnostic::Shared, renders these
        // Keynote-only facts, and merges/deduplicates by logical location and kind.
        std::mem::take(&mut self.keynote_diagnostics)
    }

    pub(super) fn finish(mut self) -> Result<Emission, PackageError> {
        let keynote_diagnostics = self.take_keynote_diagnostics();
        Ok((
            self.package.finish()?,
            self.diagnostics,
            keynote_diagnostics,
        ))
    }

    pub(super) fn emit(
        &mut self,
        layout: &BoundLayout<'package>,
        page: &PageOverrides<Arc<NativeImage>>,
    ) -> Result<(), PageEmissionError> {
        let audited = text::audit_page(page)?;
        let physical_position = self.package.next_slide_position();
        self.package
            .with_slide(layout.reference(), |registrations, slide| {
                if let Some(png) = page.background() {
                    slide.set_background(registrations.add_png_resource(png));
                }
                if let Some(note) = page.notes() {
                    slide.set_note(text::emit_note(registrations, &mut self.note_presets, note));
                }
                let mut objects = Vec::new();
                for (slot, group) in audited.into_groups(slide) {
                    let location = MeasurementLocation::Slot {
                        key: page.page().key.clone(),
                        step: page.page().step,
                        slot: slot.name().as_str().into(),
                    };
                    match group.group() {
                        SlotGroup::Placeholder { fragments } => {
                            if fragments
                                .iter()
                                .all(|fragment| fragment.content().paragraphs().is_empty())
                                && slot.geometry() == SlotGeometry::NoPlaceholder
                            {
                                continue;
                            }
                            let frame = text_frame(slot.geometry(), &location)?;
                            let (placeholder, presets) =
                                layout.text_placeholder(slot.name(), &location)?;
                            objects.push((
                                location.clone(),
                                PageObject::Text {
                                    placeholder: Some(placeholder),
                                    frame,
                                    text: text::emit(
                                        registrations,
                                        presets,
                                        &group,
                                        &mut self.diagnostics,
                                    )?,
                                },
                            ));
                        }
                        SlotGroup::TextBox { frame, .. } => {
                            if self.root_preset.is_none() {
                                self.root_preset = Some(TextPresets::root(
                                    registrations,
                                    self.design.root_style(),
                                ));
                            }
                            objects.push((
                                location.clone(),
                                PageObject::Text {
                                    placeholder: None,
                                    frame: Some(layout::frame(*frame)?),
                                    text: text::emit(
                                        registrations,
                                        self.root_preset
                                            .as_ref()
                                            .expect("free text registered its root style"),
                                        &group,
                                        &mut self.diagnostics,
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
                                frame,
                            } => {
                                let (placeholder, frame) = layout.picture_placement(
                                    slot.name(),
                                    &location,
                                    Some(picture),
                                    *frame,
                                )?;
                                let kind = src.kind().into();
                                let located = |source| PageEmissionError::Image {
                                    location: fragment.location().clone(),
                                    source,
                                };
                                let data = registrations
                                    .add_data_resource(kind, src.bytes().to_vec())
                                    .picture();
                                objects.push((
                                    fragment.location().clone(),
                                    PageObject::Picture {
                                        placeholder,
                                        picture: Picture::native(
                                            frame,
                                            data,
                                            PictureEffects {
                                                opacity: *opacity,
                                                crop: *crop,
                                                corner: *corner,
                                                description: picture.alt(),
                                            },
                                        )
                                        .map_err(located)?,
                                    },
                                ));
                            }
                            ContentOverrides::Table { frame, table } => {
                                if self.root_preset.is_none() {
                                    self.root_preset = Some(TextPresets::cells(
                                        registrations,
                                        self.design.root_style(),
                                    ));
                                }
                                let presets = self
                                    .root_preset
                                    .as_ref()
                                    .expect("table registered root defaults");
                                let reject =
                                    |content: String| PageEmissionError::UnsupportedContent {
                                        location: fragment.location().clone(),
                                        content,
                                    };
                                let mut rows = Vec::new();
                                let mut padding_diagnostics = CellPaddingCollector::new(
                                    fragment.location(),
                                    &mut self.keynote_diagnostics,
                                );
                                for (r, row) in table.rows().iter().enumerate() {
                                    let mut cells = Vec::new();
                                    for (c, cell) in row.cells().iter().enumerate() {
                                        let context = |message| {
                                            reject(format!(
                                                "table cell (task 9), row {} column {}: {message}",
                                                r + 1,
                                                c + 1
                                            ))
                                        };
                                        let text = text::emit_cell(
                                            registrations,
                                            presets,
                                            cell,
                                            fragment.location(),
                                            &mut self.diagnostics,
                                        )
                                        .map_err(|e| context(e.content))?;
                                        let strokes = cell
                                            .borders()
                                            .each_ref()
                                            .map(|b| Stroke::from_border(b.as_ref()));
                                        let [left, top, right, bottom] = strokes;
                                        let stroke_error = |e: InvalidValue| context(e.to_string());
                                        let strokes = [
                                            left.map_err(stroke_error)?,
                                            top.map_err(stroke_error)?,
                                            right.map_err(stroke_error)?,
                                            bottom.map_err(stroke_error)?,
                                        ];
                                        cells.push(TableCell::new(
                                            text,
                                            cell.padding(),
                                            cell.fill().map(|v| CharacterFill {
                                                color: Color::Rgba(RgbColor::from_checked(v)),
                                            }),
                                            strokes,
                                            r + 1,
                                            c + 1,
                                            &mut padding_diagnostics,
                                        ));
                                    }
                                    rows.push((text::points_from_emu(row.height().get()), cells));
                                }
                                let table = Table::new(
                                    layout::frame(*frame)?,
                                    table
                                        .columns()
                                        .iter()
                                        .map(|w| text::points_from_emu(w.get()))
                                        .collect(),
                                    rows,
                                )
                                .map_err(|e| reject(e.to_string()))?;
                                objects
                                    .push((fragment.location().clone(), PageObject::Table(table)));
                            }
                            ContentOverrides::Raster {
                                png,
                                placement,
                                picture,
                                ..
                            } => {
                                let (placeholder, frame) = layout.picture_placement(
                                    slot.name(),
                                    &location,
                                    picture.as_ref(),
                                    *placement,
                                )?;
                                let data = registrations
                                    .add_data_resource(MediaKind::Png, png.as_slice().to_vec())
                                    .picture();
                                objects.push((
                                    fragment.location().clone(),
                                    PageObject::Picture {
                                        placeholder,
                                        // Capture already baked effects and alpha-trimmed its ink.
                                        picture: Picture::new(frame, data)
                                            .described(picture.as_ref().map(PicturePlacement::alt)),
                                    },
                                ));
                            }
                        },
                    }
                }
                for (location, object) in objects {
                    fill_object(slide, &location, object)?;
                }
                let location = MeasurementLocation::PageNumber {
                    key: page.page().key.clone(),
                    step: page.page().step,
                };
                let emission =
                    number_emission(page.page_number().map(NumberInput::from), physical_position);
                if let Some(number) = page.page_number() {
                    let bound = layout
                        .number()
                        .ok_or_else(|| LayoutError::MissingPlaceholder {
                            location: location.clone(),
                        })?;
                    let suffix = match &emission {
                        NumberEmission::Placeholder { suffix } => Some(*suffix),
                        NumberEmission::Literal { .. } | NumberEmission::Omit => None,
                    };
                    let text = text::emit_number(
                        registrations,
                        &bound.presets,
                        number,
                        suffix,
                        &location,
                    )?;
                    let frame = number
                        .transform()
                        .map(layout::frame)
                        .transpose()?
                        .unwrap_or(bound.frame);
                    match emission {
                        NumberEmission::Placeholder { .. } => slide.fill_slide_number(
                            bound.reference,
                            SlideNumber::new(frame, number.wrap(), text, true),
                        )?,
                        NumberEmission::Literal { reason, .. } => {
                            slide.add_literal_number(frame, number.wrap(), text);
                            if let Some(reason) = reason {
                                self.keynote_diagnostics.push(
                                    KeynoteDiagnostic::automatic_numbering_lost(location, reason),
                                );
                            }
                        }
                        NumberEmission::Omit => {}
                    }
                }
                Ok(())
            })
    }
}

fn fill_object<'package>(
    slide: &mut SlideWriter<'_, 'package>,
    location: &MeasurementLocation,
    object: PageObject<'package>,
) -> Result<(), PageEmissionError> {
    let located = |source| PageEmissionError::Fill {
        location: location.clone(),
        source: Box::new(source),
    };
    match object {
        PageObject::Table(table) => slide.add_table(table),
        PageObject::Text {
            placeholder: Some(placeholder),
            frame,
            text,
        } => slide
            .fill_text_at(placeholder, frame, text)
            .map_err(located)?,
        PageObject::Text {
            placeholder: None,
            frame,
            text,
        } => slide.add_textbox(
            frame.ok_or_else(|| PageEmissionError::MissingFrame {
                location: location.clone(),
            })?,
            text,
        ),
        PageObject::Picture {
            placeholder: Some(placeholder),
            picture,
        } => slide.fill_picture(placeholder, picture).map_err(located)?,
        PageObject::Picture {
            placeholder: None,
            picture,
        } => slide.add_picture(picture),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::model::{ParagraphStyle, SizePt, SlideBackground, TextLayout};
    use super::*;

    #[test]
    fn keyx_number_decision_requires_an_exact_physical_field_and_no_prefix() {
        for suffix in ["", " / 200", " (3)  "] {
            assert_eq!(
                number_emission(
                    Some(NumberInput::Field {
                        prefix: "",
                        current: "3",
                        suffix,
                    }),
                    3
                ),
                NumberEmission::Placeholder { suffix }
            );
        }
        for prefix in ["Day 1 · ", " ", "3"] {
            assert_eq!(
                number_emission(
                    Some(NumberInput::Field {
                        prefix,
                        current: "3",
                        suffix: " / 200",
                    }),
                    3
                ),
                NumberEmission::Literal {
                    reason: Some(AutomaticNumberingLostReason::Prefix)
                }
            );
        }
        for current in ["I", "03", "3 ", "2", "4", "٣", "", "+3"] {
            assert_eq!(
                number_emission(
                    Some(NumberInput::Field {
                        prefix: "",
                        current,
                        suffix: " / 200",
                    }),
                    3
                ),
                NumberEmission::Literal {
                    reason: Some(AutomaticNumberingLostReason::NotPhysicalNumber {
                        current: current.into(),
                        physical_position: 3,
                    }),
                }
            );
        }
        assert_eq!(
            number_emission(Some(NumberInput::Literal), 1),
            NumberEmission::Literal { reason: None }
        );
        assert_eq!(number_emission(None, 3), NumberEmission::Omit);
    }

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
            let background = || SlideBackground::solid(RgbColor::new(1.0, 1.0, 1.0).unwrap());
            let first = package.add_layout("first", background()).unwrap();
            let other = package.add_layout("other", background()).unwrap();
            let data = package
                .add_data_resource(MediaKind::Png, Vec::new())
                .picture();
            let placeholder = package
                .add_picture_placeholder(
                    first,
                    Picture::new(FramePt::new(10.0, 20.0, 30.0, 40.0).unwrap(), data),
                    PlaceholderInfo::Tagged("image".into()),
                )
                .unwrap();
            let paragraph = package.add_paragraph_preset(ParagraphStyle::default());
            let text_preset = package.add_textbox_preset(paragraph, TextLayout::measured());
            let image = || PageObject::Picture {
                placeholder: Some(placeholder),
                picture: Picture::new(FramePt::new(10.0, 20.0, 30.0, 40.0).unwrap(), data),
            };
            let mut foreign = package.add_slide(other).unwrap();
            let error = fill_object(&mut foreign, &location, image()).unwrap_err();
            assert!(
                matches!(&error, PageEmissionError::Fill { location: actual, source } if actual == &location && matches!(source.as_ref(), PackageError::ForeignLayoutPlaceholder))
            );
            assert!(error.to_string().starts_with(&format!("{location}: ")));
            let mut own = package.add_slide(first).unwrap();
            let wrong = PageObject::Text {
                placeholder: Some(placeholder),
                frame: None,
                text: Text::single(text_preset, "wrong kind").unwrap(),
            };
            let error = fill_object(&mut own, &location, wrong).unwrap_err();
            assert!(
                matches!(&error, PageEmissionError::Fill { location: actual, source } if actual == &location && matches!(source.as_ref(), PackageError::WrongPlaceholderKind))
            );
            fill_object(&mut own, &location, image()).unwrap();
            let error = fill_object(&mut own, &location, image()).unwrap_err();
            assert!(
                matches!(&error, PageEmissionError::Fill { location: actual, source } if actual == &location && matches!(source.as_ref(), PackageError::PlaceholderAlreadyFilled))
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
                matches!(&error, PageEmissionError::MissingFrame { location: actual } if actual == &location)
            );
            assert_eq!(
                error.to_string(),
                "slide 'slide' step 2, slot 'zeta': text has no shape frame"
            );
        }
    }
}
