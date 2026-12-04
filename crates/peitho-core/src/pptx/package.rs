//! Owned OPC parts, package-allocated identities, and deterministic ZIP output.
//!
//! XML bodies supply the children of a part's root element. The package owns
//! the root, namespaces, relationship graph, and presentation/master ID lists.
//! Schema validation of the supplied children belongs to the part emitters.
//! Relationship IDs appear inside caller-written XML strings, so their use is
//! not type-checked, and `finish()` does not verify bodies. Relationship IDs
//! are unique within one package, so cross-part misuse within that package
//! leaves an unresolved ID that the test-only structural checker detects.
//! The checker cannot detect an ID from another `Package::build` when its
//! value matches a local ID.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fmt;
use std::io::{Cursor, Write};
use std::marker::PhantomData;

use zip::{write::SimpleFileOptions, CompressionMethod, DateTime, ZipWriter};

const P: &str = "http://schemas.openxmlformats.org/presentationml/2006/main";
const A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const OPC: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
const CONTENT_TYPES: &str = "http://schemas.openxmlformats.org/package/2006/content-types";
const XML_DECLARATION: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>";

// Both the package and every handle are invariant in the generative brand.
type Brand<'package> = PhantomData<fn(&'package ()) -> &'package ()>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PartId(usize);

macro_rules! handles {
    ($($name:ident),+ $(,)?) => {$(
        /// An opaque part identity, usable only inside its package's build scope.
        #[derive(Clone, Copy, Debug)]
        pub struct $name<'package> {
            part: PartId,
            brand: Brand<'package>,
        }

        impl $name<'_> {
            fn new(part: PartId) -> Self {
                Self { part, brand: PhantomData }
            }
        }
    )+};
}

handles!(MasterHandle, LayoutHandle, SlideHandle, MediaHandle);

/// The supported image content types and their canonical extensions.
///
/// Formats requiring conversion or a fallback belong to the picture emitter:
///
/// ```compile_fail
/// use peitho_core::pptx::package::MediaKind;
/// let _ = MediaKind::Svg;
/// ```
///
/// ```compile_fail
/// use peitho_core::pptx::package::MediaKind;
/// let _ = MediaKind::Webp;
/// ```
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
            Self::Jpeg => "jpeg",
            Self::Gif => "gif",
        }
    }

    fn content_type(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::Gif => "image/gif",
        }
    }
}

/// Master child XML surrounding its package-generated layout ID list.
///
/// Put `cSld`/`clrMap` before the list and `txStyles` after it. Other parts take
/// plain strings; presentation children follow all package-generated ID lists.
#[derive(Default)]
pub struct SplitXml {
    before_ids: String,
    after_ids: String,
}

impl SplitXml {
    pub fn new(before_ids: impl Into<String>, after_ids: impl Into<String>) -> Self {
        Self {
            before_ids: before_ids.into(),
            after_ids: after_ids.into(),
        }
    }
}

/// Named XML bodies for the presentation and its independent slide and notes themes.
#[derive(Default)]
pub struct DesignXml {
    /// Presentation children after its package-generated ID lists.
    pub presentation_body: String,
    pub slide_theme_body: String,
    pub notes_theme_body: String,
}

/// The complete design: presentation children after its generated ID lists,
/// slide theme and master, its first layout, and an independent notes theme
/// and master.
///
/// Both masters and the first layout receive an owned writer for background
/// media and hyperlinks. Requiring the first layout writer prevents a master
/// without layouts.
pub struct DesignBodies<MasterBody, FirstLayoutBody, NotesMasterBody> {
    presentation_body: String,
    slide_theme_body: String,
    slide_master_body: MasterBody,
    first_layout_body: FirstLayoutBody,
    notes_theme_body: String,
    notes_master_body: NotesMasterBody,
}

impl<MasterBody, FirstLayoutBody, NotesMasterBody>
    DesignBodies<MasterBody, FirstLayoutBody, NotesMasterBody>
{
    pub fn new<LayoutBody: Into<String>, NotesBody: Into<String>>(
        xml: DesignXml,
        slide_master_body: MasterBody,
        first_layout_body: FirstLayoutBody,
        notes_master_body: NotesMasterBody,
    ) -> Self
    where
        MasterBody: for<'brand> FnOnce(&mut PartWriter<'_, 'brand>) -> SplitXml,
        FirstLayoutBody: for<'brand> FnOnce(&mut PartWriter<'_, 'brand>) -> LayoutBody,
        NotesMasterBody: for<'brand> FnOnce(&mut PartWriter<'_, 'brand>) -> NotesBody,
    {
        Self {
            presentation_body: xml.presentation_body,
            slide_theme_body: xml.slide_theme_body,
            slide_master_body,
            first_layout_body,
            notes_theme_body: xml.notes_theme_body,
            notes_master_body,
        }
    }
}

