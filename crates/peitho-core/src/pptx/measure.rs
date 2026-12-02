//! The untrusted browser measurement contract and the IR totality boundary.

use std::{collections::BTreeSet, fmt};

use pulldown_cmark::{Event, Parser, Tag, TagEnd};
use serde::{Deserialize, Deserializer, Serialize};

use crate::{
    domain::{
        FootnoteEntry, FragmentKind, RenderedSlide, ResolvedImagePath, RevealSpan, SourceFragment,
    },
    phase::{Deck, PublicReveal, Rendered},
    render::{walk_body_markdown_list_items, BODY_MARKDOWN_OPTIONS},
};

use super::{design::Typeface, package::MediaKind, pptx_kind, PptxImageKind};

// Nullable fields are still required on the wire. Missing data must not turn
// into an implicit default, including for Option<T>.
fn required_option<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    deserializer: D,
) -> Result<Option<T>, D::Error> {
    Option::deserialize(deserializer)
}

/// Untrusted browser geometry. Every nullable field in this contract must be
/// present, using explicit `null` when absent; no fields have implicit defaults.
#[cfg_attr(any(test, feature = "ts-bindings"), derive(ts_rs::TS))]
#[cfg_attr(
    any(test, feature = "ts-bindings"),
    ts(export, export_to = "../../bindings/")
)]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PptxMeasurement {
    pub canvas: PptxCanvas,
    pub pages: Vec<MeasuredPage>,
}

#[cfg_attr(any(test, feature = "ts-bindings"), derive(ts_rs::TS))]
#[cfg_attr(
    any(test, feature = "ts-bindings"),
    ts(export, export_to = "../../bindings/")
)]
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
/// Must equal the logical canvas selected by `aspect_ratio`, never PDF `resolution`.
pub struct PptxCanvas {
    pub w: f64,
    pub h: f64,
}

#[cfg_attr(any(test, feature = "ts-bindings"), derive(ts_rs::TS))]
#[cfg_attr(
    any(test, feature = "ts-bindings"),
    ts(export, export_to = "../../bindings/")
)]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MeasuredPage {
    /// Exactly the retained slide key; pages follow deck and step order.
    pub key: String,
    /// Final mode carries the slide's `revealSteps` as its only step position,
    /// fully revealed and without stepped emphasis. Steps mode reports 0..=N.
    pub step: usize,
    /// Every declared slot must be present, including empty slots, in layout
    /// declaration order.
    pub slots: Vec<MeasuredSlot>,
    /// Explicit null when no pseudo-element measurement exists. A measurement is
    /// only allowed when page numbering is enabled and this slide does not hide it.
    #[serde(deserialize_with = "required_option")]
    pub page_number: Option<MeasuredPageNumber>,
}

#[cfg_attr(any(test, feature = "ts-bindings"), derive(ts_rs::TS))]
#[cfg_attr(
    any(test, feature = "ts-bindings"),
    ts(export, export_to = "../../bindings/")
)]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MeasuredSlot {
    pub name: String,
    /// Finite geometry with nonnegative extents; empty slots may have zero size.
    pub frame: Rect,
    /// Exactly the visible IR fragments in IR order, with stable `<slot>:<n>` ids.
    pub fragments: Vec<MeasuredFragment>,
}

#[cfg_attr(any(test, feature = "ts-bindings"), derive(ts_rs::TS))]
#[cfg_attr(
    any(test, feature = "ts-bindings"),
    ts(export, export_to = "../../bindings/")
)]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MeasuredFragment {
    pub id: String,
    /// Finite geometry with strictly positive width and height.
    pub rect: Rect,
    pub r#box: BoxStyle,
    pub content: MeasuredContent,
    /// Each decoration belongs only to this fragment, never to its slot.
    pub decorations: Vec<MeasuredDecoration>,
}

/// Finite CSS-pixel geometry relative to the slide. Offsets may be negative.
/// Extents are nonnegative; fragment, cell, decoration and page-number rectangles
/// require strictly positive width and height. Empty slot frames may be zero-sized.
#[cfg_attr(any(test, feature = "ts-bindings"), derive(ts_rs::TS))]
#[cfg_attr(
    any(test, feature = "ts-bindings"),
    ts(export, export_to = "../../bindings/")
)]
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// The TS measurer normalizes Chrome's computed color to sRGB 8-bit channels
/// plus alpha. Alpha must be finite and within 0..=1; Rust never parses CSS colors.
#[cfg_attr(any(test, feature = "ts-bindings"), derive(ts_rs::TS))]
#[cfg_attr(
    any(test, feature = "ts-bindings"),
    ts(export, export_to = "../../bindings/")
)]
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MeasuredColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: f64,
}

/// The fragment's own box, separate from its in-content decorations.
#[cfg_attr(any(test, feature = "ts-bindings"), derive(ts_rs::TS))]
#[cfg_attr(
    any(test, feature = "ts-bindings"),
    ts(export, export_to = "../../bindings/")
)]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BoxStyle {
    /// Explicit null or a measured solid sRGB color.
    #[serde(deserialize_with = "required_option")]
    pub fill: Option<MeasuredColor>,
    #[serde(deserialize_with = "required_option")]
    pub border: Option<MeasuredBorder>,
    /// Finite and nonnegative, in CSS pixels.
    pub radius_px: f64,
    pub ownership: DecorationOwnership,
}

/// Whether the box can be reproduced by shape properties or stays in the background.
#[cfg_attr(any(test, feature = "ts-bindings"), derive(ts_rs::TS))]
#[cfg_attr(
    any(test, feature = "ts-bindings"),
    ts(export, export_to = "../../bindings/")
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub enum DecorationOwnership {
    Shape,
    Background,
}

/// A solid border with a measured sRGB color and a width in CSS pixels.
#[cfg_attr(any(test, feature = "ts-bindings"), derive(ts_rs::TS))]
#[cfg_attr(
    any(test, feature = "ts-bindings"),
    ts(export, export_to = "../../bindings/")
)]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MeasuredBorder {
    /// Measured solid sRGB color.
    pub color: MeasuredColor,
    /// Finite and strictly positive, in CSS pixels; use null for no border.
    pub width_px: f64,
}

#[cfg_attr(any(test, feature = "ts-bindings"), derive(ts_rs::TS))]
#[cfg_attr(
    any(test, feature = "ts-bindings"),
    ts(export, export_to = "../../bindings/")
)]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
/// One IR fragment's visible content. Raster is required for Math, EmbedCard,
/// GenericEmbedCard and capture-only images (SVG/WebP), with no embedded image
/// data. Native PNG/JPEG/GIF images require Picture; text and tables stay editable.
pub enum MeasuredContent {
    Text {
        /// At least one paragraph, including for blank code. Preserve visible
        /// content and explicit breaks; omit future list items and footnotes.
        paragraphs: Vec<MeasuredParagraph>,
    },
    Table {
        /// Finite, strictly positive widths, one per retained IR column.
        columns: Vec<f64>,
        /// Exactly the retained IR rows, including the header row.
        rows: Vec<MeasuredRow>,
    },
    Picture {
        /// Exactly the retained resolved `assets/<hash>-<name>` string.
        /// Only native PNG/JPEG/GIF images are pictures; capture formats use Raster.
        src: String,
    },
    /// Math/cards and images whose resolved path requires capture, never editable
    /// text, native tables, or native PNG/JPEG/GIF pictures. No embedded image data.
    // A unit variant would let serde accept unknown fields in this payload.
    Raster {},
}

