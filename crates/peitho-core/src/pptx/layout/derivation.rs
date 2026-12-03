//! Checked design derivation. No package parts or relationship handles live here.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fmt,
};

use crate::{
    domain::ResolvedImagePath,
    pptx::{
        capture::{
            CaptureDiagnostic, DiagnosticKind, InvalidPng, PixelHash, PlannedCapture, PngImage,
            PptxPageIdentity, PptxRasterIdentity,
        },
        design::*,
        links::LinkTarget,
        measure::{
            self, BaselineShift, DecorationOwnership, FontResolution, FontResolvedContent,
            FontResolvedPage, FontResolvedParagraph, FontResolvedSlot, FontResolvedText,
            MeasuredBorder, MeasuredRunStyle, MeasurementLocation, TextAlign,
        },
        package::MediaKind,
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
    UnsupportedContent(super::super::slide::UnsupportedContentError),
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
    MissingBackgroundCapture,
    NonOpaqueBackground,
    MissingPageNumberDefaults,
    MissingRasterCapture,
    MissingFragmentFrame,
    MissingSlotPlaceholder,
    MissingListStart,
    ListSchemeChanged,
    ListOrdinalOverflow,
}

impl fmt::Display for LayoutInvariant {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::MissingBackgroundCapture => "missing planned background capture",
            Self::NonOpaqueBackground => "dominant background pixel must be opaque",
            Self::MissingPageNumberDefaults => "page number has no layout defaults",
            Self::MissingRasterCapture => "missing planned raster capture",
            Self::MissingFragmentFrame => "visible fragment has no frame",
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
            Self::UnsupportedContent(error) => error.fmt(f),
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
            Self::UnsupportedContent(error) => Some(error),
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
/// use peitho_core::pptx::layout::DerivedLayouts;
/// fn discard_pages(mut derived: DerivedLayouts) { derived.pages.clear(); }
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DerivedLayouts {
    design: DesignInput,
    pages: Vec<PageOverrides>,
}

/// Page overrides cannot be changed independently of their derived layout.
///
/// ```compile_fail
/// use peitho_core::pptx::layout::PageOverrides;
/// fn discard_slots(mut page: PageOverrides) { page.slots.clear(); }
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageOverrides {
    page: PptxPageIdentity,
    layout_index: usize,
    /// A PNG only when its decoded pixels differ from the layout background.
    background: Option<PngBytes>,
    slots: Vec<SlotOverrides>,
    /// Absence explicitly suppresses the number on this page.
    page_number: Option<PageNumberOverrides>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageNumberOverrides {
    transform: Option<Rect>,
    style: ParagraphStyleOverrides,
    run: RunOverrides,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlotOverrides {
    name: Name,
    geometry: SlotGeometry,
    fragments: Vec<FragmentOverrides>,
}

/// Slot placement relative to its layout placeholder. Height alone never
/// causes an override; absent page frames and absent placeholders are distinct.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlotGeometry {
    Inherited,
    Override(Rect),
    /// This IR-empty slot has no DOM frame on this page.
    NoFrame,
    /// No logical slide fills this slot, so its layout has no placeholder.
    NoPlaceholder,
}

impl SlotOverrides {
    pub fn paragraphs(&self) -> impl Iterator<Item = &ParagraphOverrides> {
        self.fragments.iter().flat_map(|f| f.content.paragraphs())
    }
}

/// Fragment geometry is retained even when its slot frame is inherited. Mixed
/// slots, independent code boxes and raster ink clips need it at emission time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FragmentOverrides<P = ParagraphOverrides> {
    id: String,
    location: MeasurementLocation,
    box_style: BoxInput,
    decorations: Vec<DecorationInput>,
    content: ContentOverrides<P>,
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
    radius: EmuExtent,
    ownership: DecorationOwnership,
    corner_adjustment: CornerAdjustment,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecorationInput {
    frame: Rect,
    fill: Option<RgbColor>,
    border: Option<BorderInput>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ContentOverrides<P = ParagraphOverrides> {
    Text {
        paragraphs: Vec<P>,
    },
    /// Text-less IR without a visible box has no paragraphs or positions.
    BoxlessText,
    Table {
        frame: Rect,
        table: TableOverrides<P>,
    },
    Picture {
        frame: Rect,
        src: ResolvedImagePath,
        kind: MediaKind,
    },
    Raster {
        frame: Rect,
        id: PptxRasterIdentity,
        png: PngBytes,
        placement: Rect,
    },
}

impl<P> ContentOverrides<P> {
    fn paragraphs(&self) -> impl Iterator<Item = &P> {
        let (text, rows): (&[P], &[RowOverrides<P>]) = match self {
            Self::Text { paragraphs } => (paragraphs, &[]),
            Self::Table { table, .. } => (&[], &table.rows),
            Self::BoxlessText | Self::Picture { .. } | Self::Raster { .. } => (&[], &[]),
        };
        text.iter().chain(
            rows.iter()
                .flat_map(|row| row.cells.iter().flat_map(|cell| &cell.paragraphs)),
        )
    }

    fn map<Q>(self, mut convert: impl FnMut(P) -> Q) -> ContentOverrides<Q> {
        match self {
            Self::Text { paragraphs } => ContentOverrides::Text {
                paragraphs: paragraphs.into_iter().map(convert).collect(),
            },
            Self::BoxlessText => ContentOverrides::BoxlessText,
            Self::Table { frame, table } => ContentOverrides::Table {
                frame,
                table: TableOverrides {
                    columns: table.columns,
                    rows: table
                        .rows
                        .into_iter()
                        .map(|row| RowOverrides {
                            height: row.height,
                            cells: row
                                .cells
                                .into_iter()
                                .map(|cell| CellOverrides {
                                    frame: cell.frame,
                                    padding: cell.padding,
                                    fill: cell.fill,
                                    borders: cell.borders,
                                    paragraphs: cell
                                        .paragraphs
                                        .into_iter()
                                        .map(&mut convert)
                                        .collect(),
                                })
                                .collect(),
                        })
                        .collect(),
                },
            },
            Self::Picture { frame, src, kind } => ContentOverrides::Picture { frame, src, kind },
            Self::Raster {
                frame,
                id,
                png,
                placement,
            } => ContentOverrides::Raster {
                frame,
                id,
                png,
                placement,
            },
        }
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
    pub fn design(&self) -> &DesignInput {
        &self.design
    }
    pub fn pages(&self) -> &[PageOverrides] {
        &self.pages
    }
}

impl PageOverrides {
    pub(in crate::pptx) fn layout_index(&self) -> usize {
        self.layout_index
    }
    pub fn page(&self) -> &PptxPageIdentity {
        &self.page
    }
    pub fn background(&self) -> Option<&PngBytes> {
        self.background.as_ref()
    }
    pub fn slots(&self) -> &[SlotOverrides] {
        &self.slots
    }
    pub fn page_number(&self) -> Option<&PageNumberOverrides> {
        self.page_number.as_ref()
    }
}

impl PageNumberOverrides {
    pub fn transform(&self) -> Option<Rect> {
        self.transform
    }
    pub fn style(&self) -> &ParagraphStyleOverrides {
        &self.style
    }
    pub fn run(&self) -> &RunOverrides {
        &self.run
    }
}

impl SlotOverrides {
    pub fn name(&self) -> &Name {
        &self.name
    }
    pub fn geometry(&self) -> SlotGeometry {
        self.geometry
    }
    pub fn fragments(&self) -> &[FragmentOverrides] {
        &self.fragments
    }
}

impl<P> FragmentOverrides<P> {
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
    pub fn content(&self) -> &ContentOverrides<P> {
        &self.content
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
    pub fn corner_adjustment(&self) -> CornerAdjustment {
        self.corner_adjustment
    }
    pub fn fill(&self) -> Option<RgbColor> {
        self.fill
    }
    pub fn border(&self) -> Option<&BorderInput> {
        self.border.as_ref()
    }
    pub fn radius(&self) -> EmuExtent {
        self.radius
    }
    pub fn ownership(&self) -> DecorationOwnership {
        self.ownership
    }
}

impl DecorationInput {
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

#[derive(Clone)]
struct ParagraphData {
    level: ListLevel,
    list: Option<ListDecision>,
    properties: ParagraphProperties,
    runs: Vec<RunData>,
    votes_space_before: bool,
}
#[derive(Clone)]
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
#[derive(Clone)]
struct RunData {
    text: String,
    break_before: usize,
    link: Option<LinkTarget>,
    style: RunStyle,
}
#[derive(Clone)]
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
    kind: PlaceholderKind,
    fragments: Vec<FragmentOverrides<ParagraphData>>,
    context: Context,
}
impl SlotData {
    fn paragraphs(&self) -> impl Iterator<Item = &ParagraphData> {
        self.fragments.iter().flat_map(|f| f.content.paragraphs())
    }
}
struct NumberData {
    frame: Rect,
    paragraph: ParagraphData,
}
struct PageData<'a> {
    id: PptxPageIdentity,
    layout: Name,
    slots: Vec<SlotData>,
    number: Option<NumberData>,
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

fn geometry_key(frame: Rect) -> (i32, i32, u32) {
    (frame.x, frame.y, frame.width)
}

fn slot_geometry(
    frame: SlotFrame,
    placeholder: Option<&PlaceholderInput>,
    context: &Context,
) -> Result<SlotGeometry> {
    Ok(match (frame, placeholder) {
        (SlotFrame::Absent | SlotFrame::NoFirstLine, None) => SlotGeometry::NoPlaceholder,
        (SlotFrame::Measured(_), None) => {
            return Err(context.invariant(LayoutInvariant::MissingSlotPlaceholder))
        }
        (SlotFrame::Absent, Some(_)) => SlotGeometry::NoFrame,
        (SlotFrame::NoFirstLine, Some(_)) => SlotGeometry::Inherited,
        (SlotFrame::Measured(frame), Some(placeholder)) => {
            if geometry_key(frame) == geometry_key(placeholder.frame) {
                SlotGeometry::Inherited
            } else {
                SlotGeometry::Override(frame)
            }
        }
    })
}

fn modal_frame(frames: impl Iterator<Item = Rect>) -> Option<Rect> {
    let frames: Vec<_> = frames.collect();
    let key = mode(frames.iter().map(|frame| (geometry_key(*frame), 1)))?;
    let height = frames
        .iter()
        .filter(|frame| geometry_key(**frame) == key)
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
        latin: font.latin.family.clone(),
        east_asian: font
            .east_asian
            .as_ref()
            .unwrap_or(&font.latin)
            .family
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

#[derive(Clone, Copy)]
enum ParagraphOrigin<'a> {
    Fragment(&'a [ParagraphPosition]),
    Cell,
}

#[derive(Clone, Copy)]
struct ParagraphPosition {
    margin_left: ParagraphMargin,
    margin_right: ParagraphMargin,
    space_before: TextSpacing,
    votes_space_before: bool,
}

fn convert_paragraphs<'a>(
    paragraphs: impl Iterator<Item = FontResolvedParagraph<'a>>,
    context: &Context,
    origin: ParagraphOrigin<'_>,
    native_runs: &mut NativeRuns,
) -> Result<Vec<ParagraphData>> {
    let mut counters: BTreeMap<usize, (NumberingScheme, u64)> = BTreeMap::new();
    paragraphs
        .enumerate()
        .map(|(index, paragraph)| {
            let mut properties =
                text_properties(paragraph.align(), paragraph.line_pitch_px(), context)?;
            let position = match origin {
                ParagraphOrigin::Fragment(positions) => positions[index],
                ParagraphOrigin::Cell => ParagraphPosition {
                    margin_left: context
                        .check(ParagraphMargin::from_px(paragraph.margin_left_px()))?,
                    margin_right: context
                        .check(ParagraphMargin::from_px(paragraph.margin_right_px()))?,
                    space_before: context
                        .check(TextSpacing::from_px(paragraph.space_before_px()))?,
                    votes_space_before: true,
                },
            };
            properties.space_before = position.space_before;
            properties.margin_left = position.margin_left;
            properties.margin_right = position.margin_right;
            properties.first_line =
                context.check(FirstLineIndent::from_px(-native_hanging(paragraph.list())))?;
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
                                let (previous_scheme, ordinal) =
                                    counters.get(&id).copied().ok_or_else(|| {
                                        context.invariant(LayoutInvariant::MissingListStart)
                                    })?;
                                if previous_scheme != scheme {
                                    return Err(
                                        context.invariant(LayoutInvariant::ListSchemeChanged)
                                    );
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
        })
        .collect()
}

fn slot_context(page: FontResolvedPage<'_>, slot: FontResolvedSlot<'_>) -> Context {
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

fn convert_slot(
    page: FontResolvedPage<'_>,
    slot: FontResolvedSlot<'_>,
    capture: &PlannedCapture<'_>,
) -> Result<SlotData> {
    let context = slot_context(page, slot);
    let SlotPositioning {
        frame,
        paragraphs: positions,
    } = position_slot(page, slot, &context)?;
    let kind = crate::pptx::slot_placeholder_kind(slot.name(), slot.source().contract().accepts);
    let mut native_runs = NativeRuns::default();
    let fragments = slot
        .fragments()
        .map(|fragment| {
            let context = Context {
                layout: context.layout.clone(),
                location: measure::fragment_location(
                    page.slide(),
                    page.step(),
                    slot.name().as_str(),
                    fragment.id(),
                ),
            };
            let frame = context.check(
                fragment
                    .rect()
                    .map(|rect| Rect::from_px(rect).and_then(Rect::require_positive_size))
                    .transpose(),
            )?;
            let required_frame =
                || frame.ok_or_else(|| context.invariant(LayoutInvariant::MissingFragmentFrame));
            let box_style = fragment.box_style();
            let radius = context.check(EmuExtent::from_px(box_style.radius_px))?;
            let border = convert_border(box_style.border.as_ref(), &context)?;
            let paint_frame = context.check(
                fragment
                    .rect()
                    .map(|rect| {
                        Rect::from_px(if box_style.ownership == DecorationOwnership::Shape {
                            inset_stroke(rect, box_style.border.as_ref())
                        } else {
                            rect
                        })
                        .and_then(Rect::require_positive_size)
                    })
                    .transpose(),
            )?;
            // CSS inner corner radii cannot be negative after subtracting the border inset.
            let centreline_radius = context.check(EmuExtent::from_px(
                (box_style.radius_px
                    - if box_style.ownership == DecorationOwnership::Shape {
                        box_style.border.as_ref().map_or(0.0, |b| b.width_px / 2.0)
                    } else {
                        0.0
                    })
                .max(0.0),
            ))?;
            let box_style = BoxInput {
                frame: paint_frame,
                fill: context.check(box_style.fill.map(RgbColor::from_measurement).transpose())?,
                border,
                radius,
                ownership: box_style.ownership,
                corner_adjustment: paint_frame.map_or_else(
                    || CornerAdjustment::new(0).expect("boxless content has no corner"),
                    |frame| CornerAdjustment::for_frame(centreline_radius, frame),
                ),
            };
            let decorations = fragment
                .decorations()
                .iter()
                .map(|decoration| {
                    let border = convert_border(decoration.border.as_ref(), &context)?;
                    Ok(DecorationInput {
                        frame: context.check(
                            Rect::from_px(inset_stroke(
                                decoration.rect,
                                decoration.border.as_ref(),
                            ))
                            .and_then(Rect::require_positive_size),
                        )?,
                        fill: context
                            .check(decoration.fill.map(RgbColor::from_measurement).transpose())?,
                        border,
                    })
                })
                .collect::<Result<_>>()?;
            let content = match fragment.content() {
                FontResolvedContent::Text(text) => {
                    let paragraphs = convert_paragraphs(
                        text.paragraphs(),
                        &context,
                        ParagraphOrigin::Fragment(&positions[fragment.id()]),
                        &mut native_runs,
                    )?;
                    ContentOverrides::Text { paragraphs }
                }
                FontResolvedContent::FramelessText => ContentOverrides::BoxlessText,
                FontResolvedContent::Table(table) => {
                    let columns = table
                        .columns()
                        .iter()
                        .map(|&px| context.check(EmuExtent::from_px(px)))
                        .collect::<Result<_>>()?;
                    let rows = table
                        .rows()
                        .map(|row| {
                            let height = context.check(EmuExtent::from_px(row.height_px()))?;
                            let cells = row
                                .cells()
                                .map(|cell| {
                                    let frame = context.check(
                                        Rect::from_px(cell.rect())
                                            .and_then(Rect::require_positive_size),
                                    )?;
                                    let padding = cell.padding();
                                    let padding = [padding.l, padding.t, padding.r, padding.b]
                                        .map(|px| context.check(CellMargin::from_px(px)));
                                    let [l, t, r, b] = padding;
                                    let [bl, bt, br, bb] = cell
                                        .borders()
                                        .each_ref()
                                        .map(|border| convert_border(border.as_ref(), &context));
                                    Ok(CellOverrides {
                                        frame,
                                        padding: [l?, t?, r?, b?],
                                        fill: context.check(
                                            cell.fill().map(RgbColor::from_measurement).transpose(),
                                        )?,
                                        borders: [bl?, bt?, br?, bb?],
                                        paragraphs: convert_paragraphs(
                                            cell.paragraphs(),
                                            &context,
                                            ParagraphOrigin::Cell,
                                            &mut NativeRuns::default(),
                                        )?,
                                    })
                                })
                                .collect::<Result<_>>()?;
                            Ok(RowOverrides { height, cells })
                        })
                        .collect::<Result<_>>()?;
                    ContentOverrides::Table {
                        frame: required_frame()?,
                        table: TableOverrides { columns, rows },
                    }
                }
                FontResolvedContent::Picture { src, kind } => ContentOverrides::Picture {
                    frame: required_frame()?,
                    src: src.clone(),
                    kind,
                },
                FontResolvedContent::Raster => {
                    let id = PptxRasterIdentity {
                        key: page.slide().key().as_str().into(),
                        step: page.step(),
                        fragment: fragment.id().into(),
                    };
                    let image =
                        capture.images.rasters().get(&id).ok_or_else(|| {
                            context.invariant(LayoutInvariant::MissingRasterCapture)
                        })?;
                    ContentOverrides::Raster {
                        frame: required_frame()?,
                        id,
                        png: context.check(PngBytes::new(image.png().bytes()))?,
                        placement: context.check(
                            Rect::from_px(image.placement()).and_then(Rect::require_positive_size),
                        )?,
                    }
                }
            };
            Ok(FragmentOverrides {
                id: fragment.id().into(),
                location: context.location,
                box_style,
                decorations,
                content,
                code: matches!(fragment.source().kind(), crate::domain::FragmentKind::Code),
            })
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(SlotData {
        name: context.check(Name::new(slot.name().as_str()))?,
        frame,
        kind,
        fragments,
        context,
    })
}

/// The text-flow walker accepts only framed text. Frameless content contributes
/// no paragraph or extent, and mixed content is refused before this type is built.
struct TextFlowFragment<'a> {
    id: &'a str,
    text: FontResolvedText<'a>,
    context: Context,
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
struct SlotPositioning {
    frame: SlotFrame,
    paragraphs: BTreeMap<String, Vec<ParagraphPosition>>,
}

fn position_slot(
    page: FontResolvedPage<'_>,
    slot: FontResolvedSlot<'_>,
    context: &Context,
) -> Result<SlotPositioning> {
    // Validate the slot independently so conversion failures retain the slot
    // location, even when the text's first line later establishes shape y.
    let checked_frame = context.check(
        slot.frame()
            .map(|r| Rect::from_px(r).and_then(Rect::require_positive_size))
            .transpose(),
    )?;
    let mut text = Vec::new();
    let mut has_text = false;
    let mut unsupported = None;
    for fragment in slot.fragments() {
        let location = measure::fragment_location(
            page.slide(),
            page.step(),
            slot.name().as_str(),
            fragment.id(),
        );
        let kind = match fragment.content() {
            FontResolvedContent::Text(content) => {
                has_text = true;
                text.push(TextFlowFragment {
                    id: fragment.id(),
                    text: content,
                    context: Context {
                        layout: context.layout.clone(),
                        location,
                    },
                });
                continue;
            }
            FontResolvedContent::FramelessText => {
                has_text = true;
                continue;
            }
            FontResolvedContent::Table(_) => super::super::slide::UnsupportedContent::Table,
            FontResolvedContent::Picture { .. } => super::super::slide::UnsupportedContent::Picture,
            FontResolvedContent::Raster => super::super::slide::UnsupportedContent::Raster,
        };
        unsupported.get_or_insert(super::super::slide::UnsupportedContentError {
            location,
            content: kind,
        });
    }
    if has_text {
        if let Some(error) = unsupported {
            return Err(LayoutDerivationError::UnsupportedContent(error));
        }
    }
    let Some(frame) = slot.frame() else {
        return Ok(SlotPositioning {
            frame: SlotFrame::Absent,
            paragraphs: BTreeMap::new(),
        });
    };
    // Pure non-text slots retain Task 12's design data and are refused by the
    // text emitter; they never enter the text-flow walker.
    if !has_text {
        return Ok(SlotPositioning {
            frame: checked_frame.map_or(SlotFrame::Absent, SlotFrame::Measured),
            paragraphs: BTreeMap::new(),
        });
    }
    position_text(frame, text)
}

fn fragment_gap(gap: f64, context: &Context) -> Result<TextSpacing> {
    if gap.is_finite() && gap < -crate::pptx::TEXT_END_TOLERANCE_PX {
        return Err(LayoutDerivationError::UnsupportedContent(
            super::super::slide::UnsupportedContentError {
                location: context.location.clone(),
                content: super::super::slide::UnsupportedContent::NonVerticalTextFlow,
            },
        ));
    }
    context.check(TextSpacing::from_px(if gap.is_finite() && gap < 0.0 {
        0.0
    } else {
        gap
    }))
}

fn native_hanging(marker: Option<&measure::ListMarker>) -> f64 {
    marker
        .filter(|m| !m.continuation && !matches!(m.marker, measure::ListMarkerKind::None {}))
        .map_or(0.0, |m| m.hanging_px)
}

fn position_text(
    slot: measure::Rect,
    fragments: Vec<TextFlowFragment<'_>>,
) -> Result<SlotPositioning> {
    let mut left = 0.0_f64;
    let mut right = slot.w;
    let columns: Vec<Vec<_>> = fragments
        .iter()
        .map(|fragment| {
            fragment
                .text
                .paragraphs()
                .map(|p| {
                    let (mut l, mut r) = (p.margin_left_px(), slot.w - p.margin_right_px());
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
    let mut first_top = None;
    let mut previous_end = None;
    let mut positions = BTreeMap::new();
    for (fragment, columns) in fragments.iter().zip(columns) {
        let mut paragraphs = Vec::new();
        let rect = fragment.text.rect();
        for (index, (p, (l, r))) in fragment.text.paragraphs().zip(columns).enumerate() {
            let space_before = if index == 0 {
                let top = rect.y + p.space_before_px();
                if let Some(end) = previous_end {
                    fragment_gap(top - end, &fragment.context)?
                } else {
                    first_top = Some((top, &fragment.context));
                    TextSpacing::new(0).expect("first paragraph's spacing lives in shape y")
                }
            } else {
                fragment
                    .context
                    .check(TextSpacing::from_px(p.space_before_px()))?
            };
            paragraphs.push(ParagraphPosition {
                margin_left: fragment.context.check(ParagraphMargin::from_px(l - left))?,
                margin_right: fragment
                    .context
                    .check(ParagraphMargin::from_px(right - r))?,
                space_before,
                votes_space_before: previous_end.is_some() || index != 0,
            });
        }
        if !paragraphs.is_empty() {
            previous_end = Some(rect.y + fragment.text.text_end_px());
        }
        positions.insert(fragment.id.to_owned(), paragraphs);
    }
    let Some((top, context)) = first_top else {
        return Ok(SlotPositioning {
            frame: SlotFrame::NoFirstLine,
            paragraphs: positions,
        });
    };
    if top >= slot.y + slot.h {
        return Err(LayoutDerivationError::FirstLineAtOrBelowSlotBottom {
            layout: context.layout.clone(),
            location: context.location.clone(),
        });
    }
    let frame = context.check(
        Rect::from_px(measure::Rect {
            x: slot.x + left,
            y: top,
            w: right - left,
            h: (slot.y + slot.h) - top,
        })
        .and_then(Rect::require_positive_size),
    )?;
    Ok(SlotPositioning {
        frame: SlotFrame::Measured(frame),
        paragraphs: positions,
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
    page: FontResolvedPage<'_>,
    capture: &'a PlannedCapture<'_>,
) -> Result<PageData<'a>> {
    let context = Context {
        layout: page.slide().layout().name().into(),
        location: MeasurementLocation::page(page.slide().key().as_str(), page.step()),
    };
    let id = PptxPageIdentity {
        key: page.slide().key().as_str().into(),
        step: page.step(),
    };
    let background = capture
        .images
        .backgrounds()
        .get(&id)
        .ok_or_else(|| context.invariant(LayoutInvariant::MissingBackgroundCapture))?;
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
                frame: context
                    .check(Rect::from_px(measured.rect).and_then(Rect::require_positive_size))?,
                paragraph: ParagraphData {
                    level: ListLevel::One,
                    list: None,
                    votes_space_before: false,
                    properties: text_properties(measured.align, measured.line_pitch_px, &context)?,
                    runs: vec![RunData {
                        text: measured.text.clone(),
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
    let style = run.style;
    RunOverrides {
        text: run.text,
        break_before: run.break_before,
        link: run.link,
        style: RunStyleOverrides {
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
        },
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

fn paragraph_overrides(paragraph: ParagraphData, inherited: &TextStyles) -> ParagraphOverrides {
    let defaults = inherited
        .levels()
        .find(|(level, _)| *level == paragraph.level)
        .map(|(_, style)| style)
        .expect("all used levels have defaults");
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
    let mut custom_warned = BTreeSet::new();
    let mut private_warned = BTreeSet::new();
    for diagnostic in &capture.diagnostics {
        match &diagnostic.kind {
            DiagnosticKind::CustomFont { family } => {
                custom_warned.insert(family.clone());
            }
            DiagnosticKind::PrivateSystemFont { family } => {
                private_warned.insert(family.clone());
            }
            _ => (),
        }
    }
    for page in capture.measurement.pages() {
        let font = page.root_style().font();
        for font in std::iter::once(&font.latin).chain(&font.east_asian) {
            if font.family != root.fonts.latin && font.family != root.fonts.east_asian {
                continue;
            }
            let family = font.family.as_str();
            let location = || MeasurementLocation::page(page.slide().key().as_str(), page.step());
            if font.custom && custom_warned.insert(family.to_owned()) {
                diagnostics.push(CaptureDiagnostic {
                    location: location(),
                    kind: DiagnosticKind::CustomFont {
                        family: family.into(),
                    },
                });
            }
            if family.starts_with('.') && private_warned.insert(family.to_owned()) {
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
pub fn derive(capture: &PlannedCapture<'_>) -> Result<(DerivedLayouts, Vec<CaptureDiagnostic>)> {
    let pages = capture
        .measurement
        .pages()
        .map(|page| convert_page(page, capture))
        .collect::<Result<Vec<_>>>()?;
    if pages.is_empty() {
        return Err(LayoutDerivationError::NoUsedLayout);
    }
    let deck_context = Context {
        layout: String::new(),
        location: MeasurementLocation::Deck,
    };
    let slide_size = deck_context.check(SlideSize::from_px(
        capture.measurement.canvas().w,
        capture.measurement.canvas().h,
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
            let Some(frame) =
                modal_frame(matching.iter().filter_map(|p| p.slots[index].frame.vote()))
            else {
                diagnostics.push(CaptureDiagnostic {
                    location: MeasurementLocation::Deck,
                    kind: DiagnosticKind::UnfilledSlot {
                        layout: page.layout.as_str().into(),
                        slot: slot.name.as_str().into(),
                    },
                });
                continue;
            };
            let content = match slot.kind {
                PlaceholderKind::Picture => PlaceholderContent::Picture,
                PlaceholderKind::Title | PlaceholderKind::Body => {
                    let paragraphs: Vec<_> = matching
                        .iter()
                        .flat_map(|p| p.slots[index].paragraphs())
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
                    if slot.kind == PlaceholderKind::Title {
                        PlaceholderContent::Title(styles)
                    } else {
                        PlaceholderContent::Body(styles)
                    }
                }
                PlaceholderKind::SlideNumber => {
                    unreachable!("page numbers are separate from HTML slots")
                }
            };
            placeholders.push(PlaceholderInput {
                name: slot.name.clone(),
                frame,
                content,
            });
        }
        let numbers: Vec<_> = matching.iter().filter_map(|p| p.number.as_ref()).collect();
        let number = modal_frame(numbers.iter().map(|n| n.frame)).map(|frame| PageNumberInput {
            frame,
            style: modal_style(numbers.iter().map(|n| &n.paragraph), &root),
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
                    slot.kind == PlaceholderKind::Title
                        && layouts
                            .iter()
                            .find(|layout| layout.name() == &page.layout)
                            .is_some_and(|layout| {
                                layout.placeholders().iter().any(|p| p.name == slot.name)
                            })
                })
                .flat_map(SlotData::paragraphs)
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
            let (index, layout) = design
                .layouts()
                .enumerate()
                .find(|(_, l)| l.name() == &page.layout)
                .expect("used layout registered");
            let slots = page
                .slots
                .into_iter()
                .map(|slot| {
                    let placeholder = layout.placeholders().iter().find(|p| p.name == slot.name);
                    let geometry = slot_geometry(slot.frame, placeholder, &slot.context)?;
                    let fragments = slot
                        .fragments
                        .into_iter()
                        .map(|fragment| FragmentOverrides {
                            id: fragment.id,
                            location: fragment.location,
                            box_style: fragment.box_style,
                            decorations: fragment.decorations,
                            code: fragment.code,
                            content: fragment.content.map(|p| {
                                paragraph_overrides(
                                    p,
                                    placeholder
                                        .and_then(|p| p.content.text_styles())
                                        .expect("text fragment has a layout text placeholder"),
                                )
                            }),
                        })
                        .collect();
                    Ok(SlotOverrides {
                        name: slot.name,
                        geometry,
                        fragments,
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
                        transform: (geometry_key(number.frame) != geometry_key(defaults.frame))
                            .then_some(number.frame),
                        style: paragraph_style_overrides(
                            &number.paragraph.properties,
                            &defaults.style,
                        ),
                        run: run_overrides(
                            number
                                .paragraph
                                .runs
                                .into_iter()
                                .next()
                                .expect("number run"),
                            &defaults.style,
                        ),
                    })
                })
                .transpose()?;
            Ok(PageOverrides {
                page: page.id,
                layout_index: index,
                background: if page.hash != hashes[index] {
                    Some(page.context.check(PngBytes::new(page.background.bytes()))?)
                } else {
                    None
                },
                slots,
                page_number,
            })
        })
        .collect::<Result<_>>()?;
    Ok((
        DerivedLayouts {
            design,
            pages: overrides,
        },
        diagnostics,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn slot_frame_without_a_placeholder_is_a_located_invariant() {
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
        let error = slot_geometry(SlotFrame::Measured(frame), None, &context).unwrap_err();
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

    #[test]
    fn pptx_background_colour_uses_frequency_scan_order_and_preserves_alpha() {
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
