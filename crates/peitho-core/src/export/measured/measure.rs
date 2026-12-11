//! The untrusted browser measurement contract and the IR totality boundary.

use std::{collections::BTreeSet, fmt};

use pulldown_cmark::{Event, Parser, Tag, TagEnd};
use serde::{Deserialize, Deserializer, Serialize};

use crate::{
    domain::{
        FootnoteEntry, FragmentKind, RenderedSlide, ResolvedImagePath, RevealSpan, SlotName,
        SourceFragment,
    },
    phase::{CheckedSlot, Deck, PublicReveal, Rendered},
    render::{drop_html_comment_event, walk_body_markdown_list_items, BODY_MARKDOWN_OPTIONS},
};

use {
    super::{
        capture::{CaptureDiagnostic, DiagnosticKind},
        export_image_kind,
        links::{classify_link, LinkTarget},
        ExportImageKind, TEXT_END_TOLERANCE_PX,
    },
    crate::export::measured::design::BulletStart,
};

/// The sole page-position authority for the private document and its validator.
pub(crate) fn measurement_pages(
    deck: &Deck<Rendered>,
) -> impl Iterator<Item = (&RenderedSlide, usize)> {
    let mode = deck.settings().public_reveal();
    deck.slides().iter().flat_map(move |slide| {
        let start = match mode {
            PublicReveal::Final => slide.reveal_steps(),
            PublicReveal::Steps => 0,
        };
        (start..=slide.reveal_steps()).map(move |step| (slide, step))
    })
}

/// Declaration order and ordinary-render deletion, shared by metadata and
/// totality validation. Reveal-hidden fragments never make a slot empty here.
pub(crate) fn measurement_slots(
    slide: &RenderedSlide,
) -> impl Iterator<Item = (&SlotName, &CheckedSlot<ResolvedImagePath>, bool)> {
    slide
        .slots()
        .iter()
        .map(|(name, source)| (name, source, source.fragments().is_empty()))
}

/// Assign identities before visibility filtering, in retained checked-slot order.
/// Both rendering and validation must consume this walker, never enumerate anew.
pub(crate) fn measurement_fragments<'a>(
    name: &'a SlotName,
    slot: &'a CheckedSlot<ResolvedImagePath>,
) -> impl ExactSizeIterator<Item = (String, &'a SourceFragment<ResolvedImagePath>)> + 'a {
    slot.fragments()
        .iter()
        .enumerate()
        .map(move |(index, fragment)| (format!("{}:{index}", name.as_str()), fragment))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ContentKind<'a> {
    Text,
    Table,
    Picture {
        src: &'a ResolvedImagePath,
        alt: &'a str,
    },
    Raster {
        reason: Option<FragmentRasterReason>,
    },
}

/// The renderer's raster marks and the validator's wire-kind checks share this
/// exhaustive IR classification, including the export image-format accessor.
pub(crate) fn measurement_content_kind(
    source: &SourceFragment<ResolvedImagePath>,
) -> Result<ContentKind<'_>, &'static str> {
    match source.kind() {
        FragmentKind::Heading { .. }
        | FragmentKind::Paragraph
        | FragmentKind::Text
        | FragmentKind::Code => Ok(ContentKind::Text),
        // parse_slide's footnote_capture event whitelist rejects Html/InlineHtml/Rule.
        FragmentKind::Footnotes { .. } => Ok(ContentKind::Text),
        FragmentKind::List | FragmentKind::Blockquote => {
            let mut in_comment = false;
            for event in Parser::new_ext(source.markdown(), BODY_MARKDOWN_OPTIONS) {
                if drop_html_comment_event(&event, &mut in_comment) {
                    continue;
                }
                let reason = match event {
                    Event::Html(_) | Event::InlineHtml(_) => {
                        Some(FragmentRasterReason::RawHtmlInContainer)
                    }
                    Event::Rule => Some(FragmentRasterReason::ThematicBreakInContainer),
                    _ => None,
                };
                if let Some(reason) = reason {
                    return Ok(ContentKind::Raster {
                        reason: Some(reason),
                    });
                }
            }
            Ok(ContentKind::Text)
        }
        FragmentKind::Table => Ok(ContentKind::Table),
        FragmentKind::Image { src, alt } => match export_image_kind(src) {
            Some(ExportImageKind::Native) => Ok(ContentKind::Picture { src, alt }),
            Some(ExportImageKind::NeedsCapture { reason }) => Ok(ContentKind::Raster {
                reason: Some(reason),
            }),
            Some(ExportImageKind::ConvertFormat) => Ok(ContentKind::Raster { reason: None }),
            None => Err("unsupported resolved image extension"),
        },
        FragmentKind::Math { .. }
        | FragmentKind::EmbedCard { .. }
        | FragmentKind::GenericEmbedCard { .. } => Ok(ContentKind::Raster { reason: None }),
        FragmentKind::SlotGroup { .. } => Err("unexpanded slot group in retained IR"),
    }
}

// Nullable fields are still required on the wire. Missing data must not turn
// into an implicit default, including for Option<T>.
pub(crate) fn required_option<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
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
pub struct ExportMeasurement {
    pub canvas: ExportCanvas,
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
pub struct ExportCanvas {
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
    /// Computed slide-root text metrics, even when the page has no text runs.
    pub root_style: MeasuredRootStyle,
    /// Explicit null when no root pseudo-element measurement exists. Report only
    /// the slide root's pseudo-element when that root has data-peitho-page-number;
    /// a decorative pseudo-element elsewhere is a measurement error.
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
    /// The content box of the slot element, or of its nearest ancestor that
    /// generates a box with positive content extent (excluding border and
    /// padding). Inline slots start at their block ancestor, regardless of the
    /// span's box. Skip boxless and zero-extent candidates inside the slide.
    /// For text-accepting slots (all accepts except image), also skip
    /// content-sized candidates. The slide is the last resort and is never
    /// content-sized for this purpose.
    /// Only IR-empty slots deleted by ordinary rendering have an explicit null;
    /// reveal-hidden fragments do not remove a slot's layout-determined frame.
    /// Non-null frames must be finite, with strictly positive width and height.
    #[serde(deserialize_with = "required_option")]
    pub frame: Option<Rect>,
    /// Exactly the visible IR fragments in IR order, with stable `<slot>:<n>` ids.
    pub fragments: Vec<MeasuredFragment>,
    /// One capture rooted at the inline slot element. Its present fragments
    /// carry SlotRaster or Hidden, never independently drawable content.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(any(test, feature = "ts-bindings"), ts(optional))]
    pub raster: Option<MeasuredSlotRaster>,
}

#[cfg_attr(any(test, feature = "ts-bindings"), derive(ts_rs::TS))]
#[cfg_attr(
    any(test, feature = "ts-bindings"),
    ts(export, export_to = "../../bindings/")
)]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MeasuredSlotRaster {
    pub rect: Rect,
    pub reasons: Vec<SlotRasterReason>,
}

#[cfg_attr(any(test, feature = "ts-bindings"), derive(ts_rs::TS))]
#[cfg_attr(
    any(test, feature = "ts-bindings"),
    ts(export, export_to = "../../bindings/")
)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, PartialOrd, Ord)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SlotRasterReason {
    pub fragment: String,
    pub reason: FragmentRasterReason,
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
    /// Explicit null for a fragment without a visible box. Non-null geometry
    /// must be finite with strictly positive width and height. A visible fragment
    /// requires a rect for native or raster content. Hidden content carries no
    /// shape; text-less frameless text retains its legacy offset-free state. Native pictures use their
    /// painted replaced-content rect after object-fit/object-position and clipping.
    /// Native tables use the union of their cell rects (the cell grid), whose
    /// edges centre the cell borders, excluding collapsed half-border outsets.
    /// The page checks the table box's permitted collapsed-border slack and
    /// keeps DOM border boxes privately for capture paint ownership and guards.
    /// Other element roots use the union of their border boxes. Range fragments keep
    /// glyph bounds horizontally and exact line-box extents vertically, measured
    /// by temporary out-of-flow START/END probes at direct-child segment edges
    /// inside the Range boundary comments. START selects its probe line's top
    /// or the next line's top by glyph membership, as defined on spaceBeforePx.
    /// Nested boundary comments are rejected. Inline geometry the native model
    /// cannot carry is classified as raster before native measurement.
    /// A Range with no content text and no positive box has a null rect.
    /// A null rect requires an empty box: null fill/border, zero radius, shape ownership.
    /// Content is Hidden, or Text with no paragraphs and textEndPx = 0. The
    /// validator retains IR-empty text as FramelessText and treats retained
    /// text emptied by the layout as Hidden.
    #[serde(deserialize_with = "required_option")]
    pub rect: Option<Rect>,
    pub r#box: BoxStyle,
    pub content: MeasuredContent,
    /// Each decoration belongs only to this fragment, never to its slot.
    /// Must be empty when rect is null.
    pub decorations: Vec<MeasuredDecoration>,
}

/// Finite CSS-pixel geometry relative to the slide. Offsets may be negative.
/// Cell, decoration, page-number, non-null fragment and slot rectangles require
/// strictly positive width and height. Absence is always explicit null, never a
/// zero rectangle.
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
/// data. The page may also classify unsupported image clips or table CSS as Raster.
/// Empty IR cells in top-level tables may have zero paragraphs. Cells nested in
/// a list or blockquote always contribute exactly one paragraph each, even when empty.
pub enum MeasuredContent {
    Text {
        /// Distance from the fragment rect's top to the last paragraph's last
        /// line-box bottom, measured by the paragraph-end probe. Zero for no
        /// paragraphs or no visible box. A frameless fragment must report no
        /// paragraphs and textEndPx = 0. Validation retains IR-empty text as
        /// FramelessText; retained text emptied by the layout becomes Hidden.
        /// Otherwise finite and at least the sum of gaps
        /// and minimum text-bearing line extents, within one Chrome layout unit.
        #[serde(rename = "textEndPx")]
        text_end_px: f64,
        /// A framed code block is exactly one paragraph (even when blank), with lines
        /// separated by runs using breakBefore, not newline characters in text.
        /// A code title adds exactly one preceding paragraph, title first.
        /// Framed Heading/Paragraph/Text fragments each report exactly one paragraph.
        /// Framed empty list items report one zero-run paragraph; a bare blockquote
        /// has no inner paragraphs.
        /// Preserve visible content; omit future list items and footnotes.
        paragraphs: Vec<MeasuredParagraph>,
    },
    Table {
        /// The fragment rect is the cell grid, never the table's border box.
        /// Finite, strictly positive widths, one per retained IR column.
        columns: Vec<f64>,
        /// Exactly the retained IR rows, including the header row.
        rows: Vec<MeasuredRow>,
    },
    Picture {
        /// Exactly the retained resolved `assets/<hash>-<name>` string.
        /// Only native PNG/JPEG/GIF images are pictures; capture formats use Raster.
        src: String,
        // Effective CSS opacity, including ancestors. Raster PNG pixels
        // already contain opacity and must not receive it again at emission.
        opacity: f64,
        #[serde(deserialize_with = "required_option")]
        crop: Option<MeasuredSourceCrop>,
        #[serde(rename = "cornerRadius")]
        corner_radius: MeasuredCornerRadius,
    },
    /// Present in the page, with no glyph or embedded ink. Layout box paint
    /// remains background-owned, even when CSS removes all text ink.
    /// Requires a null rect, no box paint and no decorations. Reveal-hidden
    /// fragments are omitted from the page instead.
    Hidden,
    /// Paint belongs to MeasuredSlot.raster; no per-fragment geometry or capture.
    SlotRaster,
    /// Required captures or unsupported native geometry.
    /// No embedded image data. Native IR kinds require one typed reason.
    /// Only IR captures (math, embeds and converted images) omit the reason.
    Raster {
        #[serde(default, skip_serializing_if = "Option::is_none", rename = "reason")]
        #[cfg_attr(any(test, feature = "ts-bindings"), ts(optional))]
        reason: Option<RasterReason>,
    },
}

/// A raster has exactly one explanation, so table and fragment reasons cannot
/// be combined or silently preferred over one another.
#[cfg_attr(any(test, feature = "ts-bindings"), derive(ts_rs::TS))]
#[cfg_attr(
    any(test, feature = "ts-bindings"),
    ts(export, export_to = "../../bindings/")
)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, PartialOrd, Ord)]
#[serde(
    tag = "kind",
    content = "reason",
    rename_all = "camelCase",
    deny_unknown_fields
)]
pub enum RasterReason {
    Table(TableRasterReason),
    Fragment(FragmentRasterReason),
}

/// The page's single table classifier retains why native DrawingML is insufficient.
#[cfg_attr(any(test, feature = "ts-bindings"), derive(ts_rs::TS))]
#[cfg_attr(
    any(test, feature = "ts-bindings"),
    ts(export, export_to = "../../bindings/")
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, PartialOrd, Ord)]
#[serde(rename_all = "camelCase")]
pub enum TableRasterReason {
    NonTilingCells,
    ClippedOrTransformed,
    ConflictingCellBorders,
    SeparateCellBorders,
    UnsupportedCellBorders,
}