#[cfg_attr(any(test, feature = "ts-bindings"), derive(ts_rs::TS))]
#[cfg_attr(
    any(test, feature = "ts-bindings"),
    ts(export, export_to = "../../bindings/")
)]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MeasuredParagraph {
    pub align: TextAlign,
    /// Zero-based list nesting depth, retained even beyond DrawingML's nine levels.
    /// Each visible footnote entry starts a level-0, non-continuation list paragraph;
    /// further paragraphs in that entry are continuations.
    pub level: usize,
    /// Explicit null for non-list paragraphs. List items, continuations and
    /// footnotes follow the visible IR paragraph structure; extra paragraphs
    /// cannot be reported as continuations.
    #[serde(deserialize_with = "required_option")]
    pub list: Option<ListMarker>,
    /// Finite and nonnegative, in CSS pixels.
    pub space_before_px: f64,
    /// Finite and strictly positive for every paragraph. Consecutive-line-box
    /// distance in CSS pixels; single-line paragraphs report the line box height.
    pub line_pitch_px: f64,
    pub runs: Vec<MeasuredRun>,
}

#[cfg_attr(any(test, feature = "ts-bindings"), derive(ts_rs::TS))]
#[cfg_attr(
    any(test, feature = "ts-bindings"),
    ts(export, export_to = "../../bindings/")
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
/// Physical alignment only. The TS measurer resolves CSS start/end through
/// computed direction before reporting left/right; direction is not on the wire.
pub enum TextAlign {
    Left,
    Center,
    Right,
    Justify,
}

#[cfg_attr(any(test, feature = "ts-bindings"), derive(ts_rs::TS))]
#[cfg_attr(
    any(test, feature = "ts-bindings"),
    ts(export, export_to = "../../bindings/")
)]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MeasuredRun {
    pub text: String,
    /// The complete, non-empty computed CSS family list, not a resolved family.
    pub font_family: String,
    /// Finite and strictly positive, in CSS pixels.
    pub size_px: f64,
    /// Measured sRGB color.
    pub color: MeasuredColor,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    /// Finite, in CSS pixels; negative letter spacing is permitted.
    pub letter_spacing_px: f64,
    pub baseline_shift: BaselineShift,
    #[serde(deserialize_with = "required_option")]
    /// Explicit null or a measured sRGB highlight.
    pub highlight: Option<MeasuredColor>,
    #[serde(deserialize_with = "required_option")]
    /// Explicit null or a non-empty href, including relative and fragment links.
    pub href: Option<String>,
    /// A count, so consecutive explicit breaks survive measurement.
    pub break_before: usize,
}

/// Style of one measured text run, without text, a link, or counted breaks.
/// Nullable fields are required and use explicit null.
#[cfg_attr(any(test, feature = "ts-bindings"), derive(ts_rs::TS))]
#[cfg_attr(
    any(test, feature = "ts-bindings"),
    ts(export, export_to = "../../bindings/")
)]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MeasuredRunStyle {
    /// The complete, non-empty computed CSS family list.
    pub font_family: String,
    /// Finite and strictly positive, in CSS pixels.
    pub size_px: f64,
    /// Measured sRGB color.
    pub color: MeasuredColor,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    /// Finite, in CSS pixels; negative letter spacing is permitted.
    pub letter_spacing_px: f64,
    pub baseline_shift: BaselineShift,
    #[serde(deserialize_with = "required_option")]
    /// Explicit null or a measured sRGB highlight.
    pub highlight: Option<MeasuredColor>,
}

#[cfg_attr(any(test, feature = "ts-bindings"), derive(ts_rs::TS))]
#[cfg_attr(
    any(test, feature = "ts-bindings"),
    ts(export, export_to = "../../bindings/")
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub enum BaselineShift {
    None,
    Super,
    Sub,
}

#[cfg_attr(any(test, feature = "ts-bindings"), derive(ts_rs::TS))]
#[cfg_attr(
    any(test, feature = "ts-bindings"),
    ts(export, export_to = "../../bindings/")
)]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ListMarker {
    pub ordered: bool,
    /// Original start on the first ordered item; no clamping to OOXML limits.
    /// Required on the first item of each ordered list. Later items, unordered
    /// items and continuation paragraphs must carry explicit null.
    #[serde(deserialize_with = "required_option")]
    #[cfg_attr(any(test, feature = "ts-bindings"), ts(type = "number | null"))]
    pub start: Option<u64>,
    /// Further IR paragraphs/blocks in the same item have no new bullet and
    /// retain that item's level. Every list paragraph has a marker; the first
    /// paragraph of an item is not a continuation. Breaks within a block,
    /// including code-block newlines, use counted breaks within its paragraph.
    pub continuation: bool,
}

#[cfg_attr(any(test, feature = "ts-bindings"), derive(ts_rs::TS))]
#[cfg_attr(
    any(test, feature = "ts-bindings"),
    ts(export, export_to = "../../bindings/")
)]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MeasuredRow {
    /// Finite and strictly positive, in CSS pixels.
    pub height_px: f64,
    /// Exactly one cell per measured column.
    pub cells: Vec<MeasuredCell>,
}

#[cfg_attr(any(test, feature = "ts-bindings"), derive(ts_rs::TS))]
#[cfg_attr(
    any(test, feature = "ts-bindings"),
    ts(export, export_to = "../../bindings/")
)]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MeasuredCell {
    pub rect: Rect,
    pub padding: MeasuredPadding,
    /// Explicit null or a measured solid sRGB color.
    #[serde(deserialize_with = "required_option")]
    pub fill: Option<MeasuredColor>,
    /// Four independent solid borders in left, top, right, bottom order.
    pub borders: [Option<MeasuredBorder>; 4],
    /// Empty cells may report zero paragraphs. Cell paragraphs have null list markers.
    pub paragraphs: Vec<MeasuredParagraph>,
}

#[cfg_attr(any(test, feature = "ts-bindings"), derive(ts_rs::TS))]
#[cfg_attr(
    any(test, feature = "ts-bindings"),
    ts(export, export_to = "../../bindings/")
)]
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
/// All four paddings must be finite and nonnegative CSS-pixel distances.
pub struct MeasuredPadding {
    pub l: f64,
    pub t: f64,
    pub r: f64,
    pub b: f64,
}

