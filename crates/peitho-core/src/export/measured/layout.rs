//! Checked design derivation. No package parts or relationship handles live here.

use super::SlotPlaceholderKind;

use std::{
    collections::{BTreeMap, HashMap},
    fmt,
};

use crate::{
    domain::ResolvedImagePath,
    export::measured::{
        capture::{
            BackgroundKey, CaptureDiagnostic, DiagnosticKind, ExportPageIdentity,
            ExportRasterIdentity, InvalidPng, PixelHash, PlannedCapture, PngImage, RasterKey,
        },
        design::*,
        links::LinkTarget,
        measure::{
            self, BaselineShift, DecorationOwnership, FontResolution, FontResolvedContent,
            FontResolvedFragment, FontResolvedPage, FontResolvedParagraph, FontResolvedSlot,
            MeasuredBorder, MeasuredRunStyle, MeasurementLocation, TextAlign,
        },
    },
};

/// Every rejected conversion retains the existing measurement location and the
/// retained layout identity. Fragment conversions retain their IR source line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LayoutDerivationError {
    FirstLineAtOrBelowSlotBottom {
        layout: String,
        location: MeasurementLocation,
    },
    Conversion {
        layout: String,
        location: MeasurementLocation,
        value: InvalidDesignValue,
    },
    BackgroundPixels {
        layout: String,
        location: MeasurementLocation,
        source: InvalidPng,
    },
    NoUsedLayout,
    Invariant {
        layout: String,
        location: MeasurementLocation,
        kind: LayoutInvariant,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayoutInvariant {
    NonOpaqueBackground,
    MissingPageNumberDefaults,
    MissingPlaceholderTextLevel,
    MissingSlotPlaceholder,
    MissingListStart,
    ListSchemeChanged,
    ListOrdinalOverflow,
}

impl fmt::Display for LayoutInvariant {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NonOpaqueBackground => "dominant background pixel must be opaque",
            Self::MissingPageNumberDefaults => "page number has no layout defaults",
            Self::MissingPlaceholderTextLevel => "missing placeholder text level",
            Self::MissingSlotPlaceholder => "slot frame has no layout placeholder",
            Self::MissingListStart => "native numbering lost its validated list start",
            Self::ListSchemeChanged => "native numbering changed scheme without a restart",
            Self::ListOrdinalOverflow => "list ordinal overflow",
        })
    }
}

impl fmt::Display for LayoutDerivationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::FirstLineAtOrBelowSlotBottom { layout, location } => write!(
                f,
                "layout '{layout}', {location}: first line at or below the slot bottom"
            ),
            Self::NoUsedLayout => f.write_str("deck: design requires a used layout"),
            Self::Conversion {
                layout,
                location,
                value,
            } => {
                if !layout.is_empty() {
                    write!(f, "layout '{layout}', ")?;
                }
                write!(f, "{location}: {value}")
            }
            Self::Invariant {
                layout,
                location,
                kind,
            } => write!(f, "layout '{layout}', {location}: {kind}"),
            Self::BackgroundPixels {
                layout,
                location,
                source,
            } => write!(f, "layout '{layout}', {location}: {source}"),
        }
    }
}
impl std::error::Error for LayoutDerivationError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Conversion { value, .. } => Some(value),
            Self::BackgroundPixels { source, .. } => Some(source),
            Self::NoUsedLayout
            | Self::Invariant { .. }
            | Self::FirstLineAtOrBelowSlotBottom { .. } => None,
        }
    }
}

type Result<T> = std::result::Result<T, LayoutDerivationError>;

#[derive(Clone)]
struct Context {
    layout: String,
    location: MeasurementLocation,
}
impl Context {
    fn check<T>(&self, value: std::result::Result<T, InvalidDesignValue>) -> Result<T> {
        value.map_err(|value| LayoutDerivationError::Conversion {
            layout: self.layout.clone(),
            location: self.location.clone(),
            value,
        })
    }
    fn invariant(&self, kind: LayoutInvariant) -> LayoutDerivationError {
        LayoutDerivationError::Invariant {
            layout: self.layout.clone(),
            location: self.location.clone(),
            kind,
        }
    }
}

/// A layout-only design plus page-ordered, fully converted emission inputs.
/// Only `derive` constructs these inputs; callers cannot replace checked pages.
///
/// ```compile_fail
/// use peitho_core::export::measured::layout::DerivedLayouts;
/// fn discard_pages(mut derived: DerivedLayouts) { derived.pages.clear(); }
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DerivedLayouts {
    design: DesignInput,
    pages: Vec<PageOverrides>,
    diagnostics: Vec<CaptureDiagnostic>,
}