/// An allocated relationship ID. Its only public operation is XML formatting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RelationshipId(u32);

impl fmt::Display for RelationshipId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "rId{}", self.0)
    }
}

/// An XML writer bound to the part being created.
///
/// Media cannot be created without this owner. Creation and attachment return
/// the owner's allocated rId, ready for `a:blip/@r:embed` or `a:hlinkClick/@r:id`.
pub struct PartWriter<'writer, 'package> {
    registry: &'writer mut Registry,
    owner: PartId,
    brand: Brand<'package>,
}

impl<'package> PartWriter<'_, 'package> {
    /// Deduplicate by bytes and kind, then register this owner's image relationship.
    pub fn add_media(
        &mut self,
        bytes: &[u8],
        kind: MediaKind,
    ) -> (MediaHandle<'package>, RelationshipId) {
        let existing = self.registry.parts.iter().position(|part| {
            part.kind == ContentKind::Media(kind)
                && matches!(&part.body, PartBody::Media(content) if content == bytes)
        });
        let media = match existing {
            Some(index) => PartId(index),
            None => self.registry.add_owned(
                Some(self.owner),
                ContentKind::Media(kind),
                PartBody::Media(bytes.to_vec()),
            ),
        };
        let relationship = self.registry.relate(
            Some(self.owner),
            RelationshipKind::Image,
            Target::Internal(media),
        );
        (MediaHandle::new(media), relationship)
    }

    /// Attach an existing image to this owner (idempotent for this owner/image).
    pub fn attach_media(&mut self, media: MediaHandle<'package>) -> RelationshipId {
        self.registry.relate(
            Some(self.owner),
            RelationshipKind::Image,
            Target::Internal(media.part),
        )
    }

    /// An external relationship has no corresponding package part.
    ///
    /// Hyperlinks require a classified and OPC-encoded target:
    ///
    /// ```compile_fail
    /// use peitho_core::pptx::package::{DesignBodies, DesignXml, Package, SplitXml};
    /// let design = DesignBodies::new(DesignXml::default(), |body| {
    ///         body.add_external_hyperlink("https://example.com/");
    ///         SplitXml::default()
    /// }, |_| "<p:cSld/>", |_| "");
    /// Package::build(design, |package, _, _| package.finish().unwrap());
    /// ```
    ///
    /// A parsed URL alone cannot bypass the closed scheme classification or
    /// the single relationship-target conversion:
    ///
    /// ```compile_fail
    /// use peitho_core::pptx::package::PartWriter;
    /// fn bypass(writer: &mut PartWriter<'_, '_>, url: &url::Url) {
    ///     writer.add_external_hyperlink(url);
    /// }
    /// ```
    pub fn add_external_hyperlink(
        &mut self,
        target: &super::links::RelationshipTarget,
    ) -> RelationshipId {
        self.registry.relate(
            Some(self.owner),
            RelationshipKind::Hyperlink,
            Target::External(target.clone()),
        )
    }
}