#[cfg_attr(any(test, feature = "ts-bindings"), derive(ts_rs::TS))]
#[cfg_attr(
    any(test, feature = "ts-bindings"),
    ts(export, export_to = "../../bindings/")
)]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MeasuredDecoration {
    /// Finite geometry with strictly positive extents. At least one of fill or
    /// border must be present for this decoration.
    pub rect: Rect,
    /// Explicit null or a measured solid sRGB color.
    #[serde(deserialize_with = "required_option")]
    pub fill: Option<MeasuredColor>,
    #[serde(deserialize_with = "required_option")]
    pub border: Option<MeasuredBorder>,
}

#[cfg_attr(any(test, feature = "ts-bindings"), derive(ts_rs::TS))]
#[cfg_attr(
    any(test, feature = "ts-bindings"),
    ts(export, export_to = "../../bindings/")
)]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MeasuredPageNumber {
    pub rect: Rect,
    /// Non-empty pseudo-element text. Content is reported once, outside style.
    pub text: String,
    pub style: MeasuredRunStyle,
}

/// Exporter-side font resolution, bound to the exact set of used CSS family lists.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FontResolution {
    pub css_family: String,
    pub latin: ResolvedFont,
    pub east_asian: Option<ResolvedFont>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedFont {
    /// Non-empty XML-safe actual family name, never a leading `+` theme reference.
    pub family: String,
    pub custom: bool,
}

/// Only fragment locations have an IR source line; unknown fragment ids have none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MeasurementLocation {
    Deck,
    Page {
        key: String,
        step: usize,
    },
    PageNumber {
        key: String,
        step: usize,
    },
    Slot {
        key: String,
        step: usize,
        slot: String,
    },
    Fragment {
        key: String,
        step: usize,
        slot: String,
        fragment: String,
        line: Option<usize>,
    },
}

impl MeasurementLocation {
    fn page(key: &str, step: usize) -> Self {
        Self::Page {
            key: key.into(),
            step,
        }
    }

    fn slot(key: &str, step: usize, slot: &str) -> Self {
        Self::Slot {
            key: key.into(),
            step,
            slot: slot.into(),
        }
    }

    fn error(&self, message: impl Into<String>) -> InvalidMeasurement {
        InvalidMeasurement {
            location: self.clone(),
            message: message.into(),
        }
    }
}

impl fmt::Display for MeasurementLocation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Deck => f.write_str("deck"),
            Self::Page { key, step } => write!(f, "slide '{key}' step {step}"),
            Self::PageNumber { key, step } => write!(f, "slide '{key}' step {step}, page number"),
            Self::Slot { key, step, slot } => write!(f, "slide '{key}' step {step}, slot '{slot}'"),
            Self::Fragment {
                key,
                step,
                slot,
                fragment,
                line,
            } => {
                write!(
                    f,
                    "slide '{key}' step {step}, slot '{slot}', fragment '{fragment}'"
                )?;
                if let Some(line) = line {
                    write!(f, " at source line {line}")?;
                }
                Ok(())
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvalidMeasurement {
    pub location: MeasurementLocation,
    pub message: String,
}

impl fmt::Display for InvalidMeasurement {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.location, self.message)
    }
}

impl std::error::Error for InvalidMeasurement {}

/// The immutable pairing built during validation. Constructors are module-private;
/// builders traverse these pairs without looking up ids or deriving visibility.
/// Pages follow public page order, slots follow layout declaration order (including
/// empty slots), and fragments follow retained IR order. Validated content retains
/// every row, cell and paragraph, including empty ones; builders never pair raw
/// arrays, reclassify pictures, or infer paragraph ownership from run pointers.
#[derive(Debug)]
pub struct ValidatedMeasurement<'a> {
    canvas: PptxCanvas,
    pages: Vec<ValidatedPage<'a>>,
    families: Vec<UsedFamily<'a>>,
}

#[derive(Debug)]
pub struct ValidatedPage<'a> {
    slide: &'a RenderedSlide,
    step: usize,
    slots: Vec<ValidatedSlot<'a>>,
    page_number: Option<PairedPageNumber<'a>>,
}

impl<'a> ValidatedPage<'a> {
    pub fn slide(&self) -> &'a RenderedSlide {
        self.slide
    }
    pub fn step(&self) -> usize {
        self.step
    }
    pub fn slots(&self) -> impl ExactSizeIterator<Item = &ValidatedSlot<'a>> {
        self.slots.iter()
    }
    pub fn page_number(&self) -> Option<&'a MeasuredPageNumber> {
        self.page_number.as_ref().map(|number| number.measured)
    }
}

#[derive(Debug)]
pub struct ValidatedSlot<'a> {
    measured: &'a MeasuredSlot,
    fragments: Vec<ValidatedFragment<'a>>,
}

impl<'a> ValidatedSlot<'a> {
    pub fn measured(&self) -> &'a MeasuredSlot {
        self.measured
    }
    pub fn fragments(&self) -> impl ExactSizeIterator<Item = &ValidatedFragment<'a>> {
        self.fragments.iter()
    }
}

#[derive(Debug)]
pub struct ValidatedFragment<'a> {
    source: &'a SourceFragment<ResolvedImagePath>,
    measured: &'a MeasuredFragment,
    content: ValidatedContent<'a>,
}

impl<'a> ValidatedFragment<'a> {
    pub fn source(&self) -> &'a SourceFragment<ResolvedImagePath> {
        self.source
    }
    pub fn measured(&self) -> &'a MeasuredFragment {
        self.measured
    }
    pub fn content(&self) -> &ValidatedContent<'a> {
        &self.content
    }
}

#[derive(Debug)]
pub enum ValidatedContent<'a> {
    Text {
        paragraphs: Vec<ValidatedParagraph<'a>>,
    },
    Table {
        columns: &'a [f64],
        rows: Vec<ValidatedRow<'a>>,
    },
    Picture {
        src: &'a ResolvedImagePath,
        kind: MediaKind,
    },
    Raster,
}

#[derive(Debug)]
pub struct ValidatedRow<'a> {
    measured: &'a MeasuredRow,
    cells: Vec<ValidatedCell<'a>>,
}

impl<'a> ValidatedRow<'a> {
    pub fn measured(&self) -> &'a MeasuredRow {
        self.measured
    }
    pub fn cells(&self) -> impl ExactSizeIterator<Item = &ValidatedCell<'a>> {
        self.cells.iter()
    }
}

#[derive(Debug)]
pub struct ValidatedCell<'a> {
    measured: &'a MeasuredCell,
    paragraphs: Vec<ValidatedParagraph<'a>>,
}

impl<'a> ValidatedCell<'a> {
    pub fn measured(&self) -> &'a MeasuredCell {
        self.measured
    }
    pub fn paragraphs(&self) -> impl ExactSizeIterator<Item = &ValidatedParagraph<'a>> {
        self.paragraphs.iter()
    }
}

