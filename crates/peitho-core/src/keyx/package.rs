//! Registration is the only source of identities and their wire spelling.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
    io::{Cursor, Write},
    marker::PhantomData,
};

use serde::{Serialize, Serializer};
use zip::{write::SimpleFileOptions, CompressionMethod, DateTime, ZipWriter};

use crate::export::measured::design::PngBytes;

use super::media::{AnimationLoop, Media};
use super::model::{
    CanvasObject, CharacterDelta, Fill, FramePt, InvalidValue, ListStyle, Manifest, PaintShape,
    ParagraphStyle, Picture, PlaceholderInfo, PlaceholderKind, Presentation, Property, SizePt,
    Slide, SlideBackground, SlideLayout, SlideNumber, SlideObject, SourceKind, Stroke, Text,
    TextFramePt, TextLayout, Textbox, Theme,
};

#[cfg(any(test, feature = "keyx-test-support"))]
use super::model::PlaceholderDefinition;

// Invariance prevents a handle from being coerced to a nested package's brand.
type Brand<'package> = PhantomData<fn(&'package ()) -> &'package ()>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LayoutRef<'package> {
    index: usize,
    brand: Brand<'package>,
}

/// A registered placeholder and the layout that owns it. Never a string key.
#[derive(Clone, Copy, Debug)]
pub struct PlaceholderRef<'package> {
    layout: LayoutRef<'package>,
    index: usize,
}

/// A predefined slide-number placeholder, minted with its owning layout.
#[derive(Clone, Copy, Debug)]
pub(super) struct NumberPlaceholderRef<'package>(PlaceholderRef<'package>);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParagraphPreset {}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextboxPreset {}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CharacterPreset {}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListPreset {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PresetRef<'package, K> {
    id: PresetId,
    brand: Brand<'package>,
    kind: PhantomData<K>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaKind {
    Png,
    Jpeg,
    Gif,
}

impl MediaKind {
    fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpg",
            Self::Gif => "gif",
        }
    }
}

impl From<crate::export::measured::media::MediaKind> for MediaKind {
    fn from(kind: crate::export::measured::media::MediaKind) -> Self {
        match kind {
            crate::export::measured::media::MediaKind::Png => Self::Png,
            crate::export::measured::media::MediaKind::Jpeg => Self::Jpeg,
            crate::export::measured::media::MediaKind::Gif => Self::Gif,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct DataRef<'package> {
    index: usize,
    kind: MediaKind,
    media: Media,
    brand: Brand<'package>,
}

/// Only PNG registration can mint a background resource handle.
#[derive(Clone, Copy, Debug)]
pub(super) struct PngRef<'package>(DataRef<'package>);

impl<'package> PngRef<'package> {
    pub(super) fn data(self) -> DataRef<'package> {
        self.0
    }
}

/// Registered still media, including single-frame GIF and PNG resources.
#[derive(Clone, Copy, Debug)]
pub(super) struct ImageRef<'package>(DataRef<'package>);

/// Only media classified as animated at registration can reach Movie.
#[derive(Clone, Copy, Debug)]
pub(super) struct AnimatedRef<'package> {
    data: DataRef<'package>,
    looping: AnimationLoop,
}

#[derive(Clone, Copy, Debug)]
pub(super) enum PictureRef<'package> {
    Still(ImageRef<'package>),
    Animated(AnimatedRef<'package>),
}

impl<'package> DataRef<'package> {
    pub(super) fn picture(self) -> PictureRef<'package> {
        match self.media {
            Media::Still => PictureRef::Still(ImageRef(self)),
            Media::Animated(looping) => PictureRef::Animated(AnimatedRef {
                data: self,
                looping,
            }),
        }
    }
}

impl<'package> AnimatedRef<'package> {
    pub(super) fn data(self) -> DataRef<'package> {
        self.data
    }

    pub(super) fn looping(self) -> AnimationLoop {
        self.looping
    }
}

impl<'package> ImageRef<'package> {
    pub(super) fn data(self) -> DataRef<'package> {
        self.0
    }
}

struct RegisteredData<'package> {
    reference: DataRef<'package>,
    bytes: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(into = "String")]
struct PresetId(usize);

impl From<PresetId> for String {
    fn from(id: PresetId) -> Self {
        format!("preset-{}", id.0 + 1)
    }
}

// Handles deliberately do not implement Serialize, Display, FromStr or
// Deserialize. Only these private field adapters can write reference strings.
pub(super) fn serialize_layout_ref<S: Serializer>(
    reference: &LayoutRef<'_>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(&format!("layout-{}", reference.index + 1))
}

pub(super) fn serialize_preset_ref<S: Serializer, K>(
    reference: &PresetRef<'_, K>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    reference.id.serialize(serializer)
}

fn data_filename(reference: DataRef<'_>) -> String {
    format!(
        "resource-{}.{}",
        reference.index + 1,
        reference.kind.extension()
    )
}

pub(super) fn serialize_data_ref<S: Serializer>(
    reference: &DataRef<'_>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(&data_filename(*reference))
}

#[derive(Serialize)]
struct RegisteredPreset<T> {
    identifier: PresetId,
    #[serde(skip_serializing_if = "Option::is_none")]
    parent_identifier: Option<PresetId>,
    properties: T,
}

#[derive(Serialize)]
#[serde(untagged)]
enum Preset<'package> {
    Paragraph(RegisteredPreset<ParagraphStyle>),
    Textbox(RegisteredPreset<TextboxProperties<'package>>),
    Character(RegisteredPreset<CharacterDelta>),
    List(RegisteredPreset<ListStyle>),
}

#[derive(Serialize)]
struct ParagraphAdoption<'package> {
    #[serde(serialize_with = "serialize_preset_ref")]
    preset_identifier: PresetRef<'package, ParagraphPreset>,
}

#[derive(Serialize)]
struct TextboxProperties<'package> {
    paragraph_properties: ParagraphAdoption<'package>,
    stroke: Stroke,
    #[serde(skip_serializing_if = "Property::is_omitted")]
    fill: Property<Fill<'package>>,
    layout_properties: TextLayout,
}

/// A generative scope: neither this package nor any handle can escape it.
pub struct Package<'package> {
    main: Presentation<'package>,
    registrations: Registrations<'package>,
}

