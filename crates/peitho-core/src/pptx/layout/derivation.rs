//! Checked design derivation. No package parts or relationship handles live here.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
};

use crate::{
    domain::{Accepts, ResolvedImagePath},
    pptx::{
        capture::{
            CaptureDiagnostic, DiagnosticKind, PixelHash, PlannedCapture, PngImage,
            PptxPageIdentity, PptxRasterIdentity,
        },
        design::*,
        links::LinkTarget,
        measure::{
            self, BaselineShift, DecorationOwnership, FontResolution, FontResolvedContent,
            FontResolvedPage, FontResolvedParagraph, FontResolvedSlot, MeasuredBorder,
            MeasuredRunStyle, MeasurementLocation, TextAlign,
        },
        package::MediaKind,
    },
};

/// Every rejected conversion retains the existing measurement location and the
/// retained layout identity. A source line is present wherever the IR has one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LayoutDerivationError {
    Conversion {
        layout: String,
        location: MeasurementLocation,
        value: InvalidDesignValue,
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
    MissingRasterCapture,
    MissingListStart,
    ListSchemeChanged,
    ListOrdinalOverflow,
}

impl fmt::Display for LayoutInvariant {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::MissingBackgroundCapture => "missing planned background capture",
            Self::MissingRasterCapture => "missing planned raster capture",
            Self::MissingListStart => "native numbering lost its validated list start",
            Self::ListSchemeChanged => "native numbering changed scheme without a restart",
            Self::ListOrdinalOverflow => "list ordinal overflow",
        })
    }
}