#[derive(Debug)]
pub struct ValidatedParagraph<'a> {
    measured: &'a MeasuredParagraph,
    runs: Vec<PairedRun<'a>>,
}

impl<'a> ValidatedParagraph<'a> {
    pub fn measured(&self) -> &'a MeasuredParagraph {
        self.measured
    }
    pub fn runs(&self) -> impl ExactSizeIterator<Item = &'a MeasuredRun> + '_ {
        self.runs.iter().map(|run| run.measured)
    }
}

#[derive(Debug)]
struct UsedFamily<'a> {
    name: &'a str,
    location: MeasurementLocation,
}

#[derive(Debug)]
struct PairedRun<'a> {
    measured: &'a MeasuredRun,
    family: usize,
}

#[derive(Debug)]
struct PairedPageNumber<'a> {
    measured: &'a MeasuredPageNumber,
    family: usize,
}

impl<'a> ValidatedMeasurement<'a> {
    pub fn canvas(&self) -> PptxCanvas {
        self.canvas
    }
    pub fn pages(&self) -> impl ExactSizeIterator<Item = &ValidatedPage<'a>> {
        self.pages.iter()
    }
    /// Distinct computed family lists in first-use order: page/slot/fragment runs,
    /// including table cell runs, followed by that page's page-number style.
    pub fn used_font_families(&self) -> impl ExactSizeIterator<Item = &'a str> + '_ {
        self.families.iter().map(|family| family.name)
    }

    /// Bind the exact set of used computed families to exporter-supplied fonts.
    /// Supplied order is immaterial; every stored run keeps its validated index.
    pub fn with_fonts(
        self,
        fonts: Vec<FontResolution>,
    ) -> Result<FontResolvedMeasurement<'a>, InvalidMeasurement> {
        let mut ordered = vec![None; self.families.len()];
        for font in fonts {
            let Some(index) = self
                .families
                .iter()
                .position(|family| family.name == font.css_family)
            else {
                return Err(MeasurementLocation::Deck.error(format!(
                    "extra font resolution for CSS family {:?}",
                    font.css_family
                )));
            };
            let location = &self.families[index].location;
            if ordered[index].is_some() {
                return Err(location.error(format!(
                    "duplicate font resolution for {:?}",
                    font.css_family
                )));
            }
            for resolved in std::iter::once(&font.latin).chain(font.east_asian.iter()) {
                Typeface::new(resolved.family.as_str())
                    .map_err(|error| location.error(error.to_string()))?;
            }
            ordered[index] = Some(font);
        }
        let fonts = ordered
            .into_iter()
            .zip(&self.families)
            .map(|(font, family)| {
                font.ok_or_else(|| {
                    family
                        .location
                        .error(format!("missing font resolution for {:?}", family.name))
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok(FontResolvedMeasurement {
            validated: self,
            fonts,
        })
    }
}

/// The same retained pairing, with a total font binding on each run and page number.
#[derive(Debug)]
pub struct FontResolvedMeasurement<'a> {
    validated: ValidatedMeasurement<'a>,
    fonts: Vec<FontResolution>,
}

impl FontResolvedMeasurement<'_> {
    pub fn canvas(&self) -> PptxCanvas {
        self.validated.canvas()
    }
    pub fn pages(&self) -> impl ExactSizeIterator<Item = FontResolvedPage<'_>> {
        self.validated.pages.iter().map(|page| FontResolvedPage {
            page,
            fonts: &self.fonts,
        })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct FontResolvedPage<'a> {
    page: &'a ValidatedPage<'a>,
    fonts: &'a [FontResolution],
}

impl<'a> FontResolvedPage<'a> {
    pub fn slide(&self) -> &'a RenderedSlide {
        self.page.slide
    }
    pub fn step(&self) -> usize {
        self.page.step
    }
    pub fn slots(&self) -> impl ExactSizeIterator<Item = FontResolvedSlot<'a>> + 'a {
        let fonts = self.fonts;
        self.page
            .slots
            .iter()
            .map(move |slot| FontResolvedSlot { slot, fonts })
    }
    pub fn page_number(&self) -> Option<FontResolvedPageNumber<'a>> {
        self.page
            .page_number
            .as_ref()
            .map(|number| FontResolvedPageNumber {
                measured: number.measured,
                font: &self.fonts[number.family],
            })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct FontResolvedSlot<'a> {
    slot: &'a ValidatedSlot<'a>,
    fonts: &'a [FontResolution],
}

impl<'a> FontResolvedSlot<'a> {
    pub fn measured(&self) -> &'a MeasuredSlot {
        self.slot.measured
    }
    pub fn fragments(&self) -> impl ExactSizeIterator<Item = FontResolvedFragment<'a>> + 'a {
        let fonts = self.fonts;
        self.slot
            .fragments
            .iter()
            .map(move |fragment| FontResolvedFragment { fragment, fonts })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct FontResolvedFragment<'a> {
    fragment: &'a ValidatedFragment<'a>,
    fonts: &'a [FontResolution],
}

impl<'a> FontResolvedFragment<'a> {
    pub fn source(&self) -> &'a SourceFragment<ResolvedImagePath> {
        self.fragment.source
    }
    pub fn measured(&self) -> &'a MeasuredFragment {
        self.fragment.measured
    }
    /// The stored, validated content decision, including its complete structure.
    pub fn content(&self) -> FontResolvedContent<'a> {
        match &self.fragment.content {
            ValidatedContent::Text { paragraphs } => FontResolvedContent::Text(FontResolvedText {
                paragraphs,
                fonts: self.fonts,
            }),
            ValidatedContent::Table { columns, rows } => {
                FontResolvedContent::Table(FontResolvedTable {
                    columns,
                    rows,
                    fonts: self.fonts,
                })
            }
            ValidatedContent::Picture { src, kind } => {
                FontResolvedContent::Picture { src, kind: *kind }
            }
            ValidatedContent::Raster => FontResolvedContent::Raster,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum FontResolvedContent<'a> {
    Text(FontResolvedText<'a>),
    Table(FontResolvedTable<'a>),
    Picture {
        src: &'a ResolvedImagePath,
        kind: MediaKind,
    },
    Raster,
}

#[derive(Clone, Copy, Debug)]
pub struct FontResolvedText<'a> {
    paragraphs: &'a [ValidatedParagraph<'a>],
    fonts: &'a [FontResolution],
}

impl<'a> FontResolvedText<'a> {
    pub fn paragraphs(&self) -> impl ExactSizeIterator<Item = FontResolvedParagraph<'a>> + 'a {
        let fonts = self.fonts;
        self.paragraphs
            .iter()
            .map(move |paragraph| FontResolvedParagraph { paragraph, fonts })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct FontResolvedTable<'a> {
    columns: &'a [f64],
    rows: &'a [ValidatedRow<'a>],
    fonts: &'a [FontResolution],
}