/// Registration-only access while a page is open. No constructor, layout
/// mutation or slide creation is available outside the package owner.
pub struct Registrations<'package> {
    presets: Vec<Preset<'package>>,
    data: Vec<RegisteredData<'package>>,
}

impl<'package> Registrations<'package> {
    pub(super) fn add_list_preset(&mut self, style: ListStyle) -> PresetRef<'package, ListPreset> {
        // Numbering::plan uses preset equality to decide whether Keynote can
        // count on. Deduplicate by the full ListStyle so equal styles share a
        // preset; without this reuse every numbered item would need list_start.
        let id = self
            .presets
            .iter()
            .find_map(|preset| match preset {
                Preset::List(preset) if preset.properties == style => Some(preset.identifier),
                _ => None,
            })
            .unwrap_or_else(|| {
                let id = PresetId(self.presets.len());
                self.presets.push(Preset::List(RegisteredPreset {
                    identifier: id,
                    parent_identifier: None,
                    properties: style,
                }));
                id
            });
        PresetRef {
            id,
            brand: PhantomData,
            kind: PhantomData,
        }
    }

    pub(super) fn add_character_preset(
        &mut self,
        delta: CharacterDelta,
    ) -> PresetRef<'package, CharacterPreset> {
        // CharacterProperties explicitly inherits absent keys from the paragraph
        // in effect. No parent is required by Apple's schema: deduplicate only
        // the delta, so the same override can inherit from different paragraphs.
        let id = self
            .presets
            .iter()
            .find_map(|preset| match preset {
                Preset::Character(preset) if preset.properties == delta => Some(preset.identifier),
                _ => None,
            })
            .unwrap_or_else(|| {
                let id = PresetId(self.presets.len());
                self.presets.push(Preset::Character(RegisteredPreset {
                    identifier: id,
                    parent_identifier: None,
                    properties: delta,
                }));
                id
            });
        PresetRef {
            id,
            brand: PhantomData,
            kind: PhantomData,
        }
    }

    pub fn add_paragraph_preset(
        &mut self,
        style: ParagraphStyle,
    ) -> PresetRef<'package, ParagraphPreset> {
        self.register_paragraph(None, style)
    }

    /// A parent can only be an already-registered preset of the same kind.
    pub fn add_paragraph_preset_with_parent(
        &mut self,
        parent: PresetRef<'package, ParagraphPreset>,
        style: ParagraphStyle,
    ) -> PresetRef<'package, ParagraphPreset> {
        self.register_paragraph(Some(parent), style)
    }

    fn register_paragraph(
        &mut self,
        parent: Option<PresetRef<'package, ParagraphPreset>>,
        properties: ParagraphStyle,
    ) -> PresetRef<'package, ParagraphPreset> {
        let id = PresetId(self.presets.len());
        self.presets.push(Preset::Paragraph(RegisteredPreset {
            identifier: id,
            parent_identifier: parent.map(|p| p.id),
            properties,
        }));
        PresetRef {
            id,
            brand: PhantomData,
            kind: PhantomData,
        }
    }

    pub fn add_textbox_preset(
        &mut self,
        paragraph: PresetRef<'package, ParagraphPreset>,
        layout: TextLayout,
    ) -> PresetRef<'package, TextboxPreset> {
        let id = PresetId(self.presets.len());
        self.presets.push(Preset::Textbox(RegisteredPreset {
            identifier: id,
            parent_identifier: None,
            properties: TextboxProperties {
                paragraph_properties: ParagraphAdoption {
                    preset_identifier: paragraph,
                },
                stroke: Stroke::Empty,
                fill: Property::Null,
                layout_properties: layout,
            },
        }));
        PresetRef {
            id,
            brand: PhantomData,
            kind: PhantomData,
        }
    }

    /// Number fields take their entire style from the textbox preset. Reuse
    /// matching registered properties, including the layout's original style.
    pub(super) fn add_number_textbox_preset(
        &mut self,
        style: ParagraphStyle,
    ) -> PresetRef<'package, TextboxPreset> {
        let paragraph = self
            .presets
            .iter()
            .find_map(|preset| match preset {
                Preset::Paragraph(preset)
                    if preset.parent_identifier.is_none() && preset.properties == style =>
                {
                    Some(PresetRef::<ParagraphPreset> {
                        id: preset.identifier,
                        brand: PhantomData,
                        kind: PhantomData,
                    })
                }
                _ => None,
            })
            .unwrap_or_else(|| self.add_paragraph_preset(style));
        let layout = TextLayout::measured();
        self.presets
            .iter()
            .find_map(|preset| match preset {
                Preset::Textbox(preset)
                    if preset.properties.paragraph_properties.preset_identifier == paragraph
                        && preset.properties.layout_properties == layout =>
                {
                    Some(PresetRef {
                        id: preset.identifier,
                        brand: PhantomData,
                        kind: PhantomData,
                    })
                }
                _ => None,
            })
            .unwrap_or_else(|| self.add_textbox_preset(paragraph, layout))
    }

    /// Register one resource per (media kind, byte sequence).
    /// The sealed input already validated its media kind; never sniff it again.
    pub fn add_data_resource(&mut self, kind: MediaKind, bytes: Vec<u8>) -> DataRef<'package> {
        // Reuse the typed frame fact too: layout samples, repeated pictures
        // and later slides must never walk the same media bytes again.
        if let Some(existing) = self
            .data
            .iter()
            .find(|data| data.reference.kind == kind && data.bytes == bytes)
        {
            return existing.reference;
        }
        let reference = DataRef {
            index: self.data.len(),
            kind,
            media: Media::classify(kind, &bytes),
            brand: PhantomData,
        };
        self.data.push(RegisteredData { reference, bytes });
        reference
    }

    pub(super) fn add_png_resource(&mut self, png: &PngBytes) -> PngRef<'package> {
        PngRef(self.add_data_resource(MediaKind::Png, png.as_slice().to_vec()))
    }
}

impl Package<'_> {
    pub fn build<T>(size: SizePt, build: impl for<'package> FnOnce(Package<'package>) -> T) -> T {
        build(Package {
            main: Presentation {
                type_identifier: "com.apple.apps.content-language.presentation",
                theme: Theme {
                    locale: "en_US",
                    slide_layouts: Vec::new(),
                },
                slide_size: size,
                slides: Vec::new(),
            },
            registrations: Registrations {
                presets: Vec::new(),
                data: Vec::new(),
            },
        })
    }
}

