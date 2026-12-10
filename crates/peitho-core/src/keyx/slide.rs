//! Emit one audited page: paint first, then every checked group in derivation order.

use std::{fmt, sync::Arc};

use crate::export::measured::{
    capture::CaptureDiagnostic,
    design::DesignInput,
    layout::{
        ContentOverrides, FragmentOverrides, PageOverrides, PicturePlacement, ShapeGeometry,
        SlotGeometry, SlotGroup,
    },
    measure::{DecorationOwnership, MeasurementLocation},
    media::NativeImage,
    ImageBytes,
};

use super::{
    diagnostic::{CellPaddingCollector, KeynoteDiagnostic},
    layout::{self, BoundLayout, LayoutBindings, LayoutError},
    media::ImageMediaError,
    model::{
        CharacterFill, Color, FramePt, InvalidBorderWidth, InvalidValue, PaintShape, Picture,
        PictureEffects, RgbColor, ShapePath, SizePt, Stroke, Table, TableCell, Text,
    },
    package::{MediaKind, Package, PackageError, PlaceholderRef, SlideWriter},
    text::{self, NotePresets, TextPresets, UnsupportedContent},
};

pub(super) type Emission = (Vec<u8>, Vec<CaptureDiagnostic>, Vec<KeynoteDiagnostic>);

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
    PptxEmitterOnlyDiagnostic {
        location: MeasurementLocation,
        kind: Box<crate::export::measured::capture::DiagnosticKind>,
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
            Self::UnsupportedContent { location, content } => write!(f, "{location}: {content}"),
            Self::PptxEmitterOnlyDiagnostic { location, kind } => write!(
                f,
                "{location}: internal error: pptx-emitter-only diagnostic {kind:?} reached the Keynote export"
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
            Self::MissingFrame { .. }
            | Self::UnsupportedContent { .. }
            | Self::PptxEmitterOnlyDiagnostic { .. } => None,
        }
    }
}

impl From<PackageError> for PageEmissionError {
    fn from(error: PackageError) -> Self {
        // Package identity/shape errors are internal: the sealed derivation
        // and LayoutBindings provide one package's layouts, presets and slots.
        Self::Package(error)
    }
}
impl From<InvalidValue> for PageEmissionError {
    fn from(error: InvalidValue) -> Self {
        // Internal conversion guard: derivation checks finite integer geometry
        // and positive extents before exposing it to this emitter.
        Self::Package(error.into())
    }
}