/// A source or DOM inspection decision. Validation restricts each reason to its applicable
/// retained content kinds; a reason never changes the IR fragment identity.
#[cfg_attr(any(test, feature = "ts-bindings"), derive(ts_rs::TS))]
#[cfg_attr(
    any(test, feature = "ts-bindings"),
    ts(export, export_to = "../../bindings/")
)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, PartialOrd, Ord)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum FragmentRasterReason {
    EmbeddedElement { tag: String },
    UnseparableMarkerPaint,
    NonLeftListMarker,
    MultipleCellParagraphs,
    TextLeavingCell,
    RightToLeft,
    UnsupportedAlignment { value: String },
    TextAlignLast { value: String },
    PartiallyHidden,
    FlexOrGrid,
    MultiColumn,
    NonStackedParagraphs,
    FirstParagraphAboveBox,
    InlineMidLineWrap,
    AmbiguousInlineStart,
    InlineProbeRewrap,
    UnrepresentableInlineContent,
    RawHtmlInContainer,
    ThematicBreakInContainer,
    BoxlessRoot,
    NoGlyphInk,
    ZeroLineExtent,
    UnsupportedPicturePainting,
    UnsupportedPictureGeometry { property: String, value: String },
    ExifOrientation,
    UnreliableImageOrientation,
}

/// Fractions of the uncropped source image, checked together by validation.
#[cfg_attr(any(test, feature = "ts-bindings"), derive(ts_rs::TS))]
#[cfg_attr(
    any(test, feature = "ts-bindings"),
    ts(export, export_to = "../../bindings/")
)]
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MeasuredSourceCrop {
    pub l: f64,
    pub t: f64,
    pub r: f64,
    pub b: f64,
}

/// The page-resolved circular radius of the image's content clip, in CSS px.
#[cfg_attr(any(test, feature = "ts-bindings"), derive(ts_rs::TS))]
#[cfg_attr(
    any(test, feature = "ts-bindings"),
    ts(export, export_to = "../../bindings/")
)]
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MeasuredCornerRadius {
    pub px: f64,
}

/// A crop with four finite source fractions and a positive remaining image.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ValidatedSourceCrop(MeasuredSourceCrop);
impl ValidatedSourceCrop {
    pub fn fractions(self) -> [f64; 4] {
        let c = self.0;
        [c.l, c.t, c.r, c.b]
    }
    fn new(
        crop: MeasuredSourceCrop,
        location: &MeasurementLocation,
    ) -> Result<Self, InvalidMeasurement> {
        if [crop.l, crop.t, crop.r, crop.b]
            .iter()
            .any(|v| !v.is_finite() || !(0.0..1.0).contains(v))
            || crop.l + crop.r >= 1.0
            || crop.t + crop.b >= 1.0
        {
            return Err(
                location.error("picture crop fractions must be in [0,1), with l+r<1 and t+b<1")
            );
        }
        Ok(Self(crop))
    }
}

#[cfg_attr(any(test, feature = "ts-bindings"), derive(ts_rs::TS))]
#[cfg_attr(
    any(test, feature = "ts-bindings"),
    ts(export, export_to = "../../bindings/")
)]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
/// A zero-run, non-continuation list paragraph immediately followed by a
/// deeper-level paragraph occupies no line; later gaps are measured from the
/// end of the previous paragraph's box, which for such a paragraph is its start.
pub struct MeasuredParagraph {
    pub align: TextAlign,
    /// True when Range text geometry has more distinct line positions than
    /// one plus the runs' forced breakBefore total. Uncertain geometry is true.
    /// Required on every paragraph, including table cells and empty paragraphs.
    pub soft_wrapped: bool,
    /// Zero for non-list paragraphs; otherwise zero-based list nesting depth,
    /// retained even beyond DrawingML's nine levels.
    /// Each visible footnote entry starts a level-0, non-continuation list paragraph;
    /// further paragraphs in that entry are continuations.
    pub level: usize,
    /// Explicit null for non-list paragraphs. List items, continuations and
    /// footnotes follow the visible IR paragraph structure; extra paragraphs
    /// cannot be reported as continuations.
    #[serde(deserialize_with = "required_option")]
    pub list: Option<ListMarker>,
    /// Finite signed CSS-pixel distance from the text body box's left edge to
    /// the paragraph's block container content-left, excluding its list marker.
    /// The body box is MeasuredSlot.frame for slot text, or the cell rect inset
    /// only by its padding for a cell (so borders remain in paragraph margins).
    /// Inline-slot ranges use their block container's actual content-left.
    /// Blockquote/list padding is included. A negative margin extends the shared shape left;
    /// list hanging is part of the same extension. First-line displacement is
    /// reported separately in displacement, including CSS text-indent.
    pub margin_left_px: f64,
    /// Finite signed CSS-pixel distance from the paragraph's block container
    /// content-right to the text body box's right edge, measured unconditionally.
    /// Negative values extend the shared shape right. Derivation widens unwrapped
    /// columns without moving their alignment anchor; marL/marR use extended edges.
    pub margin_right_px: f64,
    /// Nonzero displacement of exported text within its original column.
    /// Absent within one Chrome layout unit; omission preserves existing bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(any(test, feature = "ts-bindings"), ts(optional))]
    pub displacement: Option<ParagraphDisplacement>,
    /// Finite and nonnegative, in CSS pixels. For the first paragraph, distance
    /// from the fragment rect's top (for a cell, rect.y + padding.t) to its
    /// first line-box top. Cells use the rect inset only by reported padding,
    /// so a border remains in this offset. For later paragraphs, distance from
    /// the previous paragraph's line-box end to this paragraph's first line-box
    /// top. Non-empty paragraphs use exact line-box extents measured by temporary
    /// zero-size absolute probes. An inline START probe reads T; a block START
    /// probe reads B. T is the top of the START probes' line. B is the bottom of
    /// that line when in-flow content precedes the probes on it, otherwise that
    /// line's top (B == T). Either the first glyph shares the probes' line
    /// (start = T) or it is on the next line, whose top is B (start = B).
    /// Prefer the first ordinary glyph, otherwise the DOM-first glyph. For a
    /// Range with B - T > 0.5 whose DOM-first glyph is excluded, require an
    /// ordinary glyph and agreement between their midpoint comparisons with B.
    /// Missing ordinary glyphs or disagreement are named shifted-inline
    /// ambiguity errors. When B - T <= 0.5, start remains T. For midpoint m,
    /// start = (m < B || B - T <= 0.5) ? T : B.
    /// Vertical positions come from probes, not glyph ink.
    /// A block END probe reads the last line's bottom. Probes add no wrap
    /// opportunities and sit at direct-child segment edges in the container
    /// directly holding inline content; block children are descended into
    /// uniformly, even under pre, headings or cells. They never modify text
    /// nodes and measure blank final lines too. Nested Range markers, mid-line
    /// Ranges that wrap without a measured first-line indent (B - T > 0.5 and
    /// m < B), unrendered probes, direct flex/grid text, columns on the
    /// container/ancestors below the slide root,
    /// inverted extents, changes to content rect count/top/height (ignoring
    /// zero-size probe rects), root top/height or slide scrollHeight are errors.
    /// Kerning across inline-slot probe edges may shift glyphs horizontally;
    /// the fragment's horizontal glyph bounds use rects captured before insertion.
    /// Paragraph column margins always use the block container's content box.
    /// Empty element paragraphs use their content-box start/end, except the
    /// zero-height list parent described above. Only when subtracting a cell's
    /// padding-inset origin, offsets in (-1/32, 0) px are reported as zero:
    /// Chrome 158 rounds computed padding to 8.8px for layout using 8.796875px.
    /// Outside cells, a first line above the fragment rect rasterizes the fragment
    /// with FirstParagraphAboveBox; subsequent negative gaps use NonStackedParagraphs.
    /// All other gaps pass through unchanged; negative wire values fail validation.
    pub space_before_px: f64,
    /// Finite and strictly positive for every paragraph. Exact line-box extent
    /// measured by out-of-flow probes, divided by glyph-rect line count.
    /// Ordinary glyphs are grouped first. Rects under positioned, transformed,
    /// non-inline or non-baseline inline ancestors add line groups only when
    /// their vertical midpoints fall outside every ordinary group's vertical
    /// span; when no ordinary glyphs exist, these rects alone supply the count.
    /// Paragraphs with no content text use computed/probed line height while
    /// occupying their content height, except a zero-height list parent. Glyph
    /// rects supply line count and START membership, never vertical positions
    /// or font metrics.
    pub line_pitch_px: f64,
    /// If this paragraph's visible IR contains non-whitespace text/code or a
    /// rendered footnote reference, report at least one run with non-empty text.
    /// Each paragraph is checked independently, including code titles and table
    /// cells. Truly empty IR paragraphs, such as empty list items or blank code,
    /// may have zero runs.
    pub runs: Vec<MeasuredRun>,
}

#[cfg_attr(any(test, feature = "ts-bindings"), derive(ts_rs::TS))]
#[cfg_attr(
    any(test, feature = "ts-bindings"),
    ts(export, export_to = "../../bindings/")
)]
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum ParagraphDisplacement {
    /// Positive distance from a left-aligned column to its first exported glyph.
    /// A native list marker cannot share this indent.
    FirstLineIndent { px: f64 },
    /// Signed shift of a single unwrapped center/right line's alignment anchor.
    /// The width is mandatory so validation can recheck both column edges.
    AlignmentShift {
        px: f64,
        #[serde(rename = "lineWidthPx")]
        line_width_px: f64,
    },
}

#[derive(Clone, Copy, Debug)]
pub struct FirstLineIndentPx(f64);
impl FirstLineIndentPx {
    pub fn get(self) -> f64 {
        self.0
    }
}

#[derive(Clone, Copy, Debug)]
pub struct AlignmentShiftPx(f64);
impl AlignmentShiftPx {
    pub fn get(self) -> f64 {
        self.0
    }
}

#[derive(Clone, Copy, Debug)]
pub enum AlignmentShiftAnchor {
    Center,
    Right,
}

#[derive(Clone, Copy, Debug)]
pub enum ValidatedParagraphDisplacement {
    FirstLineIndent(FirstLineIndentPx),
    AlignmentShift {
        px: AlignmentShiftPx,
        anchor: AlignmentShiftAnchor,
    },
}

#[cfg_attr(any(test, feature = "ts-bindings"), derive(ts_rs::TS))]
#[cfg_attr(
    any(test, feature = "ts-bindings"),
    ts(export, export_to = "../../bindings/")
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
/// Physical alignment only. The TS measurer resolves CSS start/end to left/right
/// and rejects right-to-left paragraphs; direction is not on the wire.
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
    pub style: MeasuredRunStyle,
    /// Explicit null or the href attribute verbatim, including an empty string,
    /// relative references and fragment links.
    #[serde(deserialize_with = "required_option")]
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
    /// Computed -webkit-text-fill-color (resolving currentcolor), normalized to sRGB.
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
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MeasuredRootStyle {
    pub style: MeasuredRunStyle,
    pub line_pitch_px: f64,
    pub align: TextAlign,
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

/// Supported CSS marker style and measured text fill, recreated with the paragraph
/// font. Differing marker fonts stay background-owned. None is background-owned
/// (or absent) and cannot carry a colour. Number styles use the default period suffix.
#[cfg_attr(any(test, feature = "ts-bindings"), derive(ts_rs::TS))]
#[cfg_attr(
    any(test, feature = "ts-bindings"),
    ts(export, export_to = "../../bindings/")
)]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "style", rename_all = "kebab-case", deny_unknown_fields)]
pub enum ListMarkerKind {
    // An empty struct variant is intentional: serde ignores extra fields on
    // internally tagged unit variants, even with deny_unknown_fields.
    None {},
    Disc { color: MeasuredColor },
    Circle { color: MeasuredColor },
    Square { color: MeasuredColor },
    Decimal { color: MeasuredColor },
    LowerAlpha { color: MeasuredColor },
    UpperAlpha { color: MeasuredColor },
    LowerRoman { color: MeasuredColor },
    UpperRoman { color: MeasuredColor },
}

impl ListMarkerKind {
    fn numbered(&self) -> bool {
        self.ordinal_range().is_some()
    }

    pub(crate) fn ordinal_range(&self) -> Option<std::ops::RangeInclusive<u64>> {
        match self {
            Self::Decimal { .. } => {
                let range = BulletStart::range();
                Some(u64::from(*range.start())..=u64::from(*range.end()))
            }
            // CSS continues aa, ab beyond z. This cap is conservative until
            // the alpha scheme beyond z has been measured in PowerPoint.
            Self::LowerAlpha { .. } | Self::UpperAlpha { .. } => Some(1..=26),
            Self::LowerRoman { .. } | Self::UpperRoman { .. } => Some(1..=3999),
            Self::None {} | Self::Disc { .. } | Self::Circle { .. } | Self::Square { .. } => None,
        }
    }

    fn color(&self) -> Option<&MeasuredColor> {
        match self {
            Self::None {} => None,
            Self::Disc { color }
            | Self::Circle { color }
            | Self::Square { color }
            | Self::Decimal { color }
            | Self::LowerAlpha { color }
            | Self::UpperAlpha { color }
            | Self::LowerRoman { color }
            | Self::UpperRoman { color } => Some(color),
        }
    }
}