impl<'package> Package<'package> {
    pub(super) fn registrations(&mut self) -> &mut Registrations<'package> {
        &mut self.registrations
    }

    #[cfg(any(test, feature = "keyx-test-support"))]
    pub fn add_paragraph_preset(
        &mut self,
        style: ParagraphStyle,
    ) -> PresetRef<'package, ParagraphPreset> {
        self.registrations.add_paragraph_preset(style)
    }

    #[cfg(any(test, feature = "keyx-test-support"))]
    pub fn add_paragraph_preset_with_parent(
        &mut self,
        parent: PresetRef<'package, ParagraphPreset>,
        style: ParagraphStyle,
    ) -> PresetRef<'package, ParagraphPreset> {
        self.registrations
            .add_paragraph_preset_with_parent(parent, style)
    }

    #[cfg(any(test, feature = "keyx-test-support"))]
    pub fn add_textbox_preset(
        &mut self,
        paragraph: PresetRef<'package, ParagraphPreset>,
        layout: TextLayout,
    ) -> PresetRef<'package, TextboxPreset> {
        self.registrations.add_textbox_preset(paragraph, layout)
    }

    pub(super) fn add_layout(
        &mut self,
        name: impl Into<String>,
        background: SlideBackground<'package>,
    ) -> Result<LayoutRef<'package>, PackageError> {
        self.register_layout(name, Some(background))
    }

    #[cfg(feature = "keyx-test-support")]
    pub fn add_probe_layout(
        &mut self,
        name: impl Into<String>,
    ) -> Result<LayoutRef<'package>, PackageError> {
        self.register_layout(name, None)
    }

    fn register_layout(
        &mut self,
        name: impl Into<String>,
        background: Option<SlideBackground<'package>>,
    ) -> Result<LayoutRef<'package>, PackageError> {
        let name = name.into();
        if self.main.theme.slide_layouts.iter().any(|l| l.name == name) {
            return Err(PackageError::DuplicateLayoutName);
        }
        let reference = LayoutRef {
            index: self.main.theme.slide_layouts.len(),
            brand: PhantomData,
        };
        self.main.theme.slide_layouts.push(SlideLayout {
            identifier: reference,
            name,
            background,
            contents: Vec::new(),
        });
        Ok(reference)
    }

    #[cfg(any(test, feature = "keyx-test-support"))]
    pub fn add_title_placeholder(
        &mut self,
        layout: LayoutRef<'package>,
        preset: PresetRef<'package, TextboxPreset>,
        frame: FramePt,
    ) -> Result<PlaceholderRef<'package>, PackageError> {
        self.add_text_placeholder(
            layout,
            preset,
            frame,
            PlaceholderInfo::Defined(PlaceholderDefinition::title()),
            "Title",
        )
    }

    #[cfg(any(test, feature = "keyx-test-support"))]
    pub(super) fn add_text_placeholder(
        &mut self,
        layout: LayoutRef<'package>,
        preset: PresetRef<'package, TextboxPreset>,
        frame: FramePt,
        info: PlaceholderInfo,
        prompt: &str,
    ) -> Result<PlaceholderRef<'package>, PackageError> {
        let text = super::text::layout_prompt(preset, prompt.to_owned())?;
        self.add_text_placeholder_text(layout, frame, info, text)
    }

    pub(super) fn add_text_placeholder_text(
        &mut self,
        layout: LayoutRef<'package>,
        frame: FramePt,
        info: PlaceholderInfo,
        text: Text<'package>,
    ) -> Result<PlaceholderRef<'package>, PackageError> {
        self.add_placeholder(
            layout,
            info,
            CanvasObject::Textbox(Textbox {
                geometry: TextFramePt::new(frame),
                preset_identifier: text.preset(),
                text,
            }),
        )
    }

    pub(super) fn add_picture_placeholder(
        &mut self,
        layout: LayoutRef<'package>,
        picture: Picture<'package>,
        info: PlaceholderInfo,
    ) -> Result<PlaceholderRef<'package>, PackageError> {
        self.add_placeholder(layout, info, picture.into_placeholder().into_object())
    }

    pub(super) fn add_slide_number_placeholder(
        &mut self,
        layout: LayoutRef<'package>,
        number: SlideNumber<'package>,
    ) -> Result<NumberPlaceholderRef<'package>, PackageError> {
        let object = number.into_object();
        self.add_placeholder(
            layout,
            object
                .placeholder_info
                .expect("number has a predefined placeholder"),
            object.object,
        )
        .map(NumberPlaceholderRef)
    }

    fn add_placeholder(
        &mut self,
        layout: LayoutRef<'package>,
        info: PlaceholderInfo,
        object: CanvasObject<'package>,
    ) -> Result<PlaceholderRef<'package>, PackageError> {
        let contents = &mut self
            .main
            .theme
            .slide_layouts
            .get_mut(layout.index)
            .ok_or(PackageError::MissingLayout)?
            .contents;
        for existing in contents
            .iter()
            .filter_map(|object| object.placeholder_info.as_ref())
        {
            match (existing, &info) {
                (PlaceholderInfo::Defined(a), PlaceholderInfo::Defined(b)) if a.kind == b.kind => {
                    return Err(if b.kind == PlaceholderKind::Title {
                        PackageError::DuplicateTitlePlaceholder
                    } else {
                        PackageError::DuplicatePlaceholder
                    });
                }
                (PlaceholderInfo::Tagged(a), PlaceholderInfo::Tagged(b)) if a == b => {
                    return Err(PackageError::DuplicatePlaceholder);
                }
                _ => {}
            }
        }
        let reference = PlaceholderRef {
            layout,
            index: contents.len(),
        };
        contents.push(SlideObject {
            source_kind: SourceKind::Placeholder,
            object,
            placeholder_info: Some(info),
        });
        Ok(reference)
    }

    #[cfg(any(test, feature = "keyx-test-support"))]
    pub fn add_slide(
        &mut self,
        layout: LayoutRef<'package>,
    ) -> Result<SlideWriter<'_, 'package>, PackageError> {
        let slide = self.new_slide(layout);
        let placeholders = &self
            .main
            .theme
            .slide_layouts
            .get(layout.index)
            .ok_or(PackageError::MissingLayout)?
            .contents;
        self.main.slides.push(slide);
        Ok(SlideWriter {
            slide: self.main.slides.last_mut().ok_or(PackageError::NoSlides)?,
            placeholders,
            filled_placeholders: BTreeSet::new(),
        })
    }

    fn new_slide(&self, layout: LayoutRef<'package>) -> Slide<'package> {
        Slide {
            identifier: format!("slide-{}", self.main.slides.len() + 1),
            layout,
            background: None,
            contents: Vec::new(),
            note: None,
        }
    }

    /// Keep the page writer alive while its emitter registers sparse presets.
    /// The writer borrows only the local page and a snapshot of its placeholders.
    pub(super) fn with_slide<E: From<PackageError>>(
        &mut self,
        layout: LayoutRef<'package>,
        emit: impl FnOnce(&mut Registrations<'package>, &mut SlideWriter<'_, 'package>) -> Result<(), E>,
    ) -> Result<(), E> {
        let placeholders = self
            .main
            .theme
            .slide_layouts
            .get(layout.index)
            .ok_or(PackageError::MissingLayout)?
            .contents
            .clone();
        let mut slide = self.new_slide(layout);
        emit(
            &mut self.registrations,
            &mut SlideWriter {
                slide: &mut slide,
                placeholders: &placeholders,
                filled_placeholders: BTreeSet::new(),
            },
        )?;
        self.main.slides.push(slide);
        Ok(())
    }

    pub fn add_data_resource(&mut self, kind: MediaKind, bytes: Vec<u8>) -> DataRef<'package> {
        self.registrations.add_data_resource(kind, bytes)
    }

    /// Same metadata and deflate level as the PPTX writer. JSON-first order
    /// matches Keynote; sorting resources by filename is Peitho's determinism choice.
    pub fn finish(self) -> Result<Vec<u8>, PackageError> {
        if self.main.slides.is_empty() {
            return Err(PackageError::NoSlides);
        }
        let entries = [
            ("main.json".to_owned(), serde_json::to_vec(&self.main)?),
            (
                "manifest.json".to_owned(),
                serde_json::to_vec(&Manifest {
                    package_version: "1.0",
                })?,
            ),
            (
                "presets.json".to_owned(),
                serde_json::to_vec(&self.registrations.presets)?,
            ),
        ];
        let data: BTreeMap<_, _> = self
            .registrations
            .data
            .into_iter()
            .map(|resource| {
                (
                    format!("Data/{}", data_filename(resource.reference)),
                    resource.bytes,
                )
            })
            .collect();
        let options = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Deflated)
            .compression_level(Some(6))
            .last_modified_time(DateTime::default())
            .unix_permissions(0o644);
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        for (name, bytes) in entries.into_iter().chain(data) {
            zip.start_file(name, options)?;
            zip.write_all(&bytes).map_err(zip::result::ZipError::Io)?;
        }
        Ok(zip.finish()?.into_inner())
    }
}

