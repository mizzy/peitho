//! Register each source identity once, preserving derivation's placeholder order.

use std::{fmt, sync::Arc};

use crate::pptx::{
    capture::CaptureDiagnostic,
    design::{DesignInput, LayoutId, Name, PlaceholderContent, PngBytes, Rect},
    layout::PageOverrides,
    measure::MeasurementLocation,
    ImageBytes, NativeImage,
};

use super::{
    model::{
        FramePt, InvalidValue, PlaceholderDefinition, PlaceholderInfo, PlaceholderKind, SizePt,
    },
    package::{DataRef, LayoutRef, MediaKind, Package, PackageError, PlaceholderRef},
    slide::{DeckEmitter, PageScope},
    text::{points_from_emu, TextPresets},
};

type EmissionPage<'layout, 'input, 'package> = (
    &'layout BoundLayout<'package>,
    &'input PageOverrides<Arc<NativeImage>>,
);
type Emission = (Vec<u8>, Vec<CaptureDiagnostic>);

/// Compose package construction and diagnostics around one sealed input.
pub(super) fn emit<'input, E>(
    images: &'input ImageBytes,
    image: &PngBytes,
    scope: PageScope,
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
    let (bytes, diagnostics) = Package::build(
        SizePt::new(
            f64::from(size.width()) / 12700.0,
            f64::from(size.height()) / 12700.0,
        )?,
        |mut package| {
            let image = package.add_data_resource(MediaKind::Png, image.as_slice().to_vec());
            let layouts = LayoutBindings::register(&mut package, input.design(), image)?;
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
            emit(DeckEmitter::new(package, input.design(), scope), &mut pages)
        },
    )?;
    Ok((bytes, input.diagnostics_with(diagnostics)))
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
            _ => None,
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
    placeholders: Vec<(Name, PlaceholderRef<'package>)>,
    text_presets: Vec<(Name, PlaceholderRef<'package>, TextPresets<'package>)>,
}

impl<'package> LayoutBindings<'package> {
    // The explicit image resource avoids walking pages to pick a sample.
    fn register(
        package: &mut Package<'package>,
        design: &DesignInput,
        image: DataRef<'package>,
    ) -> Result<Self, LayoutError> {
        let mut layouts = Vec::new();
        for (source_id, layout) in design.identified_layouts() {
            let reference = package.add_layout(layout.name().as_str())?;
            // Probe backgrounds reuse Task 1's container seam. Page overrides
            // and the complete background policy belong to Task 11.
            if let Some(png) = layout.background_png() {
                let data = package.add_data_resource(MediaKind::Png, png.as_slice().to_vec());
                package.set_layout_background(reference, data)?;
            }
            let mut placeholders = Vec::new();
            let mut text_presets = Vec::new();
            let mut has_body = false;
            for placeholder in layout.placeholders() {
                let frame = frame(placeholder.frame)?;
                let tag = placeholder.name.as_str();
                let (info, styles) = match &placeholder.content {
                    PlaceholderContent::Title(styles) => (
                        PlaceholderInfo::Defined(PlaceholderDefinition {
                            kind: PlaceholderKind::Title,
                        }),
                        Some(styles),
                    ),
                    PlaceholderContent::Body(styles) if !has_body => {
                        has_body = true;
                        (
                            PlaceholderInfo::Defined(PlaceholderDefinition {
                                kind: PlaceholderKind::Body,
                            }),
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
                        let handle = package.add_text_placeholder(
                            reference,
                            presets.textbox,
                            frame,
                            info,
                            tag,
                        )?;
                        text_presets.push((placeholder.name.clone(), handle, presets));
                        handle
                    }
                    None => package.add_image_placeholder(reference, frame, image, info)?,
                };
                placeholders.push((placeholder.name.clone(), handle));
            }
            layouts.push((
                source_id,
                BoundLayout {
                    reference,
                    placeholders,
                    text_presets,
                },
            ));
        }
        Ok(Self { layouts })
    }
}

impl<'package> BoundLayout<'package> {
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

    pub(super) fn placeholder(
        &self,
        name: &Name,
        location: &MeasurementLocation,
    ) -> Result<PlaceholderRef<'package>, LayoutError> {
        self.placeholders
            .iter()
            .find(|(candidate, _)| candidate == name)
            .map(|(_, handle)| *handle)
            .ok_or_else(|| LayoutError::MissingPlaceholder {
                location: location.clone(),
            })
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
                    light1: white,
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
    fn keyx_missing_placeholder_is_a_located_error() {
        let design = empty_design();
        let location = MeasurementLocation::Slot {
            key: "slide".into(),
            step: 2,
            slot: "absent".into(),
        };
        Package::build(SizePt::new(960.0, 540.0).unwrap(), |mut package| {
            let data = package.add_data_resource(MediaKind::Png, Vec::new());
            let bindings = LayoutBindings::register(&mut package, &design, data).unwrap();
            let layout = &bindings.layouts[0].1;
            let error = layout
                .placeholder(&Name::new("absent").unwrap(), &location)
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