#[cfg_attr(any(test, feature = "ts-bindings"), derive(ts_rs::TS))]
#[cfg_attr(
    any(test, feature = "ts-bindings"),
    ts(export, export_to = "../../bindings/")
)]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ListMarker {
    /// Rendered ordinal, required on the first numbered item of every rendered
    /// list, including each IR list fragment even when the renderer joined it
    /// to the previous fragment's `<ol>`. No OOXML clamping; the ordinal is not
    /// checked against the Markdown start, and footnotes may start at a later
    /// visible entry. Numbering restarts after a background-owned/bullet item or style change
    /// with that next native item's actual ordinal. Other numbered items, bullet
    /// items, continuation paragraphs and style none carry explicit null.
    /// The page retains unsupported ordinals as style none and keeps their
    /// glyphs in the background. Every native ordinal, including later items,
    /// must remain in the marker's supported range.
    #[serde(deserialize_with = "required_option")]
    #[cfg_attr(any(test, feature = "ts-bindings"), ts(type = "number | null"))]
    pub start: Option<u64>,
    /// Further IR paragraphs/blocks in the same item have no new bullet and
    /// retain that item's level. Every list paragraph has a marker; the first
    /// paragraph of an item is not a continuation. Breaks within a block,
    /// including code-block newlines, use counted breaks within its paragraph.
    pub continuation: bool,
    /// Finite and nonnegative, in CSS pixels. Used inline-start padding of the
    /// item's own ul/ol container; continuations repeat their owning item's
    /// value, and footnote entries use their list container.
    /// This is not a measured marker position: margin-based list indents are
    /// approximated. Inside-positioned or non-left-aligned markers stay background-owned.
    /// Relative to the text body
    /// box's left edge, the marker sits at marginLeftPx - hangingPx. The builder
    /// extends the shared shape left of that box by max(0, max of hangingPx -
    /// marginLeftPx over paragraphs with native markers). Continuations and
    /// marker-none paragraphs do not contribute marker hanging.
    pub hanging_px: f64,
    pub marker: ListMarkerKind,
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
    /// Solid borders in left, top, right, bottom order. Facing native cell borders
    /// must be equal when both are present; either or both may be None.
    /// Derivation resolves both sides to the same border.
    pub borders: [Option<MeasuredBorder>; 4],
    /// Top-level table cells have at most one paragraph. Non-whitespace IR text,
    /// code or a rendered footnote reference requires one; other cells may report zero.
    /// A cell nested in a list/blockquote always contributes exactly one
    /// paragraph in Text content, following its container's list ownership.
    /// The top-level cell paragraphs here have level 0 and null list markers.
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
    /// Finite and nonnegative, in CSS pixels.
    pub radius_px: f64,
}

#[cfg_attr(any(test, feature = "ts-bindings"), derive(ts_rs::TS))]
#[cfg_attr(
    any(test, feature = "ts-bindings"),
    ts(export, export_to = "../../bindings/")
)]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MeasuredPageNumber {
    /// Pseudo-element content box, excluding its padding and borders.
    pub rect: Rect,
    /// Exact attr(page-number) boundary measured by the page.
    pub text: MeasuredPageNumberText,
    pub style: MeasuredRunStyle,
    pub align: TextAlign,
    pub line_pitch_px: f64,
    /// True when the text, laid out without soft wraps, is wider than the content box
    /// (so Chrome wrapped it, or one unbreakable line overflows); false when the theme forbids wrapping.
    pub soft_wrapped: bool,
}

#[cfg_attr(any(test, feature = "ts-bindings"), derive(ts_rs::TS))]
#[cfg_attr(
    any(test, feature = "ts-bindings"),
    ts(export, export_to = "../../bindings/")
)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MeasuredPageNumberText {
    pub prefix: String,
    pub number: String,
    /// Includes any literal page total; PowerPoint has no total-pages field.
    pub suffix: String,
}

impl MeasuredPageNumberText {
    pub(crate) fn plain_text(&self) -> String {
        format!("{}{}{}", self.prefix, self.number, self.suffix)
    }
}

/// Exporter-side font resolution, bound to the exact set of used CSS family lists.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FontResolution {
    pub css_family: String,
    pub latin: ResolvedFont,
    pub east_asian: Option<ResolvedFont>,
}

pub use super::font_names::ResolvedFont;

/// Only fragment locations have an IR source line; unknown fragment ids have none.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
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
    NotesBody {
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
    pub(crate) fn page(key: &str, step: usize) -> Self {
        Self::Page {
            key: key.into(),
            step,
        }
    }

    pub(crate) fn slot(key: &str, step: usize, slot: &str) -> Self {
        Self::Slot {
            key: key.into(),
            step,
            slot: slot.into(),
        }
    }

    pub(crate) fn notes_body(key: &str, step: usize) -> Self {
        Self::NotesBody {
            key: key.into(),
            step,
        }
    }

    pub(crate) fn error(&self, message: impl Into<String>) -> InvalidMeasurement {
        InvalidMeasurement {
            location: self.clone(),
            message: message.into(),
            help: None,
        }
    }
}

impl fmt::Display for MeasurementLocation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Deck => f.write_str("deck"),
            Self::Page { key, step } => write!(f, "slide '{key}' step {step}"),
            Self::PageNumber { key, step } => write!(f, "slide '{key}' step {step}, page number"),
            Self::NotesBody { key, step } => write!(f, "slide '{key}' step {step}, speaker notes"),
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
    pub help: Option<String>,
}

impl InvalidMeasurement {
    pub(crate) fn with_help(mut self, help: impl Into<String>) -> Self {
        self.help = Some(help.into());
        self
    }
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
/// Metadata accessors keep raw wire containers private so every run's link comes
/// only from its stored classification.
#[derive(Debug)]
pub struct ValidatedMeasurement<'a, R = (), B = ()> {
    canvas: ExportCanvas,
    pages: Vec<ValidatedPage<'a, R, B>>,
    families: Vec<UsedFamily<'a>>,
}

#[derive(Debug)]
pub struct ValidatedPage<'a, R = (), B = ()> {
    slide: &'a RenderedSlide,
    step: usize,
    slots: Vec<ValidatedSlot<'a, R>>,
    page_number: Option<PairedPageNumber<'a>>,
    page_number_enabled: bool,
    root_style: PairedRootStyle<'a>,
    background_key: B,
}

impl<'a, R, B> ValidatedPage<'a, R, B> {
    pub fn slide(&self) -> &'a RenderedSlide {
        self.slide
    }
    pub fn step(&self) -> usize {
        self.step
    }
    pub fn slots(&self) -> impl ExactSizeIterator<Item = &ValidatedSlot<'a, R>> {
        self.slots.iter()
    }
    pub fn page_number(&self) -> Option<&'a MeasuredPageNumber> {
        self.page_number.as_ref().map(|number| number.measured)
    }
    pub fn page_number_enabled(&self) -> bool {
        self.page_number_enabled
    }
    pub fn root_style(&self) -> &'a MeasuredRootStyle {
        self.root_style.measured
    }
}

#[derive(Debug)]
pub struct ValidatedSlot<'a, R = ()> {
    name: &'a SlotName,
    source: &'a CheckedSlot<ResolvedImagePath>,
    frame: Option<Rect>,
    content: ValidatedSlotContent<'a, R>,
}

#[derive(Debug)]
enum ValidatedSlotContent<'a, R> {
    Fragments(Vec<ValidatedFragment<'a, R>>),
    Raster(ValidatedSlotRaster<'a, R>),
}

/// A slot raster owns its fragments and its single capture key together.
/// These fragments cannot carry independent native content or capture keys.
#[derive(Debug)]
pub struct ValidatedSlotRaster<'a, R> {
    pub measured: &'a MeasuredSlotRaster,
    pub fragments: Vec<SlotRasterFragment<'a>>,
    pub capture_key: R,
}

#[derive(Debug)]
pub struct SlotRasterFragment<'a> {
    pub id: &'a str,
    pub source: &'a SourceFragment<ResolvedImagePath>,
    pub hidden: bool,
}

impl<'a, R> ValidatedSlot<'a, R> {
    pub fn name(&self) -> &'a SlotName {
        self.name
    }
    pub fn source(&self) -> &'a CheckedSlot<ResolvedImagePath> {
        self.source
    }
    pub fn frame(&self) -> Option<Rect> {
        self.frame
    }
    pub fn fragments(&self) -> impl ExactSizeIterator<Item = &ValidatedFragment<'a, R>> {
        match &self.content {
            ValidatedSlotContent::Fragments(fragments) => fragments.as_slice(),
            ValidatedSlotContent::Raster(_) => &[],
        }
        .iter()
    }
    pub fn raster(&self) -> Option<&ValidatedSlotRaster<'a, R>> {
        match &self.content {
            ValidatedSlotContent::Fragments(_) => None,
            ValidatedSlotContent::Raster(raster) => Some(raster),
        }
    }
}

#[derive(Debug)]
pub struct ValidatedFragment<'a, R = ()> {
    source: &'a SourceFragment<ResolvedImagePath>,
    measured: &'a MeasuredFragment,
    content: ValidatedContent<'a, R>,
}

impl<'a, R> ValidatedFragment<'a, R> {
    pub fn source(&self) -> &'a SourceFragment<ResolvedImagePath> {
        self.source
    }
    pub fn id(&self) -> &'a str {
        &self.measured.id
    }
    pub fn rect(&self) -> Option<Rect> {
        self.measured.rect
    }
    pub fn box_style(&self) -> &'a BoxStyle {
        &self.measured.r#box
    }
    pub fn decorations(&self) -> &'a [MeasuredDecoration] {
        &self.measured.decorations
    }
    pub fn content(&self) -> &ValidatedContent<'a, R> {
        &self.content
    }

    /// All editable runs in fragment order, including table cells in row-major
    /// order. Consumers that need every run must use this exhaustive walker.
    pub fn runs(&self) -> impl Iterator<Item = &ValidatedRun<'a>> {
        let (paragraphs, rows) = match self.content() {
            ValidatedContent::Text { paragraphs, .. } => (paragraphs.as_slice(), &[][..]),
            ValidatedContent::Table { rows, .. } => (&[][..], rows.as_slice()),
            ValidatedContent::Hidden
            | ValidatedContent::FramelessText
            | ValidatedContent::Picture { .. }
            | ValidatedContent::Raster { .. } => (&[][..], &[][..]),
        };
        paragraphs
            .iter()
            .chain(
                rows.iter()
                    .flat_map(|row| row.cells().flat_map(|cell| cell.paragraphs())),
            )
            .flat_map(ValidatedParagraph::runs)
    }
}

#[derive(Debug)]
pub enum ValidatedContent<'a, R = ()> {
    Hidden,
    Text {
        rect: Rect,
        text_end_px: f64,
        paragraphs: Vec<ValidatedParagraph<'a>>,
    },
    /// Text-less IR with no visible box: no paragraphs, offsets or line end.
    FramelessText,
    Table {
        rect: Rect,
        columns: &'a [f64],
        rows: Vec<ValidatedRow<'a>>,
    },
    Picture {
        rect: Rect,
        alt: &'a str,
        crop: Option<ValidatedSourceCrop>,
        corner_radius: MeasuredCornerRadius,
        src: &'a ResolvedImagePath,
        opacity: f64,
    },
    Raster {
        rect: Rect,
        reason: Option<&'a RasterReason>,
        capture_key: R,
    },
}

#[derive(Debug)]
pub struct ValidatedRow<'a> {
    measured: &'a MeasuredRow,
    cells: Vec<ValidatedCell<'a>>,
}

impl<'a> ValidatedRow<'a> {
    pub fn height_px(&self) -> f64 {
        self.measured.height_px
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
    pub fn rect(&self) -> Rect {
        self.measured.rect
    }
    pub fn padding(&self) -> MeasuredPadding {
        self.measured.padding
    }
    pub fn fill(&self) -> Option<MeasuredColor> {
        self.measured.fill
    }
    pub fn borders(&self) -> &'a [Option<MeasuredBorder>; 4] {
        &self.measured.borders
    }
    pub fn paragraphs(&self) -> impl ExactSizeIterator<Item = &ValidatedParagraph<'a>> {
        self.paragraphs.iter()
    }
}

/// Runs expose their stored link decision, never a raw wire href.
///
/// ```compile_fail,E0609
/// use peitho_core::export::measured::measure::ValidatedParagraph;
/// fn raw_href(paragraph: &ValidatedParagraph<'_>) {
///     let _ = &paragraph.runs().next().unwrap().href;
/// }
/// ```
///
/// Paragraph metadata must not expose the raw run array either.
///
/// ```compile_fail,E0599
/// use peitho_core::export::measured::measure::ValidatedParagraph;
/// fn raw_href(paragraph: &ValidatedParagraph<'_>) {
///     let _ = &paragraph.measured().runs[0].href;
/// }
/// ```
#[derive(Debug)]
pub struct ValidatedParagraph<'a> {
    measured: &'a MeasuredParagraph,
    displacement: Option<ValidatedParagraphDisplacement>,
    runs: Vec<ValidatedRun<'a>>,
    // Retain the IR list scope once; derivation must not reconstruct it from
    // measured depth (two adjacent nested lists can have the same depth).
    list_id: Option<usize>,
}

impl<'a> ValidatedParagraph<'a> {
    pub fn align(&self) -> TextAlign {
        self.measured.align
    }
    pub fn soft_wrapped(&self) -> bool {
        self.measured.soft_wrapped
    }
    pub fn level(&self) -> usize {
        self.measured.level
    }
    pub fn list(&self) -> Option<&'a ListMarker> {
        self.measured.list.as_ref()
    }
    pub fn margin_left_px(&self) -> f64 {
        self.measured.margin_left_px
    }
    pub fn margin_right_px(&self) -> f64 {
        self.measured.margin_right_px
    }
    pub fn displacement(&self) -> Option<ValidatedParagraphDisplacement> {
        self.displacement
    }
    pub fn space_before_px(&self) -> f64 {
        self.measured.space_before_px
    }
    pub fn line_pitch_px(&self) -> f64 {
        self.measured.line_pitch_px
    }
    pub fn runs(&self) -> impl ExactSizeIterator<Item = &ValidatedRun<'a>> {
        self.runs.iter()
    }
}