pub struct SlideWriter<'writer, 'package> {
    slide: &'writer mut Slide<'package>,
    placeholders: &'writer [SlideObject<'package>],
    filled_placeholders: BTreeSet<usize>,
}

impl<'package> SlideWriter<'_, 'package> {
    pub(super) fn set_note(&mut self, note: super::text::Note<'package>) {
        self.slide.note = Some(note);
    }

    pub(super) fn set_background(&mut self, png: PngRef<'package>) {
        self.slide.background = Some(SlideBackground::image(png));
    }

    #[cfg(feature = "keyx-test-support")]
    pub(super) fn set_solid_background_for_probe(&mut self, color: super::model::RgbColor) {
        self.slide.background = Some(SlideBackground::solid(color));
    }

    pub(super) fn prepend_paint(&mut self, shapes: Vec<PaintShape>) {
        self.slide.contents.splice(
            0..0,
            shapes.into_iter().map(|shape| SlideObject {
                source_kind: SourceKind::User,
                object: CanvasObject::Shape(shape),
                placeholder_info: None,
            }),
        );
    }

    #[cfg(any(test, feature = "keyx-test-support"))]
    pub fn fill_text(
        &mut self,
        placeholder: PlaceholderRef<'package>,
        text: impl Into<String>,
    ) -> Result<(), PackageError> {
        let object = self.placeholder(placeholder)?;
        let CanvasObject::Textbox(textbox) = object.object else {
            return Err(PackageError::WrongPlaceholderKind);
        };
        self.fill_text_at(
            placeholder,
            None,
            Text::single(textbox.preset_identifier, text)?,
        )
    }

    fn placeholder(
        &self,
        placeholder: PlaceholderRef<'package>,
    ) -> Result<SlideObject<'package>, PackageError> {
        if placeholder.layout != self.slide.layout {
            return Err(PackageError::ForeignLayoutPlaceholder);
        }
        if self.filled_placeholders.contains(&placeholder.index) {
            return Err(PackageError::PlaceholderAlreadyFilled);
        }
        self.placeholders
            .get(placeholder.index)
            .cloned()
            .ok_or(PackageError::MissingPlaceholder)
    }

    pub(super) fn fill_text_at(
        &mut self,
        placeholder: PlaceholderRef<'package>,
        frame: Option<FramePt>,
        text: Text<'package>,
    ) -> Result<(), PackageError> {
        let mut object = self.placeholder(placeholder)?;
        let CanvasObject::Textbox(textbox) = &mut object.object else {
            return Err(PackageError::WrongPlaceholderKind);
        };
        if textbox.preset_identifier != text.preset() {
            return Err(PackageError::MismatchedTextPreset);
        }
        textbox.text = text;
        if let Some(frame) = frame {
            textbox.geometry = TextFramePt::new(frame);
        }
        self.slide.contents.push(object);
        self.filled_placeholders.insert(placeholder.index);
        Ok(())
    }

    pub(super) fn add_textbox(&mut self, frame: FramePt, text: Text<'package>) {
        self.slide.contents.push(SlideObject {
            source_kind: SourceKind::User,
            object: CanvasObject::Textbox(Textbox {
                geometry: TextFramePt::new(frame),
                preset_identifier: text.preset(),
                text,
            }),
            placeholder_info: None,
        });
    }

    pub(super) fn fill_slide_number(
        &mut self,
        placeholder: NumberPlaceholderRef<'package>,
        number: SlideNumber<'package>,
    ) -> Result<(), PackageError> {
        let inherited = self.placeholder(placeholder.0)?;
        let object = number.into_object();
        if !matches!(inherited.object, CanvasObject::Textbox(_)) {
            return Err(PackageError::WrongPlaceholderKind);
        }
        // Measurement 5: the slide object's preset styles its field. P1 checks
        // a preset different from the layout's; ordinary text stays stricter.
        self.slide.contents.push(object);
        self.filled_placeholders.insert(placeholder.0.index);
        Ok(())
    }

    pub(super) fn add_literal_number(
        &mut self,
        frame: FramePt,
        wrap: crate::export::measured::design::BodyWrap,
        number: super::text::LiteralNumber<'package>,
    ) {
        let text = number.into_text();
        self.slide.contents.push(SlideObject {
            source_kind: SourceKind::User,
            object: CanvasObject::Textbox(Textbox {
                geometry: TextFramePt::number(frame, wrap),
                preset_identifier: text.preset(),
                text,
            }),
            placeholder_info: None,
        });
    }

    pub(super) fn add_table(&mut self, table: super::model::Table<'package>) {
        self.slide.contents.push(SlideObject {
            source_kind: SourceKind::User,
            object: CanvasObject::Table(table),
            placeholder_info: None,
        });
    }

    pub(super) fn fill_picture(
        &mut self,
        placeholder: PlaceholderRef<'package>,
        picture: Picture<'package>,
    ) -> Result<(), PackageError> {
        let mut object = self.placeholder(placeholder)?;
        if !matches!(
            object.object,
            CanvasObject::Image(_) | CanvasObject::Movie(_)
        ) {
            return Err(PackageError::WrongPlaceholderKind);
        }
        object.object = picture.into_placeholder().into_object();
        self.slide.contents.push(object);
        self.filled_placeholders.insert(placeholder.index);
        Ok(())
    }

    pub(super) fn add_picture(&mut self, picture: Picture<'package>) {
        self.slide.contents.push(SlideObject {
            source_kind: SourceKind::User,
            object: picture.into_object(),
            placeholder_info: None,
        });
    }
}

