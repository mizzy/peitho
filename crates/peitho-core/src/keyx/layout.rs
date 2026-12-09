//! Register each source identity once, preserving derivation's placeholder order.

use std::{fmt, sync::Arc};

use crate::pptx::{
    design::{DesignInput, LayoutId, Name, PlaceholderContent, Rect},
    layout::{ContentOverrides, PageOverrides, PicturePlacement},
    measure::MeasurementLocation,
    ImageBytes, NativeImage,
};

use super::{
    model::{
        FramePt, InvalidValue, Picture, PlaceholderDefinition, PlaceholderInfo, PlaceholderKind,
        RgbColor, SizePt, SlideBackground, SlideNumber,
    },
    package::{LayoutRef, MediaKind, NumberPlaceholderRef, Package, PackageError, PlaceholderRef},
    slide::{DeckEmitter, Emission},
    text::{points_from_emu, TextPresets},
};

type EmissionPage<'layout, 'input, 'package> = (
    &'layout BoundLayout<'package>,
    &'input PageOverrides<Arc<NativeImage>>,
);

/// Compose package construction and diagnostics around one sealed input.
pub(super) fn emit<'input, E>(
    images: &'input ImageBytes,
    emit: impl for<'package, 'layout> FnOnce(
        DeckEmitter<'input, 'package>,
        &mut dyn ExactSizeIterator<Item = EmissionPage<'layout, 'input, 'package>>,
    ) -> Result<Emission, E>,
) -> Result<Emission, E>
where
    E: From<InvalidValue> + From<LayoutError>,
{
    let input = images.emission_input();
    let size = input.design().slide_size();
    let (bytes, diagnostics, keynote_diagnostics) = Package::build(
        SizePt::new(
            f64::from(size.width()) / 12700.0,
            f64::from(size.height()) / 12700.0,
        )?,
        |mut package| {
            let layouts = LayoutBindings::register(
                &mut package,
                input.design(),
                &input.pages().collect::<Vec<_>>(),
            )?;
            let mut pages = input.pages().map(|(source, page)| {
                // Both IDs and registrations originate in this sealed input;
                // callers can only observe the already-bound pair.
                let (_, layout) = layouts
                    .layouts
                    .iter()
                    .find(|(id, _)| *id == source)
                    .expect("the sealed input's layout was registered");
                (layout, page)
            });
            emit(
                DeckEmitter::new(package, input.design(), input.pages().map(|(_, page)| page)),
                &mut pages,
            )
        },
    )?;
    Ok((
        bytes,
        input.diagnostics_with(diagnostics),
        keynote_diagnostics,
    ))
}

#[derive(Debug)]
pub enum LayoutError {
    Package(PackageError),
    MissingPlaceholder { location: MeasurementLocation },
}

impl fmt::Display for LayoutError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Package(error) => error.fmt(f),
            Self::MissingPlaceholder { location } => write!(
                f,
                "{location}: content has no placeholder in the attached layout"
            ),
        }
    }
}

impl std::error::Error for LayoutError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Package(error) => Some(error),
            Self::MissingPlaceholder { .. } => None,
        }
    }
}

impl From<PackageError> for LayoutError {
    fn from(error: PackageError) -> Self {
        Self::Package(error)
    }
}

impl From<InvalidValue> for LayoutError {
    fn from(error: InvalidValue) -> Self {
        Self::Package(error.into())
    }
}

struct LayoutBindings<'package> {
    layouts: Vec<(LayoutId, BoundLayout<'package>)>,
}

pub(super) struct BoundLayout<'package> {
    reference: LayoutRef<'package>,
    placeholders: Vec<(Name, PlaceholderRef<'package>, FramePt)>,
    text_presets: Vec<(Name, PlaceholderRef<'package>, TextPresets<'package>)>,
    number: Option<BoundNumber<'package>>,
}

pub(super) struct BoundNumber<'package> {
    pub reference: NumberPlaceholderRef<'package>,
    pub frame: FramePt,
    pub presets: TextPresets<'package>,
}