#[derive(Debug)]
struct UsedFamily<'a> {
    name: &'a str,
    location: MeasurementLocation,
}

#[derive(Debug)]
pub struct ValidatedRun<'a> {
    measured: &'a MeasuredRun,
    family: usize,
    link: Option<LinkTarget>,
}

impl<'a> ValidatedRun<'a> {
    pub fn text(&self) -> &'a str {
        &self.measured.text
    }
    pub fn style(&self) -> &'a MeasuredRunStyle {
        &self.measured.style
    }
    pub fn break_before(&self) -> usize {
        self.measured.break_before
    }
    pub fn link(&self) -> Option<&LinkTarget> {
        self.link.as_ref()
    }

    pub(crate) fn plain_text_link_diagnostic(
        &self,
        location: &MeasurementLocation,
    ) -> Option<CaptureDiagnostic> {
        let Some(LinkTarget::PlainText(reason)) = self.link() else {
            return None;
        };
        Some(CaptureDiagnostic {
            location: location.clone(),
            kind: DiagnosticKind::PlainTextLink {
                // The wire href is retained only to explain the stored decision.
                href: self
                    .measured
                    .href
                    .as_ref()
                    .expect("classified link has an href")
                    .clone(),
                reason: *reason,
            },
        })
    }
}

#[derive(Debug)]
struct PairedPageNumber<'a> {
    measured: &'a MeasuredPageNumber,
    family: usize,
    text: PageNumberText<'a>,
}

/// The page's exact split, with its number checked against the logical slide.
#[derive(Clone, Copy, Debug)]
pub struct PageNumberText<'a> {
    prefix: &'a str,
    current: &'a str,
    suffix: &'a str,
}
impl<'a> PageNumberText<'a> {
    pub fn prefix(self) -> &'a str {
        self.prefix
    }
    pub fn current(self) -> &'a str {
        self.current
    }
    pub fn suffix(self) -> &'a str {
        self.suffix
    }
}

#[derive(Debug)]
struct PairedRootStyle<'a> {
    measured: &'a MeasuredRootStyle,
    family: usize,
}

impl<'a, R, B> ValidatedMeasurement<'a, R, B> {
    pub fn canvas(&self) -> ExportCanvas {
        self.canvas
    }
    pub fn pages(&self) -> impl ExactSizeIterator<Item = &ValidatedPage<'a, R, B>> {
        self.pages.iter()
    }
    /// Distinct computed family lists in first-use order: page/slot/fragment runs,
    /// including table cell runs, followed by page-number and root styles.
    pub fn used_font_families(&self) -> impl ExactSizeIterator<Item = &'a str> + '_ {
        self.families.iter().map(|family| family.name)
    }

    pub(crate) fn used_font_locations(
        &self,
    ) -> impl Iterator<Item = (&'a str, &MeasurementLocation)> {
        self.families
            .iter()
            .map(|family| (family.name, &family.location))
    }

    /// Bind the exact set of used computed families to exporter-supplied fonts.
    /// Supplied order is immaterial; every stored run keeps its validated index.
    pub(crate) fn with_fonts(
        self,
        fonts: Vec<FontResolution>,
    ) -> Result<FontResolvedMeasurement<'a, R, B>, InvalidMeasurement> {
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

impl<'a> ValidatedMeasurement<'a> {
    pub(super) fn bind_captures<R: Copy, B>(
        self,
        mut raster: impl FnMut(&'a RenderedSlide, usize, &'a str, MeasurementLocation) -> R,
        mut background: impl FnMut(&'a RenderedSlide, usize) -> B,
    ) -> ValidatedMeasurement<'a, R, B> {
        ValidatedMeasurement {
            canvas: self.canvas,
            families: self.families,
            pages: self
                .pages
                .into_iter()
                .map(|page| ValidatedPage {
                    slide: page.slide,
                    step: page.step,
                    page_number: page.page_number,
                    page_number_enabled: page.page_number_enabled,
                    root_style: page.root_style,
                    background_key: background(page.slide, page.step),
                    slots: page
                        .slots
                        .into_iter()
                        .map(|slot| ValidatedSlot {
                            name: slot.name,
                            source: slot.source,
                            frame: slot.frame,
                            content: match slot.content {
                                ValidatedSlotContent::Raster(slot_raster) => {
                                    ValidatedSlotContent::Raster(ValidatedSlotRaster {
                                        measured: slot_raster.measured,
                                        fragments: slot_raster.fragments,
                                        capture_key: raster(
                                            page.slide,
                                            page.step,
                                            slot.name.as_str(),
                                            MeasurementLocation::slot(
                                                page.slide.key().as_str(),
                                                page.step,
                                                slot.name.as_str(),
                                            ),
                                        ),
                                    })
                                }
                                ValidatedSlotContent::Fragments(fragments) => {
                                    ValidatedSlotContent::Fragments(
                                        fragments
                                            .into_iter()
                                            .map(|fragment| ValidatedFragment {
                                                source: fragment.source,
                                                measured: fragment.measured,
                                                content: match fragment.content {
                                                    ValidatedContent::Text {
                                                        rect,
                                                        text_end_px,
                                                        paragraphs,
                                                    } => ValidatedContent::Text {
                                                        rect,
                                                        text_end_px,
                                                        paragraphs,
                                                    },
                                                    ValidatedContent::Hidden => {
                                                        ValidatedContent::Hidden
                                                    }
                                                    ValidatedContent::FramelessText => {
                                                        ValidatedContent::FramelessText
                                                    }
                                                    ValidatedContent::Table {
                                                        rect,
                                                        columns,
                                                        rows,
                                                    } => ValidatedContent::Table {
                                                        rect,
                                                        columns,
                                                        rows,
                                                    },
                                                    ValidatedContent::Picture {
                                                        rect,
                                                        alt,
                                                        crop,
                                                        corner_radius,
                                                        src,
                                                        opacity,
                                                    } => ValidatedContent::Picture {
                                                        rect,
                                                        alt,
                                                        crop,
                                                        corner_radius,
                                                        src,
                                                        opacity,
                                                    },
                                                    ValidatedContent::Raster {
                                                        rect,
                                                        reason,
                                                        ..
                                                    } => ValidatedContent::Raster {
                                                        rect,
                                                        reason,
                                                        capture_key: raster(
                                                            page.slide,
                                                            page.step,
                                                            fragment.id(),
                                                            fragment_location(
                                                                page.slide,
                                                                page.step,
                                                                slot.name.as_str(),
                                                                fragment.id(),
                                                            ),
                                                        ),
                                                    },
                                                },
                                            })
                                            .collect(),
                                    )
                                }
                            },
                        })
                        .collect(),
                })
                .collect(),
        }
    }
}

/// The same retained pairing, with a total font binding on each run and page number.
#[derive(Debug)]
pub struct FontResolvedMeasurement<'a, R = (), B = ()> {
    validated: ValidatedMeasurement<'a, R, B>,
    fonts: Vec<FontResolution>,
}

impl<R: Copy, B: Copy> FontResolvedMeasurement<'_, R, B> {
    pub fn canvas(&self) -> ExportCanvas {
        self.validated.canvas()
    }
    pub fn pages(&self) -> impl ExactSizeIterator<Item = FontResolvedPage<'_, R, B>> {
        self.validated.pages.iter().map(|page| FontResolvedPage {
            page,
            fonts: &self.fonts,
        })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct FontResolvedPage<'a, R = (), B = ()> {
    page: &'a ValidatedPage<'a, R, B>,
    fonts: &'a [FontResolution],
}

impl<'a, R: Copy, B: Copy> FontResolvedPage<'a, R, B> {
    pub(crate) fn background_key(&self) -> B {
        self.page.background_key
    }
    pub fn slide(&self) -> &'a RenderedSlide {
        self.page.slide
    }
    pub fn step(&self) -> usize {
        self.page.step
    }
    pub fn root_style(&self) -> FontResolvedRootStyle<'a> {
        FontResolvedRootStyle {
            measured: self.page.root_style.measured,
            font: &self.fonts[self.page.root_style.family],
        }
    }
    pub fn slots(&self) -> impl ExactSizeIterator<Item = FontResolvedSlot<'a, R>> + 'a {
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
                text: number.text,
            })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct FontResolvedSlot<'a, R = ()> {
    slot: &'a ValidatedSlot<'a, R>,
    fonts: &'a [FontResolution],
}

impl<'a, R: Copy> FontResolvedSlot<'a, R> {
    pub fn name(&self) -> &'a SlotName {
        self.slot.name
    }
    pub fn source(&self) -> &'a CheckedSlot<ResolvedImagePath> {
        self.slot.source
    }
    pub fn frame(&self) -> Option<Rect> {
        self.slot.frame()
    }
    pub fn raster(&self) -> Option<&'a ValidatedSlotRaster<'a, R>> {
        self.slot.raster()
    }
    pub fn fragments(&self) -> impl ExactSizeIterator<Item = FontResolvedFragment<'a, R>> + 'a {
        let fonts = self.fonts;
        self.slot
            .fragments()
            .map(move |fragment| FontResolvedFragment { fragment, fonts })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct FontResolvedFragment<'a, R = ()> {
    fragment: &'a ValidatedFragment<'a, R>,
    fonts: &'a [FontResolution],
}

impl<'a, R: Copy> FontResolvedFragment<'a, R> {
    pub fn source(&self) -> &'a SourceFragment<ResolvedImagePath> {
        self.fragment.source
    }
    pub fn id(&self) -> &'a str {
        self.fragment.id()
    }
    pub fn rect(&self) -> Option<Rect> {
        self.fragment.rect()
    }
    pub fn box_style(&self) -> &'a BoxStyle {
        self.fragment.box_style()
    }
    pub fn decorations(&self) -> &'a [MeasuredDecoration] {
        self.fragment.decorations()
    }
    /// The stored, validated content decision, including its complete structure.
    pub fn content(&self) -> FontResolvedContent<'a, R> {
        match &self.fragment.content {
            ValidatedContent::Text {
                rect,
                paragraphs,
                text_end_px,
            } => FontResolvedContent::Text(FontResolvedText {
                rect: *rect,
                text_end_px: *text_end_px,
                paragraphs,
                fonts: self.fonts,
            }),
            ValidatedContent::Hidden => FontResolvedContent::Hidden,
            ValidatedContent::FramelessText => FontResolvedContent::FramelessText,
            ValidatedContent::Table {
                rect,
                columns,
                rows,
            } => FontResolvedContent::Table(FontResolvedTable {
                rect: *rect,
                columns,
                rows,
                fonts: self.fonts,
            }),
            ValidatedContent::Picture {
                rect,
                alt,
                crop,
                corner_radius,
                src,
                opacity,
            } => FontResolvedContent::Picture {
                rect: *rect,
                alt,
                crop: *crop,
                corner_radius: *corner_radius,
                src,
                opacity: *opacity,
            },
            ValidatedContent::Raster {
                rect,
                capture_key,
                reason,
            } => FontResolvedContent::Raster {
                rect: *rect,
                reason: *reason,
                capture_key: *capture_key,
            },
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum FontResolvedContent<'a, R = ()> {
    Hidden,
    Text(FontResolvedText<'a>),
    FramelessText,
    Table(FontResolvedTable<'a>),
    Picture {
        rect: Rect,
        alt: &'a str,
        crop: Option<ValidatedSourceCrop>,
        corner_radius: MeasuredCornerRadius,
        src: &'a ResolvedImagePath,
        opacity: f64,
    },
    Raster {
        rect: Rect,
        reason: Option<&'a RasterReason>,
        capture_key: R,
    },
}

#[derive(Clone, Copy, Debug)]
pub struct FontResolvedText<'a> {
    rect: Rect,
    text_end_px: f64,
    paragraphs: &'a [ValidatedParagraph<'a>],
    fonts: &'a [FontResolution],
}

impl<'a> FontResolvedText<'a> {
    pub fn rect(&self) -> Rect {
        self.rect
    }
    pub fn text_end_px(&self) -> f64 {
        self.text_end_px
    }

    pub fn paragraphs(&self) -> impl ExactSizeIterator<Item = FontResolvedParagraph<'a>> + 'a {
        let fonts = self.fonts;
        self.paragraphs
            .iter()
            .map(move |paragraph| FontResolvedParagraph { paragraph, fonts })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct FontResolvedTable<'a> {
    rect: Rect,
    columns: &'a [f64],
    rows: &'a [ValidatedRow<'a>],
    fonts: &'a [FontResolution],
}

impl<'a> FontResolvedTable<'a> {
    pub fn rect(&self) -> Rect {
        self.rect
    }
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
    pub fn height_px(&self) -> f64 {
        self.row.height_px()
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
    pub fn rect(&self) -> Rect {
        self.cell.rect()
    }
    pub fn padding(&self) -> MeasuredPadding {
        self.cell.padding()
    }
    pub fn fill(&self) -> Option<MeasuredColor> {
        self.cell.fill()
    }
    pub fn borders(&self) -> &'a [Option<MeasuredBorder>; 4] {
        self.cell.borders()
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
    pub(crate) fn list_id(&self) -> Option<usize> {
        self.paragraph.list_id
    }

    pub fn align(&self) -> TextAlign {
        self.paragraph.align()
    }
    pub fn soft_wrapped(&self) -> bool {
        self.paragraph.soft_wrapped()
    }
    pub fn level(&self) -> usize {
        self.paragraph.level()
    }
    pub fn list(&self) -> Option<&'a ListMarker> {
        self.paragraph.list()
    }
    pub fn margin_left_px(&self) -> f64 {
        self.paragraph.margin_left_px()
    }
    pub fn margin_right_px(&self) -> f64 {
        self.paragraph.margin_right_px()
    }
    pub fn displacement(&self) -> Option<ValidatedParagraphDisplacement> {
        self.paragraph.displacement()
    }
    pub fn space_before_px(&self) -> f64 {
        self.paragraph.space_before_px()
    }
    pub fn line_pitch_px(&self) -> f64 {
        self.paragraph.line_pitch_px()
    }
    pub fn runs(&self) -> impl ExactSizeIterator<Item = FontResolvedRun<'a>> + 'a {
        let fonts = self.fonts;
        self.paragraph.runs.iter().map(move |run| FontResolvedRun {
            run,
            font: &fonts[run.family],
        })
    }
}

