//! Owned OPC parts, package-allocated identities, and deterministic ZIP output.
//!
//! XML writers supply the children of a part's root element. The package owns
//! the root, namespaces, relationship graph, and presentation/master ID lists.
//! Schema validation of the supplied children belongs to the part emitters.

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

handles!(
    PresentationHandle,
    MasterHandle,
    LayoutHandle,
    SlideHandle,
    NotesMasterHandle,
    NotesSlideHandle,
    MediaHandle,
);

/// The supported image content types and their canonical extensions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaKind {
    Png,
    Jpeg,
    Gif,
    Svg,
    Webp,
}

impl MediaKind {
    fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpeg",
            Self::Gif => "gif",
            Self::Svg => "svg",
            Self::Webp => "webp",
        }
    }

    fn content_type(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::Gif => "image/gif",
            Self::Svg => "image/svg+xml",
            Self::Webp => "image/webp",
        }
    }
}

/// Child XML surrounding a package-generated ID list.
///
/// For a presentation, put size/default-text-style children after the lists.
/// For a master, put `cSld`/`clrMap` before the layout list and `txStyles` after
/// it. Other parts can return a string directly; they have no generated lists.
#[derive(Default)]
pub struct XmlBody {
    before_ids: String,
    after_ids: String,
}

impl XmlBody {
    pub fn split(before_ids: impl Into<String>, after_ids: impl Into<String>) -> Self {
        Self {
            before_ids: before_ids.into(),
            after_ids: after_ids.into(),
        }
    }
}

impl From<String> for XmlBody {
    fn from(value: String) -> Self {
        Self::split(value, "")
    }
}

impl From<&str> for XmlBody {
    fn from(value: &str) -> Self {
        Self::split(value, "")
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
    /// Deduplicate by bytes, then register this owner's image relationship.
    /// For previously registered bytes, the original kind/extension is retained.
    pub fn add_media(
        &mut self,
        bytes: &[u8],
        kind: MediaKind,
    ) -> (MediaHandle<'package>, RelationshipId) {
        let existing =
            self.registry.parts.iter().position(
                |part| matches!(&part.body, PartBody::Media(content) if content == bytes),
            );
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
    pub fn add_external_hyperlink(&mut self, target: &str) -> RelationshipId {
        self.registry.relate(
            Some(self.owner),
            RelationshipKind::Hyperlink,
            Target::External(target.to_owned()),
        )
    }
}

/// An OPC package whose parts are created only through owned operations.
///
/// `build` introduces a fresh, invariant lifetime brand. Handles cannot escape
/// that scope or be used in a nested package, even though both packages are live.
///
/// ```
/// use peitho_core::pptx::package::{Package, XmlBody};
/// let bytes = Package::build(|_| XmlBody::default(), |_| "<a:themeElements/>", |_| "<p:cSld/>", |mut package| {
///     let master = package.add_master(package.presentation(), |_| XmlBody::split("<p:cSld/>", ""));
///     package.add_layout(master, |_| "<p:cSld/>");
///     // The design half can serialize before any slides exist.
///     package.finish().unwrap()
/// });
/// assert!(bytes.starts_with(b"PK"));
/// ```
///
/// A master from another package cannot own a layout:
///
/// ```compile_fail
/// use peitho_core::pptx::package::{Package, XmlBody};
/// Package::build(|_| XmlBody::default(), |_| "", |_| "", |mut first| {
///     let master = first.add_master(first.presentation(), |_| XmlBody::default());
///     Package::build(|_| XmlBody::default(), |_| "", |_| "", |mut second| {
///         second.add_layout(master, |_| "<p:cSld/>");
///     });
/// });
/// ```
///
/// Nor can an image be attached across package scopes:
///
/// ```compile_fail
/// use peitho_core::pptx::package::{MediaKind, Package, XmlBody};
/// Package::build(|_| XmlBody::default(), |_| "", |_| "", |mut first| {
///     let mut image = None;
///     first.add_master(first.presentation(), |body| {
///         image = Some(body.add_media(b"image", MediaKind::Png).0);
///         XmlBody::default()
///     });
///     Package::build(|_| XmlBody::default(), |_| "", |_| "", |mut second| {
///         second.add_master(second.presentation(), |body| {
///             body.attach_media(image.unwrap());
///             XmlBody::default()
///         });
///     });
/// });
/// ```
///
/// There is no ownerless media creation operation:
///
/// ```compile_fail
/// use peitho_core::pptx::package::{MediaKind, Package, XmlBody};
/// Package::build(|_| XmlBody::default(), |_| "", |_| "", |mut package| {
///     package.add_media(b"image", MediaKind::Png);
/// });
/// ```
pub struct Package<'package> {
    registry: Registry,
    presentation: PartId,
    notes_master: PartId,
    theme: PartId,
    brand: Brand<'package>,
}

impl<'package> Package<'package> {
    /// Create the presentation, shared theme, notes master, standard properties,
    /// and document metadata before calling `build` with a fresh package brand.
    /// All three body writers receive an owner and return root-element children.
    pub fn build<
        Output,
        PresentationBody: Into<XmlBody>,
        ThemeBody: Into<XmlBody>,
        NotesBody: Into<XmlBody>,
    >(
        presentation_body: impl for<'brand> FnOnce(&mut PartWriter<'_, 'brand>) -> PresentationBody,
        theme_body: impl for<'brand> FnOnce(&mut PartWriter<'_, 'brand>) -> ThemeBody,
        notes_master_body: impl for<'brand> FnOnce(&mut PartWriter<'_, 'brand>) -> NotesBody,
        build: impl for<'brand> FnOnce(Package<'brand>) -> Output,
    ) -> Output {
        let mut registry = Registry::default();
        let presentation = registry.add_owned(
            None,
            ContentKind::Presentation,
            PartBody::Xml(XmlBody::default()),
        );
        let notes_master = registry.add_owned(
            Some(presentation),
            ContentKind::NotesMaster,
            PartBody::Xml(XmlBody::default()),
        );
        let theme = registry.add_owned(
            Some(notes_master),
            ContentKind::Theme,
            PartBody::Xml(XmlBody::default()),
        );
        for (kind, body) in [
            (ContentKind::PresProps, ""),
            (ContentKind::ViewProps, ""),
            (ContentKind::TableStyles, ""),
        ] {
            registry.add_owned(Some(presentation), kind, PartBody::Xml(body.into()));
        }
        registry.add_owned(
            None,
            ContentKind::CoreProperties,
            PartBody::Xml(
                concat!(
            "<dc:creator>Peitho</dc:creator><cp:lastModifiedBy>Peitho</cp:lastModifiedBy>",
            "<dcterms:created xsi:type=\"dcterms:W3CDTF\">1980-01-01T00:00:00Z</dcterms:created>",
            "<dcterms:modified xsi:type=\"dcterms:W3CDTF\">1980-01-01T00:00:00Z</dcterms:modified>"
        )
                .into(),
            ),
        );
        registry.add_owned(
            None,
            ContentKind::AppProperties,
            PartBody::Xml(XmlBody::default()),
        );
        let mut package = Package {
            registry,
            presentation,
            notes_master,
            theme,
            brand: PhantomData,
        };
        package.write_body(presentation, presentation_body);
        package.write_body(theme, theme_body);
        package.write_body(notes_master, notes_master_body);
        build(package)
    }