/// Page overrides cannot be changed independently of their derived layout.
///
/// ```compile_fail
/// use peitho_core::export::measured::layout::PageOverrides;
/// fn discard_slots(mut page: PageOverrides) { page.slots.clear(); }
/// ```
///
/// Retained notes cannot be reassigned by position or slide name:
///
/// ```compile_fail
/// use peitho_core::export::measured::layout::PageOverrides;
/// fn replace_notes(mut page: PageOverrides, notes: String) {
///     page.notes = Some(notes);
/// }
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageOverrides<I = ResolvedImagePath> {
    page: ExportPageIdentity,
    layout_id: LayoutId,
    /// A PNG only when its decoded pixels differ from the layout background.
    background: Option<PngBytes>,
    slots: Vec<SlotOverrides<I>>,
    /// Absence explicitly suppresses the number on this page.
    page_number: Option<PageNumberOverrides>,
    /// Retained IR notes travel with this very page through native-asset loading.
    notes: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageNumberOverrides {
    transform: Option<Rect>,
    style: ParagraphStyleOverrides,
    run_style: RunStyleOverrides,
    content: PageNumberContent,
    wrap: BodyWrap,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PageNumberContent {
    Field(PageNumberText),
    Literal(PageNumberText),
}

/// Both page-number modes retain only this exact measured text split.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageNumberText {
    prefix: String,
    current: String,
    suffix: String,
}

impl PageNumberText {
    pub fn prefix(&self) -> &str {
        &self.prefix
    }
    pub fn current(&self) -> &str {
        &self.current
    }
    pub fn suffix(&self) -> &str {
        &self.suffix
    }
    pub fn plain_text(&self) -> String {
        format!("{}{}{}", self.prefix, self.current, self.suffix)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlotOverrides<I = ResolvedImagePath> {
    name: Name,
    geometry: SlotGeometry,
    groups: Vec<SlotGroup<ParagraphOverrides, I>>,
}

/// Each fragment belongs to exactly one group. Text groups cannot contain
/// tables or images, and each content group owns exactly one native shape.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SlotGroup<P: ContentStage = ParagraphOverrides, I = ResolvedImagePath> {
    Placeholder {
        fragments: Vec<FragmentOverrides<TextContent<P>>>,
    },
    TextBox {
        fragments: Vec<FragmentOverrides<TextContent<P>>>,
        frame: Rect,
    },
    EmptyText {
        fragments: Vec<FragmentOverrides<TextContent<P>>>,
    },
    Content {
        fragment: Box<FragmentOverrides<ContentOverrides<P, I>>>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextContent<P = ParagraphOverrides> {
    paragraphs: Vec<P>,
}
impl<P> TextContent<P> {
    pub fn paragraphs(&self) -> &[P] {
        &self.paragraphs
    }
}

/// Only derivation's measured stage and its compared stage implement this trait.
/// An uncomputed picture placement cannot be mistaken for inherited geometry.
mod stage {
    pub trait Sealed {}
}
pub trait ContentStage: stage::Sealed + Clone + fmt::Debug {
    type Picture: Clone + fmt::Debug + PartialEq + Eq;
}
impl stage::Sealed for ParagraphOverrides {}
impl ContentStage for ParagraphOverrides {
    type Picture = PicturePlacement;
}

impl<P: ContentStage, I> SlotGroup<P, I> {
    pub fn text_fragments(&self) -> &[FragmentOverrides<TextContent<P>>] {
        match self {
            Self::Placeholder { fragments }
            | Self::TextBox { fragments, .. }
            | Self::EmptyText { fragments } => fragments,
            Self::Content { .. } => &[],
        }
    }
    pub fn content_fragment(&self) -> Option<&FragmentOverrides<ContentOverrides<P, I>>> {
        match self {
            Self::Content { fragment } => Some(fragment),
            Self::Placeholder { .. } | Self::TextBox { .. } | Self::EmptyText { .. } => None,
        }
    }
    fn paragraphs(&self) -> impl Iterator<Item = &P> {
        self.text_fragments()
            .iter()
            .flat_map(|f| &f.content.paragraphs)
            .chain(
                self.content_fragment()
                    .into_iter()
                    .flat_map(|f| f.content.paragraphs()),
            )
    }
}

/// Text placement relative to its layout placeholder. Single-group text ignores
/// height; mixed groups own their frame. Content shapes carry their placement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlotGeometry {
    Inherited,
    Override(Rect),
    /// This slot exports no content and has no effective frame on this page.
    NoFrame,
    /// No logical slide fills this slot, so its layout has no placeholder.
    NoPlaceholder,
    /// Content shapes carry their own placement decisions.
    Content,
}

impl<I> SlotOverrides<I> {
    pub fn paragraphs(&self) -> impl Iterator<Item = &ParagraphOverrides> {
        self.groups.iter().flat_map(SlotGroup::paragraphs)
    }
}

/// Fragment geometry is retained even when its slot frame is inherited. Mixed
/// slots, independent code boxes and raster ink clips need it at emission time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FragmentOverrides<C = ContentOverrides> {
    id: String,
    location: MeasurementLocation,
    box_style: BoxInput,
    decorations: Vec<DecorationInput>,
    content: C,
    code: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BorderInput {
    color: RgbColor,
    width: LineWidth,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoxInput {
    frame: Option<Rect>,
    fill: Option<RgbColor>,
    border: Option<BorderInput>,
    ownership: DecorationOwnership,
    geometry: ShapeGeometry,
}

/// Native box paint, including the decision to retain square corners.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShapeGeometry {
    Rect,
    RoundRect(CornerAdjustment),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecorationInput {
    frame: Rect,
    fill: Option<RgbColor>,
    border: Option<BorderInput>,
    geometry: ShapeGeometry,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ContentOverrides<P: ContentStage = ParagraphOverrides, I = ResolvedImagePath> {
    Table {
        frame: Rect,
        table: TableOverrides<P>,
    },
    Picture {
        frame: Rect,
        src: I,
        opacity: Alpha,
        crop: Option<SourceCrop>,
        corner: CornerAdjustment,
        picture: P::Picture,
    },
    Raster {
        frame: Rect,
        id: ExportRasterIdentity,
        png: PngBytes,
        placement: Rect,
        picture: Option<P::Picture>,
    },
}

/// Image-slot identity and its final placement decision, computed once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PicturePlacement {
    Placeholder {
        alt: String,
        transform: Option<Rect>,
    },
    Free {
        alt: String,
        frame: Rect,
    },
}
impl PicturePlacement {
    pub fn alt(&self) -> &str {
        match self {
            Self::Placeholder { alt, .. } | Self::Free { alt, .. } => alt,
        }
    }
    pub fn transform(&self) -> Option<Rect> {
        match self {
            Self::Placeholder { transform, .. } => *transform,
            Self::Free { frame, .. } => Some(*frame),
        }
    }
    pub fn inherits_placeholder(&self) -> bool {
        matches!(self, Self::Placeholder { .. })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct UncomparedPicture {
    alt: String,
    target: PictureTarget,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PictureTarget {
    Placeholder,
    Free,
}
impl stage::Sealed for ParagraphData {}
impl ContentStage for ParagraphData {
    type Picture = UncomparedPicture;
}

fn picture_target(first: &mut bool) -> PictureTarget {
    if std::mem::replace(first, false) {
        PictureTarget::Placeholder
    } else {
        PictureTarget::Free
    }
}

impl<P: ContentStage, I> ContentOverrides<P, I> {
    fn paragraphs(&self) -> impl Iterator<Item = &P> {
        let rows = match self {
            Self::Table { table, .. } => table.rows.as_slice(),
            Self::Picture { .. } | Self::Raster { .. } => &[],
        };
        rows.iter()
            .flat_map(|r| r.cells.iter().flat_map(|c| &c.paragraphs))
    }

    fn map<Q: ContentStage>(
        self,
        mut convert: impl FnMut(P) -> Result<Q>,
        mut picture: impl FnMut(P::Picture, Rect) -> Result<Q::Picture>,
    ) -> Result<ContentOverrides<Q, I>> {
        Ok(match self {
            Self::Table { frame, table } => ContentOverrides::Table {
                frame,
                table: TableOverrides {
                    columns: table.columns,
                    rows: table
                        .rows
                        .into_iter()
                        .map(|row| {
                            Ok(RowOverrides {
                                height: row.height,
                                cells: row
                                    .cells
                                    .into_iter()
                                    .map(|cell| {
                                        Ok(CellOverrides {
                                            frame: cell.frame,
                                            padding: cell.padding,
                                            fill: cell.fill,
                                            borders: cell.borders,
                                            paragraphs: cell
                                                .paragraphs
                                                .into_iter()
                                                .map(&mut convert)
                                                .collect::<Result<_>>()?,
                                        })
                                    })
                                    .collect::<Result<_>>()?,
                            })
                        })
                        .collect::<Result<_>>()?,
                },
            },
            Self::Picture {
                frame,
                src,
                opacity,
                crop,
                corner,
                picture: pending,
            } => ContentOverrides::Picture {
                picture: picture(pending, frame)?,
                frame,
                src,
                opacity,
                crop,
                corner,
            },
            Self::Raster {
                frame,
                id,
                png,
                placement,
                picture: pending,
            } => ContentOverrides::Raster {
                picture: pending.map(|p| picture(p, placement)).transpose()?,
                frame,
                id,
                png,
                placement,
            },
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableOverrides<P = ParagraphOverrides> {
    columns: Vec<EmuExtent>,
    rows: Vec<RowOverrides<P>>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowOverrides<P = ParagraphOverrides> {
    height: EmuExtent,
    cells: Vec<CellOverrides<P>>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CellOverrides<P = ParagraphOverrides> {
    frame: Rect,
    /// Left, top, right, bottom, like the measurement contract.
    padding: [CellMargin; 4],
    fill: Option<RgbColor>,
    borders: [Option<BorderInput>; 4],
    paragraphs: Vec<P>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParagraphOverrides {
    level: ListLevel,
    list: Option<ListDecision>,
    style: ParagraphStyleOverrides,
    runs: Vec<RunOverrides>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParagraphStyleOverrides {
    alignment: Option<TextAlignment>,
    line_spacing: Option<LineSpacing>,
    space_before: Option<TextSpacing>,
    margin_left: Option<ParagraphMargin>,
    margin_right: Option<ParagraphMargin>,
    first_line: Option<FirstLineIndent>,
    bullet: Option<Bullet>,
    /// Outer None inherits; Some(None) restores run-color inheritance.
    bullet_color: Option<Option<RgbColor>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunOverrides {
    text: String,
    break_before: usize,
    link: Option<LinkTarget>,
    style: RunStyleOverrides,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RunStyleOverrides {
    font_size: Option<FontSize>,
    color: Option<RgbColor>,
    bold: Option<bool>,
    italic: Option<bool>,
    latin: Option<Typeface>,
    east_asian: Option<Typeface>,
    // Underline, strike, baseline and highlight have no layout defaults in v1.
    underline: bool,
    strike: bool,
    letter_spacing: Option<LetterSpacing>,
    baseline_shift: Option<Baseline>,
    highlight: Option<RgbColor>,
}

/// IR scope identity is local to a fragment, stable across its reveal pages.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListDecision {
    id: usize,
    clamped: bool,
    adjacent_ordered_list: bool,
}

impl DerivedLayouts {
    pub(crate) fn diagnostics(&self) -> &[CaptureDiagnostic] {
        &self.diagnostics
    }
    pub fn design(&self) -> &DesignInput {
        &self.design
    }
    pub fn pages(&self) -> &[PageOverrides] {
        &self.pages
    }
}

impl<I> PageOverrides<I> {
    pub(crate) fn layout_id(&self) -> LayoutId {
        self.layout_id
    }
    pub fn page(&self) -> &ExportPageIdentity {
        &self.page
    }
    pub fn background(&self) -> Option<&PngBytes> {
        self.background.as_ref()
    }
    pub fn slots(&self) -> &[SlotOverrides<I>] {
        &self.slots
    }
    pub fn page_number(&self) -> Option<&PageNumberOverrides> {
        self.page_number.as_ref()
    }
    pub fn notes(&self) -> Option<&str> {
        self.notes.as_deref()
    }
}

impl PageOverrides {
    /// Replace every native path with a checked asset before the emitter can see a page.
    pub(crate) fn load_images<I, E>(
        &self,
        load: &mut impl FnMut(&ResolvedImagePath, &MeasurementLocation) -> std::result::Result<I, E>,
    ) -> std::result::Result<PageOverrides<I>, E> {
        let slots = self
            .slots
            .iter()
            .map(|slot| {
                let groups = slot
                    .groups
                    .iter()
                    .map(|group| {
                        Ok(match group {
                            SlotGroup::Placeholder { fragments } => SlotGroup::Placeholder {
                                fragments: fragments.clone(),
                            },
                            SlotGroup::TextBox { fragments, frame } => SlotGroup::TextBox {
                                fragments: fragments.clone(),
                                frame: *frame,
                            },
                            SlotGroup::EmptyText { fragments } => SlotGroup::EmptyText {
                                fragments: fragments.clone(),
                            },
                            SlotGroup::Content { fragment } => {
                                let content = match fragment.content() {
                                    ContentOverrides::Table { frame, table } => {
                                        ContentOverrides::Table {
                                            frame: *frame,
                                            table: table.clone(),
                                        }
                                    }
                                    ContentOverrides::Picture {
                                        frame,
                                        src,
                                        opacity,
                                        crop,
                                        corner,
                                        picture,
                                    } => ContentOverrides::Picture {
                                        frame: *frame,
                                        src: load(src, fragment.location())?,
                                        opacity: *opacity,
                                        crop: *crop,
                                        corner: *corner,
                                        picture: picture.clone(),
                                    },
                                    ContentOverrides::Raster {
                                        frame,
                                        id,
                                        png,
                                        placement,
                                        picture,
                                    } => ContentOverrides::Raster {
                                        frame: *frame,
                                        id: id.clone(),
                                        png: png.clone(),
                                        placement: *placement,
                                        picture: picture.clone(),
                                    },
                                };
                                SlotGroup::Content {
                                    fragment: Box::new(fragment.as_ref().clone().map(content)),
                                }
                            }
                        })
                    })
                    .collect::<std::result::Result<_, E>>()?;
                Ok(SlotOverrides {
                    name: slot.name.clone(),
                    geometry: slot.geometry,
                    groups,
                })
            })
            .collect::<std::result::Result<_, E>>()?;
        Ok(PageOverrides {
            page: self.page.clone(),
            layout_id: self.layout_id,
            background: self.background.clone(),
            slots,
            page_number: self.page_number.clone(),
            notes: self.notes.clone(),
        })
    }
}

impl PageNumberOverrides {
    pub fn wrap(&self) -> BodyWrap {
        self.wrap
    }
    pub fn content(&self) -> &PageNumberContent {
        &self.content
    }
    pub fn transform(&self) -> Option<Rect> {
        self.transform
    }
    pub fn style(&self) -> &ParagraphStyleOverrides {
        &self.style
    }
    pub fn run_style(&self) -> &RunStyleOverrides {
        &self.run_style
    }
}

impl<I> SlotOverrides<I> {
    pub fn name(&self) -> &Name {
        &self.name
    }
    pub fn geometry(&self) -> SlotGeometry {
        self.geometry
    }
    pub fn text_fragments(&self) -> impl Iterator<Item = &FragmentOverrides<TextContent>> {
        self.groups.iter().flat_map(SlotGroup::text_fragments)
    }
    pub fn content_fragments(
        &self,
    ) -> impl Iterator<Item = &FragmentOverrides<ContentOverrides<ParagraphOverrides, I>>> {
        self.groups.iter().filter_map(SlotGroup::content_fragment)
    }
    pub fn groups(&self) -> &[SlotGroup<ParagraphOverrides, I>] {
        &self.groups
    }
}

impl<C> FragmentOverrides<C> {
    pub fn is_code(&self) -> bool {
        self.code
    }
    pub fn id(&self) -> &str {
        &self.id
    }
    pub fn location(&self) -> &MeasurementLocation {
        &self.location
    }
    pub fn box_style(&self) -> &BoxInput {
        &self.box_style
    }
    pub fn decorations(&self) -> &[DecorationInput] {
        &self.decorations
    }
    pub fn content(&self) -> &C {
        &self.content
    }
}

impl<C> FragmentOverrides<C> {
    fn try_map<D>(self, convert: impl FnOnce(C) -> Result<D>) -> Result<FragmentOverrides<D>> {
        Ok(FragmentOverrides {
            id: self.id,
            location: self.location,
            box_style: self.box_style,
            decorations: self.decorations,
            code: self.code,
            content: convert(self.content)?,
        })
    }
    fn map<D>(self, content: D) -> FragmentOverrides<D> {
        FragmentOverrides {
            id: self.id,
            location: self.location,
            box_style: self.box_style,
            decorations: self.decorations,
            code: self.code,
            content,
        }
    }
}

impl BorderInput {
    pub fn color(&self) -> RgbColor {
        self.color
    }
    pub fn width(&self) -> LineWidth {
        self.width
    }
}

impl BoxInput {
    pub fn frame(&self) -> Option<Rect> {
        self.frame
    }
    pub fn geometry(&self) -> ShapeGeometry {
        self.geometry
    }
    pub fn fill(&self) -> Option<RgbColor> {
        self.fill
    }
    pub fn border(&self) -> Option<&BorderInput> {
        self.border.as_ref()
    }
    pub fn ownership(&self) -> DecorationOwnership {
        self.ownership
    }
}

impl DecorationInput {
    pub fn geometry(&self) -> ShapeGeometry {
        self.geometry
    }
    pub fn frame(&self) -> Rect {
        self.frame
    }
    pub fn fill(&self) -> Option<RgbColor> {
        self.fill
    }
    pub fn border(&self) -> Option<&BorderInput> {
        self.border.as_ref()
    }
}

impl<P> TableOverrides<P> {
    pub fn columns(&self) -> &[EmuExtent] {
        &self.columns
    }
    pub fn rows(&self) -> &[RowOverrides<P>] {
        &self.rows
    }
}

impl<P> RowOverrides<P> {
    pub fn height(&self) -> EmuExtent {
        self.height
    }
    pub fn cells(&self) -> &[CellOverrides<P>] {
        &self.cells
    }
}

impl<P> CellOverrides<P> {
    pub fn frame(&self) -> Rect {
        self.frame
    }
    pub fn padding(&self) -> [CellMargin; 4] {
        self.padding
    }
    pub fn fill(&self) -> Option<RgbColor> {
        self.fill
    }
    pub fn borders(&self) -> &[Option<BorderInput>; 4] {
        &self.borders
    }
    pub fn paragraphs(&self) -> &[P] {
        &self.paragraphs
    }
}

impl ParagraphOverrides {
    pub fn level(&self) -> ListLevel {
        self.level
    }
    pub fn list(&self) -> Option<&ListDecision> {
        self.list.as_ref()
    }
    pub fn style(&self) -> &ParagraphStyleOverrides {
        &self.style
    }
    pub fn runs(&self) -> &[RunOverrides] {
        &self.runs
    }
}

impl RunOverrides {
    pub fn text(&self) -> &str {
        &self.text
    }
    pub fn break_before(&self) -> usize {
        self.break_before
    }
    pub fn link(&self) -> Option<&LinkTarget> {
        self.link.as_ref()
    }
    pub fn style(&self) -> &RunStyleOverrides {
        &self.style
    }
}

impl ListDecision {
    pub fn id(&self) -> usize {
        self.id
    }
    pub fn clamped(&self) -> bool {
        self.clamped
    }
    pub fn adjacent_ordered_list(&self) -> bool {
        self.adjacent_ordered_list
    }
}

impl ParagraphStyleOverrides {
    pub fn margin_right(&self) -> Option<ParagraphMargin> {
        self.margin_right
    }
    pub fn alignment(&self) -> Option<TextAlignment> {
        self.alignment
    }
    pub fn line_spacing(&self) -> Option<LineSpacing> {
        self.line_spacing
    }
    pub fn space_before(&self) -> Option<TextSpacing> {
        self.space_before
    }
    pub fn margin_left(&self) -> Option<ParagraphMargin> {
        self.margin_left
    }
    pub fn first_line(&self) -> Option<FirstLineIndent> {
        self.first_line
    }
    pub fn bullet(&self) -> Option<Bullet> {
        self.bullet
    }
    pub fn bullet_color(&self) -> Option<Option<RgbColor>> {
        self.bullet_color
    }
}

impl RunStyleOverrides {
    pub fn font_size(&self) -> Option<FontSize> {
        self.font_size
    }
    pub fn color(&self) -> Option<RgbColor> {
        self.color
    }
    pub fn bold(&self) -> Option<bool> {
        self.bold
    }
    pub fn italic(&self) -> Option<bool> {
        self.italic
    }
    pub fn latin(&self) -> Option<&Typeface> {
        self.latin.as_ref()
    }
    pub fn east_asian(&self) -> Option<&Typeface> {
        self.east_asian.as_ref()
    }
    pub fn underline(&self) -> bool {
        self.underline
    }
    pub fn strike(&self) -> bool {
        self.strike
    }
    pub fn letter_spacing(&self) -> Option<LetterSpacing> {
        self.letter_spacing
    }
    pub fn baseline_shift(&self) -> Option<Baseline> {
        self.baseline_shift
    }
    pub fn highlight(&self) -> Option<RgbColor> {
        self.highlight
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ParagraphData {
    level: ListLevel,
    list: Option<ListDecision>,
    properties: ParagraphProperties,
    runs: Vec<RunData>,
    votes_space_before: bool,
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct ParagraphProperties {
    alignment: TextAlignment,
    line_spacing: LineSpacing,
    space_before: TextSpacing,
    margin_left: ParagraphMargin,
    margin_right: ParagraphMargin,
    first_line: FirstLineIndent,
    bullet: Bullet,
    bullet_color: Option<RgbColor>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct RunData {
    text: String,
    break_before: usize,
    link: Option<LinkTarget>,
    style: RunStyle,
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct RunStyle {
    font_size: FontSize,
    color: RgbColor,
    bold: bool,
    italic: bool,
    fonts: FontPair,
    underline: bool,
    strike: bool,
    letter_spacing: LetterSpacing,
    baseline_shift: BaselineShift,
    highlight: Option<RgbColor>,
}
struct SlotData {
    name: Name,
    frame: SlotFrame,
    kind: SlotPlaceholderKind,
    groups: Vec<SlotGroup<ParagraphData>>,
    context: Context,
    has_hidden_fragments: bool,
}

impl SlotData {
    fn paragraphs(&self) -> impl Iterator<Item = &ParagraphData> {
        self.groups.iter().flat_map(SlotGroup::paragraphs)
    }
    fn voting_paragraphs(&self) -> impl Iterator<Item = &ParagraphData> {
        self.groups
            .iter()
            .filter_map(|group| match group {
                SlotGroup::Placeholder { fragments } => Some(fragments),
                SlotGroup::TextBox { .. }
                | SlotGroup::EmptyText { .. }
                | SlotGroup::Content { .. } => None,
            })
            .flatten()
            .flat_map(|f| &f.content.paragraphs)
    }
}
struct NumberData {
    frame: Rect,
    paragraph: ParagraphData,
    content: PageNumberContent,
    wrap: BodyWrap,
}
struct PageData<'a> {
    id: ExportPageIdentity,
    layout: Name,
    slots: Vec<SlotData>,
    number: Option<NumberData>,
    notes: Option<String>,
    background: &'a PngImage,
    hash: PixelHash,
    fully_revealed: bool,
    root_style: TextStyle,
    context: Context,
}

/// One deterministic weighted-frequency selector for geometry, every style
/// property, bullets and decoded backgrounds. Entries stay in deck order, so
/// strictly greater weights preserve the first occurrence on a tie. Zero
/// characters never vote (including empty paragraphs and empty runs).
fn ranked<T: Eq>(values: impl IntoIterator<Item = (T, usize)>) -> Vec<(T, u128)> {
    let mut frequencies: Vec<(T, u128)> = Vec::new();
    for (value, weight) in values {
        if weight == 0 {
            continue;
        }
        if let Some((_, total)) = frequencies
            .iter_mut()
            .find(|(candidate, _)| candidate == &value)
        {
            *total += weight as u128;
        } else {
            frequencies.push((value, weight as u128));
        }
    }
    frequencies.sort_by_key(|(_, weight)| std::cmp::Reverse(*weight));
    frequencies
}

fn mode<T: Eq>(values: impl IntoIterator<Item = (T, usize)>) -> Option<T> {
    ranked(values).into_iter().next().map(|(value, _)| value)
}

/// Run once, after selecting the modal background of the most used layout.
/// Ties keep raster scan order and alpha is checked before entering the theme.
fn background_color(
    pixels: impl Iterator<Item = [u16; 4]>,
    context: &Context,
) -> Result<OpaqueColor> {
    let mut frequencies = HashMap::<[u16; 4], (usize, usize)>::new();
    for (position, pixel) in pixels.enumerate() {
        frequencies.entry(pixel).or_insert((0, position)).0 += 1;
    }
    let (pixel, _) = frequencies
        .into_iter()
        .max_by_key(|(_, (count, first))| (*count, std::cmp::Reverse(*first)))
        .expect("decoded PNG dimensions are positive");
    if pixel[3] != u16::MAX {
        return Err(context.invariant(LayoutInvariant::NonOpaqueBackground));
    }
    let channel = |sample: u16| ((u32::from(sample) + 128) / 257) as u8;
    Ok(OpaqueColor::new(
        channel(pixel[0]),
        channel(pixel[1]),
        channel(pixel[2]),
    ))
}

/// Pictures depend on all four dimensions. Top-anchored text has the same
/// rendering for any positive height, so its key deliberately omits height.
fn geometry_key(frame: Rect, kind: PlaceholderKind) -> (i32, i32, u32, Option<u32>) {
    (
        frame.x,
        frame.y,
        frame.width,
        (kind == PlaceholderKind::Picture).then_some(frame.height),
    )
}

fn slot_geometry(
    frame: SlotFrame,
    placeholder: Option<&PlaceholderInput>,
    context: &Context,
    group_count: usize,
) -> Result<SlotGeometry> {
    Ok(match (frame, placeholder) {
        (SlotFrame::Absent | SlotFrame::NoFirstLine, None) => SlotGeometry::NoPlaceholder,
        // A retained slot frame alone has nothing to place. Preserve the
        // existing geometry when a layout placeholder does exist.
        (SlotFrame::Measured(_), None) if group_count == 0 => SlotGeometry::NoPlaceholder,
        (SlotFrame::Measured(_), None) => {
            return Err(context.invariant(LayoutInvariant::MissingSlotPlaceholder))
        }
        (SlotFrame::Absent, Some(_)) => SlotGeometry::NoFrame,
        (SlotFrame::NoFirstLine, Some(_)) => SlotGeometry::Inherited,
        (SlotFrame::Measured(frame), Some(placeholder)) => {
            let kind = match placeholder.content {
                PlaceholderContent::Picture => PlaceholderKind::Picture,
                PlaceholderContent::Title(_) => PlaceholderKind::Title,
                PlaceholderContent::Body(_) => PlaceholderKind::Body,
            };
            if group_count <= 1
                && geometry_key(frame, kind) == geometry_key(placeholder.frame, kind)
            {
                SlotGeometry::Inherited
            } else {
                SlotGeometry::Override(frame)
            }
        }
    })
}

fn compare_text_fragments(
    fragments: Vec<FragmentOverrides<TextContent<ParagraphData>>>,
    placeholder: Option<&PlaceholderInput>,
    root: &TextStyle,
    inherits: bool,
    context: &Context,
) -> Result<Vec<FragmentOverrides<TextContent>>> {
    fragments
        .into_iter()
        .map(|fragment| {
            let context = Context {
                layout: context.layout.clone(),
                location: fragment.location.clone(),
            };
            fragment.try_map(|text| {
                let paragraphs = text
                    .paragraphs
                    .into_iter()
                    .map(|p| {
                        let defaults = if inherits {
                            placeholder_level_style(placeholder, p.level, &context)?
                        } else {
                            root
                        };
                        Ok(paragraph_overrides(p, defaults))
                    })
                    .collect::<Result<_>>()?;
                Ok(TextContent { paragraphs })
            })
        })
        .collect()
}

fn compare_picture(
    pending: UncomparedPicture,
    frame: Rect,
    placeholder: Option<&PlaceholderInput>,
    context: &Context,
) -> Result<PicturePlacement> {
    Ok(match (pending.target, placeholder) {
        (PictureTarget::Placeholder, Some(defaults)) => PicturePlacement::Placeholder {
            alt: pending.alt,
            transform: (geometry_key(frame, PlaceholderKind::Picture)
                != geometry_key(defaults.frame, PlaceholderKind::Picture))
            .then_some(frame),
        },
        (PictureTarget::Placeholder, None) => {
            return Err(context.invariant(LayoutInvariant::MissingSlotPlaceholder));
        }
        (PictureTarget::Free, _) => PicturePlacement::Free {
            alt: pending.alt,
            frame,
        },
    })
}

fn placeholder_level_style<'a>(
    placeholder: Option<&'a PlaceholderInput>,
    level: ListLevel,
    context: &Context,
) -> Result<&'a TextStyle> {
    placeholder
        .and_then(|p| p.content.text_styles())
        .and_then(|styles| {
            styles
                .levels()
                .find(|(l, _)| *l == level)
                .map(|(_, style)| style)
        })
        .ok_or_else(|| context.invariant(LayoutInvariant::MissingPlaceholderTextLevel))
}

fn modal_frame(frames: impl Iterator<Item = Rect>, kind: PlaceholderKind) -> Option<Rect> {
    let frames: Vec<_> = frames.collect();
    let key = mode(frames.iter().map(|frame| (geometry_key(*frame, kind), 1)))?;
    let height = frames
        .iter()
        .filter(|frame| geometry_key(**frame, kind) == key)
        .map(|frame| frame.height)
        .max()
        .expect("modal frame exists");
    Some(Rect {
        x: key.0,
        y: key.1,
        width: key.2,
        height,
    })
}

fn eligible(paragraph: &ParagraphData) -> bool {
    paragraph.list.as_ref().is_none_or(|list| !list.clamped)
}

fn modal_root_style(pages: &[&PageData<'_>]) -> TextStyle {
    fn pick<T: Eq>(pages: &[&PageData<'_>], property: impl Fn(&TextStyle) -> T) -> T {
        mode(pages.iter().map(|page| (property(&page.root_style), 1)))
            .expect("validated slides have a fully revealed page")
    }
    TextStyle {
        font_size: pick(pages, |style| style.font_size),
        letter_spacing: pick(pages, |style| style.letter_spacing),
        color: pick(pages, |style| style.color),
        bold: pick(pages, |style| style.bold),
        italic: pick(pages, |style| style.italic),
        fonts: FontPair {
            latin: pick(pages, |style| style.fonts.latin.clone()),
            east_asian: pick(pages, |style| style.fonts.east_asian.clone()),
        },
        alignment: pick(pages, |style| style.alignment),
        line_spacing: pick(pages, |style| style.line_spacing),
        ..pages[0].root_style.clone()
    }
}

fn modal_style<'a>(
    paragraphs: impl Iterator<Item = &'a ParagraphData>,
    fallback: &TextStyle,
) -> TextStyle {
    let samples: Vec<_> = paragraphs
        .filter(|p| eligible(p))
        .flat_map(|paragraph| {
            paragraph
                .runs
                .iter()
                .map(move |run| (paragraph, run, run.text.chars().count()))
        })
        .collect();
    macro_rules! pick {
        ($value:expr, $fallback:expr) => {
            mode(samples.iter().map(|(p, r, w)| (($value)(p, r), *w))).unwrap_or_else(|| $fallback)
        };
    }
    let (bullet, bullet_color) = pick!(
        |p: &&ParagraphData, _: &&RunData| (p.properties.bullet, p.properties.bullet_color),
        (fallback.bullet, fallback.bullet_color)
    );
    TextStyle {
        font_size: pick!(
            |_: &&ParagraphData, r: &&RunData| r.style.font_size,
            fallback.font_size
        ),
        letter_spacing: pick!(
            |_: &&ParagraphData, r: &&RunData| r.style.letter_spacing,
            fallback.letter_spacing
        ),
        color: pick!(
            |_: &&ParagraphData, r: &&RunData| r.style.color,
            fallback.color
        ),
        bold: pick!(
            |_: &&ParagraphData, r: &&RunData| r.style.bold,
            fallback.bold
        ),
        italic: pick!(
            |_: &&ParagraphData, r: &&RunData| r.style.italic,
            fallback.italic
        ),
        fonts: FontPair {
            latin: pick!(
                |_: &&ParagraphData, r: &&RunData| r.style.fonts.latin.clone(),
                fallback.fonts.latin.clone()
            ),
            east_asian: pick!(
                |_: &&ParagraphData, r: &&RunData| r.style.fonts.east_asian.clone(),
                fallback.fonts.east_asian.clone()
            ),
        },
        alignment: pick!(
            |p: &&ParagraphData, _: &&RunData| p.properties.alignment,
            fallback.alignment
        ),
        line_spacing: pick!(
            |p: &&ParagraphData, _: &&RunData| p.properties.line_spacing,
            fallback.line_spacing
        ),
        space_before: mode(
            samples
                .iter()
                .filter(|(p, _, _)| p.votes_space_before)
                .map(|(p, _, w)| (p.properties.space_before, *w)),
        )
        .unwrap_or(fallback.space_before),
        indent: ParagraphIndent::new(
            pick!(
                |p: &&ParagraphData, _: &&RunData| p.properties.margin_left.get(),
                fallback.indent.margin_left()
            ),
            pick!(
                |p: &&ParagraphData, _: &&RunData| p.properties.first_line.get(),
                fallback.indent.first_line()
            ),
        )
        .expect("checked indent components remain in range"),
        bullet,
        bullet_color,
    }
}

fn font_pair(font: &FontResolution) -> FontPair {
    FontPair {
        latin: font.latin.family().clone(),
        east_asian: font
            .east_asian
            .as_ref()
            .unwrap_or(&font.latin)
            .family()
            .clone(),
    }
}

fn convert_style(
    style: &MeasuredRunStyle,
    font: &FontResolution,
    context: &Context,
) -> Result<RunStyle> {
    Ok(RunStyle {
        font_size: context.check(FontSize::from_px(style.size_px))?,
        color: context.check(RgbColor::from_measurement(style.color))?,
        bold: style.bold,
        italic: style.italic,
        fonts: font_pair(font),
        underline: style.underline,
        strike: style.strike,
        letter_spacing: context.check(LetterSpacing::from_px(style.letter_spacing_px))?,
        baseline_shift: style.baseline_shift,
        highlight: context.check(style.highlight.map(RgbColor::from_measurement).transpose())?,
    })
}

fn convert_border(
    border: Option<&MeasuredBorder>,
    context: &Context,
) -> Result<Option<BorderInput>> {
    border
        .map(|border| {
            Ok(BorderInput {
                color: context.check(RgbColor::from_measurement(border.color))?,
                width: context.check(LineWidth::from_px(border.width_px))?,
            })
        })
        .transpose()
}

fn marker(
    marker: &measure::ListMarkerKind,
    start: Option<BulletStart>,
    context: &Context,
) -> Result<(Bullet, Option<RgbColor>)> {
    use measure::ListMarkerKind as M;
    let (character, scheme, color) = match marker {
        M::None {} => return Ok((Bullet::None, None)),
        M::Disc { color } => (Some('•'), None, color),
        M::Circle { color } => (Some('◦'), None, color),
        M::Square { color } => (Some('▪'), None, color),
        M::Decimal { color } => (None, Some(NumberingScheme::DecimalPeriod), color),
        M::LowerAlpha { color } => (None, Some(NumberingScheme::LowerAlphaPeriod), color),
        M::UpperAlpha { color } => (None, Some(NumberingScheme::UpperAlphaPeriod), color),
        M::LowerRoman { color } => (None, Some(NumberingScheme::LowerRomanPeriod), color),
        M::UpperRoman { color } => (None, Some(NumberingScheme::UpperRomanPeriod), color),
    };
    let bullet = if let Some(character) = character {
        Bullet::Character(context.check(BulletCharacter::new(character))?)
    } else {
        Bullet::AutoNumber {
            scheme: scheme.expect("numbered marker"),
            start_at: start.unwrap_or_else(|| BulletStart::new(1).expect("constant start")),
        }
    };
    Ok((
        bullet,
        Some(context.check(RgbColor::from_measurement(*color))?),
    ))
}

#[derive(Default)]
struct NativeRuns(BTreeMap<usize, NativeRun>);

struct NativeRun {
    list: usize,
    location: MeasurementLocation,
    scheme: NumberingScheme,
    start: BulletStart,
}

/// Every same-level paragraph without native numbering in the same scheme breaks
/// the run; deeper paragraphs leave it intact. Each native item repeats the run's
/// first ordinal, and the first item after a break uses its own ordinal.
/// PowerPoint for Mac (2026-12-04) counts on with equal `startAt` values (3, 4, 5).
/// A differing `startAt` starts a new sequence at that value; omission starts at 1.
/// Same-level `a:buNone` interrupts the count (1, 2, plain, 1); deeper bullet,
/// numbered or plain paragraphs do not. A scheme change starts a new sequence.
fn native_run_start(
    runs: &mut NativeRuns,
    level: usize,
    list: Option<usize>,
    bullet: Bullet,
    context: &Context,
) -> (Bullet, bool) {
    runs.0.retain(|&depth, _| depth <= level);
    let previous = runs.0.remove(&level);
    let Bullet::AutoNumber {
        scheme,
        start_at: ordinal,
    } = bullet
    else {
        return (bullet, false);
    };
    let list = list.expect("native numbering has a validated list scope");
    let same_list = previous
        .as_ref()
        .is_some_and(|run| run.list == list && run.location == context.location);
    let start = previous
        .as_ref()
        .filter(|run| same_list && run.scheme == scheme)
        .map_or(ordinal, |run| run.start);
    let adjacent =
        previous.is_some_and(|run| !same_list && run.scheme == scheme && run.start == start);
    runs.0.insert(
        level,
        NativeRun {
            list,
            location: context.location.clone(),
            scheme,
            start,
        },
    );
    (
        Bullet::AutoNumber {
            scheme,
            start_at: start,
        },
        adjacent,
    )
}

#[derive(Clone, Copy, Debug)]
struct ParagraphPosition {
    margin_left: ParagraphMargin,
    margin_right: ParagraphMargin,
    space_before: TextSpacing,
    votes_space_before: bool,
}

fn convert_paragraphs<'a>(
    paragraphs: impl IntoIterator<Item = PositionedParagraph<'a>>,
    context: &Context,
    native_runs: &mut NativeRuns,
) -> Result<Vec<ParagraphData>> {
    let mut counters = BTreeMap::new();
    paragraphs
        .into_iter()
        .map(|paragraph| convert_paragraph(paragraph, context, &mut counters, native_runs))
        .collect()
}

fn convert_paragraph(
    PositionedParagraph {
        paragraph,
        position,
    }: PositionedParagraph<'_>,
    context: &Context,
    counters: &mut BTreeMap<usize, (NumberingScheme, u64)>,
    native_runs: &mut NativeRuns,
) -> Result<ParagraphData> {
    let mut properties = text_properties(paragraph.align(), paragraph.line_pitch_px(), context)?;
    properties.space_before = position.space_before;
    properties.margin_left = position.margin_left;
    properties.margin_right = position.margin_right;
    let indent = match paragraph.displacement() {
        Some(measure::ValidatedParagraphDisplacement::FirstLineIndent(px)) => px.get(),
        Some(measure::ValidatedParagraphDisplacement::AlignmentShift { .. }) | None => 0.0,
    };
    properties.first_line = context.check(FirstLineIndent::from_px(
        indent - native_hanging(paragraph.list()),
    ))?;
    let list = if let Some(measured) = paragraph.list() {
        let id = paragraph
            .list_id()
            .expect("validated list paragraph has an IR scope");
        let start = measured
            .start
            .map(|ordinal| context.check(BulletStart::from_measurement(ordinal)))
            .transpose()?;
        let (bullet, color) = marker(&measured.marker, start, context)?;
        let bullet = match bullet {
            Bullet::AutoNumber { scheme, .. } => {
                let ordinal = match measured.start {
                    Some(ordinal) => ordinal,
                    None => {
                        let (previous_scheme, ordinal) = counters
                            .get(&id)
                            .copied()
                            .ok_or_else(|| context.invariant(LayoutInvariant::MissingListStart))?;
                        if previous_scheme != scheme {
                            return Err(context.invariant(LayoutInvariant::ListSchemeChanged));
                        }
                        ordinal
                            .checked_add(u64::from(!measured.continuation))
                            .ok_or_else(|| {
                                context.invariant(LayoutInvariant::ListOrdinalOverflow)
                            })?
                    }
                };
                counters.insert(id, (scheme, ordinal));
                Bullet::AutoNumber {
                    scheme,
                    start_at: context.check(BulletStart::from_measurement(ordinal))?,
                }
            }
            other => {
                counters.remove(&id);
                other
            }
        };
        let actual = if measured.continuation {
            Bullet::None
        } else {
            bullet
        };
        let (bullet, adjacent_ordered_list) =
            native_run_start(native_runs, paragraph.level(), Some(id), actual, context);
        properties.bullet = bullet;
        if bullet != Bullet::None {
            properties.bullet_color = color;
        }
        Some(ListDecision {
            id,
            clamped: paragraph.level() > 8,
            adjacent_ordered_list,
        })
    } else {
        native_run_start(native_runs, paragraph.level(), None, Bullet::None, context);
        None
    };
    let runs: Vec<_> = paragraph
        .runs()
        .map(|run| {
            Ok(RunData {
                text: run.text().into(),
                break_before: run.break_before(),
                link: run.link().cloned(),
                style: convert_style(run.style(), run.font(), context)?,
            })
        })
        .collect::<Result<_>>()?;
    // Converted colours are compared once. Absence lets the marker
    // follow text recolouring when the recipient edits the paragraph.
    if properties.bullet_color == runs.first().map(|run| run.style.color) {
        properties.bullet_color = None;
    }
    Ok(ParagraphData {
        level: ListLevel::ALL[paragraph.level().min(8)],
        list,
        properties,
        runs,
        votes_space_before: position.votes_space_before,
    })
}

fn slot_context(
    page: FontResolvedPage<'_, RasterKey, BackgroundKey>,
    slot: FontResolvedSlot<'_, RasterKey>,
) -> Context {
    let location = MeasurementLocation::slot(
        page.slide().key().as_str(),
        page.step(),
        slot.name().as_str(),
    );
    Context {
        layout: page.slide().layout().name().into(),
        location,
    }
}

fn position_fragment<C>(
    fragment: FontResolvedFragment<'_, RasterKey>,
    context: &Context,
    content: C,
    native_frame: Option<Rect>,
) -> Result<FragmentOverrides<C>> {
    position_box(
        fragment.id(),
        fragment.rect(),
        fragment.box_style(),
        fragment.decorations(),
        matches!(fragment.source().kind(), crate::domain::FragmentKind::Code),
        context,
        content,
        native_frame,
    )
}

#[allow(clippy::too_many_arguments)]
fn position_box<C>(
    id: &str,
    rect: Option<measure::Rect>,
    box_style: &measure::BoxStyle,
    measured_decorations: &[measure::MeasuredDecoration],
    code: bool,
    context: &Context,
    content: C,
    native_frame: Option<Rect>,
) -> Result<FragmentOverrides<C>> {
    let decorations = measured_decorations
        .iter()
        .map(|decoration| {
            let border = convert_border(decoration.border.as_ref(), context)?;
            let frame = context.check(
                Rect::from_px(inset_stroke(decoration.rect, decoration.border.as_ref()))
                    .and_then(Rect::require_positive_size),
            )?;
            Ok(DecorationInput {
                frame,
                fill: context.check(decoration.fill.map(RgbColor::from_measurement).transpose())?,
                border,
                geometry: shape_geometry(
                    decoration.radius_px,
                    decoration.border.as_ref(),
                    Some(decoration.rect),
                    Some(frame),
                    context,
                )?,
            })
        })
        .collect::<Result<_>>()?;
    let border = convert_border(box_style.border.as_ref(), context)?;
    let owns_stroke =
        box_style.ownership == DecorationOwnership::Shape && box_style.border.is_some();
    let paint_frame = if !owns_stroke && native_frame.is_some() {
        native_frame
    } else {
        context.check(
            rect.map(|rect| {
                Rect::from_px(if owns_stroke {
                    inset_stroke(rect, box_style.border.as_ref())
                } else {
                    rect
                })
                .and_then(Rect::require_positive_size)
            })
            .transpose(),
        )?
    };
    let box_style = BoxInput {
        frame: paint_frame,
        fill: context.check(box_style.fill.map(RgbColor::from_measurement).transpose())?,
        border,
        ownership: box_style.ownership,
        geometry: shape_geometry(
            box_style.radius_px,
            box_style.border.as_ref().filter(|_| owns_stroke),
            rect,
            paint_frame,
            context,
        )?,
    };
    let metadata = FragmentOverrides {
        id: id.into(),
        location: context.location.clone(),
        box_style,
        decorations,
        content: (),
        code,
    };
    Ok(metadata.map(content))
}

struct TableAxis {
    origin: i32,
    extent: EmuExtent,
    cells: Vec<(i32, EmuExtent)>,
}

/// Convert each accumulated grid edge once. All cell spans and the frame use
/// differences of those same integers, so rounding cannot leave a gap.
fn table_axis(
    origin: f64,
    lengths: impl Iterator<Item = f64>,
    context: &Context,
) -> Result<TableAxis> {
    let start = context.check(EmuOffset::from_px(origin))?.get();
    let mut px = origin;
    let mut edge = start;
    let cells = lengths
        .map(|length| {
            px += length;
            let next = context.check(EmuOffset::from_px(px))?.get();
            let span = context.check(EmuExtent::new(next.abs_diff(edge)))?;
            let cell = (edge, span);
            edge = next;
            Ok(cell)
        })
        .collect::<Result<_>>()?;
    Ok(TableAxis {
        origin: start,
        extent: context.check(EmuExtent::new(edge.abs_diff(start)))?,
        cells,
    })
}

fn position_content<'a>(
    source: PositionedNativeSource<'a>,
    fragment: FontResolvedFragment<'a, RasterKey>,
    page: FontResolvedPage<'a, RasterKey, BackgroundKey>,
    context: &Context,
    capture: &PlannedCapture<'_>,
    first_picture: &mut bool,
) -> Result<FragmentOverrides<ContentOverrides<PositionedParagraph<'a>>>> {
    let content = match source {
        PositionedNativeSource::Table(table) => {
            // Measurement and validation define this as the cell grid. The
            // collapsed CSS border box must never enter frame or cell positioning.
            let grid = table.rect();
            let x = table_axis(grid.x, table.columns().iter().copied(), context)?;
            let y = table_axis(grid.y, table.rows().map(|row| row.height_px()), context)?;
            let frame = context.check(
                Rect {
                    x: x.origin,
                    y: y.origin,
                    width: x.extent.get(),
                    height: y.extent.get(),
                }
                .require_positive_size(),
            )?;
            let columns = x.cells.iter().map(|(_, width)| *width).collect();
            let mut rows: Vec<RowOverrides<_>> = table
                .rows()
                .zip(&y.cells)
                .map(|(row, &(y, height))| {
                    let cells = row
                        .cells()
                        .zip(&x.cells)
                        .map(|(cell, &(x, width))| {
                            let rect = cell.rect();
                            let frame = context.check(
                                Rect {
                                    x,
                                    y,
                                    width: width.get(),
                                    height: height.get(),
                                }
                                .require_positive_size(),
                            )?;
                            let padding = cell.padding();
                            let body = measure::Rect {
                                x: rect.x + padding.l,
                                y: rect.y + padding.t,
                                w: rect.w - padding.l - padding.r,
                                h: rect.h - padding.t - padding.b,
                            };
                            let empty = cell.paragraphs().all(|p| {
                                p.runs()
                                    .all(|r| r.text().is_empty() && r.break_before() == 0)
                            });
                            let positioned = position_text(
                                body,
                                vec![TextFlowFragment {
                                    payload: (),
                                    gap: None,
                                    rect: body,
                                    text_end_px: body.h,
                                    paragraphs: if empty {
                                        vec![]
                                    } else {
                                        cell.paragraphs().collect()
                                    },
                                    context: context.clone(),
                                }],
                                TextBottom::Body,
                            )?;
                            let text_frame = positioned.frame.map_or(body, |(frame, _)| frame);
                            // Authority for exportMeasure.ts::TextMeasurement.inspect:
                            // first-line top must precede the padded body bottom
                            // (position_text); these margins round to unsigned EMU.
                            // Line bottoms never reject a cell: a:tr/@h is a minimum.
                            // The page uses the exported pixel/EMU constant and
                            // shares its first-line rounding with finish().
                            // Cell padding and first-line alignment live in cell margins.
                            let margins = [
                                text_frame.x - rect.x,
                                text_frame.y - rect.y,
                                rect.x + rect.w - text_frame.x - text_frame.w,
                                rect.y + rect.h - text_frame.y - text_frame.h,
                            ];
                            let [l, t, r, b] =
                                margins.map(|px| context.check(CellMargin::from_px(px)));
                            let [bl, bt, br, bb] = cell
                                .borders()
                                .each_ref()
                                .map(|border| convert_border(border.as_ref(), context));
                            Ok(CellOverrides {
                                frame,
                                padding: [l?, t?, r?, b?],
                                fill: context.check(
                                    cell.fill().map(RgbColor::from_measurement).transpose(),
                                )?,
                                borders: [bl?, bt?, br?, bb?],
                                paragraphs: positioned
                                    .fragments
                                    .into_iter()
                                    .flat_map(|f| f.paragraphs)
                                    .collect(),
                            })
                        })
                        .collect::<Result<_>>()?;
                    Ok(RowOverrides { height, cells })
                })
                .collect::<Result<_>>()?;
            // DrawingML owns one shared edge. Give both facing sides the same
            // checked line so PowerPoint's choice of the winning cell is harmless.
            for row in &mut rows {
                let mut cells = row.cells.iter_mut();
                if let Some(mut left) = cells.next() {
                    for right in cells {
                        let line = left.borders[2].clone().or_else(|| right.borders[0].clone());
                        left.borders[2] = line.clone();
                        right.borders[0] = line;
                        left = right;
                    }
                }
            }
            let mut adjacent_rows = rows.iter_mut();
            if let Some(mut above) = adjacent_rows.next() {
                for below in adjacent_rows {
                    for (above, below) in above.cells.iter_mut().zip(&mut below.cells) {
                        let line = above.borders[3]
                            .clone()
                            .or_else(|| below.borders[1].clone());
                        above.borders[3] = line.clone();
                        below.borders[1] = line;
                    }
                    above = below;
                }
            }
            Ok(ContentOverrides::Table {
                frame,
                table: TableOverrides { columns, rows },
            })
        }
        PositionedNativeSource::Picture {
            rect,
            alt,
            src,
            opacity,
            crop,
            corner_radius,
        } => {
            let frame = context.check(Rect::from_px(rect).and_then(Rect::require_positive_size))?;
            let radius = context.check(EmuExtent::from_px(corner_radius.px))?;
            Ok(ContentOverrides::Picture {
                frame,
                src: src.clone(),
                opacity: context.check(Alpha::from_fraction(opacity))?,
                crop: context.check(crop.map(SourceCrop::from_measurement).transpose())?,
                corner: context.check(CornerAdjustment::from_radius(radius, frame))?,
                picture: UncomparedPicture {
                    alt: alt.into(),
                    target: picture_target(first_picture),
                },
            })
        }
        PositionedNativeSource::Raster {
            rect,
            reason,
            capture_key,
        } => {
            let id = ExportRasterIdentity {
                key: page.slide().key().as_str().into(),
                step: page.step(),
                fragment: fragment.id().into(),
            };
            let image = capture.raster(capture_key);
            Ok(ContentOverrides::Raster {
                frame: context.check(Rect::from_px(rect).and_then(Rect::require_positive_size))?,
                id,
                png: context.check(PngBytes::new(image.png().bytes()))?,
                placement: context.check(
                    Rect::from_px(image.placement()).and_then(Rect::require_positive_size),
                )?,
                picture: match fragment.source().kind() {
                    crate::domain::FragmentKind::Image { alt, .. } => Some(UncomparedPicture {
                        alt: alt.clone(),
                        target: picture_target(first_picture),
                    }),
                    crate::domain::FragmentKind::Heading { .. }
                    | crate::domain::FragmentKind::Paragraph
                    | crate::domain::FragmentKind::Text
                    | crate::domain::FragmentKind::Code
                    | crate::domain::FragmentKind::Footnotes { .. }
                    | crate::domain::FragmentKind::List
                    | crate::domain::FragmentKind::Blockquote
                    | crate::domain::FragmentKind::Table
                        if matches!(reason, Some(measure::RasterReason::Fragment(_))) =>
                    {
                        Some(UncomparedPicture {
                            alt: raster_text(fragment.source()),
                            target: PictureTarget::Free,
                        })
                    }
                    crate::domain::FragmentKind::Heading { .. }
                    | crate::domain::FragmentKind::Paragraph
                    | crate::domain::FragmentKind::Text
                    | crate::domain::FragmentKind::Code
                    | crate::domain::FragmentKind::Footnotes { .. }
                    | crate::domain::FragmentKind::List
                    | crate::domain::FragmentKind::Blockquote
                    | crate::domain::FragmentKind::Table
                    | crate::domain::FragmentKind::Math { .. }
                    | crate::domain::FragmentKind::EmbedCard { .. }
                    | crate::domain::FragmentKind::GenericEmbedCard { .. }
                    | crate::domain::FragmentKind::SlotGroup { .. } => None,
                },
            })
        }
    }?;
    let frame = match &content {
        ContentOverrides::Table { frame, .. }
        | ContentOverrides::Picture { frame, .. }
        | ContentOverrides::Raster { frame, .. } => *frame,
    };
    position_fragment(fragment, context, content, Some(frame))
}

fn raster_text(source: &crate::domain::SourceFragment<ResolvedImagePath>) -> String {
    use crate::domain::FragmentKind;
    match source.kind() {
        FragmentKind::Heading { .. } | FragmentKind::Text => source.plain_text().into(),
        FragmentKind::Code => source.code_text().into(),
        FragmentKind::Footnotes { entries } => entries
            .iter()
            .map(|entry| crate::plain::body_fragment_text(entry.markdown()))
            .collect::<Vec<_>>()
            .join("\n"),
        FragmentKind::Paragraph
        | FragmentKind::List
        | FragmentKind::Blockquote
        | FragmentKind::Table => crate::plain::body_fragment_text(source.markdown()),
        FragmentKind::Math { .. }
        | FragmentKind::EmbedCard { .. }
        | FragmentKind::GenericEmbedCard { .. }
        | FragmentKind::Image { .. }
        | FragmentKind::SlotGroup { .. } => String::new(),
    }
}

fn convert_slot(
    page: FontResolvedPage<'_, RasterKey, BackgroundKey>,
    slot: FontResolvedSlot<'_, RasterKey>,
    capture: &PlannedCapture<'_>,
) -> Result<SlotData> {
    let context = slot_context(page, slot);
    let SlotPositioning {
        frame,
        groups: positioned,
    } = position_slot(page, slot, &context, capture)?;
    let kind = crate::export::measured::slot_placeholder_kind(
        slot.name(),
        slot.source().contract().accepts,
    );
    let has_hidden_fragments = slot
        .fragments()
        .any(|f| matches!(f.content(), FontResolvedContent::Hidden));
    let groups = positioned
        .into_iter()
        .map(|group| {
            let convert_text =
                |fragments: Vec<FragmentOverrides<TextContent<PositionedParagraph<'_>>>>| {
                    let mut native_runs = NativeRuns::default();
                    fragments
                        .into_iter()
                        .map(|fragment| {
                            let context = Context {
                                layout: context.layout.clone(),
                                location: fragment.location.clone(),
                            };
                            fragment.try_map(|text| {
                                Ok(TextContent {
                                    paragraphs: convert_paragraphs(
                                        text.paragraphs,
                                        &context,
                                        &mut native_runs,
                                    )?,
                                })
                            })
                        })
                        .collect::<Result<_>>()
                };
            Ok(match group {
                SlotGroup::Placeholder { fragments } => SlotGroup::Placeholder {
                    fragments: convert_text(fragments)?,
                },
                SlotGroup::TextBox { fragments, frame } => SlotGroup::TextBox {
                    fragments: convert_text(fragments)?,
                    frame,
                },
                SlotGroup::EmptyText { fragments } => SlotGroup::EmptyText {
                    fragments: convert_text(fragments)?,
                },
                SlotGroup::Content { fragment } => {
                    let context = Context {
                        layout: context.layout.clone(),
                        location: fragment.location.clone(),
                    };
                    SlotGroup::Content {
                        fragment: Box::new((*fragment).try_map(|content| {
                            content.map(
                                |p| {
                                    convert_paragraph(
                                        p,
                                        &context,
                                        &mut BTreeMap::new(),
                                        &mut NativeRuns::default(),
                                    )
                                },
                                |picture, _| Ok(picture),
                            )
                        })?),
                    }
                }
            })
        })
        .collect::<Result<Vec<_>>>()?;
    // Only the first picture participates in the layout vote. A raster image
    // votes its captured ink frame, the very frame later compared and emitted.
    let frame = if kind == SlotPlaceholderKind::Picture {
        groups
            .iter()
            .filter_map(|g| g.content_fragment())
            .find_map(|f| match &f.content {
                ContentOverrides::Picture { frame, picture, .. }
                    if picture.target == PictureTarget::Placeholder =>
                {
                    Some(*frame)
                }
                ContentOverrides::Raster {
                    placement,
                    picture: Some(picture),
                    ..
                } if picture.target == PictureTarget::Placeholder => Some(*placement),
                ContentOverrides::Table { .. }
                | ContentOverrides::Picture { .. }
                | ContentOverrides::Raster { .. } => None,
            })
            .map_or(SlotFrame::Absent, SlotFrame::Measured)
    } else {
        frame
    };
    Ok(SlotData {
        name: context.check(Name::new(slot.name().as_str()))?,
        frame,
        kind,
        groups,
        context,
        has_hidden_fragments,
    })
}

/// Positioning carries source fragments and paired paragraphs through the
/// partition; conversion never reconstructs a group or joins by fragment ID.
struct TextFlowFragment<'a, T> {
    payload: T,
    rect: measure::Rect,
    text_end_px: f64,
    paragraphs: Vec<FontResolvedParagraph<'a>>,
    gap: Option<TextSpacing>,
    context: Context,
}

#[derive(Clone, Copy, Debug)]
struct PositionedParagraph<'a> {
    paragraph: FontResolvedParagraph<'a>,
    position: ParagraphPosition,
}
impl stage::Sealed for PositionedParagraph<'_> {}
impl ContentStage for PositionedParagraph<'_> {
    type Picture = UncomparedPicture;
}

struct PositionedFlowFragment<'a, T> {
    payload: T,
    context: Context,
    paragraphs: Vec<PositionedParagraph<'a>>,
}

#[derive(Clone, Copy)]
enum SlotFrame {
    Absent,
    NoFirstLine,
    Measured(Rect),
}
impl SlotFrame {
    fn vote(self) -> Option<Rect> {
        match self {
            Self::Measured(frame) => Some(frame),
            Self::Absent | Self::NoFirstLine => None,
        }
    }
}
struct SlotPositioning<'a> {
    frame: SlotFrame,
    groups: Vec<SlotGroup<PositionedParagraph<'a>>>,
}

enum PendingGroup<'a> {
    Text(Vec<TextFlowFragment<'a, FontResolvedFragment<'a, RasterKey>>>),
    Content(Box<FragmentOverrides<ContentOverrides<PositionedParagraph<'a>>>>),
}

enum PositionedNativeSource<'a> {
    Table(measure::FontResolvedTable<'a>),
    Picture {
        rect: measure::Rect,
        alt: &'a str,
        src: &'a ResolvedImagePath,
        opacity: f64,
        crop: Option<measure::ValidatedSourceCrop>,
        corner_radius: measure::MeasuredCornerRadius,
    },
    Raster {
        rect: measure::Rect,
        reason: Option<&'a measure::RasterReason>,
        capture_key: RasterKey,
    },
}

fn position_slot<'a>(
    page: FontResolvedPage<'a, RasterKey, BackgroundKey>,
    slot: FontResolvedSlot<'a, RasterKey>,
    context: &Context,
    capture: &PlannedCapture<'_>,
) -> Result<SlotPositioning<'a>> {
    // Validation removes the body of IR-empty and entirely CSS-hidden slots.
    let Some(body) = slot.frame() else {
        return Ok(SlotPositioning {
            frame: SlotFrame::Absent,
            groups: vec![],
        });
    };
    let picture_slot = slot.source().contract().accepts == crate::domain::Accepts::Image;
    let checked_frame = if picture_slot {
        None
    } else {
        Some(context.check(Rect::from_px(body).and_then(Rect::require_positive_size))?)
    };
    if let Some(raster) = slot.raster() {
        let rect = raster.measured.rect;
        let frame = context.check(Rect::from_px(rect).and_then(Rect::require_positive_size))?;
        let image = capture.raster(raster.capture_key);
        let content = ContentOverrides::Raster {
            frame,
            id: ExportRasterIdentity {
                key: page.slide().key().as_str().into(),
                step: page.step(),
                fragment: slot.name().as_str().into(),
            },
            png: context.check(PngBytes::new(image.png().bytes()))?,
            placement: context
                .check(Rect::from_px(image.placement()).and_then(Rect::require_positive_size))?,
            picture: Some(UncomparedPicture {
                alt: raster
                    .fragments
                    .iter()
                    .filter(|fragment| !fragment.hidden)
                    .map(|fragment| raster_text(fragment.source))
                    .collect::<Vec<_>>()
                    .join("\n"),
                target: PictureTarget::Free,
            }),
        };
        let group = position_box(
            slot.name().as_str(),
            Some(rect),
            &measure::BoxStyle {
                fill: None,
                border: None,
                radius_px: 0.0,
                ownership: measure::DecorationOwnership::Shape,
            },
            &[],
            false,
            context,
            content,
            Some(frame),
        )?;
        return Ok(SlotPositioning {
            frame: SlotFrame::Absent,
            groups: vec![SlotGroup::Content {
                fragment: Box::new(group),
            }],
        });
    }
    let multi_code = slot
        .source()
        .fragments()
        .iter()
        .filter(|f| matches!(f.kind(), crate::domain::FragmentKind::Code))
        .count()
        > 1;
    let mut pending = Vec::new();
    let mut previous_end = None;
    let mut previous_code = false;
    let mut first_picture = true;
    for fragment in slot.fragments() {
        let context = Context {
            layout: context.layout.clone(),
            location: measure::fragment_location(
                page.slide(),
                page.step(),
                slot.name().as_str(),
                fragment.id(),
            ),
        };
        let code =
            multi_code && matches!(fragment.source().kind(), crate::domain::FragmentKind::Code);
        let text = match fragment.content() {
            FontResolvedContent::Hidden => continue,
            FontResolvedContent::Text(text) => Some(text),
            FontResolvedContent::FramelessText => None,
            FontResolvedContent::Table(table) => {
                pending.push(PendingGroup::Content(Box::new(position_content(
                    PositionedNativeSource::Table(table),
                    fragment,
                    page,
                    &context,
                    capture,
                    &mut first_picture,
                )?)));
                previous_end = None;
                previous_code = false;
                continue;
            }
            FontResolvedContent::Picture {
                rect,
                alt,
                src,
                opacity,
                crop,
                corner_radius,
            } => {
                pending.push(PendingGroup::Content(Box::new(position_content(
                    PositionedNativeSource::Picture {
                        rect,
                        alt,
                        src,
                        opacity,
                        crop,
                        corner_radius,
                    },
                    fragment,
                    page,
                    &context,
                    capture,
                    &mut first_picture,
                )?)));
                previous_end = None;
                previous_code = false;
                continue;
            }
            FontResolvedContent::Raster {
                rect,
                reason,
                capture_key,
            } => {
                pending.push(PendingGroup::Content(Box::new(position_content(
                    PositionedNativeSource::Raster {
                        rect,
                        reason,
                        capture_key,
                    },
                    fragment,
                    page,
                    &context,
                    capture,
                    &mut first_picture,
                )?)));
                previous_end = None;
                previous_code = false;
                continue;
            }
        };
        let gap = text
            .and_then(|text| {
                text.paragraphs()
                    .next()
                    .map(|p| text.rect().y + p.space_before_px())
            })
            .zip(previous_end)
            .map(|(top, end)| fragment_gap(top - end, &context))
            .transpose()?;
        let split = code || previous_code || gap == Some(None);
        let extends = !split && matches!(pending.last(), Some(PendingGroup::Text(_)));
        let flow = TextFlowFragment {
            payload: fragment,
            rect: text.map_or(body, |text| text.rect()),
            text_end_px: text.map_or(0.0, |text| text.text_end_px()),
            paragraphs: text.map_or_else(Vec::new, |text| text.paragraphs().collect()),
            gap: if extends { gap.flatten() } else { None },
            context,
        };
        if !flow.paragraphs.is_empty() {
            previous_end = Some(flow.rect.y + flow.text_end_px);
        }
        match pending.last_mut() {
            Some(PendingGroup::Text(fragments)) if extends => fragments.push(flow),
            Some(PendingGroup::Text(_) | PendingGroup::Content(_)) | None => {
                pending.push(PendingGroup::Text(vec![flow]))
            }
        }
        previous_code = code;
    }
    let split = pending.len() > 1 || multi_code;
    let mut groups = Vec::new();
    let mut has_placeholder = false;
    let mut frame = if picture_slot || pending.is_empty() {
        checked_frame.map_or(SlotFrame::Absent, SlotFrame::Measured)
    } else {
        SlotFrame::NoFirstLine
    };
    for group in pending {
        match group {
            PendingGroup::Content(fragment) => groups.push(SlotGroup::Content { fragment }),
            PendingGroup::Text(fragments) => {
                let positioned = position_text(
                    body,
                    fragments,
                    if split {
                        TextBottom::LastLine
                    } else {
                        TextBottom::Body
                    },
                )?;
                let checked = positioned
                    .frame
                    .map(|(r, context)| {
                        context.check(Rect::from_px(r).and_then(Rect::require_positive_size))
                    })
                    .transpose()?;
                let fragments = positioned
                    .fragments
                    .into_iter()
                    .map(|positioned| {
                        position_fragment(
                            positioned.payload,
                            &positioned.context,
                            TextContent {
                                paragraphs: positioned.paragraphs,
                            },
                            None,
                        )
                    })
                    .collect::<Result<_>>()?;
                groups.push(if !has_placeholder {
                    frame = checked.map_or(SlotFrame::NoFirstLine, SlotFrame::Measured);
                    has_placeholder = true;
                    SlotGroup::Placeholder { fragments }
                } else if let Some(frame) = checked {
                    SlotGroup::TextBox { fragments, frame }
                } else {
                    SlotGroup::EmptyText { fragments }
                });
            }
        }
    }
    Ok(SlotPositioning { frame, groups })
}

/// None means a new flow. Tolerated Chrome layout rounding becomes a real zero;
/// all finite/range checks still go through the shared numeric constructors.
fn fragment_gap(gap: f64, context: &Context) -> Result<Option<TextSpacing>> {
    // One Chrome layout unit exceeds half a unit of either output scale, so a
    // gap below this tolerance necessarily converts below zero. It is a group
    // boundary, not an emitted spacing value requiring a conversion.
    if gap.is_finite() && gap < -crate::export::measured::TEXT_END_TOLERANCE_PX {
        return Ok(None);
    }
    Ok(Some(context.check(TextSpacing::from_px(
        if gap.is_finite() && gap < 0.0 {
            0.0
        } else {
            gap
        },
    ))?))
}

enum TextBottom {
    Body,
    LastLine,
}
struct TextPositioning<'a, T> {
    frame: Option<(measure::Rect, Context)>,
    fragments: Vec<PositionedFlowFragment<'a, T>>,
}

fn native_hanging(marker: Option<&measure::ListMarker>) -> f64 {
    marker
        .filter(|m| !m.continuation && !matches!(m.marker, measure::ListMarkerKind::None {}))
        .map_or(0.0, |m| m.hanging_px)
}

fn position_text<'a, T>(
    slot: measure::Rect,
    fragments: Vec<TextFlowFragment<'a, T>>,
    bottom: TextBottom,
) -> Result<TextPositioning<'a, T>> {
    let mut left = 0.0_f64;
    let mut right = slot.w;
    let columns: Vec<Vec<_>> = fragments
        .iter()
        .map(|fragment| {
            fragment
                .paragraphs
                .iter()
                .map(|p| {
                    let (mut l, mut r) = (p.margin_left_px(), slot.w - p.margin_right_px());
                    // Apply the separately measured anchor displacement in this
                    // single column definition, before the usual unwrapped widening.
                    if let Some(measure::ValidatedParagraphDisplacement::AlignmentShift {
                        px,
                        anchor,
                    }) = p.displacement()
                    {
                        let shift = px.get();
                        match anchor {
                            measure::AlignmentShiftAnchor::Center if shift > 0.0 => {
                                l += 2.0 * shift
                            }
                            measure::AlignmentShiftAnchor::Center => r += 2.0 * shift,
                            measure::AlignmentShiftAnchor::Right => r += shift,
                        }
                    }
                    if !p.soft_wrapped() {
                        if p.list().is_some_and(|marker| {
                            !matches!(marker.marker, measure::ListMarkerKind::None {})
                        }) {
                            r = r.max(slot.w);
                        } else {
                            match p.align() {
                                TextAlign::Left | TextAlign::Justify => r = r.max(slot.w),
                                TextAlign::Right => l = l.min(0.0),
                                TextAlign::Center => {
                                    let center = (l + r) / 2.0;
                                    let half = ((r - l) / 2.0).max(center.min(slot.w - center));
                                    (l, r) = (center - half, center + half);
                                }
                            }
                        }
                    }
                    // Extend once for final columns and native marker columns.
                    left = left
                        .min(l)
                        .min(p.margin_left_px() - native_hanging(p.list()));
                    right = right.max(r);
                    (l, r)
                })
                .collect()
        })
        .collect();
    let mut bounds: Option<(f64, f64, Context)> = None;
    let mut positioned = Vec::new();
    for (fragment, columns) in fragments.into_iter().zip(columns) {
        let mut paragraphs = Vec::new();
        let rect = fragment.rect;
        for (index, (p, (l, r))) in fragment.paragraphs.into_iter().zip(columns).enumerate() {
            let space_before = if index == 0 {
                fragment.gap.unwrap_or(
                    TextSpacing::new(0).expect("first paragraph's spacing lives in shape y"),
                )
            } else {
                fragment
                    .context
                    .check(TextSpacing::from_px(p.space_before_px()))?
            };
            paragraphs.push(PositionedParagraph {
                paragraph: p,
                position: ParagraphPosition {
                    margin_left: fragment.context.check(ParagraphMargin::from_px(l - left))?,
                    margin_right: fragment
                        .context
                        .check(ParagraphMargin::from_px(right - r))?,
                    space_before,
                    votes_space_before: bounds.is_some() || index != 0,
                },
            });
        }
        if let Some(first) = paragraphs.first() {
            let extent = bounds.get_or_insert_with(|| {
                (
                    rect.y + first.paragraph.space_before_px(),
                    0.0,
                    fragment.context.clone(),
                )
            });
            extent.1 = rect.y + fragment.text_end_px;
        }
        positioned.push(PositionedFlowFragment {
            payload: fragment.payload,
            context: fragment.context,
            paragraphs,
        });
    }
    let Some((top, last_end, context)) = bounds else {
        return Ok(TextPositioning {
            frame: None,
            fragments: positioned,
        });
    };
    let end = match bottom {
        TextBottom::Body => slot.y + slot.h,
        TextBottom::LastLine => last_end,
    };
    if top >= end {
        return Err(LayoutDerivationError::FirstLineAtOrBelowSlotBottom {
            layout: context.layout,
            location: context.location,
        });
    }
    Ok(TextPositioning {
        frame: Some((
            measure::Rect {
                x: slot.x + left,
                y: top,
                w: right - left,
                h: end - top,
            },
            context,
        )),
        fragments: positioned,
    })
}

/// CSS borders are centred on the emitted rectangle's stroke path. Perform the
/// inset in px so each final coordinate and extent crosses the unit seam once.
fn inset_stroke(rect: measure::Rect, border: Option<&MeasuredBorder>) -> measure::Rect {
    let width = border.map_or(0.0, |b| b.width_px);
    measure::Rect {
        x: rect.x + width / 2.0,
        y: rect.y + width / 2.0,
        w: rect.w - width,
        h: rect.h - width,
    }
}

fn shape_geometry(
    radius_px: f64,
    border: Option<&MeasuredBorder>,
    measured_rect: Option<measure::Rect>,
    frame: Option<Rect>,
    context: &Context,
) -> Result<ShapeGeometry> {
    // w + h still reaches for_frame's half-short-side cap after the stroke
    // inset (border <= short side). This preserves existing corners and the
    // Rect/RoundRect decision while avoiding radius conversion overflow.
    let radius_px = measured_rect.map_or(radius_px, |rect| radius_px.min(rect.w + rect.h));
    let radius = context.check(EmuExtent::from_px(radius_px))?;
    let centreline_radius = if let Some(border) = border {
        context.check(EmuExtent::from_px(
            (radius_px - border.width_px / 2.0).max(0.0),
        ))?
    } else {
        radius
    };
    let corner = context
        .check(
            frame
                .map(|frame| CornerAdjustment::for_frame(centreline_radius, frame))
                .transpose(),
        )?
        .unwrap_or(CornerAdjustment::ZERO);
    // Keep the root box's choice after unit conversion, independently of the
    // stroke inset: a positive radius can still have a zero corner adjustment.
    Ok(if radius.get() == 0 {
        ShapeGeometry::Rect
    } else {
        ShapeGeometry::RoundRect(corner)
    })
}

fn text_properties(
    align: TextAlign,
    line_pitch_px: f64,
    context: &Context,
) -> Result<ParagraphProperties> {
    Ok(ParagraphProperties {
        alignment: match align {
            TextAlign::Left => TextAlignment::Left,
            TextAlign::Center => TextAlignment::Center,
            TextAlign::Right => TextAlignment::Right,
            TextAlign::Justify => TextAlignment::Justify,
        },
        line_spacing: context.check(LineSpacing::from_px(line_pitch_px))?,
        space_before: TextSpacing::new(0).expect("no preceding paragraph"),
        margin_left: ParagraphMargin::new(0).expect("text starts at the content box"),
        margin_right: ParagraphMargin::new(0).expect("text ends at the content box"),
        first_line: FirstLineIndent::new(0).expect("no first-line indent"),
        bullet: Bullet::None,
        bullet_color: None,
    })
}

fn convert_page<'a>(
    page: FontResolvedPage<'_, RasterKey, BackgroundKey>,
    capture: &'a PlannedCapture<'_>,
) -> Result<PageData<'a>> {
    let context = Context {
        layout: page.slide().layout().name().into(),
        location: MeasurementLocation::page(page.slide().key().as_str(), page.step()),
    };
    let id = ExportPageIdentity {
        key: page.slide().key().as_str().into(),
        step: page.step(),
    };
    let background = capture.background(page.background_key());
    let number = page
        .page_number()
        .map(|number| {
            let context = Context {
                layout: context.layout.clone(),
                location: MeasurementLocation::PageNumber {
                    key: id.key.clone(),
                    step: id.step,
                },
            };
            let measured = number.measured();
            Ok(NumberData {
                wrap: if measured.soft_wrapped {
                    BodyWrap::Square
                } else {
                    BodyWrap::NoWrap
                },
                content: PageNumberContent::Field(PageNumberText {
                    prefix: number.text().prefix().into(),
                    current: number.text().current().into(),
                    suffix: number.text().suffix().into(),
                }),
                frame: context
                    .check(Rect::from_px(measured.rect).and_then(Rect::require_positive_size))?,
                paragraph: ParagraphData {
                    level: ListLevel::One,
                    list: None,
                    votes_space_before: false,
                    properties: text_properties(measured.align, measured.line_pitch_px, &context)?,
                    runs: vec![RunData {
                        text: measured.text.plain_text(),
                        break_before: 0,
                        link: None,
                        style: convert_style(&measured.style, number.font(), &context)?,
                    }],
                },
            })
        })
        .transpose()?;
    let root = page.root_style();
    let root_run = convert_style(&root.measured().style, root.font(), &context)?;
    let root_properties = text_properties(
        root.measured().align,
        root.measured().line_pitch_px,
        &context,
    )?;
    let root_style = TextStyle {
        font_size: root_run.font_size,
        letter_spacing: root_run.letter_spacing,
        color: root_run.color,
        bold: root_run.bold,
        italic: root_run.italic,
        fonts: root_run.fonts,
        alignment: root_properties.alignment,
        line_spacing: root_properties.line_spacing,
        space_before: root_properties.space_before,
        indent: ParagraphIndent::default(),
        bullet: Bullet::None,
        bullet_color: None,
    };
    Ok(PageData {
        layout: context.check(Name::new(&context.layout))?,
        slots: page
            .slots()
            .map(|slot| convert_slot(page, slot, capture))
            .collect::<Result<_>>()?,
        id,
        number,
        notes: page.slide().notes().map(str::to_owned),
        background: &background.png,
        hash: background.png.pixel_hash(),
        fully_revealed: page.step() == page.slide().reveal_steps(),
        root_style,
        context,
    })
}

fn difference<T: Eq + Clone>(actual: &T, inherited: &T) -> Option<T> {
    (actual != inherited).then(|| actual.clone())
}

fn run_overrides(run: RunData, inherited: &TextStyle) -> RunOverrides {
    RunOverrides {
        text: run.text,
        break_before: run.break_before,
        link: run.link,
        style: run_style_overrides(run.style, inherited),
    }
}

fn run_style_overrides(style: RunStyle, inherited: &TextStyle) -> RunStyleOverrides {
    RunStyleOverrides {
        font_size: difference(&style.font_size, &inherited.font_size),
        color: difference(&style.color, &inherited.color),
        bold: difference(&style.bold, &inherited.bold),
        italic: difference(&style.italic, &inherited.italic),
        latin: difference(&style.fonts.latin, &inherited.fonts.latin),
        east_asian: difference(&style.fonts.east_asian, &inherited.fonts.east_asian),
        underline: style.underline,
        strike: style.strike,
        letter_spacing: difference(&style.letter_spacing, &inherited.letter_spacing),
        baseline_shift: match style.baseline_shift {
            BaselineShift::None => None,
            BaselineShift::Super => Some(Baseline::new(30000).expect("superscript baseline")),
            BaselineShift::Sub => Some(Baseline::new(-25000).expect("subscript baseline")),
        },
        highlight: style.highlight,
    }
}

fn paragraph_style_overrides(
    p: &ParagraphProperties,
    defaults: &TextStyle,
) -> ParagraphStyleOverrides {
    ParagraphStyleOverrides {
        alignment: difference(&p.alignment, &defaults.alignment),
        line_spacing: difference(&p.line_spacing, &defaults.line_spacing),
        space_before: difference(&p.space_before, &defaults.space_before),
        margin_left: (p.margin_left.get() != defaults.indent.margin_left())
            .then_some(p.margin_left),
        first_line: (p.first_line.get() != defaults.indent.first_line()).then_some(p.first_line),
        margin_right: (p.margin_right.get() != 0).then_some(p.margin_right),
        bullet: difference(&p.bullet, &defaults.bullet),
        bullet_color: (p.bullet != Bullet::None)
            .then(|| difference(&p.bullet_color, &defaults.bullet_color))
            .flatten(),
    }
}

fn paragraph_overrides(paragraph: ParagraphData, defaults: &TextStyle) -> ParagraphOverrides {
    let style = paragraph_style_overrides(&paragraph.properties, defaults);
    ParagraphOverrides {
        level: paragraph.level,
        list: paragraph.list,
        style,
        runs: paragraph
            .runs
            .into_iter()
            .map(|run| run_overrides(run, defaults))
            .collect(),
    }
}

// Root-only fonts are warned about only after choosing the emitted defaults.
fn root_font_diagnostics(
    capture: &PlannedCapture<'_>,
    root: &TextStyle,
    diagnostics: &mut Vec<CaptureDiagnostic>,
) {
    for page in capture.measurement().pages() {
        let font = page.root_style().font();
        for font in std::iter::once(&font.latin).chain(&font.east_asian) {
            if *font.family() != root.fonts.latin && *font.family() != root.fonts.east_asian {
                continue;
            }
            let family = font.family().as_str();
            let location = || MeasurementLocation::page(page.slide().key().as_str(), page.step());
            if font.is_custom() {
                diagnostics.push(CaptureDiagnostic {
                    location: location(),
                    kind: DiagnosticKind::CustomFont {
                        family: family.into(),
                    },
                });
            }
            if family.starts_with('.') {
                diagnostics.push(CaptureDiagnostic {
                    location: location(),
                    kind: DiagnosticKind::PrivateSystemFont {
                        family: family.into(),
                    },
                });
            }
        }
    }
}

/// Derive inheritance from exactly Task 11's completed capture. The returned
/// data contains no CSS-pixel numbers and opens no package build scope.
pub(crate) fn derive(capture: &PlannedCapture<'_>) -> Result<DerivedLayouts> {
    let pages = capture
        .measurement()
        .pages()
        .map(|page| convert_page(page, capture))
        .collect::<Result<Vec<_>>>()?;
    if pages.is_empty() {
        return Err(LayoutDerivationError::NoUsedLayout);
    }
    // A nonfinal page can exist only when the validated export expands steps.
    // PowerPoint recomputes fields from physical position, for the whole file.
    let has_step_copies = pages.iter().any(|page| !page.fully_revealed);
    let deck_context = Context {
        layout: String::new(),
        location: MeasurementLocation::Deck,
    };
    let slide_size = deck_context.check(SlideSize::from_px(
        capture.measurement().canvas().w,
        capture.measurement().canvas().h,
    ))?;
    // Every logical slide contributes exactly its fully revealed page. Earlier
    // pages are converted and emitted too, but never multiply mode weights.
    let voting: Vec<_> = pages.iter().filter(|page| page.fully_revealed).collect();
    let root = modal_root_style(&voting);
    let mut diagnostics = Vec::new();
    let mut layouts: Vec<LayoutInput> = Vec::new();
    let mut hashes = Vec::new();
    let mut backgrounds = Vec::new();
    for page in &voting {
        if layouts.iter().any(|layout| layout.name() == &page.layout) {
            continue;
        }
        let matching: Vec<_> = voting
            .iter()
            .copied()
            .filter(|p| p.layout == page.layout)
            .collect();
        let hash = mode(matching.iter().map(|p| (p.hash, 1))).expect("used layout has backgrounds");
        let background_page = *matching
            .iter()
            .find(|p| p.hash == hash)
            .expect("modal background exists");
        let background = background_page.background;
        let mut placeholders = Vec::new();
        for (index, slot) in page.slots.iter().enumerate() {
            let Some(frame) = modal_frame(
                matching.iter().filter_map(|p| p.slots[index].frame.vote()),
                slot.kind.into(),
            ) else {
                // A native-only slot needs no text placeholder, but its shapes
                // still fill it. The unfilled note applies only to absence.
                if !matching.iter().any(|p| {
                    p.slots[index].has_hidden_fragments
                        || p.slots[index]
                            .groups
                            .iter()
                            .any(|group| matches!(group, SlotGroup::Content { .. }))
                }) {
                    diagnostics.push(CaptureDiagnostic {
                        location: MeasurementLocation::Deck,
                        kind: DiagnosticKind::UnfilledSlot {
                            layout: page.layout.as_str().into(),
                            slot: slot.name.as_str().into(),
                        },
                    });
                }
                continue;
            };
            let content = match slot.kind {
                SlotPlaceholderKind::Picture => PlaceholderContent::Picture,
                SlotPlaceholderKind::Title | SlotPlaceholderKind::Body => {
                    let paragraphs: Vec<_> = matching
                        .iter()
                        .flat_map(|p| p.slots[index].voting_paragraphs())
                        .collect();
                    let max_level = pages
                        .iter()
                        .filter(|p| p.layout == page.layout)
                        .flat_map(|p| p.slots[index].paragraphs())
                        .map(|p| p.level)
                        .max_by_key(|level| level.number())
                        .unwrap_or(ListLevel::One);
                    let first = modal_style(
                        paragraphs
                            .iter()
                            .copied()
                            .filter(|p| p.level == ListLevel::One),
                        &root,
                    );
                    let deeper = ListLevel::ALL
                        .into_iter()
                        .skip(1)
                        .take(usize::from(max_level.number() - 1))
                        .map(|level| {
                            modal_style(
                                paragraphs.iter().copied().filter(|p| p.level == level),
                                &root,
                            )
                        })
                        .collect();
                    let styles = slot.context.check(TextStyles::new(first, deeper))?;
                    if slot.kind == SlotPlaceholderKind::Title {
                        PlaceholderContent::Title(styles)
                    } else {
                        PlaceholderContent::Body(styles)
                    }
                }
            };
            placeholders.push(PlaceholderInput {
                name: slot.name.clone(),
                frame,
                content,
            });
        }
        let numbers: Vec<_> = matching.iter().filter_map(|p| p.number.as_ref()).collect();
        let number = modal_frame(
            numbers.iter().map(|n| n.frame),
            PlaceholderKind::SlideNumber,
        )
        .map(|frame| PageNumberInput {
            frame,
            style: modal_style(numbers.iter().map(|n| &n.paragraph), &root),
            wrap: mode(numbers.iter().map(|n| (n.wrap, 1))).expect("voting page numbers"),
        });
        layouts.push(page.context.check(LayoutInput::new(
            page.layout.clone(),
            Some(page.context.check(PngBytes::new(background.bytes()))?),
            placeholders,
            number,
        ))?);
        hashes.push(hash);
        backgrounds.push(background_page);
    }
    let most_used_layout = mode(voting.iter().map(|page| (&page.layout, 1))).expect("used layouts");
    let index = layouts
        .iter()
        .position(|layout| layout.name() == most_used_layout)
        .expect("used layout registered");
    let background = backgrounds[index];
    let pixels = background.background.decoded_pixels().map_err(|source| {
        LayoutDerivationError::BackgroundPixels {
            layout: background.context.layout.clone(),
            location: background.context.location.clone(),
            source,
        }
    })?;
    let light1 = background_color(pixels.rgba(), &background.context)?;
    let title = modal_style(
        voting.iter().flat_map(|page| {
            page.slots
                .iter()
                .filter(|slot| {
                    slot.kind == SlotPlaceholderKind::Title
                        && layouts
                            .iter()
                            .find(|layout| layout.name() == &page.layout)
                            .is_some_and(|layout| {
                                layout.placeholders().iter().any(|p| p.name == slot.name)
                            })
                })
                .flat_map(SlotData::voting_paragraphs)
                .filter(|p| p.level == ListLevel::One)
        }),
        &root,
    );
    let runs: Vec<_> = voting
        .iter()
        .flat_map(|p| {
            p.slots
                .iter()
                .flat_map(SlotData::paragraphs)
                .chain(p.number.iter().map(|n| &n.paragraph))
        })
        .flat_map(|p| &p.runs)
        .filter(|run| run.style.color.alpha().get() != 0)
        .map(|run| (run, run.style.color.over(light1), run.text.chars().count()))
        .collect();
    let colors = ranked(runs.iter().map(|(_, color, weight)| (*color, *weight)));
    let dark1 = colors
        .first()
        .map_or_else(|| root.color.over(light1), |(color, _)| *color);
    let other_colors: Vec<_> = colors
        .iter()
        .map(|(color, _)| *color)
        .filter(|color| *color != dark1 && *color != light1)
        .collect();
    let hyperlink = mode(
        runs.iter()
            .filter(|(run, _, _)| run.link.is_some())
            .map(|(_, color, weight)| (*color, *weight)),
    )
    .unwrap_or(dark1);
    let theme = ThemeInput {
        fonts: ThemeFonts {
            major: title.fonts.clone(),
            minor: root.fonts.clone(),
        },
        colors: ThemeColors {
            dark1,
            light1,
            dark2: dark1,
            light2: light1,
            accents: std::array::from_fn(|i| other_colors.get(i).copied().unwrap_or(dark1)),
            hyperlink,
            followed_hyperlink: hyperlink,
        },
    };
    root_font_diagnostics(capture, &root, &mut diagnostics);
    let mut combined_diagnostics = capture.diagnostics().to_vec();
    combined_diagnostics.append(&mut diagnostics);
    super::capture::deduplicate_diagnostics(&mut combined_diagnostics);
    let mut remaining = layouts.into_iter();
    let design = deck_context.check(DesignInput::new(
        slide_size,
        theme,
        root,
        title,
        remaining.next().expect("at least one used layout"),
        remaining.collect(),
    ))?;
    let overrides = pages
        .into_iter()
        .map(|page| {
            let ((layout_id, layout), layout_hash) = design
                .identified_layouts()
                .zip(&hashes)
                .find(|((_, l), _)| l.name() == &page.layout)
                .expect("used layout registered");
            let slots = page
                .slots
                .into_iter()
                .map(|slot| {
                    let placeholder = layout.placeholders().iter().find(|p| p.name == slot.name);
                    let geometry = match slot.kind {
                        SlotPlaceholderKind::Picture => SlotGeometry::Content,
                        SlotPlaceholderKind::Title | SlotPlaceholderKind::Body => slot_geometry(
                            slot.frame,
                            placeholder,
                            &slot.context,
                            slot.groups.len(),
                        )?,
                    };
                    let groups = slot
                        .groups
                        .into_iter()
                        .map(|group| {
                            let context = &slot.context;
                            Ok(match group {
                                SlotGroup::Placeholder { fragments } => {
                                    let fragments = compare_text_fragments(
                                        fragments,
                                        placeholder,
                                        design.root_style(),
                                        true,
                                        context,
                                    )?;
                                    SlotGroup::Placeholder { fragments }
                                }
                                SlotGroup::TextBox { fragments, frame } => SlotGroup::TextBox {
                                    fragments: compare_text_fragments(
                                        fragments,
                                        placeholder,
                                        design.root_style(),
                                        false,
                                        context,
                                    )?,
                                    frame,
                                },
                                SlotGroup::EmptyText { fragments } => SlotGroup::EmptyText {
                                    fragments: compare_text_fragments(
                                        fragments,
                                        placeholder,
                                        design.root_style(),
                                        false,
                                        context,
                                    )?,
                                },
                                SlotGroup::Content { fragment } => SlotGroup::Content {
                                    fragment: Box::new((*fragment).try_map(|content| {
                                        content.map(
                                            |p| Ok(paragraph_overrides(p, design.root_style())),
                                            |pending, frame| {
                                                compare_picture(
                                                    pending,
                                                    frame,
                                                    placeholder,
                                                    context,
                                                )
                                            },
                                        )
                                    })?),
                                },
                            })
                        })
                        .collect::<Result<_>>()?;
                    Ok(SlotOverrides {
                        name: slot.name,
                        geometry,
                        groups,
                    })
                })
                .collect::<Result<_>>()?;
            let page_number = page
                .number
                .map(|number| {
                    let context = Context {
                        layout: page.context.layout.clone(),
                        location: MeasurementLocation::PageNumber {
                            key: page.id.key.clone(),
                            step: page.id.step,
                        },
                    };
                    let defaults = layout.page_number().ok_or_else(|| {
                        context.invariant(LayoutInvariant::MissingPageNumberDefaults)
                    })?;
                    Ok(PageNumberOverrides {
                        wrap: number.wrap,
                        content: match number.content {
                            PageNumberContent::Field(text) if has_step_copies => {
                                PageNumberContent::Literal(text)
                            }
                            content => content,
                        },
                        transform: (geometry_key(number.frame, PlaceholderKind::SlideNumber)
                            != geometry_key(defaults.frame, PlaceholderKind::SlideNumber))
                        .then_some(number.frame),
                        style: paragraph_style_overrides(
                            &number.paragraph.properties,
                            &defaults.style,
                        ),
                        run_style: run_style_overrides(
                            number
                                .paragraph
                                .runs
                                .into_iter()
                                .next()
                                .expect("number run")
                                .style,
                            &defaults.style,
                        ),
                    })
                })
                .transpose()?;
            Ok(PageOverrides {
                page: page.id,
                layout_id,
                background: if page.hash != *layout_hash {
                    Some(page.context.check(PngBytes::new(page.background.bytes()))?)
                } else {
                    None
                },
                slots,
                page_number,
                notes: page.notes,
            })
        })
        .collect::<Result<_>>()?;
    Ok(DerivedLayouts {
        design,
        pages: overrides,
        diagnostics: combined_diagnostics,
    })
}

#[cfg(test)]
pub(crate) fn decorated_fragment_fixture() -> FragmentOverrides<()> {
    let frame = Rect {
        x: 0,
        y: 0,
        width: 100,
        height: 100,
    };
    let fill = Some(RgbColor::new(17, 34, 51));
    FragmentOverrides {
        id: "body:0".into(),
        location: MeasurementLocation::Fragment {
            key: "too-many-shapes".into(),
            step: 2,
            slot: "body".into(),
            fragment: "body:0".into(),
            line: Some(7),
        },
        box_style: BoxInput {
            frame: Some(frame),
            fill,
            border: None,
            ownership: DecorationOwnership::Shape,
            geometry: ShapeGeometry::Rect,
        },
        decorations: vec![DecorationInput {
            frame,
            fill,
            border: None,
            geometry: ShapeGeometry::Rect,
        }],
        content: (),
        code: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn geometry_without_a_measured_rect_keeps_radius_validation() {
        let context = Context {
            layout: "radius".into(),
            location: MeasurementLocation::page("frameless", 0),
        };
        assert_eq!(
            shape_geometry(12.0, None, None, None, &context).unwrap(),
            ShapeGeometry::RoundRect(CornerAdjustment::ZERO)
        );
        assert!(shape_geometry(999999.0, None, None, None, &context).is_err());
    }

    #[test]
    fn missing_placeholder_level_is_a_located_error() {
        let context = Context {
            layout: "missing-level".into(),
            location: MeasurementLocation::slot("one", 0, "body"),
        };
        let style = TextStyle {
            font_size: FontSize::new(1800).unwrap(),
            letter_spacing: LetterSpacing::new(0).unwrap(),
            color: RgbColor::new(0x12, 0x34, 0x56),
            bold: false,
            italic: false,
            fonts: FontPair {
                latin: Typeface::new("Arial").unwrap(),
                east_asian: Typeface::new("Arial").unwrap(),
            },
            alignment: TextAlignment::Left,
            line_spacing: LineSpacing::new(2400).unwrap(),
            space_before: TextSpacing::new(0).unwrap(),
            indent: ParagraphIndent::default(),
            bullet: Bullet::None,
            bullet_color: None,
        };
        let placeholder = PlaceholderInput {
            name: Name::new("body").unwrap(),
            frame: Rect {
                x: 0,
                y: 0,
                width: 100,
                height: 100,
            },
            content: PlaceholderContent::Body(TextStyles::new(style, vec![]).unwrap()),
        };
        let error =
            placeholder_level_style(Some(&placeholder), ListLevel::Two, &context).unwrap_err();
        assert_eq!(
            error,
            context.invariant(LayoutInvariant::MissingPlaceholderTextLevel)
        );
        let error = placeholder_level_style(None, ListLevel::One, &context).unwrap_err();
        assert!(
            error.to_string().contains("missing placeholder text level"),
            "{error}"
        );
        assert!(error.to_string().contains("slot 'body'"), "{error}");
    }

    #[test]
    fn fragment_gap_tolerance_does_not_accept_nonfinite_values() {
        let context = Context {
            layout: "measurement".into(),
            location: MeasurementLocation::slot("one", 0, "body"),
        };
        for gap in [f64::NEG_INFINITY, f64::INFINITY, f64::NAN] {
            assert!(matches!(
                fragment_gap(gap, &context),
                Err(LayoutDerivationError::Conversion { .. })
            ));
        }
    }

    #[test]
    fn nonempty_slot_frame_without_a_placeholder_is_a_located_invariant() {
        let context = Context {
            layout: "measurement".into(),
            location: MeasurementLocation::Slot {
                key: "one".into(),
                step: 0,
                slot: "body".into(),
            },
        };
        let frame = Rect {
            x: 0,
            y: 0,
            width: 1,
            height: 1,
        };
        for group_count in [1, 2] {
            let error =
                slot_geometry(SlotFrame::Measured(frame), None, &context, group_count).unwrap_err();
            assert_eq!(
                error,
                context.invariant(LayoutInvariant::MissingSlotPlaceholder)
            );
            assert!(
                error
                    .to_string()
                    .contains("slot frame has no layout placeholder"),
                "{error}"
            );
        }
    }

    #[test]
    fn picture_without_a_placeholder_is_a_located_invariant() {
        let context = Context {
            layout: "measurement".into(),
            location: MeasurementLocation::slot("one", 0, "image"),
        };
        let frame = Rect {
            x: 0,
            y: 0,
            width: 1,
            height: 1,
        };
        let pending = UncomparedPicture {
            alt: "image".into(),
            target: PictureTarget::Placeholder,
        };
        assert_eq!(
            compare_picture(pending, frame, None, &context).unwrap_err(),
            context.invariant(LayoutInvariant::MissingSlotPlaceholder)
        );
    }

    #[test]
    fn export_background_colour_uses_frequency_scan_order_and_preserves_alpha() {
        let context = Context {
            layout: "pixels".into(),
            location: MeasurementLocation::Deck,
        };
        for (pixels, expected) in [
            (
                vec![[9, 8, 7, 255], [1, 2, 3, 255], [1, 2, 3, 255]],
                OpaqueColor::new(1, 2, 3),
            ),
            (
                vec![[9, 8, 7, 255], [1, 2, 3, 255], [4, 5, 6, 255]],
                OpaqueColor::new(9, 8, 7),
            ),
        ] {
            let pixels = pixels
                .into_iter()
                .map(|pixel| pixel.map(|sample: u8| u16::from(sample) * 257));
            assert_eq!(background_color(pixels, &context).unwrap(), expected);
        }
        let error = background_color([[0, 0, 0, u16::MAX - 1]].into_iter(), &context).unwrap_err();
        assert!(matches!(
            error,
            LayoutDerivationError::Invariant {
                kind: LayoutInvariant::NonOpaqueBackground,
                ..
            }
        ));
    }
}