impl From<LayoutError> for PageEmissionError {
    fn from(error: LayoutError) -> Self {
        // Internal binding guard: derivation binds every page and inherited
        // slot to the layout registered by LayoutBindings::register.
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
    // Both exporters take the corner decision from ShapeGeometry, so drawing
    // any box requires deciding its corners.
    let path = |frame, geometry| match geometry {
        ShapeGeometry::Rect => None,
        ShapeGeometry::RoundRect(corner) => ShapePath::rounded(frame, corner),
    };
    let box_style = fragment.box_style();
    if box_style.ownership() == DecorationOwnership::Shape
        && (box_style.fill().is_some() || box_style.border().is_some())
    {
        // Validate paint even for positionless EmptyText: no shape may lose a
        // requested border or fill simply because its content emits nothing.
        // Accepted located failure: measured borders may be outside Keynote's
        // range even after the shared checked LineWidth conversion.
        let stroke =
            Stroke::from_border(box_style.border()).map_err(|error| reject(&error.to_string()))?;
        // Internal invariant: validate_measurement forbids paint without a
        // positive fragment rect; position_box retains its checked frame.
        let frame = box_style
            .frame()
            .ok_or_else(|| reject("box fill/border without a frame"))?;
        shapes.push(PaintShape {
            geometry: layout::frame(frame).map_err(|_| {
                reject("Keynote requires a finite box frame with positive dimensions")
            })?,
            fill: box_style.fill().map(color),
            stroke,
            path: path(frame, box_style.geometry()),
        });
    }
    for decoration in fragment.decorations() {
        shapes.push(PaintShape {
            // Internal invariant: validate_measurement and position_box retain
            // only finite, positive decoration frames.
            geometry: layout::frame(decoration.frame()).map_err(|_| {
                reject("Keynote requires a finite decoration frame with positive dimensions")
            })?,
            fill: decoration.fill().map(color),
            // Accepted located failure, as for the fragment's box stroke.
            stroke: Stroke::from_border(decoration.border())
                .map_err(|error| reject(&error.to_string()))?,
            path: path(decoration.frame(), decoration.geometry()),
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
            // Internal invariant: derivation's slot_geometry assigns a native
            // text placeholder Inherited/Override; the emitter handles the one
            // positionless, paragraph-free NoPlaceholder case before this call.
            Err(PageEmissionError::MissingFrame {
                location: location.clone(),
            })
        }
    }
}

/// One package owns the complete page loop and one lazily registered root preset.
pub(super) struct DeckEmitter<'design, 'package> {
    package: Package<'package>,
    design: &'design DesignInput,
    root_preset: Option<TextPresets<'package>>,
    note_presets: Option<NotePresets<'package>>,
    diagnostics: Vec<CaptureDiagnostic>,
    keynote_diagnostics: Vec<KeynoteDiagnostic>,
    nonphysical_fields: bool,
}

impl<'design, 'package> DeckEmitter<'design, 'package> {
    pub(super) fn emit_all(images: &ImageBytes) -> Result<Emission, PageEmissionError> {
        let input = images.emission_input();
        let size = input.design().slide_size();
        let nonphysical_fields =
            text::has_nonphysical_fields(input.pages().map(|(_, page)| page.page_number()));
        let (bytes, diagnostics, keynote_diagnostics) = Package::build(
            SizePt::new(
                f64::from(size.width()) / 12700.0,
                f64::from(size.height()) / 12700.0,
            )?,
            |mut package| -> Result<Emission, PageEmissionError> {
                let layouts = LayoutBindings::register(
                    &mut package,
                    input.design(),
                    &input.pages().collect::<Vec<_>>(),
                )?;
                let mut emitter = DeckEmitter {
                    package,
                    design: input.design(),
                    root_preset: None,
                    note_presets: None,
                    diagnostics: Vec::new(),
                    keynote_diagnostics: Vec::new(),
                    nonphysical_fields,
                };
                for (index, (source, page)) in input.pages().enumerate() {
                    emitter.emit(layouts.get(source), page, index + 1)?;
                }
                Ok(emitter.finish()?)
            },
        )?;
        Ok((
            bytes,
            input.diagnostics_with(diagnostics),
            keynote_diagnostics,
        ))
    }

    fn finish(self) -> Result<Emission, PackageError> {
        Ok((
            self.package.finish()?,
            self.diagnostics,
            self.keynote_diagnostics,
        ))
    }

    fn emit(
        &mut self,
        layout: &BoundLayout<'package>,
        page: &PageOverrides<Arc<NativeImage>>,
        physical_position: usize,
    ) -> Result<(), PageEmissionError> {
        let audited = text::audit_page(page)?;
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
                                // AnimatedMask is an accepted located failure.
                                // InvalidValue is internal: derivation requires
                                // positive frames and SourceCrop validates sums
                                // below one, so map_picture stays finite/positive.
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
                                                "table cell, row {} column {}: {message}",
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
                                        // Accepted located failure: the shared
                                        // LineWidth range is wider than Keynote's.
                                        let stroke_error =
                                            |e: InvalidBorderWidth| context(e.to_string());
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
                                // Internal invariant: validate_measurement checks
                                // a nonempty rectangular grid; derivation checks
                                // positive column widths/row heights in EMU.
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
                if let Some(number) = page.page_number() {
                    // Internal invariant: derivation registers a page-number
                    // placeholder for every layout with retained page numbers.
                    let bound = layout
                        .number()
                        .ok_or_else(|| LayoutError::MissingPlaceholder {
                            location: location.clone(),
                        })?;
                    let frame = number
                        .transform()
                        .map(layout::frame)
                        .transpose()?
                        .unwrap_or(bound.frame);
                    match text::emit_number(
                        registrations,
                        &bound.presets,
                        number,
                        frame,
                        self.nonphysical_fields,
                        physical_position,
                    ) {
                        text::EmittedNumber::Automatic(number) => {
                            slide.fill_slide_number(bound.reference, number)?;
                        }
                        text::EmittedNumber::Literal {
                            number: literal,
                            reason,
                        } => {
                            slide.add_literal_number(frame, number.wrap(), literal);
                            if let Some(reason) = reason {
                                KeynoteDiagnostic::record_automatic_numbering_lost(
                                    &mut self.keynote_diagnostics,
                                    location,
                                    reason,
                                );
                            }
                        }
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
    // Internal invariant: LayoutBindings and derivation pair each placeholder
    // with its own layout, kind and presets, and select at most one filling group.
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
            // Internal invariant: the TextBox branch always supplies its
            // checked group frame when constructing this PageObject.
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