impl<'a> FontResolvedTable<'a> {
    pub fn columns(&self) -> &'a [f64] {
        self.columns
    }
    pub fn rows(&self) -> impl ExactSizeIterator<Item = FontResolvedRow<'a>> + 'a {
        let fonts = self.fonts;
        self.rows
            .iter()
            .map(move |row| FontResolvedRow { row, fonts })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct FontResolvedRow<'a> {
    row: &'a ValidatedRow<'a>,
    fonts: &'a [FontResolution],
}

impl<'a> FontResolvedRow<'a> {
    pub fn measured(&self) -> &'a MeasuredRow {
        self.row.measured
    }
    pub fn cells(&self) -> impl ExactSizeIterator<Item = FontResolvedCell<'a>> + 'a {
        let fonts = self.fonts;
        self.row
            .cells
            .iter()
            .map(move |cell| FontResolvedCell { cell, fonts })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct FontResolvedCell<'a> {
    cell: &'a ValidatedCell<'a>,
    fonts: &'a [FontResolution],
}

impl<'a> FontResolvedCell<'a> {
    pub fn measured(&self) -> &'a MeasuredCell {
        self.cell.measured
    }
    pub fn paragraphs(&self) -> impl ExactSizeIterator<Item = FontResolvedParagraph<'a>> + 'a {
        let fonts = self.fonts;
        self.cell
            .paragraphs
            .iter()
            .map(move |paragraph| FontResolvedParagraph { paragraph, fonts })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct FontResolvedParagraph<'a> {
    paragraph: &'a ValidatedParagraph<'a>,
    fonts: &'a [FontResolution],
}

impl<'a> FontResolvedParagraph<'a> {
    pub fn measured(&self) -> &'a MeasuredParagraph {
        self.paragraph.measured
    }
    pub fn runs(&self) -> impl ExactSizeIterator<Item = FontResolvedRun<'a>> + 'a {
        let fonts = self.fonts;
        self.paragraph.runs.iter().map(move |run| FontResolvedRun {
            measured: run.measured,
            font: &fonts[run.family],
        })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct FontResolvedRun<'a> {
    measured: &'a MeasuredRun,
    font: &'a FontResolution,
}

impl<'a> FontResolvedRun<'a> {
    pub fn measured(&self) -> &'a MeasuredRun {
        self.measured
    }
    pub fn font(&self) -> &'a FontResolution {
        self.font
    }
}

#[derive(Clone, Copy, Debug)]
pub struct FontResolvedPageNumber<'a> {
    measured: &'a MeasuredPageNumber,
    font: &'a FontResolution,
}

impl<'a> FontResolvedPageNumber<'a> {
    pub fn measured(&self) -> &'a MeasuredPageNumber {
        self.measured
    }
    pub fn font(&self) -> &'a FontResolution {
        self.font
    }
}

/// Require ordered, one-to-one coverage of public retained IR. The resulting
/// page/slot/fragment pairs are stored here, never re-derived by builder accessors.
pub fn validate_measurement<'a>(
    deck: &'a Deck<Rendered>,
    measurement: &'a PptxMeasurement,
) -> Result<ValidatedMeasurement<'a>, InvalidMeasurement> {
    let ratio = deck.settings().aspect_ratio();
    if measurement.canvas.w != f64::from(ratio.width())
        || measurement.canvas.h != f64::from(ratio.height())
    {
        return Err(MeasurementLocation::Deck.error(format!(
            "canvas must be the logical {} x {} CSS pixels, got {} x {}",
            ratio.width(),
            ratio.height(),
            measurement.canvas.w,
            measurement.canvas.h
        )));
    }
    let mode = deck.settings().public_reveal();
    let mut seen = BTreeSet::new();
    for page in &measurement.pages {
        let location = MeasurementLocation::page(&page.key, page.step);
        let Some(slide) = deck
            .slides()
            .iter()
            .find(|slide| slide.key().as_str() == page.key)
        else {
            return Err(location.error("unknown page key"));
        };
        let allowed = match mode {
            PublicReveal::Final => page.step == slide.reveal_steps(),
            PublicReveal::Steps => page.step <= slide.reveal_steps(),
        };
        if !allowed {
            return Err(location.error("unexpected step for public reveal mode"));
        }
        if !seen.insert((page.key.as_str(), page.step)) {
            return Err(location.error("duplicate page"));
        }
    }
    let expected_pages: Vec<_> = deck
        .slides()
        .iter()
        .flat_map(|slide| {
            let start = match mode {
                PublicReveal::Final => slide.reveal_steps(),
                PublicReveal::Steps => 0,
            };
            (start..=slide.reveal_steps()).map(move |step| (slide, step))
        })
        .collect();
    for (slide, step) in &expected_pages {
        if !seen.contains(&(slide.key().as_str(), *step)) {
            return Err(
                MeasurementLocation::page(slide.key().as_str(), *step).error("missing page")
            );
        }
    }
    let mut pages = Vec::with_capacity(expected_pages.len());
    let mut families = Vec::new();
    for ((slide, step), page) in expected_pages.into_iter().zip(&measurement.pages) {
        if page.key != slide.key().as_str() || page.step != step {
            return Err(
                MeasurementLocation::page(slide.key().as_str(), step).error(format!(
                    "page order: expected ({}, {step}), got ({}, {})",
                    slide.key().as_str(),
                    page.key,
                    page.step
                )),
            );
        }
        pages.push(validate_page(deck, slide, page, mode, &mut families)?);
    }
    Ok(ValidatedMeasurement {
        canvas: measurement.canvas,
        pages,
        families,
    })
}

fn fragment_id(slot: &str, index: usize) -> String {
    format!("{slot}:{index}")
}

fn fragment_location(
    slide: &RenderedSlide,
    step: usize,
    slot: &str,
    id: &str,
) -> MeasurementLocation {
    let line = slide.slots().get_by_str(slot).and_then(|source| {
        source
            .fragments()
            .iter()
            .enumerate()
            .find(|(index, _)| fragment_id(slot, *index) == id)
            .map(|(_, fragment)| fragment.line())
    });
    MeasurementLocation::Fragment {
        key: slide.key().as_str().into(),
        step,
        slot: slot.into(),
        fragment: id.into(),
        line,
    }
}

fn entry_visible(entry: &FootnoteEntry, step: usize, mode: PublicReveal) -> bool {
    mode == PublicReveal::Final || entry.reveal_step().is_none_or(|start| start <= step)
}

fn visible(fragment: &SourceFragment<ResolvedImagePath>, step: usize, mode: PublicReveal) -> bool {
    if let FragmentKind::Footnotes { entries } = fragment.kind() {
        return entries.iter().any(|entry| entry_visible(entry, step, mode));
    }
    mode == PublicReveal::Final || fragment.reveal_span().is_none_or(|span| span.start <= step)
}