impl<'package> LayoutBindings<'package> {
    // Placeholder content comes from an already classified first image on a
    // bound page. This is resource selection, never a second layout vote.
    fn register(
        package: &mut Package<'package>,
        design: &DesignInput,
        pages: &[(LayoutId, &PageOverrides<Arc<NativeImage>>)],
    ) -> Result<Self, LayoutError> {
        let mut layouts = Vec::new();
        for (source_id, layout) in design.identified_layouts() {
            // Derivation has already voted by decoded pixels. Carry its exact
            // chosen bytes; no PNG means the existing theme's light1 colour.
            let background = match layout.background_png() {
                Some(png) => SlideBackground::image(package.registrations().add_png_resource(png)),
                None => SlideBackground::solid(RgbColor::from_checked(
                    design.theme().colors.light1.into(),
                )),
            };
            let reference = package.add_layout(layout.name().as_str(), background)?;
            let mut placeholders = Vec::new();
            let mut text_presets = Vec::new();
            let mut has_body = false;
            for placeholder in layout.placeholders() {
                let frame = frame(placeholder.frame)?;
                let tag = placeholder.name.as_str();
                let (info, styles) = match &placeholder.content {
                    PlaceholderContent::Title(styles) => (
                        PlaceholderInfo::Defined(PlaceholderDefinition::new(
                            PlaceholderKind::Title,
                        )),
                        Some(styles),
                    ),
                    PlaceholderContent::Body(styles) if !has_body => {
                        has_body = true;
                        (
                            PlaceholderInfo::Defined(PlaceholderDefinition::new(
                                PlaceholderKind::Body,
                            )),
                            Some(styles),
                        )
                    }
                    PlaceholderContent::Body(styles) => {
                        (PlaceholderInfo::Tagged(tag.into()), Some(styles))
                    }
                    PlaceholderContent::Picture => (PlaceholderInfo::Tagged(tag.into()), None),
                };
                let handle = match styles {
                    Some(styles) => {
                        let presets = TextPresets::register(package.registrations(), styles);
                        let textbox = presets.textbox(package.registrations());
                        let handle =
                            package.add_text_placeholder(reference, textbox, frame, info, tag)?;
                        text_presets.push((placeholder.name.clone(), handle, presets));
                        handle
                    }
                    None => {
                        let sample = pages
                            .iter()
                            .filter(|(id, _)| *id == source_id)
                            .flat_map(|(_, page)| page.slots())
                            .filter(|slot| slot.name() == &placeholder.name)
                            .flat_map(|slot| slot.groups())
                            .filter_map(|group| group.content_fragment())
                            .find_map(|fragment| {
                                let data = match fragment.content() {
                                    ContentOverrides::Picture { src, picture, .. } => {
                                        picture.inherits_placeholder().then(|| {
                                            package.add_data_resource(
                                                src.kind().into(),
                                                src.bytes().to_vec(),
                                            )
                                        })
                                    }
                                    ContentOverrides::Raster { png, picture, .. } => picture
                                        .as_ref()
                                        .is_some_and(PicturePlacement::inherits_placeholder)
                                        .then(|| {
                                            package.add_data_resource(
                                                MediaKind::Png,
                                                png.as_slice().to_vec(),
                                            )
                                        }),
                                    ContentOverrides::Table { .. } => None,
                                }?;
                                Some(Picture::new(frame, data.picture()))
                            })
                            .ok_or_else(|| LayoutError::MissingPlaceholder {
                                location: MeasurementLocation::Slot {
                                    key: layout.name().as_str().into(),
                                    step: 0,
                                    slot: tag.into(),
                                },
                            })?;
                        // Measurement 3: the sample only supplies the layout
                        // frame and resource. Crop/radius masks live on each
                        // slide's image, where the actual placement is known.
                        package.add_picture_placeholder(reference, sample, info)?
                    }
                };
                placeholders.push((placeholder.name.clone(), handle, frame));
            }
            let number = layout
                .page_number()
                .map(|number| {
                    let frame = frame(number.frame)?;
                    let presets = TextPresets::root(package.registrations(), &number.style);
                    let text = super::text::number_prompt(presets.textbox(package.registrations()));
                    let handle = package.add_slide_number_placeholder(
                        reference,
                        SlideNumber::new(frame, number.wrap, text),
                    )?;
                    Ok::<_, LayoutError>(BoundNumber {
                        reference: handle,
                        frame,
                        presets,
                    })
                })
                .transpose()?;
            layouts.push((
                source_id,
                BoundLayout {
                    reference,
                    placeholders,
                    text_presets,
                    number,
                },
            ));
        }
        Ok(Self { layouts })
    }
}

impl<'package> BoundLayout<'package> {
    pub(super) fn number(&self) -> Option<&BoundNumber<'package>> {
        self.number.as_ref()
    }

    pub(super) fn text_placeholder(
        &self,
        name: &Name,
        location: &MeasurementLocation,
    ) -> Result<(PlaceholderRef<'package>, &TextPresets<'package>), LayoutError> {
        self.text_presets
            .iter()
            .find(|(candidate, _, _)| candidate == name)
            .map(|(_, handle, presets)| (*handle, presets))
            .ok_or_else(|| LayoutError::MissingPlaceholder {
                location: location.clone(),
            })
    }
    pub(super) fn reference(&self) -> LayoutRef<'package> {
        self.reference
    }

    pub(super) fn picture_placement(
        &self,
        name: &Name,
        location: &MeasurementLocation,
        picture: Option<&PicturePlacement>,
        ink: Rect,
    ) -> Result<(Option<PlaceholderRef<'package>>, FramePt), LayoutError> {
        match picture {
            Some(PicturePlacement::Placeholder { transform, .. }) => {
                let (_, handle, inherited) = self
                    .placeholders
                    .iter()
                    .find(|(candidate, _, _)| candidate == name)
                    .ok_or_else(|| LayoutError::MissingPlaceholder {
                        location: location.clone(),
                    })?;
                Ok((
                    Some(*handle),
                    transform.map(frame).transpose()?.unwrap_or(*inherited),
                ))
            }
            Some(PicturePlacement::Free { frame: rect, .. }) => Ok((None, frame(*rect)?)),
            None => Ok((None, frame(ink)?)),
        }
    }
}