/// An OPC package whose parts are created only through owned operations.
///
/// `build` introduces a fresh, invariant lifetime brand. Handles cannot escape
/// that scope or be used in a nested package, even though both packages are live.
///
/// ```
/// use peitho_core::pptx::package::{DesignBodies, DesignXml, Package, SplitXml};
/// let design = DesignBodies::new(
///     DesignXml {
///         presentation_body: "".into(),
///         slide_theme_body: "<a:themeElements/>".into(),
///         notes_theme_body: "<a:themeElements/>".into(),
///     },
///     |_| SplitXml::new("<p:cSld/>", ""),
///     |_| "<p:cSld/>",
///     |_| "<p:cSld/>",
/// );
/// let bytes = Package::build(design, |package, _master, _first_layout| {
///     // The master and first layout already exist, even without slides.
///     package.finish().unwrap()
/// });
/// assert!(bytes.starts_with(b"PK"));
/// ```
///
/// A handle cannot escape as the build scope's return value:
///
/// ```compile_fail
/// use peitho_core::pptx::package::{DesignBodies, DesignXml, Package, SplitXml};
/// let design = DesignBodies::new(
///     DesignXml::default(), |_| SplitXml::default(), |_| "<p:cSld/>", |_| "",
/// );
/// let master = Package::build(design, |_, master, _| master);
/// ```
///
/// The first layout's writer cannot be omitted:
///
/// ```compile_fail
/// use peitho_core::pptx::package::{DesignBodies, DesignXml, Package, SplitXml};
/// let design = DesignBodies::new(DesignXml::default(), |_| SplitXml::default(), |_| "");
/// Package::build(design, |package, _, _| package.finish().unwrap());
/// ```
///
/// A presentation takes only an after-lists body; split bodies belong to masters:
///
/// ```compile_fail
/// use peitho_core::pptx::package::{DesignBodies, DesignXml, Package, SplitXml};
/// let design = DesignBodies::new(
///     DesignXml {
///         presentation_body: SplitXml::new("<p:sldSz/>", ""),
///         ..DesignXml::default()
///     },
///     |_| SplitXml::default(), |_| "<p:cSld/>", |_| "",
/// );
/// Package::build(design, |_, _, _| ());
/// ```
///
/// A master body must explicitly split its children:
///
/// ```compile_fail
/// use peitho_core::pptx::package::{DesignBodies, DesignXml, Package, SplitXml};
/// let design = DesignBodies::new(
///     DesignXml::default(), |_| "<p:cSld/>", |_| "<p:cSld/>", |_| "",
/// );
/// Package::build(design, |_, _, _| ());
/// ```
///
/// A master from another package cannot own a layout:
///
/// ```compile_fail
/// use peitho_core::pptx::package::{DesignBodies, DesignXml, Package, SplitXml};
/// let design = DesignBodies::new(
///     DesignXml::default(), |_| SplitXml::default(), |_| "<p:cSld/>", |_| "",
/// );
/// Package::build(design, |_, master, _| {
///     let design = DesignBodies::new(
///         DesignXml::default(), |_| SplitXml::default(), |_| "<p:cSld/>", |_| "",
///     );
///     Package::build(design, |mut second, _, _| {
///         second.add_layout(master, |_| "<p:cSld/>");
///     });
/// });
/// ```
///
/// The first layout cannot be used by another package either:
///
/// ```compile_fail
/// use peitho_core::pptx::package::{DesignBodies, DesignXml, Package, SplitXml};
/// let design = DesignBodies::new(
///     DesignXml::default(), |_| SplitXml::default(), |_| "<p:cSld/>", |_| "",
/// );
/// Package::build(design, |_, _, first_layout| {
///     let design = DesignBodies::new(
///         DesignXml::default(), |_| SplitXml::default(), |_| "<p:cSld/>", |_| "",
///     );
///     Package::build(design, |mut second, _, _| {
///         second.add_slide(first_layout, |_| "<p:cSld/>");
///     });
/// });
/// ```
///
/// Nor can an image be attached across package scopes:
///
/// ```compile_fail
/// use peitho_core::pptx::package::{DesignBodies, DesignXml, MediaKind, Package, SplitXml};
/// let design = DesignBodies::new(
///     DesignXml::default(), |_| SplitXml::default(), |_| "<p:cSld/>", |_| "",
/// );
/// Package::build(design, |mut first, master, _| {
///     let mut image = None;
///     first.add_layout(master, |body| {
///         image = Some(body.add_media(b"image", MediaKind::Png).0);
///         "<p:cSld/>"
///     });
///     let design = DesignBodies::new(
///         DesignXml::default(), |_| SplitXml::default(), |_| "<p:cSld/>", |_| "",
///     );
///     Package::build(design, |mut second, master, _| {
///         second.add_layout(master, |body| {
///             body.attach_media(image.unwrap());
///             "<p:cSld/>"
///         });
///     });
/// });
/// ```
///
/// Media created in a design closure cannot be attached in the build scope:
///
/// ```compile_fail
/// use std::cell::Cell;
/// use peitho_core::pptx::package::{DesignBodies, DesignXml, MediaKind, Package, SplitXml};
/// let image = Cell::new(None);
/// let design = DesignBodies::new(DesignXml::default(), |body| {
///     image.set(Some(body.add_media(b"master image", MediaKind::Png).0));
///     SplitXml::default()
/// }, |_| "<p:cSld/>", |_| "");
/// Package::build(design, |mut package, master, _| {
///     package.add_layout(master, |body| {
///         body.attach_media(image.get().unwrap());
///         "<p:cSld/>"
///     });
/// });
/// ```
///
/// There is no ownerless media creation operation:
///
/// ```compile_fail
/// use peitho_core::pptx::package::{DesignBodies, DesignXml, MediaKind, Package, SplitXml};
/// let design = DesignBodies::new(
///     DesignXml::default(), |_| SplitXml::default(), |_| "<p:cSld/>", |_| "",
/// );
/// Package::build(design, |mut package, _, _| {
///     package.add_media(b"image", MediaKind::Png);
/// });
/// ```
pub struct Package<'package> {
    registry: Registry,
    presentation: PartId,
    notes_master: PartId,
    brand: Brand<'package>,
}