fn validate_page<'a>(
    deck: &Deck<Rendered>,
    slide: &'a RenderedSlide,
    page: &'a MeasuredPage,
    mode: PublicReveal,
    families: &mut Vec<UsedFamily<'a>>,
) -> Result<ValidatedPage<'a>, InvalidMeasurement> {
    let key = slide.key().as_str();
    let mut seen = BTreeSet::new();
    for slot in &page.slots {
        let location = MeasurementLocation::slot(key, page.step, &slot.name);
        if slide.slots().get_by_str(&slot.name).is_none() {
            return Err(location.error("unknown slot"));
        }
        if !seen.insert(slot.name.as_str()) {
            return Err(location.error("duplicate slot"));
        }
    }
    for name in slide.slots().keys() {
        if !seen.contains(name.as_str()) {
            return Err(
                MeasurementLocation::slot(key, page.step, name.as_str()).error("missing slot")
            );
        }
    }
    let mut slots = Vec::with_capacity(page.slots.len());
    for ((name, source_slot), measured_slot) in slide.slots().iter().zip(&page.slots) {
        let name = name.as_str();
        let location = MeasurementLocation::slot(key, page.step, name);
        if measured_slot.name != name {
            return Err(location.error("slot order differs from layout declaration order"));
        }
        validate_rect(measured_slot.frame, false, "slot frame", &location)?;
        let expected: Vec<_> = source_slot
            .fragments()
            .iter()
            .enumerate()
            .filter(|(_, fragment)| visible(fragment, page.step, mode))
            .collect();
        let mut seen = BTreeSet::new();
        for fragment in &measured_slot.fragments {
            let location = fragment_location(slide, page.step, name, &fragment.id);
            if !seen.insert(fragment.id.as_str()) {
                return Err(location.error("duplicate fragment"));
            }
            if !expected
                .iter()
                .any(|(index, _)| fragment.id == fragment_id(name, *index))
            {
                return Err(location.error("unknown fragment or fragment not visible at this step"));
            }
        }
        for (index, _) in &expected {
            let id = fragment_id(name, *index);
            if !seen.contains(id.as_str()) {
                return Err(
                    fragment_location(slide, page.step, name, &id).error("missing fragment")
                );
            }
        }
        let mut fragments = Vec::with_capacity(expected.len());
        for ((index, source), measured) in expected.into_iter().zip(&measured_slot.fragments) {
            let id = fragment_id(name, index);
            let location = fragment_location(slide, page.step, name, &id);
            if measured.id != id {
                return Err(location.error("fragment order differs from retained IR"));
            }
            validate_rect(measured.rect, true, "fragment rect", &location)?;
            validate_color(measured.r#box.fill.as_ref(), &location)?;
            validate_border(measured.r#box.border.as_ref(), &location)?;
            nonnegative(measured.r#box.radius_px, "box radius", &location)?;
            for decoration in &measured.decorations {
                validate_rect(decoration.rect, true, "decoration rect", &location)?;
                validate_color(decoration.fill.as_ref(), &location)?;
                validate_border(decoration.border.as_ref(), &location)?;
                if decoration.fill.is_none() && decoration.border.is_none() {
                    return Err(location.error("decoration has neither fill nor border"));
                }
            }
            let content = validate_content(
                source,
                &measured.content,
                page.step,
                mode,
                &location,
                families,
            )?;
            fragments.push(ValidatedFragment {
                source,
                measured,
                content,
            });
        }
        slots.push(ValidatedSlot {
            measured: measured_slot,
            fragments,
        });
    }
    let page_number = if let Some(number) = &page.page_number {
        let location = MeasurementLocation::PageNumber {
            key: key.into(),
            step: page.step,
        };
        if deck.settings().page_numbers().is_none() || slide.page_number_hidden() {
            return Err(location.error("page number measured although disabled"));
        }
        validate_rect(number.rect, true, "page number rect", &location)?;
        nonempty(&number.text, "page number text", &location)?;
        let style = &number.style;
        validate_style(
            &style.font_family,
            style.size_px,
            &style.color,
            style.letter_spacing_px,
            style.highlight.as_ref(),
            &location,
        )?;
        Some(PairedPageNumber {
            measured: number,
            family: register_family(&style.font_family, &location, families),
        })
    } else {
        None
    };
    Ok(ValidatedPage {
        slide,
        step: page.step,
        slots,
        page_number,
    })
}

fn validate_content<'a>(
    source: &'a SourceFragment<ResolvedImagePath>,
    content: &'a MeasuredContent,
    step: usize,
    mode: PublicReveal,
    location: &MeasurementLocation,
    families: &mut Vec<UsedFamily<'a>>,
) -> Result<ValidatedContent<'a>, InvalidMeasurement> {
    let wrong_kind = || {
        location.error(format!(
            "incompatible content kind for {}",
            source.kind().removal_noun()
        ))
    };
    match source.kind() {
        FragmentKind::Heading { .. }
        | FragmentKind::Paragraph
        | FragmentKind::Text
        | FragmentKind::Code
        | FragmentKind::List
        | FragmentKind::Blockquote
        | FragmentKind::Footnotes { .. } => {
            let MeasuredContent::Text { paragraphs } = content else {
                return Err(wrong_kind());
            };
            if paragraphs.is_empty() {
                return Err(location.error("missing text paragraphs"));
            }
            let paired = pair_paragraphs(paragraphs, location, families)?;
            validate_list_structure(source, paragraphs, step, mode, location)?;
            let has_content = paragraphs.iter().any(|p| {
                p.runs
                    .iter()
                    .any(|r| !r.text.is_empty() || r.break_before > 0)
            });
            let empty_code =
                matches!(source.kind(), FragmentKind::Code) && source.code_text().trim().is_empty();
            if !(has_content || empty_code) {
                return Err(location.error("text payload contains no content"));
            }
            Ok(ValidatedContent::Text { paragraphs: paired })
        }
        FragmentKind::Table => {
            let MeasuredContent::Table { columns, rows } = content else {
                return Err(wrong_kind());
            };
            let mut expected_columns = 0;
            let mut expected_rows = 0;
            for event in Parser::new_ext(source.markdown(), BODY_MARKDOWN_OPTIONS) {
                match event {
                    Event::Start(Tag::Table(alignments)) => expected_columns = alignments.len(),
                    Event::Start(Tag::TableHead | Tag::TableRow) => expected_rows += 1,
                    _ => {}
                }
            }
            if columns.is_empty()
                || rows.is_empty()
                || columns.len() != expected_columns
                || rows.len() != expected_rows
            {
                return Err(location.error("table dimensions differ from retained IR"));
            }
            for &column in columns {
                positive(column, "table column width", location)?;
            }
            let mut paired_rows = Vec::with_capacity(rows.len());
            for row in rows {
                positive(row.height_px, "table row height", location)?;
                if row.cells.len() != columns.len() {
                    return Err(location.error("table row has wrong cell count"));
                }
                let mut cells = Vec::with_capacity(row.cells.len());
                for cell in &row.cells {
                    validate_rect(cell.rect, true, "cell rect", location)?;
                    for padding in [
                        cell.padding.l,
                        cell.padding.t,
                        cell.padding.r,
                        cell.padding.b,
                    ] {
                        nonnegative(padding, "cell padding", location)?;
                    }
                    validate_color(cell.fill.as_ref(), location)?;
                    for border in &cell.borders {
                        validate_border(border.as_ref(), location)?;
                    }
                    if cell
                        .paragraphs
                        .iter()
                        .any(|paragraph| paragraph.list.is_some())
                    {
                        return Err(
                            location.error("table cell paragraphs must not carry list markers")
                        );
                    }
                    cells.push(ValidatedCell {
                        measured: cell,
                        paragraphs: pair_paragraphs(&cell.paragraphs, location, families)?,
                    });
                }
                paired_rows.push(ValidatedRow {
                    measured: row,
                    cells,
                });
            }
            Ok(ValidatedContent::Table {
                columns,
                rows: paired_rows,
            })
        }
        FragmentKind::Image { src, .. } => match pptx_kind(src) {
            Some(PptxImageKind::Native(kind)) => {
                let MeasuredContent::Picture { src: measured_src } = content else {
                    return Err(wrong_kind());
                };
                if measured_src != src.as_str() {
                    return Err(location.error("picture source differs from resolved IR asset"));
                }
                Ok(ValidatedContent::Picture { src, kind })
            }
            Some(PptxImageKind::NeedsCapture) => {
                if !matches!(content, MeasuredContent::Raster {}) {
                    return Err(wrong_kind());
                }
                Ok(ValidatedContent::Raster)
            }
            None => Err(location.error("unsupported resolved image extension")),
        },
        FragmentKind::Math { .. }
        | FragmentKind::EmbedCard { .. }
        | FragmentKind::GenericEmbedCard { .. } => {
            if !matches!(content, MeasuredContent::Raster {}) {
                return Err(wrong_kind());
            }
            Ok(ValidatedContent::Raster)
        }
        FragmentKind::SlotGroup { .. } => {
            Err(location.error("unexpanded slot group in retained IR"))
        }
    }
}