pub(super) fn frame(rect: Rect) -> Result<FramePt, super::model::InvalidValue> {
    FramePt::new(
        points_from_emu(rect.x),
        points_from_emu(rect.y),
        points_from_emu(rect.width),
        points_from_emu(rect.height),
    )
}

#[cfg(test)]
mod tests {
    use super::super::model::SizePt;
    use super::*;
    use crate::pptx::design::*;

    fn empty_design() -> DesignInput {
        let fonts = FontPair {
            latin: Typeface::new("Helvetica").unwrap(),
            east_asian: Typeface::new("Helvetica").unwrap(),
        };
        let style = TextStyle {
            font_size: FontSize::new(2400).unwrap(),
            letter_spacing: LetterSpacing::new(0).unwrap(),
            color: crate::pptx::design::RgbColor::new(17, 34, 51),
            bold: false,
            italic: false,
            fonts: fonts.clone(),
            alignment: TextAlignment::Left,
            line_spacing: LineSpacing::new(3000).unwrap(),
            space_before: TextSpacing::new(0).unwrap(),
            indent: ParagraphIndent::default(),
            bullet: Bullet::None,
            bullet_color: None,
        };
        let black = OpaqueColor::new(0, 0, 0);
        let white = OpaqueColor::new(255, 255, 255);
        DesignInput::new(
            SlideSize::new(12192000, 6858000).unwrap(),
            ThemeInput {
                fonts: ThemeFonts {
                    major: fonts.clone(),
                    minor: fonts,
                },
                colors: ThemeColors {
                    dark1: black,
                    light1: OpaqueColor::new(23, 45, 67),
                    dark2: black,
                    light2: white,
                    accents: [black; 6],
                    hyperlink: black,
                    followed_hyperlink: black,
                },
            },
            style.clone(),
            style,
            LayoutInput::new(Name::new("empty").unwrap(), None, Vec::new(), None).unwrap(),
            Vec::new(),
        )
        .unwrap()
    }

    #[test]
    fn keyx_layout_without_capture_uses_theme_light1() {
        let design = empty_design();
        let bytes = Package::build(SizePt::new(960.0, 540.0).unwrap(), |mut package| {
            let bindings = LayoutBindings::register(&mut package, &design, &[]).unwrap();
            package
                .add_slide(bindings.layouts[0].1.reference())
                .unwrap();
            package.finish().unwrap()
        });
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        let main: serde_json::Value =
            serde_json::from_reader(archive.by_name("main.json").unwrap()).unwrap();
        let fill = &main["theme"]["slide_layouts"][0]["background"]["standard"];
        assert_eq!(
            fill.as_object().unwrap().keys().collect::<Vec<_>>(),
            ["color"]
        );
        let rgba = &fill["color"]["rgba"];
        assert_eq!(rgba["color_space"], "srgb");
        assert_eq!(rgba["alpha"], 1.0);
        for (channel, expected) in [
            ("red", 23.0 / 255.0),
            ("green", 45.0 / 255.0),
            ("blue", 67.0 / 255.0),
        ] {
            assert!(
                (rgba[channel].as_f64().unwrap() - expected).abs() < 1e-15,
                "{channel}"
            );
        }
        assert!(main["slides"][0].get("background").is_none());
        assert_eq!(archive.len(), 3, "solid backgrounds register no media");
    }

    #[test]
    fn keyx_missing_placeholder_is_a_located_error() {
        let design = empty_design();
        let location = MeasurementLocation::Slot {
            key: "slide".into(),
            step: 2,
            slot: "absent".into(),
        };
        Package::build(SizePt::new(960.0, 540.0).unwrap(), |mut package| {
            let bindings = LayoutBindings::register(&mut package, &design, &[]).unwrap();
            let layout = &bindings.layouts[0].1;
            let error = layout
                .picture_placement(
                    &Name::new("absent").unwrap(),
                    &location,
                    Some(&PicturePlacement::Placeholder {
                        alt: String::new(),
                        transform: None,
                    }),
                    Rect::from_px(crate::pptx::measure::Rect {
                        x: 0.0,
                        y: 0.0,
                        w: 1.0,
                        h: 1.0,
                    })
                    .unwrap(),
                )
                .unwrap_err();
            assert!(
                matches!(&error, LayoutError::MissingPlaceholder { location: actual } if actual == &location)
            );
            assert!(error
                .to_string()
                .starts_with("slide 'slide' step 2, slot 'absent':"));
        });
    }
}