/// Font resolution preserves the validated link decision.
///
/// ```compile_fail,E0599
/// use peitho_core::export::measured::measure::FontResolvedRun;
/// fn raw_href(run: FontResolvedRun<'_>) {
///     let _ = &run.measured().href;
/// }
/// ```
#[derive(Clone, Copy, Debug)]
pub struct FontResolvedRun<'a> {
    run: &'a ValidatedRun<'a>,
    font: &'a FontResolution,
}

impl<'a> FontResolvedRun<'a> {
    pub fn text(&self) -> &'a str {
        self.run.text()
    }
    pub fn style(&self) -> &'a MeasuredRunStyle {
        self.run.style()
    }
    pub fn break_before(&self) -> usize {
        self.run.break_before()
    }
    pub fn link(&self) -> Option<&'a LinkTarget> {
        self.run.link()
    }
    pub fn font(&self) -> &'a FontResolution {
        self.font
    }
}

#[derive(Clone, Copy, Debug)]
pub struct FontResolvedPageNumber<'a> {
    measured: &'a MeasuredPageNumber,
    font: &'a FontResolution,
    text: PageNumberText<'a>,
}

#[derive(Clone, Copy, Debug)]
pub struct FontResolvedRootStyle<'a> {
    measured: &'a MeasuredRootStyle,
    font: &'a FontResolution,
}

impl<'a> FontResolvedRootStyle<'a> {
    pub fn measured(&self) -> &'a MeasuredRootStyle {
        self.measured
    }
    pub fn font(&self) -> &'a FontResolution {
        self.font
    }
}

impl<'a> FontResolvedPageNumber<'a> {
    pub fn text(&self) -> PageNumberText<'a> {
        self.text
    }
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
    measurement: &'a ExportMeasurement,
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
    let expected_pages: Vec<_> = measurement_pages(deck).collect();
    let mut seen = BTreeSet::new();
    for page in &measurement.pages {
        let location = MeasurementLocation::page(&page.key, page.step);
        let Some(slide) = deck
            .slides()
            .iter()
            .find(|slide| slide.key().as_str() == page.key)
        else {
            return Err(location.error(format!(
                "unknown page key: expected one of {:?}, got {:?}",
                deck.slides()
                    .iter()
                    .map(|slide| slide.key().as_str())
                    .collect::<Vec<_>>(),
                page.key,
            )));
        };
        let allowed = expected_pages
            .iter()
            .any(|(expected, step)| std::ptr::eq(*expected, slide) && *step == page.step);
        if !allowed {
            let expected = match mode {
                PublicReveal::Final => format!("{} (final)", slide.reveal_steps()),
                PublicReveal::Steps => format!("0..={} (steps)", slide.reveal_steps()),
            };
            return Err(location.error(format!(
                "unexpected step for public reveal mode: expected {expected}, got {}",
                page.step,
            )));
        }
        if !seen.insert((page.key.as_str(), page.step)) {
            return Err(location.error("duplicate page"));
        }
    }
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