#[derive(Debug)]
struct ExpectedList {
    level: usize,
    ordered: bool,
    continuation: bool,
    start_required: bool,
}

struct ListScope {
    ordered: bool,
    first: bool,
}
struct ItemScope {
    level: usize,
    ordered: bool,
    start: bool,
    paragraphs: usize,
    visible: bool,
}

/// Paragraph/block boundaries come from the same Markdown events as rendering.
/// A tight item's inline content forms one paragraph. Further blocks continue the
/// owning item; nested items have their own scopes. Breaks stay inside a paragraph.
#[derive(Default)]
struct ParagraphPlan {
    expected: Vec<Option<ExpectedList>>,
    lists: Vec<ListScope>,
    items: Vec<ItemScope>,
    active: bool,
}

impl ParagraphPlan {
    fn paragraph(&mut self) {
        if let Some(item) = self.items.last_mut() {
            if item.visible {
                self.expected.push(Some(ExpectedList {
                    level: item.level,
                    ordered: item.ordered,
                    continuation: item.paragraphs > 0,
                    start_required: item.start && item.paragraphs == 0,
                }));
            }
            item.paragraphs += 1;
        } else {
            self.expected.push(None);
        }
    }

    fn visit(&mut self, event: Event<'_>, top_level: bool, visible: bool) {
        match event {
            Event::Start(Tag::List(kind)) => {
                if self.items.last().is_some_and(|item| item.paragraphs == 0) {
                    self.paragraph();
                }
                self.active = false;
                self.lists.push(ListScope {
                    ordered: kind.is_some(),
                    first: true,
                });
            }
            Event::End(TagEnd::List(_)) => {
                self.lists.pop();
                self.active = false;
            }
            Event::Start(Tag::Item) => {
                let inherited = self.items.last().is_none_or(|item| item.visible);
                let level = self.lists.len() - 1;
                let list = self.lists.last_mut().expect("IR list item has a list");
                let item = ItemScope {
                    level,
                    ordered: list.ordered,
                    start: list.ordered && list.first,
                    paragraphs: 0,
                    visible: if top_level {
                        visible && inherited
                    } else {
                        inherited
                    },
                };
                list.first = false;
                self.items.push(item);
                self.active = false;
            }
            Event::End(TagEnd::Item) => {
                if self.items.last().is_some_and(|item| item.paragraphs == 0) {
                    self.paragraph();
                }
                self.items.pop();
                self.active = false;
            }
            Event::Start(
                Tag::Paragraph | Tag::Heading { .. } | Tag::CodeBlock(_) | Tag::TableCell,
            ) => {
                self.paragraph();
                self.active = true;
            }
            Event::End(
                TagEnd::Paragraph | TagEnd::Heading(_) | TagEnd::CodeBlock | TagEnd::TableCell,
            ) => self.active = false,
            Event::Text(_)
            | Event::Code(_)
            | Event::Html(_)
            | Event::InlineHtml(_)
            | Event::InlineMath(_)
            | Event::DisplayMath(_)
            | Event::FootnoteReference(_)
            | Event::Start(Tag::Image { .. })
            | Event::TaskListMarker(_)
                if !self.active =>
            {
                self.paragraph();
                self.active = true;
            }
            Event::Start(
                Tag::BlockQuote(_)
                | Tag::HtmlBlock
                | Tag::Table(_)
                | Tag::TableHead
                | Tag::TableRow,
            )
            | Event::End(
                TagEnd::BlockQuote(_)
                | TagEnd::HtmlBlock
                | TagEnd::Table
                | TagEnd::TableHead
                | TagEnd::TableRow,
            ) => self.active = false,
            _ => {}
        }
    }

    fn markdown(
        &mut self,
        markdown: &str,
        span: Option<RevealSpan>,
        step: usize,
        mode: PublicReveal,
    ) {
        let mut top_index = 0;
        walk_body_markdown_list_items(markdown, |event, top_level| {
            let visible = if top_level {
                let visible = mode == PublicReveal::Final
                    || span.is_none_or(|span| span.list_item_step(top_index) <= step);
                top_index += 1;
                visible
            } else {
                true
            };
            self.visit(event, top_level, visible);
        });
    }
}