    pub fn presentation(&self) -> PresentationHandle<'package> {
        PresentationHandle::new(self.presentation)
    }

    pub fn notes_master(&self) -> NotesMasterHandle<'package> {
        NotesMasterHandle::new(self.notes_master)
    }

    pub fn add_master<B: Into<XmlBody>>(
        &mut self,
        presentation: PresentationHandle<'package>,
        body: impl FnOnce(&mut PartWriter<'_, 'package>) -> B,
    ) -> MasterHandle<'package> {
        let master = self.registry.add_owned(
            Some(presentation.part),
            ContentKind::Master,
            PartBody::Xml(XmlBody::default()),
        );
        self.registry.relate(
            Some(master),
            RelationshipKind::Theme,
            Target::Internal(self.theme),
        );
        self.write_body(master, body);
        MasterHandle::new(master)
    }

    pub fn add_layout<B: Into<XmlBody>>(
        &mut self,
        master: MasterHandle<'package>,
        body: impl FnOnce(&mut PartWriter<'_, 'package>) -> B,
    ) -> LayoutHandle<'package> {
        let layout = self.registry.add_owned(
            Some(master.part),
            ContentKind::Layout,
            PartBody::Xml(XmlBody::default()),
        );
        self.registry.relate(
            Some(layout),
            RelationshipKind::Master,
            Target::Internal(master.part),
        );
        self.write_body(layout, body);
        LayoutHandle::new(layout)
    }

    pub fn add_slide<B: Into<XmlBody>>(
        &mut self,
        layout: LayoutHandle<'package>,
        body: impl FnOnce(&mut PartWriter<'_, 'package>) -> B,
    ) -> SlideHandle<'package> {
        let slide = self.registry.add_owned(
            Some(self.presentation),
            ContentKind::Slide,
            PartBody::Xml(XmlBody::default()),
        );
        self.registry.relate(
            Some(slide),
            RelationshipKind::Layout,
            Target::Internal(layout.part),
        );
        self.write_body(slide, body);
        SlideHandle::new(slide)
    }

    pub fn add_notes<B: Into<XmlBody>>(
        &mut self,
        slide: SlideHandle<'package>,
        master: NotesMasterHandle<'package>,
        body: impl FnOnce(&mut PartWriter<'_, 'package>) -> B,
    ) -> Result<NotesSlideHandle<'package>, NotesAlreadyPresent> {
        if self.registry.parts[slide.part.0]
            .relationships
            .iter()
            .any(|relationship| relationship.kind == RelationshipKind::NotesSlide)
        {
            return Err(NotesAlreadyPresent);
        }
        let notes = NotesSlideHandle::new(self.registry.add_owned(
            Some(slide.part),
            ContentKind::NotesSlide,
            PartBody::Xml(XmlBody::default()),
        ));
        self.registry.relate(
            Some(notes.part),
            RelationshipKind::Slide,
            Target::Internal(slide.part),
        );
        self.registry.relate(
            Some(notes.part),
            RelationshipKind::NotesMaster,
            Target::Internal(master.part),
        );
        self.write_body(notes.part, body);
        Ok(notes)
    }

    fn write_body<B: Into<XmlBody>>(
        &mut self,
        owner: PartId,
        body: impl FnOnce(&mut PartWriter<'_, 'package>) -> B,
    ) {
        let xml = body(&mut PartWriter {
            registry: &mut self.registry,
            owner,
            brand: PhantomData,
        })
        .into();
        self.registry.parts[owner.0].body = PartBody::Xml(xml);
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
                PartBody::Xml(body) => Cow::Owned(self.registry.part_xml(part, body).into_bytes()),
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
            Self::Theme => "ppt/theme/theme1.xml".into(),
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
    External(String),
}