impl<'package> Package<'package> {
    /// Create the presentation, its single slide master and first layout, the
    /// notes master, their independent themes, standard properties, and metadata
    /// before entering the build scope. Both theme bodies may be identical.
    /// The scope receives the package, master handle, and first layout handle;
    /// `add_layout` registers any further layouts.
    /// Presentation children follow its generated master, notes-master and slide
    /// ID lists, which must precede all other children in `CT_Presentation`.
    pub fn build<Output, LayoutBody: Into<String>, NotesBody: Into<String>>(
        design: DesignBodies<
            impl for<'brand> FnOnce(&mut PartWriter<'_, 'brand>) -> SplitXml,
            impl for<'brand> FnOnce(&mut PartWriter<'_, 'brand>) -> LayoutBody,
            impl for<'brand> FnOnce(&mut PartWriter<'_, 'brand>) -> NotesBody,
        >,
        build: impl for<'brand> FnOnce(
            Package<'brand>,
            MasterHandle<'brand>,
            LayoutHandle<'brand>,
        ) -> Output,
    ) -> Output {
        let mut registry = Registry::default();
        let presentation = registry.add_owned(
            None,
            ContentKind::Presentation,
            PartBody::Xml(design.presentation_body),
        );
        let theme = registry.add_owned(
            Some(presentation),
            ContentKind::Theme,
            PartBody::Xml(design.slide_theme_body),
        );
        let master = registry.add_xml(Some(presentation), ContentKind::Master);
        registry.relate(
            Some(master),
            RelationshipKind::Theme,
            Target::Internal(theme),
        );
        let notes_master = registry.add_xml(Some(presentation), ContentKind::NotesMaster);
        registry.add_owned(
            Some(notes_master),
            ContentKind::Theme,
            PartBody::Xml(design.notes_theme_body),
        );
        for kind in [
            ContentKind::PresProps,
            ContentKind::ViewProps,
            ContentKind::TableStyles,
        ] {
            registry.add_xml(Some(presentation), kind);
        }
        registry.add_owned(
            None,
            ContentKind::CoreProperties,
            PartBody::Xml(
                concat!(
                    "<dc:creator>Peitho</dc:creator><cp:lastModifiedBy>Peitho</cp:lastModifiedBy>",
                    "<dcterms:created xsi:type=\"dcterms:W3CDTF\">1980-01-01T00:00:00Z</dcterms:created>",
                    "<dcterms:modified xsi:type=\"dcterms:W3CDTF\">1980-01-01T00:00:00Z</dcterms:modified>"
                ).into(),
            ),
        );
        registry.add_owned(
            None,
            ContentKind::AppProperties,
            PartBody::Xml("<Application>Peitho</Application>".into()),
        );
        let mut package = Package {
            registry,
            presentation,
            notes_master,
            brand: PhantomData,
        };
        package.write_body(master, |writer| {
            PartBody::Master((design.slide_master_body)(writer))
        });
        package.write_body(notes_master, |writer| {
            PartBody::Xml((design.notes_master_body)(writer).into())
        });
        let master = MasterHandle::new(master);
        let first_layout = package.add_layout(master, design.first_layout_body);
        build(package, master, first_layout)
    }

    pub fn add_layout<B: Into<String>>(
        &mut self,
        master: MasterHandle<'package>,
        body: impl FnOnce(&mut PartWriter<'_, 'package>) -> B,
    ) -> LayoutHandle<'package> {
        let layout = self
            .registry
            .add_xml(Some(master.part), ContentKind::Layout);
        self.registry.relate(
            Some(layout),
            RelationshipKind::Master,
            Target::Internal(master.part),
        );
        self.write_body(layout, |writer| PartBody::Xml(body(writer).into()));
        LayoutHandle::new(layout)
    }

    pub fn add_slide<B: Into<String>>(
        &mut self,
        layout: LayoutHandle<'package>,
        body: impl FnOnce(&mut PartWriter<'_, 'package>) -> B,
    ) -> SlideHandle<'package> {
        let slide = self
            .registry
            .add_xml(Some(self.presentation), ContentKind::Slide);
        self.registry.relate(
            Some(slide),
            RelationshipKind::Layout,
            Target::Internal(layout.part),
        );
        self.write_body(slide, |writer| PartBody::Xml(body(writer).into()));
        SlideHandle::new(slide)
    }

    /// Add notes using this package's single notes master.
    pub fn add_notes<B: Into<String>>(
        &mut self,
        slide: SlideHandle<'package>,
        body: impl FnOnce(&mut PartWriter<'_, 'package>) -> B,
    ) -> Result<(), NotesAlreadyPresent> {
        if self.registry.parts[slide.part.0]
            .relationships
            .iter()
            .any(|relationship| relationship.kind == RelationshipKind::NotesSlide)
        {
            return Err(NotesAlreadyPresent);
        }
        let notes = self
            .registry
            .add_xml(Some(slide.part), ContentKind::NotesSlide);
        self.registry.relate(
            Some(notes),
            RelationshipKind::Slide,
            Target::Internal(slide.part),
        );
        self.registry.relate(
            Some(notes),
            RelationshipKind::NotesMaster,
            Target::Internal(self.notes_master),
        );
        self.write_body(notes, |writer| PartBody::Xml(body(writer).into()));
        Ok(())
    }

    fn write_body(
        &mut self,
        owner: PartId,
        body: impl FnOnce(&mut PartWriter<'_, 'package>) -> PartBody,
    ) {
        let xml = body(&mut PartWriter {
            registry: &mut self.registry,
            owner,
            brand: PhantomData,
        });
        self.registry.parts[owner.0].body = xml;
    }

    /// Serialize canonical, sorted entries with fixed metadata and deflate level.
    pub fn finish(self) -> zip::result::ZipResult<Vec<u8>> {
        let mut entries = BTreeMap::new();
        entries.insert(
            "[Content_Types].xml".to_owned(),
            Cow::Owned(self.registry.content_types().into_bytes()),
        );
        entries.insert(
            "_rels/.rels".to_owned(),
            Cow::Owned(self.registry.relationships_xml(None).into_bytes()),
        );
        for (index, part) in self.registry.parts.iter().enumerate() {
            let content = match &part.body {
                PartBody::Xml(_) | PartBody::Master(_) => {
                    Cow::Owned(self.registry.part_xml(part).into_bytes())
                }
                PartBody::Media(bytes) => Cow::Borrowed(bytes.as_slice()),
            };
            entries.insert(part.name.clone(), content);
            if !part.relationships.is_empty() {
                let (directory, file) = part
                    .name
                    .rsplit_once('/')
                    .expect("canonical part has a directory");
                entries.insert(
                    format!("{directory}/_rels/{file}.rels"),
                    Cow::Owned(
                        self.registry
                            .relationships_xml(Some(PartId(index)))
                            .into_bytes(),
                    ),
                );
            }
        }
        let options = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Deflated)
            .compression_level(Some(6))
            .last_modified_time(DateTime::default())
            .unix_permissions(0o644);
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        for (name, body) in entries {
            writer.start_file(name, options)?;
            writer.write_all(&body)?;
        }
        Ok(writer.finish()?.into_inner())
    }
}