#[derive(Debug)]
pub enum PackageError {
    InvalidValue(InvalidValue),
    DuplicateLayoutName,
    DuplicateTitlePlaceholder,
    DuplicatePlaceholder,
    ForeignLayoutPlaceholder,
    MissingLayout,
    MissingPlaceholder,
    WrongPlaceholderKind,
    MismatchedTextPreset,
    PlaceholderAlreadyFilled,
    NoSlides,
    Json(serde_json::Error),
    Zip(zip::result::ZipError),
}

impl fmt::Display for PackageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidValue(e) => e.fmt(f),
            Self::DuplicateLayoutName => f.write_str("layout names must be unique"),
            Self::DuplicateTitlePlaceholder => {
                f.write_str("the layout already has a title placeholder")
            }
            Self::DuplicatePlaceholder => f.write_str("the layout already has this placeholder"),
            Self::ForeignLayoutPlaceholder => {
                f.write_str("the placeholder belongs to another layout")
            }
            Self::MissingLayout => f.write_str("the slide layout is not registered"),
            Self::MissingPlaceholder => {
                f.write_str("the placeholder is not registered in this layout")
            }
            Self::WrongPlaceholderKind => {
                f.write_str("the placeholder has a different object kind")
            }
            Self::MismatchedTextPreset => {
                f.write_str("text was built with a different text-box preset")
            }
            Self::PlaceholderAlreadyFilled => {
                f.write_str("the slide's placeholder is already filled")
            }
            Self::NoSlides => f.write_str("a Keynote package must contain at least one slide"),
            Self::Json(e) => e.fmt(f),
            Self::Zip(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for PackageError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::InvalidValue(e) => Some(e),
            Self::Json(e) => Some(e),
            Self::Zip(e) => Some(e),
            _ => None,
        }
    }
}