struct Relationship {
    kind: RelationshipKind,
    target: Target,
    id: RelationshipId,
}

enum PartBody {
    Xml(XmlBody),
    Media(Vec<u8>),
}

struct Part {
    kind: ContentKind,
    name: String,
    ordinal: u32,
    body: PartBody,
    relationships: Vec<Relationship>,
}

#[derive(Default)]
struct Registry {
    parts: Vec<Part>,
    root_relationships: Vec<Relationship>,
}

impl Registry {
    // Every registration requires an existing owner or the package root, and
    // creates its inbound edge before any caller-provided body writer runs.
    fn add_owned(&mut self, owner: Option<PartId>, kind: ContentKind, body: PartBody) -> PartId {
        let count = self
            .parts
            .iter()
            .filter(|part| match (part.kind, kind) {
                (ContentKind::Media(_), ContentKind::Media(_)) => true,
                (existing, new) => existing == new,
            })
            .count();
        let ordinal = u32::try_from(count)
            .expect("OPC part count fits u32")
            .checked_add(1)
            .expect("OPC part count fits u32");
        let id = PartId(self.parts.len());
        self.parts.push(Part {
            kind,
            name: kind.name(ordinal),
            ordinal,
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
        let id = RelationshipId(
            u32::try_from(relationships.len())
                .expect("relationship count fits u32")
                .checked_add(1)
                .expect("relationship count fits u32"),
        );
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
        let mut xml = format!("<Types xmlns=\"{CONTENT_TYPES}\">");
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
        let mut xml = format!("<Relationships xmlns=\"{OPC}\">");
        for relationship in relationships {
            let (target, mode) = match &relationship.target {
                Target::Internal(target) => {
                    (relative_target(source, &self.parts[target.0].name), "")
                }
                Target::External(target) => (target.clone(), " TargetMode=\"External\""),
            };
            xml.push_str(&format!(
                "<Relationship Id=\"{}\" Type=\"{}\" Target=\"{}\"{mode}/>",
                relationship.id,
                relationship.kind.uri(),
                html_escape::encode_double_quoted_attribute(&target)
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
        base: Option<u32>,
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
            let id = match base {
                Some(base) => format!(
                    " id=\"{}\"",
                    base.checked_add(self.parts[target.0].ordinal)
                        .expect("OOXML identifier range exhausted")
                ),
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

    fn part_xml(&self, part: &Part, body: &XmlBody) -> String {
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
            ContentKind::TableStyles => " def=\"{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}\"",
            _ => "",
        };
        let mut xml = format!("<{root} {attributes}{extra}>{}", body.before_ids);
        match part.kind {
            ContentKind::Presentation => {
                xml.push_str(&self.id_list(
                    part,
                    RelationshipKind::Master,
                    "sldMasterIdLst",
                    "sldMasterId",
                    Some(2147483647),
                ));
                xml.push_str(&self.id_list(
                    part,
                    RelationshipKind::NotesMaster,
                    "notesMasterIdLst",
                    "notesMasterId",
                    None,
                ));
                xml.push_str(&self.id_list(
                    part,
                    RelationshipKind::Slide,
                    "sldIdLst",
                    "sldId",
                    Some(255),
                ));
            }
            ContentKind::Master => xml.push_str(&self.id_list(
                part,
                RelationshipKind::Layout,
                "sldLayoutIdLst",
                "sldLayoutId",
                Some(2147483648),
            )),
            ContentKind::AppProperties => {
                let slides = self
                    .parts
                    .iter()
                    .filter(|part| part.kind == ContentKind::Slide)
                    .count();
                let notes = self
                    .parts
                    .iter()
                    .filter(|part| part.kind == ContentKind::NotesSlide)
                    .count();
                xml.push_str(&format!("<Application>Peitho</Application><Slides>{slides}</Slides><Notes>{notes}</Notes>"));
            }
            _ => {}
        }
        xml.push_str(&body.after_ids);
        xml.push_str(&format!("</{root}>"));
        xml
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