impl fmt::Display for LayoutDerivationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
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
        }
    }
}
impl std::error::Error for LayoutDerivationError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Conversion { value, .. } => Some(value),
            Self::NoUsedLayout | Self::Invariant { .. } => None,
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
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DerivedLayouts {
    pub design: DesignInput,
    pub pages: Vec<PageOverrides>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageOverrides {
    pub page: PptxPageIdentity,
    pub layout: Name,
    /// A PNG only when its decoded pixels differ from the layout background.
    pub background: Option<PngBytes>,
    pub slots: Vec<SlotOverrides>,
    /// Absence explicitly suppresses the number on this page.
    pub page_number: Option<PageNumberOverrides>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageNumberOverrides {
    pub transform: Option<Rect>,
    pub style: ParagraphStyleOverrides,
    pub run: RunOverrides,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlotOverrides {
    pub name: Name,
    /// Height alone never causes a transform override.
    pub transform: Option<Rect>,
    pub fragments: Vec<FragmentOverrides>,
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
    pub id: String,
    pub location: MeasurementLocation,
    pub frame: Rect,
    pub box_style: BoxInput,
    pub decorations: Vec<DecorationInput>,
    pub content: ContentOverrides<P>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BorderInput {
    pub color: RgbColor,
    pub width: LineWidth,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoxInput {
    pub fill: Option<RgbColor>,
    pub border: Option<BorderInput>,
    pub radius: EmuExtent,
    pub ownership: DecorationOwnership,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecorationInput {
    pub frame: Rect,
    pub fill: Option<RgbColor>,
    pub border: Option<BorderInput>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ContentOverrides<P = ParagraphOverrides> {
    Text(Vec<P>),
    Table(TableOverrides<P>),
    Picture {
        src: ResolvedImagePath,
        kind: MediaKind,
    },
    Raster {
        id: PptxRasterIdentity,
        png: PngBytes,
        placement: Rect,
    },
}

impl<P> ContentOverrides<P> {
    fn paragraphs(&self) -> impl Iterator<Item = &P> {
        let (text, rows): (&[P], &[RowOverrides<P>]) = match self {
            Self::Text(paragraphs) => (paragraphs, &[]),
            Self::Table(table) => (&[], &table.rows),
            Self::Picture { .. } | Self::Raster { .. } => (&[], &[]),
        };
        text.iter().chain(
            rows.iter()
                .flat_map(|row| row.cells.iter().flat_map(|cell| &cell.paragraphs)),
        )
    }

    fn map<Q>(self, mut convert: impl FnMut(P) -> Q) -> ContentOverrides<Q> {
        match self {
            Self::Text(paragraphs) => {
                ContentOverrides::Text(paragraphs.into_iter().map(convert).collect())
            }
            Self::Table(table) => ContentOverrides::Table(TableOverrides {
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
                                paragraphs: cell.paragraphs.into_iter().map(&mut convert).collect(),
                            })
                            .collect(),
                    })
                    .collect(),
            }),
            Self::Picture { src, kind } => ContentOverrides::Picture { src, kind },
            Self::Raster { id, png, placement } => ContentOverrides::Raster { id, png, placement },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableOverrides<P = ParagraphOverrides> {
    pub columns: Vec<EmuExtent>,
    pub rows: Vec<RowOverrides<P>>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowOverrides<P = ParagraphOverrides> {
    pub height: EmuExtent,
    pub cells: Vec<CellOverrides<P>>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CellOverrides<P = ParagraphOverrides> {
    pub frame: Rect,
    /// Left, top, right, bottom, like the measurement contract.
    pub padding: [CellMargin; 4],
    pub fill: Option<RgbColor>,
    pub borders: [Option<BorderInput>; 4],
    pub paragraphs: Vec<P>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParagraphOverrides {
    pub level: ListLevel,
    pub list: Option<ListDecision>,
    pub style: ParagraphStyleOverrides,
    pub runs: Vec<RunOverrides>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ParagraphStyleOverrides {
    pub alignment: Option<TextAlignment>,
    pub line_spacing: Option<LineSpacing>,
    pub space_before: Option<TextSpacing>,
    pub margin_left: Option<ParagraphMargin>,
    pub first_line: Option<FirstLineIndent>,
    pub bullet: Option<Bullet>,
    /// Outer None inherits; Some(None) restores run-color inheritance.
    pub bullet_color: Option<Option<RgbColor>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunOverrides {
    pub text: String,
    pub break_before: usize,
    pub link: Option<LinkTarget>,
    pub style: RunStyleOverrides,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RunStyleOverrides {
    pub font_size: Option<FontSize>,
    pub color: Option<RgbColor>,
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub latin: Option<Typeface>,
    pub east_asian: Option<Typeface>,
    // These properties have no layout default in v1. Their neutral value
    // inherits; every non-neutral measured value survives explicitly.
    pub underline: bool,
    pub strike: bool,
    pub letter_spacing: Option<LetterSpacing>,
    pub baseline_shift: Option<BaselineShift>,
    pub highlight: Option<RgbColor>,
}

/// IR scope identity is local to a fragment, stable across its reveal pages.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListDecision {
    pub id: usize,
    pub continuation: bool,
    /// An explicit measured numbering restart, distinct from an inherited bullet.
    pub start: Option<BulletStart>,
    /// Zero-based depth, including depths beyond DrawingML's ninth level.
    pub original_level: usize,
    /// Retained even for buNone paragraphs; shape expansion uses the original
    /// measured list padding, independently of the first-line text indent.
    pub hanging: EmuExtent,
    pub clamped: bool,
    pub numbering: ListNumbering,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ListNumbering {
    /// Marker none is absent or owned by the captured background.
    Background,
    Unnumbered,
    Native {
        scheme: NumberingScheme,
        ordinal: u64,
    },
    Literal {
        scheme: NumberingScheme,
        ordinal: u64,
    },
}

#[derive(Clone)]
struct ParagraphData {
    level: ListLevel,
    list: Option<ListDecision>,
    properties: ParagraphProperties,
    runs: Vec<RunData>,
    ordinal_max: Option<u64>,
}
#[derive(Clone)]
struct ParagraphProperties {
    alignment: TextAlignment,
    line_spacing: LineSpacing,
    space_before: TextSpacing,
    margin_left: ParagraphMargin,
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
    frame: Option<Rect>,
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

fn geometry_key(frame: Rect) -> (i32, i32, u32) {
    (frame.x, frame.y, frame.width)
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
    paragraph.list.as_ref().is_none_or(|list| {
        !list.clamped && !matches!(list.numbering, ListNumbering::Literal { .. })
    })
}

fn modal_root_style(pages: &[&PageData<'_>]) -> TextStyle {
    fn pick<T: Eq>(pages: &[&PageData<'_>], property: impl Fn(&TextStyle) -> T) -> T {
        mode(pages.iter().map(|page| (property(&page.root_style), 1)))
            .expect("validated slides have a fully revealed page")
    }
    TextStyle {
        font_size: pick(pages, |style| style.font_size),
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
        space_before: pick!(
            |p: &&ParagraphData, _: &&RunData| p.properties.space_before,
            fallback.space_before
        ),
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

fn convert_paragraphs<'a>(
    paragraphs: impl Iterator<Item = FontResolvedParagraph<'a>>,
    context: &Context,
) -> Result<Vec<ParagraphData>> {
    let mut counters: BTreeMap<usize, (NumberingScheme, u64)> = BTreeMap::new();
    paragraphs
        .map(|paragraph| {
            let mut properties =
                text_properties(paragraph.align(), paragraph.line_pitch_px(), context)?;
            properties.space_before =
                context.check(TextSpacing::from_px(paragraph.space_before_px()))?;
            properties.margin_left =
                context.check(ParagraphMargin::from_px(paragraph.margin_left_px()))?;
            properties.first_line = context.check(FirstLineIndent::from_px(
                -paragraph.list().map_or(0.0, |m| m.hanging_px),
            ))?;
            let list = if let Some(measured) = paragraph.list() {
                let id = paragraph
                    .list_id()
                    .expect("validated list paragraph has an IR scope");
                let start = context.check(
                    measured
                        .start
                        .map(BulletStart::from_measurement)
                        .transpose(),
                )?;
                let (bullet, color) = marker(&measured.marker, start, context)?;
                let hanging = EmuExtent::new(properties.first_line.get().unsigned_abs())
                    .expect("checked first-line indent fits an extent");
                if measured.continuation || bullet == Bullet::None {
                    properties.first_line = FirstLineIndent::new(0).expect("zero indent");
                }
                let numbering = match bullet {
                    Bullet::None => {
                        counters.remove(&id);
                        ListNumbering::Background
                    }
                    Bullet::Character(_) => {
                        counters.remove(&id);
                        ListNumbering::Unnumbered
                    }
                    Bullet::AutoNumber { scheme, .. } => {
                        let ordinal = match start {
                            Some(start) => u64::from(start.get()),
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
                        ListNumbering::Native { scheme, ordinal }
                    }
                };
                if !measured.continuation {
                    properties.bullet = bullet;
                    properties.bullet_color = color;
                }
                Some(ListDecision {
                    id,
                    continuation: measured.continuation,
                    start,
                    original_level: paragraph.level(),
                    hanging,
                    clamped: paragraph.level() > 8,
                    numbering,
                })
            } else {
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
                ordinal_max: paragraph
                    .list()
                    .and_then(|list| list.marker.ordinal_range())
                    .map(|range| *range.end()),
            })
        })
        .collect()
}

fn slot_context(page: FontResolvedPage<'_>, slot: FontResolvedSlot<'_>) -> Context {
    let location =
        if let Some((id, _)) = measure::measurement_fragments(slot.name(), slot.source()).next() {
            measure::fragment_location(page.slide(), page.step(), slot.name().as_str(), &id)
        } else {
            MeasurementLocation::slot(
                page.slide().key().as_str(),
                page.step(),
                slot.name().as_str(),
            )
        };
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
    let frame = context.check(slot.frame().map(Rect::from_px).transpose())?;
    let kind = match slot.source().contract().accepts {
        Accepts::Image => PlaceholderKind::Picture,
        Accepts::Inline | Accepts::Blocks | Accepts::Text | Accepts::Code | Accepts::List => {
            if slot.name().as_str() == "title" {
                PlaceholderKind::Title
            } else {
                PlaceholderKind::Body
            }
        }
    };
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
            let frame = context.check(Rect::from_px(fragment.rect()))?;
            let box_style = fragment.box_style();
            let box_style = BoxInput {
                fill: context.check(box_style.fill.map(RgbColor::from_measurement).transpose())?,
                border: convert_border(box_style.border.as_ref(), &context)?,
                radius: context.check(EmuExtent::from_px(box_style.radius_px))?,
                ownership: box_style.ownership,
            };
            let decorations = fragment
                .decorations()
                .iter()
                .map(|decoration| {
                    Ok(DecorationInput {
                        frame: context.check(Rect::from_px(decoration.rect))?,
                        fill: context
                            .check(decoration.fill.map(RgbColor::from_measurement).transpose())?,
                        border: convert_border(decoration.border.as_ref(), &context)?,
                    })
                })
                .collect::<Result<_>>()?;
            let content = match fragment.content() {
                FontResolvedContent::Text(text) => {
                    ContentOverrides::Text(convert_paragraphs(text.paragraphs(), &context)?)
                }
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
                                    let frame = context.check(Rect::from_px(cell.rect()))?;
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
                                        )?,
                                    })
                                })
                                .collect::<Result<_>>()?;
                            Ok(RowOverrides { height, cells })
                        })
                        .collect::<Result<_>>()?;
                    ContentOverrides::Table(TableOverrides { columns, rows })
                }
                FontResolvedContent::Picture { src, kind } => ContentOverrides::Picture {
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
                        id,
                        png: context.check(PngBytes::new(image.png().bytes()))?,
                        placement: context.check(Rect::from_px(image.placement()))?,
                    }
                }
            };
            Ok(FragmentOverrides {
                id: fragment.id().into(),
                location: context.location,
                frame,
                box_style,
                decorations,
                content,
            })
        })
        .collect::<Result<_>>()?;
    Ok(SlotData {
        name: context.check(Name::new(slot.name().as_str()))?,
        frame,
        kind,
        fragments,
        context,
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
                frame: context.check(Rect::from_px(measured.rect))?,
                paragraph: ParagraphData {
                    level: ListLevel::One,
                    list: None,
                    ordinal_max: None,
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

/// Classify the complete logical list across reveal copies before any votes.
/// Background-owned markers remain background-owned, even in a fallback list.
fn classify_lists(pages: &mut [PageData]) {
    let mut literal = BTreeSet::new();
    for page in pages.iter() {
        for slot in &page.slots {
            for fragment in &slot.fragments {
                for paragraph in fragment.content.paragraphs() {
                    if let Some(ListDecision {
                        id,
                        numbering: ListNumbering::Native { ordinal, .. },
                        ..
                    }) = &paragraph.list
                    {
                        if paragraph
                            .ordinal_max
                            .is_some_and(|maximum| *ordinal > maximum)
                        {
                            literal.insert((
                                page.id.key.clone(),
                                slot.name.as_str().to_owned(),
                                fragment.id.clone(),
                                *id,
                            ));
                        }
                    }
                }
            }
        }
    }
    for page in pages {
        for slot in &mut page.slots {
            for fragment in &mut slot.fragments {
                // Only Text content can own IR lists; validated table cells
                // explicitly have no list markers.
                if let ContentOverrides::Text(paragraphs) = &mut fragment.content {
                    for paragraph in paragraphs {
                        if let Some(list) = &mut paragraph.list {
                            if literal.contains(&(
                                page.id.key.clone(),
                                slot.name.as_str().to_owned(),
                                fragment.id.clone(),
                                list.id,
                            )) {
                                if let ListNumbering::Native { scheme, ordinal } = list.numbering {
                                    list.numbering = ListNumbering::Literal { scheme, ordinal };
                                    paragraph.properties.bullet = Bullet::None;
                                    // Marker color is needed to draw the literal
                                    // number; keep it even though buNone wins.
                                }
                            }
                        }
                    }
                }
            }
        }
    }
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
            letter_spacing: (style.letter_spacing.get() != 0).then_some(style.letter_spacing),
            baseline_shift: (style.baseline_shift != BaselineShift::None)
                .then_some(style.baseline_shift),
            highlight: style.highlight,
        },
    }
}

fn paragraph_style_overrides(
    p: &ParagraphProperties,
    defaults: &TextStyle,
    literal: bool,
) -> ParagraphStyleOverrides {
    ParagraphStyleOverrides {
        alignment: difference(&p.alignment, &defaults.alignment),
        line_spacing: difference(&p.line_spacing, &defaults.line_spacing),
        space_before: difference(&p.space_before, &defaults.space_before),
        margin_left: (p.margin_left.get() != defaults.indent.margin_left())
            .then_some(p.margin_left),
        first_line: (p.first_line.get() != defaults.indent.first_line()).then_some(p.first_line),
        bullet: if literal {
            Some(Bullet::None)
        } else {
            difference(&p.bullet, &defaults.bullet)
        },
        bullet_color: difference(&p.bullet_color, &defaults.bullet_color),
    }
}

fn paragraph_overrides(paragraph: ParagraphData, inherited: &TextStyles) -> ParagraphOverrides {
    let defaults = inherited
        .levels()
        .find(|(level, _)| *level == paragraph.level)
        .map(|(_, style)| style)
        .expect("all used levels have defaults");
    let literal = paragraph
        .list
        .as_ref()
        .is_some_and(|list| matches!(list.numbering, ListNumbering::Literal { .. }));
    ParagraphOverrides {
        level: paragraph.level,
        list: paragraph.list,
        style: paragraph_style_overrides(&paragraph.properties, defaults, literal),
        runs: paragraph
            .runs
            .into_iter()
            .map(|run| run_overrides(run, defaults))
            .collect(),
    }
}

/// Derive inheritance from exactly Task 11's completed capture. The returned
/// data contains no CSS-pixel numbers and opens no package build scope.
pub fn derive(capture: &PlannedCapture<'_>) -> Result<(DerivedLayouts, Vec<CaptureDiagnostic>)> {
    let mut pages = capture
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
    classify_lists(&mut pages);
    // Every logical slide contributes exactly its fully revealed page. Earlier
    // pages are converted and emitted too, but never multiply mode weights.
    let voting: Vec<_> = pages.iter().filter(|page| page.fully_revealed).collect();
    let root = modal_root_style(&voting);
    let major = modal_style(
        voting.iter().flat_map(|page| {
            page.slots
                .iter()
                .filter(|slot| slot.kind == PlaceholderKind::Title)
                .flat_map(SlotData::paragraphs)
        }),
        &root,
    );
    let mut diagnostics = Vec::new();
    let mut layouts: Vec<LayoutInput> = Vec::new();
    let mut hashes = Vec::new();
    let mut background_colors = Vec::new();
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
        let background = matching
            .iter()
            .find(|p| p.hash == hash)
            .expect("modal background exists")
            .background;
        let mut placeholders = Vec::new();
        for (index, slot) in page.slots.iter().enumerate() {
            let Some(frame) = modal_frame(matching.iter().filter_map(|p| p.slots[index].frame))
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
        background_colors.push(background.most_frequent_color());
    }
    let most_used_layout = mode(voting.iter().map(|page| (&page.layout, 1))).expect("used layouts");
    let index = layouts
        .iter()
        .position(|layout| layout.name() == most_used_layout)
        .expect("used layout registered");
    let light1 = background_colors[index];
    let runs: Vec<_> = voting
        .iter()
        .flat_map(|p| {
            p.slots
                .iter()
                .flat_map(SlotData::paragraphs)
                .chain(p.number.iter().map(|n| &n.paragraph))
        })
        .flat_map(|p| &p.runs)
        .map(|run| (run, run.style.color.over(light1), run.text.chars().count()))
        .collect();
    let colors = ranked(runs.iter().map(|(_, color, weight)| (*color, *weight)));
    let dark1 = colors
        .first()
        .map_or_else(|| root.color.over(light1), |(color, _)| *color);
    let other_colors: Vec<_> = colors
        .iter()
        .map(|(color, _)| *color)
        .filter(|color| *color != dark1)
        .collect();
    let hyperlink = mode(
        runs.iter()
            .filter(|(run, _, _)| run.link.is_some())
            .map(|(_, color, weight)| (*color, *weight)),
    )
    .unwrap_or(dark1);
    let theme = ThemeInput {
        fonts: ThemeFonts {
            major: major.fonts,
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
    let mut remaining = layouts.into_iter();
    let design = deck_context.check(DesignInput::new(
        slide_size,
        theme,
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
                    let fragments = slot
                        .fragments
                        .into_iter()
                        .map(|fragment| FragmentOverrides {
                            id: fragment.id,
                            location: fragment.location,
                            frame: fragment.frame,
                            box_style: fragment.box_style,
                            decorations: fragment.decorations,
                            content: fragment.content.map(|p| {
                                paragraph_overrides(
                                    p,
                                    placeholder
                                        .and_then(|p| p.content.text_styles())
                                        .expect("text paragraphs require a text placeholder"),
                                )
                            }),
                        })
                        .collect();
                    SlotOverrides {
                        name: slot.name,
                        transform: slot
                            .frame
                            .zip(placeholder)
                            .and_then(|(frame, placeholder)| {
                                (geometry_key(frame) != geometry_key(placeholder.frame))
                                    .then_some(frame)
                            }),
                        fragments,
                    }
                })
                .collect();
            let page_number = page.number.map(|number| {
                let defaults = layout
                    .page_number()
                    .expect("measured number has layout defaults");
                PageNumberOverrides {
                    transform: difference(&number.frame, &defaults.frame),
                    style: paragraph_style_overrides(
                        &number.paragraph.properties,
                        &defaults.style,
                        false,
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
                }
            });
            Ok(PageOverrides {
                page: page.id,
                layout: page.layout,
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