impl From<InvalidValue> for PackageError {
    fn from(error: InvalidValue) -> Self {
        Self::InvalidValue(error)
    }
}
impl From<serde_json::Error> for PackageError {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error)
    }
}
impl From<zip::result::ZipError> for PackageError {
    fn from(error: zip::result::ZipError) -> Self {
        Self::Zip(error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keyx::model::{FramePt, ParagraphStyle, RgbColor, TextLayout};

    fn white_background<'package>() -> SlideBackground<'package> {
        SlideBackground::solid(RgbColor::new(1.0, 1.0, 1.0).unwrap())
    }

    fn title_style() -> ParagraphStyle {
        ParagraphStyle::new(
            "Helvetica-Bold",
            42.0,
            true,
            RgbColor::new(0.09, 0.09, 0.09).unwrap(),
        )
        .unwrap()
    }

    #[test]
    fn keyx_unregistered_placeholder_returns_an_error() {
        let error = Package::build(SizePt::new(960.0, 540.0).unwrap(), |mut p| {
            let layout = p.add_layout("lookup", white_background()).unwrap();
            let missing = PlaceholderRef { layout, index: 0 };
            p.add_slide(layout)
                .unwrap()
                .fill_text(missing, "text")
                .expect_err("accepted an unregistered placeholder")
        });
        assert!(error.to_string().contains("not registered"), "{error}");
    }

    #[test]
    fn keyx_unregistered_slide_layout_returns_an_error() {
        let error = Package::build(SizePt::new(960.0, 540.0).unwrap(), |mut p| {
            let missing = LayoutRef {
                index: 0,
                brand: PhantomData,
            };
            p.with_slide(missing, |_, _| Ok::<_, PackageError>(()))
                .expect_err("accepted an unregistered layout")
        });
        assert!(error.to_string().contains("not registered"), "{error}");
    }

    #[test]
    fn keyx_page_writer_registers_presets_and_keeps_paint_behind_existing_content() {
        use crate::keyx::model::{CharacterFill, Color};
        let bytes = Package::build(SizePt::new(960.0, 540.0).unwrap(), |mut p| {
            let layout = p.add_layout("page-writer", white_background()).unwrap();
            p.add_slide(layout).unwrap();
            p.with_slide(layout, |p, slide| {
                let paragraph = p.add_paragraph_preset(title_style());
                let textbox = p.add_textbox_preset(paragraph, TextLayout::measured());
                slide.add_textbox(
                    FramePt::new(54.0, 96.0, 852.0, 240.0).unwrap(),
                    Text::single(textbox, "content").unwrap(),
                );
                let shape = |x| PaintShape {
                    geometry: FramePt::new(x, 96.0, 30.0, 40.0).unwrap(),
                    fill: Some(CharacterFill {
                        color: Color::Rgba(RgbColor::new(0.1, 0.2, 0.3).unwrap()),
                    }),
                    stroke: Stroke::Empty,
                    path: None,
                };
                slide.prepend_paint(vec![shape(10.0), shape(20.0)]);
                Ok::<_, PackageError>(())
            })
            .unwrap();
            p.add_slide(layout).unwrap();
            p.finish().unwrap()
        });
        let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
        let main: serde_json::Value =
            serde_json::from_reader(zip.by_name("main.json").unwrap()).unwrap();
        let slides = main["slides"].as_array().unwrap();
        assert_eq!(
            slides
                .iter()
                .map(|s| s["identifier"].as_str().unwrap())
                .collect::<Vec<_>>(),
            ["slide-1", "slide-2", "slide-3"]
        );
        let contents = slides[1]["contents"].as_array().unwrap();
        assert_eq!(
            contents[0]["object"]["shape"]["geometry"]["position"]["x"],
            10.0
        );
        assert_eq!(
            contents[1]["object"]["shape"]["geometry"]["position"]["x"],
            20.0
        );
        assert_eq!(
            contents[2]["object"]["textbox"]["text"]["paragraphs"][0]["contents"][0]["run"]
                ["string"],
            "content"
        );
    }

    #[test]
    fn keyx_data_resources_deduplicate_by_kind_and_bytes() {
        let bytes = Package::build(SizePt::new(960.0, 540.0).unwrap(), |mut p| {
            let first = p.add_data_resource(MediaKind::Png, b"same".to_vec());
            let again = p.add_data_resource(MediaKind::Png, b"same".to_vec());
            assert_eq!(first.index, again.index);
            let jpeg = p.add_data_resource(MediaKind::Jpeg, b"same".to_vec());
            assert_ne!(first.index, jpeg.index);
            let different = p.add_data_resource(MediaKind::Png, b"different".to_vec());
            assert_ne!(first.index, different.index);
            let layout = p.add_layout("resources", white_background()).unwrap();
            p.add_slide(layout).unwrap();
            p.finish().unwrap()
        });
        let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
        let names: Vec<_> = (0..archive.len())
            .map(|index| archive.by_index(index).unwrap().name().to_owned())
            .filter(|name| name.starts_with("Data/"))
            .collect();
        assert_eq!(
            names,
            [
                "Data/resource-1.png",
                "Data/resource-2.jpg",
                "Data/resource-3.png"
            ]
        );
    }

    #[test]
    fn keyx_tagged_image_handles_reject_foreign_and_wrong_kind_fills_atomically() {
        Package::build(SizePt::new(960.0, 540.0).unwrap(), |mut p| {
            let first = p.add_layout("first", white_background()).unwrap();
            let second = p.add_layout("second", white_background()).unwrap();
            let data = p.add_data_resource(MediaKind::Png, Vec::new()).picture();
            let frame = FramePt::new(10.0, 20.0, 30.0, 40.0).unwrap();
            let picture = || Picture::new(frame, data);
            let image = p
                .add_picture_placeholder(first, picture(), PlaceholderInfo::Tagged("image".into()))
                .unwrap();
            assert!(matches!(
                p.add_picture_placeholder(
                    first,
                    picture(),
                    PlaceholderInfo::Tagged("image".into())
                ),
                Err(PackageError::DuplicatePlaceholder)
            ));
            let mut foreign = p.add_slide(second).unwrap();
            assert!(matches!(
                foreign.fill_picture(image, picture()),
                Err(PackageError::ForeignLayoutPlaceholder)
            ));
            assert!(foreign.slide.contents.is_empty());
            let mut own = p.add_slide(first).unwrap();
            assert!(matches!(
                own.fill_text(image, "wrong kind"),
                Err(PackageError::WrongPlaceholderKind)
            ));
            assert!(own.slide.contents.is_empty());
            own.fill_picture(image, picture()).unwrap();
            assert!(matches!(
                own.fill_picture(image, picture()),
                Err(PackageError::PlaceholderAlreadyFilled)
            ));
            assert_eq!(own.slide.contents.len(), 1);
        });
    }

    #[test]
    fn keyx_foreign_layout_placeholder_is_rejected_without_mutating_the_slide() {
        Package::build(SizePt::new(960.0, 540.0).unwrap(), |mut p| {
            let paragraph = p.add_paragraph_preset(title_style());
            let textbox = p.add_textbox_preset(paragraph, TextLayout::measured());
            let first = p.add_layout("first", white_background()).unwrap();
            let second = p.add_layout("second", white_background()).unwrap();
            let title = p
                .add_title_placeholder(
                    first,
                    textbox,
                    FramePt::new(54.0, 48.0, 852.0, 44.0).unwrap(),
                )
                .unwrap();
            let mut slide = p.add_slide(second).unwrap();
            assert!(matches!(
                slide.fill_text(title, "Wrong layout"),
                Err(PackageError::ForeignLayoutPlaceholder)
            ));
            assert!(p.main.slides[0].contents.is_empty());
            assert!(p.finish().is_ok());
        });
    }

    #[test]
    fn keyx_registration_and_fill_reject_duplicates_atomically() {
        Package::build(SizePt::new(960.0, 540.0).unwrap(), |mut p| {
            let paragraph = p.add_paragraph_preset(title_style());
            let textbox = p.add_textbox_preset(paragraph, TextLayout::measured());
            let layout = p.add_layout("minimal", white_background()).unwrap();
            assert!(p.add_layout("minimal", white_background()).is_err());
            let frame = FramePt::new(54.0, 48.0, 852.0, 44.0).unwrap();
            let title = p.add_title_placeholder(layout, textbox, frame).unwrap();
            assert!(p.add_title_placeholder(layout, textbox, frame).is_err());
            let mut slide = p.add_slide(layout).unwrap();
            slide.fill_text(title, "Title").unwrap();
            assert!(matches!(
                slide.fill_text(title, "Again"),
                Err(PackageError::PlaceholderAlreadyFilled)
            ));
            assert_eq!(p.main.theme.slide_layouts.len(), 1);
            assert_eq!(p.main.theme.slide_layouts[0].contents.len(), 1);
            assert_eq!(p.main.slides[0].contents.len(), 1);
        });
    }

    #[test]
    fn keyx_title_registration_checks_the_placeholder_kind() {
        Package::build(SizePt::new(960.0, 540.0).unwrap(), |mut p| {
            let paragraph = p.add_paragraph_preset(title_style());
            let textbox = p.add_textbox_preset(paragraph, TextLayout::measured());
            let layout = p.add_layout("minimal", white_background()).unwrap();
            let frame = FramePt::new(54.0, 48.0, 852.0, 44.0).unwrap();
            let body = p
                .add_text_placeholder(
                    layout,
                    textbox,
                    frame,
                    PlaceholderInfo::Defined(PlaceholderDefinition::body()),
                    "Body",
                )
                .unwrap();
            let title = p
                .add_title_placeholder(layout, textbox, frame)
                .expect("a body placeholder must not prevent registering a title");
            assert_ne!(body.index, title.index);
            assert!(matches!(
                p.add_title_placeholder(layout, textbox, frame),
                Err(PackageError::DuplicateTitlePlaceholder)
            ));
            assert_eq!(p.main.theme.slide_layouts[layout.index].contents.len(), 2);
        });
    }

    #[test]
    fn keyx_slide_fills_each_placeholder_once_independently() {
        Package::build(SizePt::new(960.0, 540.0).unwrap(), |mut p| {
            let paragraph = p.add_paragraph_preset(title_style());
            let textbox = p.add_textbox_preset(paragraph, TextLayout::measured());
            let layout = p.add_layout("minimal", white_background()).unwrap();
            let frame = FramePt::new(54.0, 48.0, 852.0, 44.0).unwrap();
            let body = p
                .add_text_placeholder(
                    layout,
                    textbox,
                    frame,
                    PlaceholderInfo::Defined(PlaceholderDefinition::body()),
                    "Body",
                )
                .unwrap();
            let title = p.add_title_placeholder(layout, textbox, frame).unwrap();
            let mut slide = p.add_slide(layout).unwrap();
            slide.fill_text(body, "Body").unwrap();
            slide
                .fill_text(title, "A different title")
                .expect("filling another placeholder must not block the title");
            for placeholder in [body, title] {
                assert!(matches!(
                    slide.fill_text(placeholder, "Again"),
                    Err(PackageError::PlaceholderAlreadyFilled)
                ));
            }
            p.add_slide(layout)
                .unwrap()
                .fill_text(title, "Next slide")
                .unwrap();
            assert_eq!(p.main.slides[0].contents.len(), 2);
            assert_eq!(p.main.slides[1].contents.len(), 1);
        });
    }

    #[test]
    fn keyx_layout_prompt_rejects_literal_separators() {
        for separator in [
            '\n', '\r', '\u{000B}', '\u{000C}', '\u{0085}', '\u{2028}', '\u{2029}',
        ] {
            Package::build(SizePt::new(960.0, 540.0).unwrap(), |mut p| {
                let paragraph = p.add_paragraph_preset(title_style());
                let textbox = p.add_textbox_preset(paragraph, TextLayout::measured());
                let layout = p.add_layout("prompt audit", white_background()).unwrap();
                let error = p
                    .add_text_placeholder(
                        layout,
                        textbox,
                        FramePt::new(54.0, 48.0, 852.0, 44.0).unwrap(),
                        PlaceholderInfo::Defined(PlaceholderDefinition::title()),
                        &format!("before{separator}after"),
                    )
                    .unwrap_err();
                assert!(
                    error
                        .to_string()
                        .contains("literal line separators in prompt text"),
                    "{separator:?}: {error}"
                );
            });
        }
    }

    #[test]
    fn keyx_fill_text_changes_the_slide_but_keeps_the_layout_prompt() {
        let bytes = Package::build(SizePt::new(960.0, 540.0).unwrap(), |mut p| {
            let paragraph = p.add_paragraph_preset(title_style());
            let textbox = p.add_textbox_preset(paragraph, TextLayout::measured());
            let layout = p.add_layout("minimal", white_background()).unwrap();
            let title = p
                .add_title_placeholder(
                    layout,
                    textbox,
                    FramePt::new(54.0, 48.0, 852.0, 44.0).unwrap(),
                )
                .unwrap();
            p.add_slide(layout)
                .unwrap()
                .fill_text(title, "A different title")
                .unwrap();
            p.finish().unwrap()
        });
        let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
        let main: serde_json::Value =
            serde_json::from_reader(zip.by_name("main.json").unwrap()).unwrap();
        assert_eq!(
            main["theme"]["slide_layouts"][0]["contents"][0]["object"]["textbox"]["text"]
                ["paragraphs"][0]["contents"][0]["run"]["string"],
            "Title"
        );
        assert_eq!(
            main["slides"][0]["contents"][0]["object"]["textbox"]["text"]["paragraphs"][0]
                ["contents"][0]["run"]["string"],
            "A different title"
        );
    }

    #[test]
    fn keyx_cannot_finish_without_a_slide() {
        let result = Package::build(SizePt::new(960.0, 540.0).unwrap(), |p| p.finish());
        assert!(matches!(result, Err(PackageError::NoSlides)));
    }

    #[test]
    fn keyx_package_omits_every_optional_field_when_unset() {
        let bytes = Package::build(SizePt::new(960.0, 540.0).unwrap(), |mut p| {
            let paragraph = p.add_paragraph_preset(title_style());
            let textbox = p.add_textbox_preset(paragraph, TextLayout::measured());
            let layout = p.add_layout("minimal", white_background()).unwrap();
            let title = p
                .add_title_placeholder(
                    layout,
                    textbox,
                    FramePt::new(54.0, 48.0, 852.0, 44.0).unwrap(),
                )
                .unwrap();
            p.add_slide(layout)
                .unwrap()
                .fill_text(title, "Title")
                .unwrap();
            let Preset::Textbox(preset) = &mut p.registrations.presets[1] else {
                unreachable!()
            };
            preset.properties.fill = Property::Omitted;
            p.finish().unwrap()
        });
        let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
        let main: serde_json::Value =
            serde_json::from_reader(zip.by_name("main.json").unwrap()).unwrap();
        let presets: serde_json::Value =
            serde_json::from_reader(zip.by_name("presets.json").unwrap()).unwrap();
        assert!(main["theme"]["slide_layouts"][0]
            .get("background")
            .is_some());
        assert!(main["slides"][0].get("background").is_none());
        for preset in presets.as_array().unwrap() {
            assert!(preset.get("parent_identifier").is_none());
            assert!(preset["properties"].get("fill").is_none());
        }
    }

    #[test]
    fn keyx_resources_and_preset_parents_are_registered_with_their_handles() {
        use std::io::{Cursor, Read};
        let mut png_bytes = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut png_bytes, 1, 1);
            encoder.set_color(png::ColorType::Rgb);
            encoder.set_depth(png::BitDepth::Eight);
            encoder
                .write_header()
                .unwrap()
                .write_image_data(&[17, 34, 51])
                .unwrap();
        }
        let png = PngBytes::new(png_bytes).unwrap();
        let bytes = Package::build(SizePt::new(960.0, 540.0).unwrap(), |mut p| {
            let parent = p.add_paragraph_preset(title_style());
            let child = p.add_paragraph_preset_with_parent(parent, title_style());
            let textbox = p.add_textbox_preset(child, TextLayout::measured());
            let data = p.registrations().add_png_resource(&png);
            assert!(matches!(
                p.registrations.data[data.data().index].reference.kind,
                MediaKind::Png
            ));
            for index in 1..10 {
                p.add_data_resource(MediaKind::Png, vec![index]);
            }
            let layout = p
                .add_layout("resource probe", SlideBackground::image(data))
                .unwrap();
            let title = p
                .add_title_placeholder(
                    layout,
                    textbox,
                    FramePt::new(54.0, 48.0, 852.0, 44.0).unwrap(),
                )
                .unwrap();
            p.add_slide(layout)
                .unwrap()
                .fill_text(title, "Title")
                .unwrap();
            p.finish().unwrap()
        });
        let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
        let names: Vec<_> = (0..zip.len())
            .map(|index| zip.by_index(index).unwrap().name().to_owned())
            .collect();
        assert_eq!(
            names,
            [
                "main.json",
                "manifest.json",
                "presets.json",
                "Data/resource-1.png",
                "Data/resource-10.png",
                "Data/resource-2.png",
                "Data/resource-3.png",
                "Data/resource-4.png",
                "Data/resource-5.png",
                "Data/resource-6.png",
                "Data/resource-7.png",
                "Data/resource-8.png",
                "Data/resource-9.png",
            ]
        );
        let mut main = String::new();
        zip.by_name("main.json")
            .unwrap()
            .read_to_string(&mut main)
            .unwrap();
        let main: serde_json::Value = serde_json::from_str(&main).unwrap();
        assert_eq!(
            main["theme"]["slide_layouts"][0]["background"]["standard"]["image"]["resource"]
                ["indirect"]["filename"],
            "resource-1.png"
        );
        let mut presets = String::new();
        zip.by_name("presets.json")
            .unwrap()
            .read_to_string(&mut presets)
            .unwrap();
        let presets: serde_json::Value = serde_json::from_str(&presets).unwrap();
        assert_eq!(presets[1]["parent_identifier"], presets[0]["identifier"]);
        let mut data = Vec::new();
        zip.by_name("Data/resource-1.png")
            .unwrap()
            .read_to_end(&mut data)
            .unwrap();
        assert_eq!(data, png.as_slice());
    }

