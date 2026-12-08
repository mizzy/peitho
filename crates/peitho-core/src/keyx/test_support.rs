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
    layout::{
        ContentOverrides, FragmentOverrides, PageOverrides, PicturePlacement, SlotGeometry,
        SlotGroup, TextContent,
    },
    measure::MeasurementLocation,
    ImageBytes, NativeImage,
};

use super::{
    layout::{self, BoundLayout},
    model::Text,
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

/// Task 4 attachment probe over one sealed derivation. It is deliberately not
/// the production exporter; unsupported content fails with its source location.
pub fn layout_probe(
    images: &ImageBytes,
    placeholder_png: &PngBytes,
) -> Result<ProbeOutput, ProbeError> {
    let (bytes, diagnostics) = layout::emit(
        images,
        placeholder_png,
        probe_textbox,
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

// The attachment probe uses Task 1's measured minimal text preset. Task 5
// measures and implements the complete text geometry and style mapping.
fn probe_textbox<'package>(
    package: &mut Package<'package>,
    style: &TextStyle,
) -> Result<PresetRef<'package, TextboxPreset>, LayoutError> {
    let paragraph = package.add_paragraph_preset(ParagraphStyle::new(
        style.fonts.latin.as_str(),
        f64::from(style.font_size.get()) / 100.0,
        style.bold,
        RgbColor::from_checked(style.color),
    )?);
    Ok(package.add_textbox_preset(paragraph, TextLayout::new(0.0, false)?))
}

enum ProbeObject<'package> {
    Text {
        placeholder: Option<PlaceholderRef<'package>>,
        frame: Option<FramePt>,
        text: Text,
    },
    Image {
        placeholder: Option<PlaceholderRef<'package>>,
        frame: Option<FramePt>,
        data: DataRef<'package>,
    },
}

fn probe_text(fragments: &[FragmentOverrides<TextContent>]) -> Text {
    Text::paragraphs(
        fragments
            .iter()
            .flat_map(|fragment| fragment.content().paragraphs())
            .map(|paragraph| {
                let mut text = String::new();
                for run in paragraph.runs() {
                    for _ in 0..run.break_before() {
                        text.push('\n');
                    }
                    text.push_str(run.text());
                }
                text
            }),
    )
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
    root_preset: &mut Option<PresetRef<'package, TextboxPreset>>,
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
                    objects.push((
                        location.clone(),
                        ProbeObject::Text {
                            placeholder: Some(layout.placeholder(slot.name(), &location)?),
                            frame,
                            text: probe_text(fragments),
                        },
                    ));
                }
                SlotGroup::TextBox { fragments, frame } => {
                    if root_preset.is_none() {
                        *root_preset = Some(probe_textbox(package, root_style)?);
                    }
                    objects.push((
                        location.clone(),
                        ProbeObject::Text {
                            placeholder: None,
                            frame: Some(layout::frame(*frame)?),
                            text: probe_text(fragments),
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
        fill_probe_object(&mut slide, &location, object, *root_preset)?;
    }
    Ok(())
}

fn fill_probe_object<'package>(
    slide: &mut SlideWriter<'_, 'package>,
    location: &MeasurementLocation,
    object: ProbeObject<'package>,
    root_preset: Option<PresetRef<'package, TextboxPreset>>,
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
            root_preset.expect("free text registered its root style"),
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
            let image = || ProbeObject::Image {
                placeholder: Some(placeholder),
                frame: None,
                data,
            };
            let mut foreign = package.add_slide(other);
            let error = fill_probe_object(&mut foreign, &location, image(), None).unwrap_err();
            assert!(
                matches!(&error, ProbeError::Fill { location: actual, source } if actual == &location && matches!(source.as_ref(), PackageError::ForeignLayoutPlaceholder))
            );
            assert!(error.to_string().starts_with(&format!("{location}: ")));
            let mut own = package.add_slide(first);
            let wrong = ProbeObject::Text {
                placeholder: Some(placeholder),
                frame: None,
                text: Text::single("wrong kind"),
            };
            let error = fill_probe_object(&mut own, &location, wrong, None).unwrap_err();
            assert!(
                matches!(&error, ProbeError::Fill { location: actual, source } if actual == &location && matches!(source.as_ref(), PackageError::WrongPlaceholderKind))
            );
            fill_probe_object(&mut own, &location, image(), None).unwrap();
            let error = fill_probe_object(&mut own, &location, image(), None).unwrap_err();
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