fn validate_list_structure(
    source: &SourceFragment<ResolvedImagePath>,
    paragraphs: &[MeasuredParagraph],
    step: usize,
    mode: PublicReveal,
    location: &MeasurementLocation,
) -> Result<(), InvalidMeasurement> {
    let mut plan = ParagraphPlan::default();
    let label = match source.kind() {
        FragmentKind::List => {
            plan.markdown(source.markdown(), source.reveal_span(), step, mode);
            "visible list items"
        }
        FragmentKind::Blockquote => {
            plan.markdown(source.markdown(), None, step, mode);
            "blockquote paragraphs"
        }
        FragmentKind::Footnotes { entries } => {
            for (index, entry) in entries
                .iter()
                .filter(|entry| entry_visible(entry, step, mode))
                .enumerate()
            {
                let mut entry_plan = ParagraphPlan::default();
                entry_plan.lists.push(ListScope {
                    ordered: true,
                    first: false,
                });
                entry_plan.items.push(ItemScope {
                    level: 0,
                    ordered: true,
                    start: index == 0,
                    paragraphs: 0,
                    visible: true,
                });
                entry_plan.markdown(entry.markdown(), None, step, mode);
                if entry_plan.items[0].paragraphs == 0 {
                    entry_plan.paragraph();
                }
                plan.expected.extend(entry_plan.expected);
            }
            "visible footnotes"
        }
        FragmentKind::Heading { .. }
        | FragmentKind::Paragraph
        | FragmentKind::Text
        | FragmentKind::Code => {
            if paragraphs.iter().any(|paragraph| paragraph.list.is_some()) {
                return Err(location.error("non-list text paragraphs must not carry list markers"));
            }
            return Ok(());
        }
        FragmentKind::Table
        | FragmentKind::Image { .. }
        | FragmentKind::Math { .. }
        | FragmentKind::EmbedCard { .. }
        | FragmentKind::GenericEmbedCard { .. }
        | FragmentKind::SlotGroup { .. } => {
            return Err(location.error("non-text IR fragment cannot have text paragraphs"));
        }
    };
    if plan.expected.len() != paragraphs.len() {
        return Err(location.error(format!(
            "{label}: expected {} IR paragraphs, got {}",
            plan.expected.len(),
            paragraphs.len()
        )));
    }
    for (expected, paragraph) in plan.expected.iter().zip(paragraphs) {
        match (expected, &paragraph.list) {
            (None, None) => {}
            (Some(expected), Some(marker))
                if expected.level == paragraph.level
                    && expected.ordered == marker.ordered
                    && expected.continuation == marker.continuation
                    && expected.start_required == marker.start.is_some() => {}
            _ => {
                return Err(location.error(format!(
                    "{label}: list marker, level, continuation or list start differs from IR"
                )))
            }
        }
    }
    Ok(())
}

fn validate_rect(
    rect: Rect,
    content: bool,
    label: &str,
    location: &MeasurementLocation,
) -> Result<(), InvalidMeasurement> {
    if [rect.x, rect.y, rect.w, rect.h]
        .iter()
        .any(|value| !value.is_finite())
    {
        return Err(location.error(format!("{label} coordinates must be finite")));
    }
    if rect.w < 0.0 || rect.h < 0.0 || (content && (rect.w == 0.0 || rect.h == 0.0)) {
        return Err(location.error(format!(
            "{label} size must be {}",
            if content { "positive" } else { "nonnegative" }
        )));
    }
    Ok(())
}

fn nonnegative(
    value: f64,
    label: &str,
    location: &MeasurementLocation,
) -> Result<(), InvalidMeasurement> {
    if !value.is_finite() || value < 0.0 {
        return Err(location.error(format!("{label} must be finite and nonnegative")));
    }
    Ok(())
}

fn positive(
    value: f64,
    label: &str,
    location: &MeasurementLocation,
) -> Result<(), InvalidMeasurement> {
    if !value.is_finite() || value <= 0.0 {
        return Err(location.error(format!("{label} must be finite and positive")));
    }
    Ok(())
}

fn nonempty(
    value: &str,
    label: &str,
    location: &MeasurementLocation,
) -> Result<(), InvalidMeasurement> {
    if value.trim().is_empty() {
        return Err(location.error(format!("{label} must not be empty")));
    }
    Ok(())
}

fn validate_optional_text(
    value: Option<&str>,
    label: &str,
    location: &MeasurementLocation,
) -> Result<(), InvalidMeasurement> {
    if let Some(value) = value {
        nonempty(value, label, location)?;
    }
    Ok(())
}

fn validate_border(
    border: Option<&MeasuredBorder>,
    location: &MeasurementLocation,
) -> Result<(), InvalidMeasurement> {
    if let Some(border) = border {
        positive(border.width_px, "border width", location)?;
        validate_color(Some(&border.color), location)?;
    }
    Ok(())
}

fn validate_paragraphs(
    paragraphs: &[MeasuredParagraph],
    location: &MeasurementLocation,
) -> Result<(), InvalidMeasurement> {
    for paragraph in paragraphs {
        nonnegative(
            paragraph.space_before_px,
            "paragraph space before",
            location,
        )?;
        positive(paragraph.line_pitch_px, "paragraph line pitch", location)?;
        if let Some(marker) = &paragraph.list {
            if marker.start.is_some() && (!marker.ordered || marker.continuation) {
                return Err(location.error("list start requires an ordered, non-continuation item"));
            }
        }
        for run in &paragraph.runs {
            validate_style(
                &run.font_family,
                run.size_px,
                &run.color,
                run.letter_spacing_px,
                run.highlight.as_ref(),
                location,
            )?;
            validate_optional_text(run.href.as_deref(), "run href", location)?;
        }
    }
    Ok(())
}

fn validate_style(
    family: &str,
    size: f64,
    color: &MeasuredColor,
    letter_spacing: f64,
    highlight: Option<&MeasuredColor>,
    location: &MeasurementLocation,
) -> Result<(), InvalidMeasurement> {
    nonempty(family, "computed font family", location)?;
    validate_color(Some(color), location)?;
    positive(size, "run font size", location)?;
    if !letter_spacing.is_finite() {
        return Err(location.error("letter spacing must be finite"));
    }
    validate_color(highlight, location)
}

fn register_family<'a>(
    name: &'a str,
    location: &MeasurementLocation,
    families: &mut Vec<UsedFamily<'a>>,
) -> usize {
    if let Some(index) = families.iter().position(|family| family.name == name) {
        return index;
    }
    let index = families.len();
    families.push(UsedFamily {
        name,
        location: location.clone(),
    });
    index
}

fn pair_paragraphs<'a>(
    paragraphs: &'a [MeasuredParagraph],
    location: &MeasurementLocation,
    families: &mut Vec<UsedFamily<'a>>,
) -> Result<Vec<ValidatedParagraph<'a>>, InvalidMeasurement> {
    validate_paragraphs(paragraphs, location)?;
    Ok(paragraphs
        .iter()
        .map(|measured| {
            let runs = measured
                .runs
                .iter()
                .map(|run| PairedRun {
                    measured: run,
                    family: register_family(&run.font_family, location, families),
                })
                .collect();
            ValidatedParagraph { measured, runs }
        })
        .collect())
}

fn validate_color(
    color: Option<&MeasuredColor>,
    location: &MeasurementLocation,
) -> Result<(), InvalidMeasurement> {
    if let Some(color) = color {
        if !color.a.is_finite() || !(0.0..=1.0).contains(&color.a) {
            return Err(location.error("color alpha must be finite and within 0..=1"));
        }
    }
    Ok(())
}