    #[test]
    fn keyx_number_registration_and_fill_keep_layout_ownership() {
        use crate::export::measured::design::BodyWrap;
        Package::build(SizePt::new(960.0, 540.0).unwrap(), |mut package| {
            let paragraph = package.add_paragraph_preset(ParagraphStyle::default());
            let textbox = package.add_textbox_preset(paragraph, TextLayout::measured());
            let frame = FramePt::new(860.0, 500.0, 80.0, 24.0).unwrap();
            let number = || {
                SlideNumber::new(
                    frame,
                    BodyWrap::NoWrap,
                    super::super::text::number_prompt(textbox),
                )
            };
            let background = || {
                SlideBackground::solid(super::super::model::RgbColor::new(1.0, 1.0, 1.0).unwrap())
            };
            let own = package.add_layout("own", background()).unwrap();
            let other = package.add_layout("other", background()).unwrap();
            let handle = package.add_slide_number_placeholder(own, number()).unwrap();
            assert!(matches!(
                package.add_slide_number_placeholder(own, number()),
                Err(PackageError::DuplicatePlaceholder)
            ));
            assert!(matches!(
                package
                    .add_slide(other)
                    .unwrap()
                    .fill_slide_number(handle, number()),
                Err(PackageError::ForeignLayoutPlaceholder)
            ));
            let mut slide = package.add_slide(own).unwrap();
            slide.fill_slide_number(handle, number()).unwrap();
            assert!(matches!(
                slide.fill_slide_number(handle, number()),
                Err(PackageError::PlaceholderAlreadyFilled)
            ));
        });
    }