/// A slide can own at most one notes slide; a rejected call changes no parts.
#[derive(Debug)]
pub struct NotesAlreadyPresent;

impl fmt::Display for NotesAlreadyPresent {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("the slide already has notes")
    }
}

impl std::error::Error for NotesAlreadyPresent {}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ContentKind {
    Presentation,
    Master,
    Layout,
    Slide,
    NotesMaster,
    NotesSlide,
    Theme,
    PresProps,
    ViewProps,
    TableStyles,
    CoreProperties,
    AppProperties,
    Media(MediaKind),
}

impl ContentKind {
    fn name(self, ordinal: u32) -> String {
        match self {
            Self::Presentation => "ppt/presentation.xml".into(),
            Self::Master => format!("ppt/slideMasters/slideMaster{ordinal}.xml"),
            Self::Layout => format!("ppt/slideLayouts/slideLayout{ordinal}.xml"),
            Self::Slide => format!("ppt/slides/slide{ordinal}.xml"),
            Self::NotesMaster => "ppt/notesMasters/notesMaster1.xml".into(),
            Self::NotesSlide => format!("ppt/notesSlides/notesSlide{ordinal}.xml"),
            Self::Theme => format!("ppt/theme/theme{ordinal}.xml"),
            Self::PresProps => "ppt/presProps.xml".into(),
            Self::ViewProps => "ppt/viewProps.xml".into(),
            Self::TableStyles => "ppt/tableStyles.xml".into(),
            Self::CoreProperties => "docProps/core.xml".into(),
            Self::AppProperties => "docProps/app.xml".into(),
            Self::Media(kind) => format!("ppt/media/image{ordinal}.{}", kind.extension()),
        }
    }