pub(crate) fn fragment_location(
    slide: &RenderedSlide,
    step: usize,
    slot: &str,
    id: &str,
) -> MeasurementLocation {
    let line = slide
        .slots()
        .iter()
        .find(|(name, _)| name.as_str() == slot)
        .and_then(|(name, source)| {
            measurement_fragments(name, source)
                .find(|(candidate, _)| candidate == id)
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
    for (name, _, _) in measurement_slots(slide) {
        if !seen.contains(name.as_str()) {
            return Err(
                MeasurementLocation::slot(key, page.step, name.as_str()).error("missing slot")
            );
        }
    }
    let mut slots = Vec::with_capacity(page.slots.len());
    for ((name, source_slot, empty), measured_slot) in measurement_slots(slide).zip(&page.slots) {
        let ir_name = name;
        let name = name.as_str();
        let location = MeasurementLocation::slot(key, page.step, name);
        if measured_slot.name != name {
            return Err(location.error("slot order differs from layout declaration order"));
        }
        if empty && measured_slot.frame.is_some() {
            return Err(location.error("deleted empty slot must have a null frame"));
        }
        if !empty && measured_slot.frame.is_none() {
            return Err(location.error("nonempty slot requires a frame"));
        }
        if let Some(frame) = measured_slot.frame {
            validate_rect(frame, "slot frame", &location)?;
        }
        let expected: Vec<_> = measurement_fragments(ir_name, source_slot)
            .filter(|(_, fragment)| visible(fragment, page.step, mode))
            .collect();
        let mut seen = BTreeSet::new();
        for fragment in &measured_slot.fragments {
            let location = fragment_location(slide, page.step, name, &fragment.id);
            if !seen.insert(fragment.id.as_str()) {
                return Err(location.error("duplicate fragment"));
            }
            if !expected.iter().any(|(id, _)| fragment.id == *id) {
                return Err(location.error("unknown fragment or fragment not visible at this step"));
            }
        }
        for (id, _) in &expected {
            if !seen.contains(id.as_str()) {
                return Err(fragment_location(slide, page.step, name, id).error("missing fragment"));
            }
        }
        if let Some(raster) = &measured_slot.raster {
            if source_slot.contract().accepts != crate::domain::Accepts::Inline {
                return Err(location.error("slot raster requires an inline slot"));
            }
            validate_rect(raster.rect, "slot raster rect", &location)?;
            if raster.reasons.is_empty() {
                return Err(location.error("slot raster requires a triggering reason"));
            }
            let mut triggers = BTreeSet::new();
            for trigger in &raster.reasons {
                let Some((_, source)) = expected.iter().find(|(id, _)| *id == trigger.fragment)
                else {
                    return Err(location.error("unknown slot raster triggering fragment"));
                };
                if !triggers.insert(&trigger.fragment) {
                    return Err(location.error("duplicate slot raster triggering fragment"));
                }
                if !measured_slot.fragments.iter().any(|fragment| {
                    fragment.id == trigger.fragment
                        && matches!(fragment.content, MeasuredContent::SlotRaster)
                }) {
                    return Err(
                        location.error("slot raster trigger must belong to painted slot content")
                    );
                }
                validate_raster_reason(
                    source,
                    &RasterReason::Fragment(trigger.reason.clone()),
                    &fragment_location(slide, page.step, name, &trigger.fragment),
                )?;
            }
            let mut fragments = Vec::new();
            for ((id, source), measured) in expected.into_iter().zip(&measured_slot.fragments) {
                let location = fragment_location(slide, page.step, name, &id);
                if measured.id != id {
                    return Err(location.error("fragment order differs from retained IR"));
                }
                let hidden = match measured.content {
                    MeasuredContent::Hidden => true,
                    MeasuredContent::SlotRaster => false,
                    MeasuredContent::Text { .. }
                    | MeasuredContent::Table { .. }
                    | MeasuredContent::Picture { .. }
                    | MeasuredContent::Raster { .. } => {
                        return Err(location.error(
                            "slot raster requires all painted fragments to carry slotRaster",
                        ))
                    }
                };
                if measured.rect.is_some()
                    || measured.r#box.fill.is_some()
                    || measured.r#box.border.is_some()
                    || measured.r#box.radius_px != 0.0
                    || measured.r#box.ownership != DecorationOwnership::Shape
                    || !measured.decorations.is_empty()
                {
                    return Err(location.error(
                        "slot raster fragment must not carry independent geometry or paint",
                    ));
                }
                fragments.push(SlotRasterFragment {
                    id: &measured.id,
                    source,
                    hidden,
                });
            }
            slots.push(ValidatedSlot {
                name: ir_name,
                source: source_slot,
                frame: measured_slot.frame,
                content: ValidatedSlotContent::Raster(ValidatedSlotRaster {
                    measured: raster,
                    fragments,
                    capture_key: (),
                }),
            });
            continue;
        }
        if measured_slot
            .fragments
            .iter()
            .any(|fragment| matches!(fragment.content, MeasuredContent::SlotRaster))
        {
            return Err(location.error("slotRaster content requires a slot raster"));
        }
        let multi_fragment_inline =
            source_slot.contract().accepts == crate::domain::Accepts::Inline && expected.len() > 1;
        let mut fragments = Vec::with_capacity(expected.len());
        for ((id, source), measured) in expected.into_iter().zip(&measured_slot.fragments) {
            let location = fragment_location(slide, page.step, name, &id);
            if measured.id != id {
                return Err(location.error("fragment order differs from retained IR"));
            }
            if source_slot.contract().accepts == crate::domain::Accepts::Inline
                && matches!(measured.content, MeasuredContent::Raster { .. })
            {
                return Err(location.error("inline fallback requires a slot raster"));
            }
            if let Some(rect) = measured.rect {
                validate_rect(rect, "fragment rect", &location)?;
            }
            if measured.rect.is_none()
                && (measured.r#box.fill.is_some()
                    || measured.r#box.border.is_some()
                    || measured.r#box.radius_px != 0.0
                    || measured.r#box.ownership != DecorationOwnership::Shape
                    || !measured.decorations.is_empty())
            {
                return Err(location
                    .error("fragment without a rect must not carry box paint or decorations"));
            }
            validate_color(measured.r#box.fill.as_ref(), &location)?;
            validate_border(measured.r#box.border.as_ref(), &location)?;
            nonnegative(measured.r#box.radius_px, "box radius", &location)?;
            for decoration in &measured.decorations {
                validate_rect(decoration.rect, "decoration rect", &location)?;
                validate_color(decoration.fill.as_ref(), &location)?;
                validate_border(decoration.border.as_ref(), &location)?;
                nonnegative(decoration.radius_px, "decoration radius", &location)?;
                if decoration.fill.is_none() && decoration.border.is_none() {
                    return Err(location.error("decoration has neither fill nor border"));
                }
            }
            let content = validate_content(
                source,
                &measured.content,
                ContentFrame {
                    rect: measured.rect,
                    column: if multi_fragment_inline {
                        ParagraphColumn::MultiFragmentInline
                    } else {
                        ParagraphColumn::Body(
                            measured_slot.frame.expect("nonempty slots have a frame").w,
                        )
                    },
                },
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
            name: ir_name,
            source: source_slot,
            // Keep hidden fragment identities for diagnostics, but use the
            // existing absent-frame rule when this page exports no content.
            frame: if !fragments.is_empty()
                && fragments
                    .iter()
                    .all(|f| matches!(f.content, ValidatedContent::Hidden))
            {
                None
            } else {
                measured_slot.frame
            },
            content: ValidatedSlotContent::Fragments(fragments),
        });
    }
    let page_number_enabled =
        deck.settings().page_numbers().is_some() && !slide.page_number_hidden();
    let page_number = if let Some(number) = &page.page_number {
        let location = MeasurementLocation::PageNumber {
            key: key.into(),
            step: page.step,
        };
        if !page_number_enabled {
            return Err(location.error("page number measured although disabled"));
        }
        validate_rect(number.rect, "page number rect", &location)?;
        positive(number.line_pitch_px, "page number line pitch", &location)?;
        let current = slide
            .index()
            .checked_add(1)
            .ok_or_else(|| location.error("logical page number overflow"))?
            .to_string();
        if number.text.number != current {
            return Err(location.error(format!(
                "page number must equal its logical page number: expected {current:?}, got {:?}",
                number.text.number
            )));
        }
        let text = PageNumberText {
            prefix: &number.text.prefix,
            current: &number.text.number,
            suffix: &number.text.suffix,
        };
        let style = &number.style;
        validate_style(style, &location)?;
        Some(PairedPageNumber {
            measured: number,
            family: register_family(&style.font_family, &location, families),
            text,
        })
    } else {
        None
    };
    let root_location = MeasurementLocation::page(key, page.step);
    validate_style(&page.root_style.style, &root_location)?;
    positive(
        page.root_style.line_pitch_px,
        "root style line pitch",
        &root_location,
    )?;
    let root_style = PairedRootStyle {
        measured: &page.root_style,
        family: register_family(&page.root_style.style.font_family, &root_location, families),
    };
    Ok(ValidatedPage {
        slide,
        step: page.step,
        slots,
        page_number,
        page_number_enabled,
        root_style,
        background_key: (),
    })
}

fn visible_content_rect(
    rect: Option<Rect>,
    location: &MeasurementLocation,
) -> Result<Rect, InvalidMeasurement> {
    rect.ok_or_else(|| {
        location.error(
            "native or raster content requires a rect; CSS-hidden content must report kind hidden",
        ).with_help("Change the layout's CSS so visible content has a positive-size box, or use a layout supported by the PowerPoint and Keynote exports")
    })
}

fn validate_raster_reason(
    source: &SourceFragment<ResolvedImagePath>,
    reason: &RasterReason,
    location: &MeasurementLocation,
) -> Result<(), InvalidMeasurement> {
    let kind = measurement_content_kind(source).map_err(|message| location.error(message))?;
    let fragment_reason = match reason {
        RasterReason::Table(_) => {
            if !matches!(kind, ContentKind::Table) {
                return Err(location.error("only a table raster may carry a table reason"));
            }
            return Ok(());
        }
        RasterReason::Fragment(fragment_reason) => fragment_reason,
    };
    let compatible = match fragment_reason {
        FragmentRasterReason::RawHtmlInContainer
        | FragmentRasterReason::ThematicBreakInContainer
        | FragmentRasterReason::ExifOrientation
        | FragmentRasterReason::UnreliableImageOrientation => {
            matches!(&kind, ContentKind::Raster { reason: Some(expected) } if expected == fragment_reason)
        }
        FragmentRasterReason::UnsupportedPictureGeometry { .. }
        | FragmentRasterReason::UnsupportedPicturePainting => {
            matches!(kind, ContentKind::Picture { .. })
        }
        FragmentRasterReason::EmbeddedElement { tag } => {
            matches!(
                kind,
                ContentKind::Text | ContentKind::Table | ContentKind::Picture { .. }
            ) && !(tag == "table" && matches!(kind, ContentKind::Table))
        }
        FragmentRasterReason::MultipleCellParagraphs | FragmentRasterReason::TextLeavingCell => {
            matches!(kind, ContentKind::Table)
        }
        FragmentRasterReason::NonStackedParagraphs
        | FragmentRasterReason::FirstParagraphAboveBox => matches!(kind, ContentKind::Text),
        FragmentRasterReason::UnseparableMarkerPaint | FragmentRasterReason::NonLeftListMarker => {
            matches!(kind, ContentKind::Text | ContentKind::Table)
        }
        FragmentRasterReason::RightToLeft
        | FragmentRasterReason::UnsupportedAlignment { .. }
        | FragmentRasterReason::TextAlignLast { .. }
        | FragmentRasterReason::PartiallyHidden
        | FragmentRasterReason::FlexOrGrid
        | FragmentRasterReason::MultiColumn
        | FragmentRasterReason::InlineMidLineWrap
        | FragmentRasterReason::AmbiguousInlineStart
        | FragmentRasterReason::InlineProbeRewrap
        | FragmentRasterReason::UnrepresentableInlineContent
        | FragmentRasterReason::BoxlessRoot
        | FragmentRasterReason::NoGlyphInk
        | FragmentRasterReason::ZeroLineExtent => {
            matches!(kind, ContentKind::Text | ContentKind::Table)
        }
    };
    if !compatible {
        return Err(location.error("raster reason does not apply to the retained fragment kind"));
    }
    match fragment_reason {
        FragmentRasterReason::EmbeddedElement { tag } => {
            if ![
                "svg", "canvas", "video", "audio", "iframe", "object", "embed", "input", "select",
                "textarea", "button", "progress", "meter", "img", "picture", "table",
            ]
            .contains(&tag.as_str())
            {
                return Err(location.error("unrecognized embedded text element"));
            }
        }
        FragmentRasterReason::UnsupportedAlignment { value } => {
            if value.is_empty()
                || ["left", "right", "center", "justify", "start", "end"].contains(&value.as_str())
            {
                return Err(location
                    .error("text alignment raster reason must name an unsupported alignment"));
            }
        }
        FragmentRasterReason::TextAlignLast { value } => {
            if value.is_empty() || value == "auto" {
                return Err(
                    location.error("text-align-last raster reason must name a non-auto alignment")
                );
            }
        }
        FragmentRasterReason::InlineMidLineWrap
        | FragmentRasterReason::AmbiguousInlineStart
        | FragmentRasterReason::InlineProbeRewrap => {
            if !matches!(
                source.kind(),
                FragmentKind::Heading { .. } | FragmentKind::Text
            ) {
                return Err(location
                    .error("inline line geometry raster reason requires an inline fragment"));
            }
        }
        FragmentRasterReason::UnsupportedPictureGeometry { property, value } => {
            if ![
                "object-position",
                "object-fit",
                "border-top-left-radius",
                "border-top-right-radius",
                "border-bottom-left-radius",
                "border-bottom-right-radius",
            ]
            .contains(&property.as_str())
            {
                return Err(location.error("unrecognized picture geometry property"));
            }
            nonempty(value, "unsupported picture geometry", location)?;
        }
        FragmentRasterReason::RawHtmlInContainer
        | FragmentRasterReason::ThematicBreakInContainer
        | FragmentRasterReason::ExifOrientation
        | FragmentRasterReason::UnreliableImageOrientation
        | FragmentRasterReason::UnseparableMarkerPaint
        | FragmentRasterReason::NonLeftListMarker
        | FragmentRasterReason::MultipleCellParagraphs
        | FragmentRasterReason::TextLeavingCell
        | FragmentRasterReason::RightToLeft
        | FragmentRasterReason::PartiallyHidden
        | FragmentRasterReason::FlexOrGrid
        | FragmentRasterReason::MultiColumn
        | FragmentRasterReason::BoxlessRoot
        | FragmentRasterReason::NonStackedParagraphs
        | FragmentRasterReason::FirstParagraphAboveBox
        | FragmentRasterReason::UnrepresentableInlineContent
        | FragmentRasterReason::NoGlyphInk
        | FragmentRasterReason::ZeroLineExtent
        | FragmentRasterReason::UnsupportedPicturePainting => {}
    }
    Ok(())
}

#[derive(Clone, Copy)]
enum ParagraphColumn {
    Body(f64),
    MultiFragmentInline,
}

struct ContentFrame {
    rect: Option<Rect>,
    column: ParagraphColumn,
}

fn validate_content<'a>(
    source: &'a SourceFragment<ResolvedImagePath>,
    content: &'a MeasuredContent,
    frame: ContentFrame,
    step: usize,
    mode: PublicReveal,
    location: &MeasurementLocation,
    families: &mut Vec<UsedFamily<'a>>,
) -> Result<ValidatedContent<'a>, InvalidMeasurement> {
    let rect = frame.rect;
    let wrong_kind = || {
        location.error(format!(
            "incompatible content kind for {}",
            source.kind().removal_noun()
        ))
    };
    let kind = measurement_content_kind(source).map_err(|message| location.error(message))?;
    if matches!(content, MeasuredContent::Hidden) {
        if rect.is_some() {
            return Err(location.error("hidden content requires a null rect"));
        }
        return Ok(ValidatedContent::Hidden);
    }
    if let MeasuredContent::Raster {
        reason: Some(reason),
    } = content
    {
        validate_raster_reason(source, reason, location)?;
        return Ok(ValidatedContent::Raster {
            rect: visible_content_rect(rect, location)?,
            reason: Some(reason),
            capture_key: (),
        });
    }
    match kind {
        ContentKind::Text => {
            let MeasuredContent::Text {
                paragraphs,
                text_end_px,
            } = content
            else {
                return Err(wrong_kind());
            };
            let Some(rect) = rect else {
                if !paragraphs.is_empty() || *text_end_px != 0.0 {
                    return Err(location.error(
                        "frameless text must have no paragraph positions and a zero text end",
                    ));
                }
                let (expected, _) = expected_paragraphs(source, step, mode, location)?;
                if expected.iter().any(|p| p.text_bearing) {
                    // The validator alone can pair retained text with a layout
                    // script's empty DOM. Genuinely IR-empty text stays frameless.
                    return Ok(ValidatedContent::Hidden);
                }
                return Ok(ValidatedContent::FramelessText);
            };
            let expected = validate_paragraph_structure(source, paragraphs, step, mode, location)?;
            let paired = pair_paragraphs(paragraphs, &expected, frame.column, location, families)?;
            nonnegative(*text_end_px, "text end", location)?;
            // A text-bearing paragraph occupies at least one measured line.
            // Empty paragraphs can occupy no line before a nested list; their
            // element-box fallback can also be shorter than the line pitch.
            // Do not guess soft wrapping. Overflow is a located error even
            // when every input is individually finite.
            let offsets: f64 = paragraphs
                .iter()
                .map(|p| {
                    p.space_before_px
                        + if p.runs.iter().any(|r| !r.text.is_empty()) {
                            p.line_pitch_px
                        } else {
                            0.0
                        }
                })
                .sum();
            if !offsets.is_finite()
                || offsets - *text_end_px > TEXT_END_TOLERANCE_PX
                || (paragraphs.is_empty() && *text_end_px != 0.0)
            {
                return Err(location
                    .error("text end must dominate paragraph offsets and minimum line extents"));
            }
            Ok(ValidatedContent::Text {
                rect,
                text_end_px: *text_end_px,
                paragraphs: paired,
            })
        }
        ContentKind::Table => {
            let rect = visible_content_rect(rect, location)?;
            if matches!(content, MeasuredContent::Raster { .. }) {
                return Err(location.error("a table raster requires a table reason"));
            }
            let MeasuredContent::Table { columns, rows } = content else {
                return Err(wrong_kind());
            };
            let expected_columns = Parser::new_ext(source.markdown(), BODY_MARKDOWN_OPTIONS)
                .find_map(|event| {
                    if let Event::Start(Tag::Table(alignments)) = event {
                        Some(alignments.len())
                    } else {
                        None
                    }
                })
                .ok_or_else(|| location.error("missing table in retained IR"))?;
            let expected_rows = Parser::new_ext(source.markdown(), BODY_MARKDOWN_OPTIONS)
                .filter(|event| matches!(event, Event::Start(Tag::TableHead | Tag::TableRow)))
                .count();
            if columns.len() != expected_columns || rows.len() != expected_rows {
                return Err(location.error(format!(
                    "table dimensions differ from retained IR: expected {expected_rows} rows x {expected_columns} columns, got {} rows x {} columns",
                    rows.len(), columns.len(),
                )));
            }
            for &column in columns {
                positive(column, "table column width", location)?;
            }
            let mut plan = ParagraphPlan::default();
            plan.markdown(source.markdown(), None, step, mode, location)?;
            if plan.expected.len() != expected_rows * expected_columns {
                return Err(location.error("retained IR table has inconsistent cell dimensions"));
            }
            let mut paired_rows = Vec::with_capacity(rows.len());
            let mut y = rect.y;
            for (row_index, row) in rows.iter().enumerate() {
                positive(row.height_px, "table row height", location)?;
                if row.cells.len() != columns.len() {
                    return Err(location.error("table row has wrong cell count"));
                }
                let mut cells = Vec::with_capacity(row.cells.len());
                let mut x = rect.x;
                for (column_index, cell) in row.cells.iter().enumerate() {
                    validate_rect(cell.rect, "cell rect", location)?;
                    if [
                        (cell.rect.x, x),
                        (cell.rect.y, y),
                        (cell.rect.w, columns[column_index]),
                        (cell.rect.h, row.height_px),
                    ]
                    .into_iter()
                    .any(|(actual, expected)| (actual - expected).abs() > TEXT_END_TOLERANCE_PX)
                    {
                        return Err(location.error("native table cell rect must tile its column and row at the accumulated origin within one Chrome layout unit"));
                    }
                    x += cell.rect.w;
                    for padding in [
                        cell.padding.l,
                        cell.padding.t,
                        cell.padding.r,
                        cell.padding.b,
                    ] {
                        nonnegative(padding, "cell padding", location)?;
                    }
                    if cell.padding.l + cell.padding.r - cell.rect.w > TEXT_END_TOLERANCE_PX
                        || cell.padding.t + cell.padding.b - cell.rect.h > TEXT_END_TOLERANCE_PX
                    {
                        return Err(location.error("cell padding exceeds its frame"));
                    }
                    validate_color(cell.fill.as_ref(), location)?;
                    for border in &cell.borders {
                        validate_border(border.as_ref(), location)?;
                    }
                    if cell.paragraphs.len() > 1 {
                        return Err(location.error("table cell expects at most 1 paragraph"));
                    }
                    let expected = &plan.expected[row_index * expected_columns + column_index];
                    let expected = if cell.paragraphs.is_empty() && !expected.text_bearing {
                        &[]
                    } else {
                        std::slice::from_ref(expected)
                    };
                    validate_plan(expected, &cell.paragraphs, "table cell", location)?;
                    cells.push(ValidatedCell {
                        measured: cell,
                        paragraphs: pair_paragraphs(
                            &cell.paragraphs,
                            expected,
                            ParagraphColumn::Body(cell.rect.w - cell.padding.l - cell.padding.r),
                            location,
                            families,
                        )?,
                    });
                }
                if (x - rect.x - rect.w).abs() > TEXT_END_TOLERANCE_PX {
                    return Err(location.error(
                        "native table cells must tile the row width within one Chrome layout unit",
                    ));
                }
                y += row.height_px;
                paired_rows.push(ValidatedRow {
                    measured: row,
                    cells,
                });
            }
            if (columns.iter().sum::<f64>() - rect.w).abs() > TEXT_END_TOLERANCE_PX
                || (rows.iter().map(|r| r.height_px).sum::<f64>() - rect.h).abs()
                    > TEXT_END_TOLERANCE_PX
            {
                return Err(location.error("native table columns and rows must tile its frame within one Chrome layout unit"));
            }
            let grid_edges = rows.iter().flat_map(|row| &row.cells).fold(
                [
                    f64::INFINITY,
                    f64::INFINITY,
                    f64::NEG_INFINITY,
                    f64::NEG_INFINITY,
                ],
                |[l, t, r, b], cell| {
                    [
                        l.min(cell.rect.x),
                        t.min(cell.rect.y),
                        r.max(cell.rect.x + cell.rect.w),
                        b.max(cell.rect.y + cell.rect.h),
                    ]
                },
            );
            if grid_edges
                .into_iter()
                .zip([rect.x, rect.y, rect.x + rect.w, rect.y + rect.h])
                .any(|(actual, expected)| (actual - expected).abs() > TEXT_END_TOLERANCE_PX)
            {
                return Err(location.error(
                    "native table frame must equal its cell grid within one Chrome layout unit",
                ));
            }
            // A wire value cannot smuggle two competing owners for one native edge.
            let horizontal = rows.iter().flat_map(|row| {
                row.cells
                    .iter()
                    .zip(row.cells.iter().skip(1))
                    .map(|(left, right)| (&left.borders[2], &right.borders[0]))
            });
            let vertical = rows
                .iter()
                .zip(rows.iter().skip(1))
                .flat_map(|(above, below)| {
                    above
                        .cells
                        .iter()
                        .zip(&below.cells)
                        .map(|(above, below)| (&above.borders[3], &below.borders[1]))
                });
            for (line, opposite) in horizontal.chain(vertical) {
                if let (Some(line), Some(opposite)) = (line, opposite) {
                    if line != opposite {
                        return Err(location.error("native table facing cell borders must be equal when both are present; either or both may be none"));
                    }
                }
            }
            Ok(ValidatedContent::Table {
                rect,
                columns,
                rows: paired_rows,
            })
        }
        ContentKind::Picture { src, alt } => {
            let rect = visible_content_rect(rect, location)?;
            if matches!(content, MeasuredContent::Raster { .. }) {
                return Err(location.error("a native picture raster requires a picture reason"));
            }
            let MeasuredContent::Picture {
                src: measured_src,
                opacity,
                crop,
                corner_radius,
            } = content
            else {
                return Err(wrong_kind());
            };
            if measured_src != src.as_str() {
                return Err(location.error("picture source differs from resolved IR asset"));
            }
            finite(*opacity, "picture opacity", location)?;
            if !(0.0..=1.0).contains(opacity) {
                return Err(location.error("picture opacity must be in 0..=1"));
            }
            nonnegative(corner_radius.px, "picture corner radius", location)?;
            let crop = crop
                .map(|c| ValidatedSourceCrop::new(c, location))
                .transpose()?;
            Ok(ValidatedContent::Picture {
                rect,
                alt,
                crop,
                corner_radius: *corner_radius,
                src,
                opacity: *opacity,
            })
        }
        ContentKind::Raster { reason } => {
            if reason.is_some() || !matches!(content, MeasuredContent::Raster { reason: None }) {
                return Err(wrong_kind());
            }
            Ok(ValidatedContent::Raster {
                rect: visible_content_rect(rect, location)?,
                reason: None,
                capture_key: (),
            })
        }
    }
}

#[derive(Debug)]
struct ExpectedList {
    id: usize,
    level: usize,
    continuation: bool,
}

#[derive(Debug)]
struct ExpectedParagraph {
    list: Option<ExpectedList>,
    code: bool,
    text_bearing: bool,
}

fn event_has_text(event: &Event<'_>) -> bool {
    matches!(event, Event::Text(text) | Event::Code(text) if !text.trim().is_empty())
        || matches!(event, Event::FootnoteReference(_))
}

struct ListScope {
    id: usize,
}
struct ItemScope {
    list_id: usize,
    level: usize,
    paragraphs: usize,
    visible: bool,
}

/// Paragraph/block boundaries come from the same Markdown events as rendering.
/// A tight item's inline content forms one paragraph. Further blocks continue the
/// owning item; nested items have their own scopes. Breaks stay inside a paragraph.
#[derive(Default)]
struct ParagraphPlan {
    expected: Vec<ExpectedParagraph>,
    lists: Vec<ListScope>,
    items: Vec<ItemScope>,
    active: bool,
    next_list_id: usize,
}

impl ParagraphPlan {
    fn paragraph(&mut self) {
        if let Some(item) = self.items.last_mut() {
            if item.visible {
                self.expected.push(ExpectedParagraph {
                    list: Some(ExpectedList {
                        id: item.list_id,
                        level: item.level,
                        continuation: item.paragraphs > 0,
                    }),
                    code: false,
                    text_bearing: false,
                });
            }
            item.paragraphs += 1;
        } else {
            self.expected.push(ExpectedParagraph {
                list: None,
                code: false,
                text_bearing: false,
            });
        }
    }

    fn visit(
        &mut self,
        event: Event<'_>,
        top_level: bool,
        visible: bool,
        location: &MeasurementLocation,
    ) -> Result<(), InvalidMeasurement> {
        let text_bearing = event_has_text(&event);
        match event {
            Event::Start(Tag::List(_)) => {
                if self.items.last().is_some_and(|item| item.paragraphs == 0) {
                    self.paragraph();
                }
                self.active = false;
                self.lists.push(ListScope {
                    id: self.next_list_id,
                });
                self.next_list_id += 1;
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
                    list_id: list.id,
                    level,
                    paragraphs: 0,
                    visible: if top_level {
                        visible && inherited
                    } else {
                        inherited
                    },
                };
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
            Event::Start(Tag::Paragraph | Tag::Heading { .. } | Tag::TableCell) => {
                self.paragraph();
                self.active = true;
            }
            Event::Start(Tag::CodeBlock(_)) => {
                let before = self.expected.len();
                self.paragraph();
                if self.expected.len() > before {
                    self.expected.last_mut().unwrap().code = true;
                }
                self.active = true;
            }
            Event::End(
                TagEnd::Paragraph | TagEnd::Heading(_) | TagEnd::CodeBlock | TagEnd::TableCell,
            ) => self.active = false,
            Event::Text(_)
            | Event::Code(_)
            | Event::InlineMath(_)
            | Event::DisplayMath(_)
            | Event::FootnoteReference(_)
            | Event::Start(Tag::Image { .. })
            | Event::TaskListMarker(_) => {
                if !self.active {
                    self.paragraph();
                    self.active = true;
                }
                if text_bearing && self.items.last().is_none_or(|item| item.visible) {
                    self.expected
                        .last_mut()
                        .expect("visible IR text has a paragraph")
                        .text_bearing = true;
                }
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
            // Inline formatting and breaks remain within their paragraph.
            Event::Start(
                Tag::Emphasis
                | Tag::Strong
                | Tag::Strikethrough
                | Tag::Superscript
                | Tag::Subscript
                | Tag::Link { .. },
            )
            | Event::End(
                TagEnd::Emphasis
                | TagEnd::Strong
                | TagEnd::Strikethrough
                | TagEnd::Superscript
                | TagEnd::Subscript
                | TagEnd::Link
                | TagEnd::Image,
            )
            | Event::SoftBreak
            | Event::HardBreak => {}
            Event::Html(_) | Event::InlineHtml(_) => {
                return Err(location.error("raw HTML inside a list or blockquote cannot be exported to PowerPoint or Keynote; replace the raw HTML with Markdown inside the list or blockquote"));
            }
            Event::Start(
                Tag::FootnoteDefinition(_)
                | Tag::DefinitionList
                | Tag::DefinitionListTitle
                | Tag::DefinitionListDefinition
                | Tag::MetadataBlock(_),
            )
            | Event::End(
                TagEnd::FootnoteDefinition
                | TagEnd::DefinitionList
                | TagEnd::DefinitionListTitle
                | TagEnd::DefinitionListDefinition
                | TagEnd::MetadataBlock(_),
            )
            | Event::Rule => {
                return Err(location.error(format!(
                    "unsupported Markdown event inside a list or blockquote: {event:?}"
                )));
            }
        }
        Ok(())
    }

    fn markdown(
        &mut self,
        markdown: &str,
        span: Option<RevealSpan>,
        step: usize,
        mode: PublicReveal,
        location: &MeasurementLocation,
    ) -> Result<(), InvalidMeasurement> {
        let mut top_index = 0;
        let mut in_html_comment = false;
        let mut error = None;
        walk_body_markdown_list_items(markdown, |event, top_level| {
            if error.is_some() || drop_html_comment_event(&event, &mut in_html_comment) {
                return;
            }
            let visible = if top_level {
                let visible = mode == PublicReveal::Final
                    || span.is_none_or(|span| span.list_item_step(top_index) <= step);
                top_index += 1;
                visible
            } else {
                true
            };
            error = self.visit(event, top_level, visible, location).err();
        });
        error.map_or(Ok(()), Err)
    }
}

fn expected_paragraphs(
    source: &SourceFragment<ResolvedImagePath>,
    step: usize,
    mode: PublicReveal,
    location: &MeasurementLocation,
) -> Result<(Vec<ExpectedParagraph>, &'static str), InvalidMeasurement> {
    let mut plan = ParagraphPlan::default();
    let label = match source.kind() {
        FragmentKind::List => {
            plan.markdown(
                source.markdown(),
                source.reveal_span(),
                step,
                mode,
                location,
            )?;
            "visible list items"
        }
        FragmentKind::Blockquote => {
            plan.markdown(source.markdown(), None, step, mode, location)?;
            "blockquote paragraphs"
        }
        FragmentKind::Footnotes { entries } => {
            let list_id = plan.next_list_id;
            plan.next_list_id += 1;
            for entry in entries
                .iter()
                .filter(|entry| entry_visible(entry, step, mode))
            {
                let mut entry_plan = ParagraphPlan {
                    next_list_id: plan.next_list_id,
                    ..ParagraphPlan::default()
                };
                entry_plan.lists.push(ListScope { id: list_id });
                entry_plan.items.push(ItemScope {
                    list_id,
                    level: 0,
                    paragraphs: 0,
                    visible: true,
                });
                entry_plan.markdown(entry.markdown(), None, step, mode, location)?;
                if entry_plan.items[0].paragraphs == 0 {
                    entry_plan.paragraph();
                }
                plan.next_list_id = entry_plan.next_list_id;
                plan.expected.extend(entry_plan.expected);
            }
            "visible footnotes"
        }
        FragmentKind::Heading { .. } | FragmentKind::Paragraph | FragmentKind::Text => {
            plan.expected.push(ExpectedParagraph {
                list: None,
                code: false,
                text_bearing: Parser::new_ext(source.markdown(), BODY_MARKDOWN_OPTIONS)
                    .any(|event| event_has_text(&event)),
            });
            "text paragraphs"
        }
        FragmentKind::Code => {
            if let Some(title) = source.code_title() {
                plan.expected.push(ExpectedParagraph {
                    list: None,
                    code: false,
                    text_bearing: title.has_text(),
                });
            }
            plan.expected.push(ExpectedParagraph {
                list: None,
                code: true,
                text_bearing: !source.code_text().trim().is_empty(),
            });
            "code paragraphs"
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
    Ok((plan.expected, label))
}

fn validate_paragraph_structure(
    source: &SourceFragment<ResolvedImagePath>,
    paragraphs: &[MeasuredParagraph],
    step: usize,
    mode: PublicReveal,
    location: &MeasurementLocation,
) -> Result<Vec<ExpectedParagraph>, InvalidMeasurement> {
    let (expected, label) = expected_paragraphs(source, step, mode, location)?;
    validate_plan(&expected, paragraphs, label, location)?;
    Ok(expected)
}

fn validate_plan(
    expected: &[ExpectedParagraph],
    paragraphs: &[MeasuredParagraph],
    label: &str,
    location: &MeasurementLocation,
) -> Result<(), InvalidMeasurement> {
    if expected.len() != paragraphs.len() {
        return Err(location.error(format!(
            "{label}: expected {} IR paragraphs, got {}",
            expected.len(),
            paragraphs.len()
        )));
    }
    let mut native_lists = std::collections::HashMap::new();
    let mut item_markers = std::collections::HashMap::new();
    let mut native_ordinals = std::collections::HashMap::<usize, u64>::new();
    for (expected, paragraph) in expected.iter().zip(paragraphs) {
        match (&expected.list, &paragraph.list) {
            (None, None) if paragraph.level == 0 => {}
            (None, None) => return Err(location.error("non-list paragraph level must be zero")),
            (None, Some(_)) => {
                return Err(location.error("non-list text paragraphs must not carry list markers"))
            }
            (Some(_), None) => {
                return Err(location.error("list paragraph must carry a list marker"))
            }
            (Some(expected), Some(marker)) => {
                // Each list scope has one active item. A nested list gets a
                // separate id, so returning to the outer item preserves its marker.
                if !expected.continuation {
                    item_markers.insert(expected.id, &marker.marker);
                }
                let numbered = marker.marker.numbered();
                if !numbered {
                    native_lists.remove(&expected.id);
                    native_ordinals.remove(&expected.id);
                }
                let scheme = std::mem::discriminant(&marker.marker);
                let start_required = numbered
                    && !expected.continuation
                    && native_lists.insert(expected.id, scheme) != Some(scheme);
                let reason = if expected.level != paragraph.level {
                    "list level differs from its IR owner"
                } else if expected.continuation != marker.continuation {
                    "list continuation differs from IR"
                } else if expected.continuation
                    && item_markers.get(&expected.id).copied() != Some(&marker.marker)
                {
                    "list continuation marker differs from its item's first paragraph"
                } else if start_required != marker.start.is_some() {
                    "list start differs from its IR paragraph role"
                } else {
                    ""
                };
                if !reason.is_empty() {
                    return Err(location.error(format!("{label}: {reason}")));
                }
                if let Some(range) = marker.marker.ordinal_range() {
                    let ordinal = match marker.start {
                        Some(start) => start,
                        None => native_ordinals
                            .get(&expected.id)
                            .copied()
                            .and_then(|ordinal| {
                                ordinal.checked_add(u64::from(!expected.continuation))
                            })
                            .ok_or_else(|| {
                                location.error("native list ordinal overflow or missing start")
                            })?,
                    };
                    if marker.start.is_none() && !range.contains(&ordinal) {
                        return Err(
                            location.error(format!("native list ordinal must be within {range:?}"))
                        );
                    }
                    native_ordinals.insert(expected.id, ordinal);
                }
            }
        }
        if expected.text_bearing && !paragraph.runs.iter().any(|run| !run.text.is_empty()) {
            return Err(location.error("text-bearing IR paragraph requires a non-empty run"));
        }
        if expected.code
            && paragraph
                .runs
                .iter()
                .any(|run| run.text.contains(['\n', '\r']))
        {
            return Err(location
                .error("code lines must use breakBefore, not newline characters in run text"));
        }
    }
    Ok(())
}

fn validate_rect(
    rect: Rect,
    label: &str,
    location: &MeasurementLocation,
) -> Result<(), InvalidMeasurement> {
    if [rect.x, rect.y, rect.w, rect.h]
        .iter()
        .any(|value| !value.is_finite())
    {
        return Err(location.error(format!("{label} coordinates must be finite")));
    }
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return Err(location.error(format!("{label} size must be positive")));
    }
    Ok(())
}

fn finite(
    value: f64,
    label: &str,
    location: &MeasurementLocation,
) -> Result<(), InvalidMeasurement> {
    if value.is_finite() {
        Ok(())
    } else {
        Err(location.error(format!("{label} must be finite")))
    }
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
        finite(paragraph.margin_left_px, "paragraph margin left", location)?;
        finite(
            paragraph.margin_right_px,
            "paragraph margin right",
            location,
        )?;
        nonnegative(
            paragraph.space_before_px,
            "paragraph space before",
            location,
        )?;
        positive(paragraph.line_pitch_px, "paragraph line pitch", location)?;
        if let Some(marker) = &paragraph.list {
            if !matches!(marker.marker, ListMarkerKind::None {})
                && paragraph.align != TextAlign::Left
            {
                return Err(location.error("native list markers require left alignment"));
            }
            nonnegative(marker.hanging_px, "list hanging indent", location)?;
            validate_color(marker.marker.color(), location)?;
            if let (Some(range), Some(start)) = (marker.marker.ordinal_range(), marker.start) {
                if !range.contains(&start) {
                    let label =
                        match &marker.marker {
                            ListMarkerKind::Decimal { .. } => "decimal",
                            ListMarkerKind::LowerAlpha { .. }
                            | ListMarkerKind::UpperAlpha { .. } => "alphabetic",
                            ListMarkerKind::LowerRoman { .. }
                            | ListMarkerKind::UpperRoman { .. } => "Roman",
                            _ => unreachable!("only numbered markers have an ordinal range"),
                        };
                    return Err(
                        location.error(format!("{label} list start must be within {range:?}"))
                    );
                }
            }
        }
        for run in &paragraph.runs {
            validate_style(&run.style, location)?;
        }
    }
    Ok(())
}

/// Construct displacement values only after checking the original column,
/// before derivation widens unwrapped text. Cells use their padded body width.
fn validate_displacement(
    p: &MeasuredParagraph,
    column: ParagraphColumn,
    location: &MeasurementLocation,
) -> Result<Option<ValidatedParagraphDisplacement>, InvalidMeasurement> {
    let Some(displacement) = p.displacement else {
        return Ok(None);
    };
    let body_width = match column {
        ParagraphColumn::Body(width) => width,
        ParagraphColumn::MultiFragmentInline => {
            return Err(
                location.error("multi-fragment inline slots must not carry paragraph displacement")
            );
        }
    };
    let width = body_width - p.margin_left_px - p.margin_right_px;
    if !width.is_finite() || width <= 0.0 {
        return Err(location.error("displacement requires a finite positive paragraph column"));
    }
    let nonzero = |px: f64, label: &str| {
        finite(px, label, location)?;
        if px.abs() <= TEXT_END_TOLERANCE_PX {
            return Err(location.error(format!(
                "{label} must exceed one Chrome layout unit; omit zero displacement"
            )));
        }
        Ok(())
    };
    Ok(Some(match displacement {
        ParagraphDisplacement::FirstLineIndent { px } => {
            nonzero(px, "paragraph first-line indent")?;
            if px < 0.0 {
                return Err(location.error("first-line indent must be positive"));
            }
            if p.align != TextAlign::Left {
                return Err(location.error("first-line indent requires left alignment"));
            }
            if p.list.as_ref().is_some_and(|marker| {
                !marker.continuation && !matches!(marker.marker, ListMarkerKind::None {})
            }) {
                return Err(
                    location.error("first-line indent cannot share native list marker geometry")
                );
            }
            // Recomputing the page's content width through margins can differ
            // from its direct comparison by one Chrome layout unit.
            if px - width > TEXT_END_TOLERANCE_PX {
                return Err(location
                    .error("first-line indent moves the start outside the paragraph column"));
            }
            ValidatedParagraphDisplacement::FirstLineIndent(FirstLineIndentPx(px))
        }
        ParagraphDisplacement::AlignmentShift { px, line_width_px } => {
            nonzero(px, "paragraph alignment shift")?;
            positive(line_width_px, "paragraph alignment line width", location)?;
            let anchor = match p.align {
                TextAlign::Center => AlignmentShiftAnchor::Center,
                TextAlign::Right => AlignmentShiftAnchor::Right,
                _ => {
                    return Err(location
                        .error("alignment shift requires a single unwrapped center/right line"))
                }
            };
            if p.soft_wrapped || p.runs.iter().any(|run| run.break_before > 0) {
                return Err(
                    location.error("alignment shift requires a single unwrapped center/right line")
                );
            }
            let start = match anchor {
                AlignmentShiftAnchor::Center => (width - line_width_px) / 2.0,
                AlignmentShiftAnchor::Right => width - line_width_px,
            } + px;
            if !start.is_finite()
                || start < -TEXT_END_TOLERANCE_PX
                || start + line_width_px - width > TEXT_END_TOLERANCE_PX
            {
                return Err(
                    location.error("alignment shift moves the line outside the paragraph column")
                );
            }
            ValidatedParagraphDisplacement::AlignmentShift {
                px: AlignmentShiftPx(px),
                anchor,
            }
        }
    }))
}

fn validate_style(
    style: &MeasuredRunStyle,
    location: &MeasurementLocation,
) -> Result<(), InvalidMeasurement> {
    nonempty(&style.font_family, "computed font family", location)?;
    validate_color(Some(&style.color), location)?;
    positive(style.size_px, "run font size", location)?;
    if !style.letter_spacing_px.is_finite() {
        return Err(location.error("letter spacing must be finite"));
    }
    validate_color(style.highlight.as_ref(), location)
}

fn register_family<'a>(
    name: &'a str,
    location: &MeasurementLocation,
    families: &mut Vec<UsedFamily<'a>>,
) -> usize {
    if let Some((index, family)) = families
        .iter_mut()
        .enumerate()
        .find(|(_, family)| family.name == name)
    {
        // Page locations are root-only uses. If content later uses the same CSS
        // family, diagnostics must name that content rather than an earlier root.
        if matches!(family.location, MeasurementLocation::Page { .. })
            && !matches!(location, MeasurementLocation::Page { .. })
        {
            family.location = location.clone();
        }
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
    expected: &[ExpectedParagraph],
    column: ParagraphColumn,
    location: &MeasurementLocation,
    families: &mut Vec<UsedFamily<'a>>,
) -> Result<Vec<ValidatedParagraph<'a>>, InvalidMeasurement> {
    validate_paragraphs(paragraphs, location)?;
    paragraphs
        .iter()
        .zip(expected)
        .map(|(measured, expected)| {
            let runs = measured
                .runs
                .iter()
                .map(|run| {
                    let link = run
                        .href
                        .as_deref()
                        .map(|href| {
                            classify_link(href).map_err(|error| {
                                location.error(format!("invalid link {href:?}: {error}"))
                            })
                        })
                        .transpose()?;
                    Ok(ValidatedRun {
                        measured: run,
                        family: register_family(&run.style.font_family, location, families),
                        link,
                    })
                })
                .collect::<Result<_, InvalidMeasurement>>()?;
            Ok(ValidatedParagraph {
                displacement: validate_displacement(measured, column, location)?,
                measured,
                runs,
                list_id: expected.list.as_ref().map(|list| list.id),
            })
        })
        .collect()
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn font_binding_requires_an_exact_set_and_orders_it_by_first_use() {
        let location = |slot: &str| MeasurementLocation::Fragment {
            key: "fonts".into(),
            step: 0,
            slot: slot.into(),
            fragment: format!("{slot}:0"),
            line: Some(4),
        };
        let measurement = || ValidatedMeasurement::<(), ()> {
            canvas: ExportCanvas {
                w: 1280.0,
                h: 720.0,
            },
            pages: vec![],
            families: vec![
                UsedFamily {
                    name: "Title, serif",
                    location: location("title"),
                },
                UsedFamily {
                    name: "Body, sans-serif",
                    location: location("body"),
                },
            ],
        };
        let resolution = |css: &str| FontResolution {
            css_family: css.into(),
            latin: crate::export::measured::test_support::resolved_font(
                &format!("Resolved {css}"),
                false,
            ),
            east_asian: None,
        };
        let title = resolution("Title, serif");
        let body = resolution("Body, sans-serif");
        let resolved = measurement()
            .with_fonts(vec![body.clone(), title.clone()])
            .unwrap();
        assert_eq!(resolved.fonts, [title.clone(), body.clone()]);
        for (fonts, location, message) in [
            (vec![title.clone()], location("body"), "missing font"),
            (
                vec![title.clone(), body.clone(), resolution("Unused")],
                MeasurementLocation::Deck,
                "extra font",
            ),
            (
                vec![title.clone(), body, title],
                location("title"),
                "duplicate font",
            ),
        ] {
            let error = measurement().with_fonts(fonts).unwrap_err();
            assert_eq!(error.location, location, "{error}");
            assert!(error.message.contains(message), "{error}");
        }
    }

    #[test]
    fn unsupported_container_event_has_a_located_error() {
        let location = MeasurementLocation::Fragment {
            key: "unsupported".into(),
            step: 0,
            slot: "body".into(),
            fragment: "body:0".into(),
            line: Some(3),
        };
        let mut plan = ParagraphPlan::default();
        let error = plan
            .markdown("> ---\n", None, 0, PublicReveal::Final, &location)
            .unwrap_err();
        assert_eq!(error.location, location);
        assert_eq!(
            error.message,
            "unsupported Markdown event inside a list or blockquote: Rule"
        );
    }

    #[test]
    fn multi_paragraph_footnote_entry_keeps_one_list_item() {
        // The current public parser restricts entries to one paragraph. Exercise
        // the retained-IR contract without changing that parser behavior.
        let source = SourceFragment::footnotes(
            5,
            vec![FootnoteEntry::new(4, "n", "First.\n\nSecond.", 5, None)],
        )
        .try_map_image_src::<ResolvedImagePath, (), _>(|_| unreachable!("fixture has no images"))
        .unwrap();
        let location = MeasurementLocation::Fragment {
            key: "notes".into(),
            step: 0,
            slot: "body".into(),
            fragment: "body:1".into(),
            line: Some(5),
        };
        let paragraph = |text, continuation| {
            serde_json::from_value::<MeasuredParagraph>(serde_json::json!({
            "align":"left","softWrapped":false,"level":0,"marginLeftPx":0,"marginRightPx":0,"spaceBeforePx":0,"linePitchPx":20,
            "list":{"marker":{"style":"decimal","color":{"r":17,"g":34,"b":51,"a":1}},"start":if continuation { None } else { Some(4) },"continuation":continuation,"hangingPx":24},
            "runs":[{"text":text,"href":null,"breakBefore":0,"style":{
                "fontFamily":"Inter","sizePx":16,"color":{"r":0,"g":0,"b":0,"a":1},
                "bold":false,"italic":false,"underline":false,"strike":false,
                "letterSpacingPx":0,"baselineShift":"none","highlight":null,
            }}],
        })).unwrap()
        };
        let mut content = MeasuredContent::Text {
            text_end_px: 40.0,
            paragraphs: vec![paragraph("First.", false), paragraph("Second.", true)],
        };
        let mut families = Vec::new();
        let paired = validate_content(
            &source,
            &content,
            ContentFrame {
                rect: Some(Rect {
                    x: 0.0,
                    y: 0.0,
                    w: 600.0,
                    h: 100.0,
                }),
                column: ParagraphColumn::Body(600.0),
            },
            0,
            PublicReveal::Final,
            &location,
            &mut families,
        )
        .unwrap();
        let ValidatedContent::Text { paragraphs, .. } = paired else {
            panic!("footnote text")
        };
        assert_eq!(paragraphs.len(), 2);
        assert_eq!(paragraphs[1].runs().next().unwrap().text(), "Second.");
        let MeasuredContent::Text { paragraphs, .. } = &mut content else {
            unreachable!()
        };
        paragraphs[1].list.as_mut().unwrap().continuation = false;
        let error = validate_content(
            &source,
            &content,
            ContentFrame {
                rect: Some(Rect {
                    x: 0.0,
                    y: 0.0,
                    w: 600.0,
                    h: 100.0,
                }),
                column: ParagraphColumn::Body(600.0),
            },
            0,
            PublicReveal::Final,
            &location,
            &mut Vec::new(),
        )
        .unwrap_err();
        assert_eq!(error.location, location);
        assert_eq!(
            error.message,
            "visible footnotes: list continuation differs from IR"
        );
    }
}