    #[test]
    fn keyx_number_presets_deduplicate_the_entire_effective_style() {
        Package::build(SizePt::new(960.0, 540.0).unwrap(), |mut package| {
            let mut style = ParagraphStyle::new(
                "Helvetica",
                14.0,
                true,
                super::super::model::RgbColor::new(1.0, 0.0, 0.0).unwrap(),
            )
            .unwrap();
            let paragraph = package.add_paragraph_preset(style.clone());
            let original = package.add_textbox_preset(paragraph, TextLayout::measured());
            let registry = package.registrations();
            assert_eq!(registry.add_number_textbox_preset(style.clone()), original);
            assert_eq!(registry.presets.len(), 2);
            style.alignment = super::super::model::Alignment::Right.into();
            let styled = registry.add_number_textbox_preset(style.clone());
            assert_ne!(styled, original);
            assert_eq!(registry.add_number_textbox_preset(style.clone()), styled);
            assert_eq!(registry.presets.len(), 4);
            style.character_properties.as_mut().unwrap().bold = false.into();
            let normal = registry.add_number_textbox_preset(style.clone());
            assert_ne!(normal, styled);
            assert_eq!(registry.add_number_textbox_preset(style), normal);
            assert_eq!(registry.presets.len(), 6);
        });
    }
}