    fn content_type(self) -> &'static str {
        match self {
            Self::Presentation => {
                "application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"
            }
            Self::Master => {
                "application/vnd.openxmlformats-officedocument.presentationml.slideMaster+xml"
            }
            Self::Layout => {
                "application/vnd.openxmlformats-officedocument.presentationml.slideLayout+xml"
            }
            Self::Slide => "application/vnd.openxmlformats-officedocument.presentationml.slide+xml",
            Self::NotesMaster => {
                "application/vnd.openxmlformats-officedocument.presentationml.notesMaster+xml"
            }
            Self::NotesSlide => {
                "application/vnd.openxmlformats-officedocument.presentationml.notesSlide+xml"
            }
            Self::Theme => "application/vnd.openxmlformats-officedocument.theme+xml",
            Self::PresProps => {
                "application/vnd.openxmlformats-officedocument.presentationml.presProps+xml"
            }
            Self::ViewProps => {
                "application/vnd.openxmlformats-officedocument.presentationml.viewProps+xml"
            }
            Self::TableStyles => {
                "application/vnd.openxmlformats-officedocument.presentationml.tableStyles+xml"
            }
            Self::CoreProperties => "application/vnd.openxmlformats-package.core-properties+xml",
            Self::AppProperties => {
                "application/vnd.openxmlformats-officedocument.extended-properties+xml"
            }
            Self::Media(kind) => kind.content_type(),
        }
    }

    fn relationship_kind(self) -> RelationshipKind {
        match self {
            Self::Presentation => RelationshipKind::Presentation,
            Self::Master => RelationshipKind::Master,
            Self::Layout => RelationshipKind::Layout,
            Self::Slide => RelationshipKind::Slide,
            Self::NotesMaster => RelationshipKind::NotesMaster,
            Self::NotesSlide => RelationshipKind::NotesSlide,
            Self::Theme => RelationshipKind::Theme,
            Self::PresProps => RelationshipKind::PresProps,
            Self::ViewProps => RelationshipKind::ViewProps,
            Self::TableStyles => RelationshipKind::TableStyles,
            Self::CoreProperties => RelationshipKind::CoreProperties,
            Self::AppProperties => RelationshipKind::AppProperties,
            Self::Media(_) => RelationshipKind::Image,
        }
    }

    fn root(self) -> &'static str {
        match self {
            Self::Presentation => "p:presentation",
            Self::Master => "p:sldMaster",
            Self::Layout => "p:sldLayout",
            Self::Slide => "p:sld",
            Self::NotesMaster => "p:notesMaster",
            Self::NotesSlide => "p:notes",
            Self::Theme => "a:theme",
            Self::PresProps => "p:presentationPr",
            Self::ViewProps => "p:viewPr",
            Self::TableStyles => "a:tblStyleLst",
            Self::CoreProperties => "cp:coreProperties",
            Self::AppProperties => "Properties",
            Self::Media(_) => unreachable!("media has no XML root"),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RelationshipKind {
    Presentation,
    Master,
    Layout,
    Slide,
    NotesMaster,
    NotesSlide,
    Theme,
    PresProps,
    ViewProps,
    TableStyles,
    CoreProperties,
    AppProperties,
    Image,
    Hyperlink,
}

impl RelationshipKind {
    fn uri(self) -> String {
        let name = match self {
            Self::Presentation => "officeDocument",
            Self::Master => "slideMaster",
            Self::Layout => "slideLayout",
            Self::Slide => "slide",
            Self::NotesMaster => "notesMaster",
            Self::NotesSlide => "notesSlide",
            Self::Theme => "theme",
            Self::PresProps => "presProps",
            Self::ViewProps => "viewProps",
            Self::TableStyles => "tableStyles",
            Self::CoreProperties => return format!("{OPC}/metadata/core-properties"),
            Self::AppProperties => "extended-properties",
            Self::Image => "image",
            Self::Hyperlink => "hyperlink",
        };
        format!("{R}/{name}")
    }
}

#[derive(PartialEq, Eq)]
enum Target {
    Internal(PartId),
    External(super::links::RelationshipTarget),
}

struct Relationship {
    kind: RelationshipKind,
    target: Target,
    id: RelationshipId,
}

enum PartBody {
    Xml(String),
    Master(SplitXml),
    Media(Vec<u8>),
}

struct Part {
    kind: ContentKind,
    name: String,
    numeric_id: Option<u32>,
    body: PartBody,
    relationships: Vec<Relationship>,
}

struct Registry {
    parts: Vec<Part>,
    root_relationships: Vec<Relationship>,
    next_relationship_id: u32,
    next_master_layout_id: u32,
}

impl Default for Registry {
    fn default() -> Self {
        Self {
            parts: Vec::new(),
            root_relationships: Vec::new(),
            next_relationship_id: 1,
            next_master_layout_id: 2147483648,
        }
    }
}

impl Registry {
    fn add_xml(&mut self, owner: Option<PartId>, kind: ContentKind) -> PartId {
        self.add_owned(owner, kind, PartBody::Xml(String::new()))
    }

    // Every registration requires an existing owner or the package root, and
    // creates its inbound edge before any caller-provided body writer runs.
    fn add_owned(&mut self, owner: Option<PartId>, kind: ContentKind, body: PartBody) -> PartId {
        let count = self
            .parts
            .iter()
            .filter(|part| std::mem::discriminant(&part.kind) == std::mem::discriminant(&kind))
            .count();
        let ordinal = checked_id(count, 1);
        let numeric_id = match kind {
            ContentKind::Master | ContentKind::Layout => {
                let id = self.next_master_layout_id;
                self.next_master_layout_id = id
                    .checked_add(1)
                    .expect("OOXML master/layout identifier range exhausted");
                Some(id)
            }
            ContentKind::Slide => Some(checked_id(count, 256)),
            _ => None,
        };
        let id = PartId(self.parts.len());
        self.parts.push(Part {
            kind,
            name: kind.name(ordinal),
            numeric_id,
            body,
            relationships: Vec::new(),
        });
        self.relate(owner, kind.relationship_kind(), Target::Internal(id));
        id
    }

    fn relate(
        &mut self,
        owner: Option<PartId>,
        kind: RelationshipKind,
        target: Target,
    ) -> RelationshipId {
        let relationships = match owner {
            Some(owner) => &mut self.parts[owner.0].relationships,
            None => &mut self.root_relationships,
        };
        if let Some(existing) = relationships
            .iter()
            .find(|relationship| relationship.kind == kind && relationship.target == target)
        {
            return existing.id;
        }
        let id = RelationshipId(self.next_relationship_id);
        self.next_relationship_id = self
            .next_relationship_id
            .checked_add(1)
            .expect("OPC relationship identifier range exhausted");
        relationships.push(Relationship { kind, target, id });
        id
    }

    fn content_types(&self) -> String {
        let mut defaults = BTreeMap::from([
            (
                "rels",
                "application/vnd.openxmlformats-package.relationships+xml",
            ),
            ("xml", "application/xml"),
        ]);
        let mut overrides = BTreeMap::new();
        for part in &self.parts {
            match part.kind {
                ContentKind::Media(kind) => {
                    defaults.insert(kind.extension(), kind.content_type());
                }
                _ => {
                    overrides.insert(&part.name, part.kind.content_type());
                }
            }
        }
        let mut xml = format!("{XML_DECLARATION}<Types xmlns=\"{CONTENT_TYPES}\">");
        for (extension, content_type) in defaults {
            xml.push_str(&format!(
                "<Default Extension=\"{extension}\" ContentType=\"{content_type}\"/>"
            ));
        }
        for (name, content_type) in overrides {
            xml.push_str(&format!(
                "<Override PartName=\"/{name}\" ContentType=\"{content_type}\"/>"
            ));
        }
        xml.push_str("</Types>");
        xml
    }

    fn relationships_xml(&self, owner: Option<PartId>) -> String {
        let (source, relationships) = match owner {
            Some(owner) => (
                self.parts[owner.0].name.as_str(),
                &self.parts[owner.0].relationships,
            ),
            None => ("", &self.root_relationships),
        };
        let mut xml = format!("{XML_DECLARATION}<Relationships xmlns=\"{OPC}\">");
        for relationship in relationships {
            let (target, mode) = match &relationship.target {
                Target::Internal(target) => (
                    super::layout::xml_attribute(&InternalRelationshipPath::relative(
                        source,
                        &self.parts[target.0].name,
                    )),
                    "",
                ),
                Target::External(target) => (
                    super::layout::xml_attribute(target),
                    " TargetMode=\"External\"",
                ),
            };
            xml.push_str(&format!(
                "<Relationship Id=\"{}\" Type=\"{}\" Target=\"{}\"{mode}/>",
                relationship.id,
                relationship.kind.uri(),
                target
            ));
        }
        xml.push_str("</Relationships>");
        xml
    }

    fn id_list(
        &self,
        owner: &Part,
        kind: RelationshipKind,
        list_tag: &str,
        item_tag: &str,
    ) -> String {
        let mut items = String::new();
        for relationship in owner
            .relationships
            .iter()
            .filter(|relationship| relationship.kind == kind)
        {
            let Target::Internal(target) = relationship.target else {
                unreachable!("ID lists only contain internal targets")
            };
            let id = match self.parts[target.0].numeric_id {
                Some(id) => format!(" id=\"{id}\""),
                None => String::new(),
            };
            items.push_str(&format!("<p:{item_tag}{id} r:id=\"{}\"/>", relationship.id));
        }
        if items.is_empty() {
            String::new()
        } else {
            format!("<p:{list_tag}>{items}</p:{list_tag}>")
        }
    }

    fn part_xml(&self, part: &Part) -> String {
        let (before_ids, after_ids) = match &part.body {
            PartBody::Master(body) => (body.before_ids.as_str(), body.after_ids.as_str()),
            PartBody::Xml(body) => ("", body.as_str()),
            PartBody::Media(_) => unreachable!("media has no XML body"),
        };
        let root = part.kind.root();
        let attributes = match part.kind {
            ContentKind::CoreProperties => concat!(
                "xmlns:cp=\"http://schemas.openxmlformats.org/package/2006/metadata/core-properties\" ",
                "xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:dcterms=\"http://purl.org/dc/terms/\" ",
                "xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\""
            ).to_owned(),
            ContentKind::AppProperties => "xmlns=\"http://schemas.openxmlformats.org/officeDocument/2006/extended-properties\"".into(),
            _ => format!("xmlns:p=\"{P}\" xmlns:a=\"{A}\" xmlns:r=\"{R}\""),
        };
        let extra = match part.kind {
            ContentKind::Theme => " name=\"Peitho\"",
            ContentKind::Layout => " type=\"cust\" preserve=\"1\"",
            ContentKind::TableStyles => " def=\"{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}\"",
            _ => "",
        };
        let mut xml = format!("{XML_DECLARATION}<{root} {attributes}{extra}>{before_ids}");
        match part.kind {
            ContentKind::Presentation => {
                xml.push_str(&self.id_list(
                    part,
                    RelationshipKind::Master,
                    "sldMasterIdLst",
                    "sldMasterId",
                ));
                xml.push_str(&self.id_list(
                    part,
                    RelationshipKind::NotesMaster,
                    "notesMasterIdLst",
                    "notesMasterId",
                ));
                xml.push_str(&self.id_list(part, RelationshipKind::Slide, "sldIdLst", "sldId"));
            }
            ContentKind::Master => xml.push_str(&self.id_list(
                part,
                RelationshipKind::Layout,
                "sldLayoutIdLst",
                "sldLayoutId",
            )),
            _ => {}
        }
        xml.push_str(after_ids);
        xml.push_str(&format!("</{root}>"));
        xml
    }
}

fn checked_id(count: usize, start: u32) -> u32 {
    u32::try_from(count)
        .ok()
        .and_then(|count| start.checked_add(count))
        .expect("OPC identifier range exhausted")
}

/// Paths derived exclusively from the package's generated part names. Author
/// text cannot construct an internal relationship or enter this escaping route.
pub(super) struct InternalRelationshipPath(String);

impl InternalRelationshipPath {
    fn relative(source: &str, target: &str) -> Self {
        Self(relative_target(source, target))
    }
    pub(super) fn as_str(&self) -> &str {
        &self.0
    }
}

fn relative_target(source: &str, target: &str) -> String {
    let source: Vec<_> = source
        .rsplit_once('/')
        .map(|(directory, _)| directory.split('/').collect())
        .unwrap_or_default();
    let target: Vec<_> = target.split('/').collect();
    let common = source
        .iter()
        .zip(&target)
        .take_while(|(left, right)| left == right)
        .count();
    format!(
        "{}{}",
        "../".repeat(source.len() - common),
        target[common..].join("/")
    )
}
