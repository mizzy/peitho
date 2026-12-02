//! The untrusted browser measurement contract and the IR totality boundary.

use std::{collections::BTreeSet, fmt};

use pulldown_cmark::{Event, Parser, Tag, TagEnd};
use serde::{Deserialize, Deserializer, Serialize};

use crate::{
    domain::{FragmentKind, RenderedSlide, ResolvedImagePath, SourceFragment},
    phase::{Deck, PublicReveal, Rendered},
    render::{walk_body_markdown_list_items, BODY_MARKDOWN_OPTIONS},
};

// Nullable fields are still required on the wire. Missing data must not turn
// into an implicit default, including for Option<T>.
fn required_option<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    deserializer: D,
) -> Result<Option<T>, D::Error> {
    Option::deserialize(deserializer)
}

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
    /// Actual-font probes are filled by the capture planner, after measurement.
    pub fonts: Vec<FontResolution>,
}

#[cfg_attr(any(test, feature = "ts-bindings"), derive(ts_rs::TS))]
#[cfg_attr(
    any(test, feature = "ts-bindings"),
    ts(export, export_to = "../../bindings/")
)]
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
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
    pub key: String,
    /// Final mode uses the fully revealed position, without stepped emphasis.
    pub step: usize,
    pub slots: Vec<MeasuredSlot>,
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
    pub frame: Rect,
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
    pub rect: Rect,
    pub r#box: BoxStyle,
    pub content: MeasuredContent,
    /// Each decoration belongs only to this fragment, never to its slot.
    pub decorations: Vec<MeasuredDecoration>,
}

/// CSS-pixel geometry relative to the slide. Offsets may be negative.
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

/// The fragment's own box, separate from its in-content decorations.
#[cfg_attr(any(test, feature = "ts-bindings"), derive(ts_rs::TS))]
#[cfg_attr(
    any(test, feature = "ts-bindings"),
    ts(export, export_to = "../../bindings/")
)]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BoxStyle {
    #[serde(deserialize_with = "required_option")]
    pub fill: Option<String>,
    #[serde(deserialize_with = "required_option")]
    pub border: Option<MeasuredBorder>,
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

/// A solid border with a CSS color and a width in CSS pixels.
#[cfg_attr(any(test, feature = "ts-bindings"), derive(ts_rs::TS))]
#[cfg_attr(
    any(test, feature = "ts-bindings"),
    ts(export, export_to = "../../bindings/")
)]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MeasuredBorder {
    pub color: String,
    pub width_px: f64,
}

#[cfg_attr(any(test, feature = "ts-bindings"), derive(ts_rs::TS))]
#[cfg_attr(
    any(test, feature = "ts-bindings"),
    ts(export, export_to = "../../bindings/")
)]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum MeasuredContent {
    Text {
        paragraphs: Vec<MeasuredParagraph>,
    },
    Table {
        columns: Vec<f64>,
        rows: Vec<MeasuredRow>,
    },
    Picture {
        src: String,
    },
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
    pub align: String,
    /// Zero-based nesting depth, retained even beyond DrawingML's nine levels.
    pub level: usize,
    #[serde(deserialize_with = "required_option")]
    pub list: Option<ListMarker>,
    pub space_before_px: f64,
    pub line_pitch_px: f64,
    pub runs: Vec<MeasuredRun>,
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
    /// The complete computed CSS family list, not a guessed resolved family.
    pub font_family: String,
    pub size_px: f64,
    pub color: String,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub letter_spacing_px: f64,
    pub baseline_shift: BaselineShift,
    #[serde(deserialize_with = "required_option")]
    pub highlight: Option<String>,
    #[serde(deserialize_with = "required_option")]
    pub href: Option<String>,
    /// A count, so consecutive explicit breaks survive measurement.
    pub break_before: usize,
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
    #[serde(deserialize_with = "required_option")]
    #[cfg_attr(any(test, feature = "ts-bindings"), ts(type = "number | null"))]
    pub start: Option<u64>,
    /// Further paragraphs belonging to the same item have no new bullet.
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
    pub height_px: f64,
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
    #[serde(deserialize_with = "required_option")]
    pub fill: Option<String>,
    /// Four independent solid borders in left, top, right, bottom order.
    pub borders: [Option<MeasuredBorder>; 4],
    pub paragraphs: Vec<MeasuredParagraph>,
}

#[cfg_attr(any(test, feature = "ts-bindings"), derive(ts_rs::TS))]
#[cfg_attr(
    any(test, feature = "ts-bindings"),
    ts(export, export_to = "../../bindings/")
)]
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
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
    pub rect: Rect,
    #[serde(deserialize_with = "required_option")]
    pub fill: Option<String>,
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
    pub text: String,
    pub style: MeasuredRun,
}

#[cfg_attr(any(test, feature = "ts-bindings"), derive(ts_rs::TS))]
#[cfg_attr(
    any(test, feature = "ts-bindings"),
    ts(export, export_to = "../../bindings/")
)]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FontResolution {
    pub css_family: String,
    pub latin: ResolvedFont,
    #[serde(deserialize_with = "required_option")]
    pub east_asian: Option<ResolvedFont>,
}

#[cfg_attr(any(test, feature = "ts-bindings"), derive(ts_rs::TS))]
#[cfg_attr(
    any(test, feature = "ts-bindings"),
    ts(export, export_to = "../../bindings/")
)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResolvedFont {
    pub family: String,
    pub custom: bool,
}

/// Measurement errors carry IR source context, including for page-level errors.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvalidMeasurement {
    pub key: String,
    pub step: usize,
    pub slot: String,
    pub fragment: String,
    pub line: usize,
    pub message: String,
}

impl fmt::Display for InvalidMeasurement {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "slide '{}' step {}, slot '{}', fragment '{}' at line {}: {}",
            self.key, self.step, self.slot, self.fragment, self.line, self.message
        )
    }
}

impl std::error::Error for InvalidMeasurement {}

/// An immutable measurement paired with the exact rendered deck it passed.
/// Only this module can construct it; neither input can be mutated while it lives.
///
/// ```compile_fail
/// use peitho_core::{Deck, Rendered, pptx::measure::{PptxMeasurement, ValidatedMeasurement}};
/// fn unchecked<'a>(deck: &'a Deck<Rendered>, measurement: &'a PptxMeasurement) {
///     let _ = ValidatedMeasurement { deck, measurement };
/// }
/// ```
#[derive(Debug)]
pub struct ValidatedMeasurement<'a> {
    deck: &'a Deck<Rendered>,
    measurement: &'a PptxMeasurement,
}

impl<'a> ValidatedMeasurement<'a> {
    pub fn deck(&self) -> &'a Deck<Rendered> {
        self.deck
    }

    pub fn measurement(&self) -> &'a PptxMeasurement {
        self.measurement
    }
}

/// Require ordered, one-to-one coverage of the retained public IR.
///
/// Final mode's only page is at `slide.reveal_steps()`, with all content visible;
/// the measurement document must leave stepped emphasis inactive in that mode.
/// Every declared slot is measured, including slots with no visible fragments.
/// Font probes may still be empty here: capture planning resolves them later.
pub fn validate_measurement<'a>(
    deck: &'a Deck<Rendered>,
    measurement: &'a PptxMeasurement,
) -> Result<ValidatedMeasurement<'a>, InvalidMeasurement> {
    let mode = deck.settings().public_reveal();
    let first = deck.slides().first();
    let first_step = match mode {
        PublicReveal::Final => first.map_or(0, RenderedSlide::reveal_steps),
        PublicReveal::Steps => 0,
    };
    let anchor = Context::page(first, first_step);
    let ratio = deck.settings().aspect_ratio();
    if measurement.canvas.w != f64::from(ratio.width())
        || measurement.canvas.h != f64::from(ratio.height())
    {
        return Err(anchor.error(format!(
            "canvas must be the logical {} x {} CSS pixels, got {} x {}",
            ratio.width(),
            ratio.height(),
            measurement.canvas.w,
            measurement.canvas.h,
        )));
    }

    // Check identity before ordering. Sets detect duplicates; no measurement
    // ever enters a last-wins map, even when the duplicate has another payload.
    let mut seen = BTreeSet::new();
    for page in &measurement.pages {
        let Some(slide) = deck
            .slides()
            .iter()
            .find(|slide| slide.key().as_str() == page.key)
        else {
            let mut context = Context::page(first, page.step);
            context.key = &page.key;
            return Err(context.error("unknown page key"));
        };
        let context = Context::page(Some(slide), page.step);
        let allowed = match mode {
            PublicReveal::Final => page.step == slide.reveal_steps(),
            PublicReveal::Steps => page.step <= slide.reveal_steps(),
        };
        if !allowed {
            return Err(context.error("unexpected step for public reveal mode"));
        }
        if !seen.insert((page.key.as_str(), page.step)) {
            return Err(context.error("duplicate page"));
        }
    }

    // The parser's retained step count is the sole authority for page positions,
    // including slides whose only steps change code emphasis.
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
            return Err(Context::page(Some(slide), *step).error("missing page"));
        }
    }
    for ((slide, step), page) in expected_pages.iter().zip(&measurement.pages) {
        if page.key != slide.key().as_str() || page.step != *step {
            return Err(Context::page(Some(slide), *step).error(format!(
                "page order: expected ({}, {step}), got ({}, {})",
                slide.key().as_str(),
                page.key,
                page.step,
            )));
        }
        validate_page(deck, slide, page, mode)?;
    }
    validate_fonts(deck, measurement)?;
    Ok(ValidatedMeasurement { deck, measurement })
}

struct Context<'a> {
    key: &'a str,
    step: usize,
    slot: &'a str,
    fragment: String,
    line: usize,
}

impl<'a> Context<'a> {
    fn page(slide: Option<&'a RenderedSlide>, step: usize) -> Self {
        if let Some(slide) = slide {
            for (name, slot) in slide.slots().iter() {
                if let Some(fragment) = slot.fragments().first() {
                    return Self::fragment(slide, step, name.as_str(), 0, fragment);
                }
            }
        }
        // Blank slides have no fragment source location. Anchor errors to the
        // document's first line and name the page rather than inventing an IR id.
        Self {
            key: slide.map_or("<deck>", |s| s.key().as_str()),
            step,
            slot: "<page>",
            fragment: "<page>".into(),
            line: 1,
        }
    }

    fn fragment(
        slide: &'a RenderedSlide,
        step: usize,
        slot: &'a str,
        index: usize,
        fragment: &SourceFragment<ResolvedImagePath>,
    ) -> Self {
        Self {
            key: slide.key().as_str(),
            step,
            slot,
            fragment: format!("{slot}:{index}"),
            line: fragment.line(),
        }
    }

    fn slot(slide: &'a RenderedSlide, step: usize, slot: &'a str) -> Self {
        if let Some(fragment) = slide
            .slots()
            .get_by_str(slot)
            .and_then(|s| s.fragments().first())
        {
            return Self::fragment(slide, step, slot, 0, fragment);
        }
        let mut context = Self::page(Some(slide), step);
        context.slot = slot;
        context.fragment = format!("{slot}:0");
        context
    }

    fn measured(slide: &'a RenderedSlide, step: usize, slot: &'a str, id: &str) -> Self {
        let mut context = Self::slot(slide, step, slot);
        if let Some(source) = slide.slots().get_by_str(slot).and_then(|s| {
            s.fragments()
                .iter()
                .enumerate()
                .find(|(index, _)| format!("{slot}:{index}") == id)
        }) {
            context.line = source.1.line();
        }
        context.fragment = id.to_owned();
        context
    }

    fn error(&self, message: impl Into<String>) -> InvalidMeasurement {
        InvalidMeasurement {
            key: self.key.to_owned(),
            step: self.step,
            slot: self.slot.to_owned(),
            fragment: self.fragment.clone(),
            line: self.line,
            message: message.into(),
        }
    }
}

fn visible(fragment: &SourceFragment<ResolvedImagePath>, step: usize, mode: PublicReveal) -> bool {
    if let FragmentKind::Footnotes { entries } = fragment.kind() {
        return entries.iter().any(|entry| {
            mode == PublicReveal::Final || entry.reveal_step().is_none_or(|start| start <= step)
        });
    }
    mode == PublicReveal::Final || fragment.reveal_span().is_none_or(|span| span.start <= step)
}

fn validate_page(
    deck: &Deck<Rendered>,
    slide: &RenderedSlide,
    page: &MeasuredPage,
    mode: PublicReveal,
) -> Result<(), InvalidMeasurement> {
    let mut seen = BTreeSet::new();
    for slot in &page.slots {
        let context = Context::slot(slide, page.step, &slot.name);
        if slide.slots().get_by_str(&slot.name).is_none() {
            let mut context = context;
            if let Some(fragment) = slot.fragments.first() {
                context.fragment.clone_from(&fragment.id);
            }
            return Err(context.error("unknown slot"));
        }
        if !seen.insert(slot.name.as_str()) {
            return Err(context.error("duplicate slot"));
        }
    }
    for name in slide.slots().keys() {
        if !seen.contains(name.as_str()) {
            return Err(Context::slot(slide, page.step, name.as_str()).error("missing slot"));
        }
    }
    for ((name, source_slot), measured_slot) in slide.slots().iter().zip(&page.slots) {
        let context = Context::slot(slide, page.step, name.as_str());
        if measured_slot.name != name.as_str() {
            return Err(context.error("slot order differs from layout declaration order"));
        }
        validate_rect(measured_slot.frame, false, "slot frame", &context)?;
        let expected: Vec<_> = source_slot
            .fragments()
            .iter()
            .enumerate()
            .filter(|(_, fragment)| visible(fragment, page.step, mode))
            .collect();
        let mut seen = BTreeSet::new();
        for fragment in &measured_slot.fragments {
            let context = Context::measured(slide, page.step, name.as_str(), &fragment.id);
            if !seen.insert(fragment.id.as_str()) {
                return Err(context.error("duplicate fragment"));
            }
            if !expected
                .iter()
                .any(|(index, _)| fragment.id == format!("{}:{index}", name.as_str()))
            {
                return Err(context.error("unknown fragment or fragment not visible at this step"));
            }
        }
        for (index, fragment) in &expected {
            let context = Context::fragment(slide, page.step, name.as_str(), *index, fragment);
            if !seen.contains(context.fragment.as_str()) {
                return Err(context.error("missing fragment"));
            }
        }
        for ((index, source), fragment) in expected.into_iter().zip(&measured_slot.fragments) {
            let context = Context::fragment(slide, page.step, name.as_str(), index, source);
            if fragment.id != context.fragment {
                return Err(context.error("fragment order differs from retained IR"));
            }
            validate_rect(fragment.rect, true, "fragment rect", &context)?;
            validate_optional_text(fragment.r#box.fill.as_deref(), "box fill", &context)?;
            validate_border(fragment.r#box.border.as_ref(), &context)?;
            nonnegative(fragment.r#box.radius_px, "box radius", &context)?;
            for decoration in &fragment.decorations {
                validate_rect(decoration.rect, true, "decoration rect", &context)?;
                validate_optional_text(decoration.fill.as_deref(), "decoration fill", &context)?;
                validate_border(decoration.border.as_ref(), &context)?;
                if decoration.fill.is_none() && decoration.border.is_none() {
                    return Err(context.error("decoration has neither fill nor border"));
                }
            }
            validate_content(source, &fragment.content, page.step, mode, &context)?;
        }
    }
    if let Some(number) = &page.page_number {
        let mut context = Context::page(Some(slide), page.step);
        context.slot = "<pageNumber>";
        context.fragment = "<pageNumber>".into();
        if deck.settings().page_numbers().is_none() || slide.page_number_hidden() {
            return Err(context.error("page number measured although disabled"));
        }
        validate_rect(number.rect, true, "page number rect", &context)?;
        nonempty(&number.text, "page number text", &context)?;
        validate_run(&number.style, &context)?;
    }
    Ok(())
}

fn validate_content(
    source: &SourceFragment<ResolvedImagePath>,
    content: &MeasuredContent,
    step: usize,
    mode: PublicReveal,
    context: &Context<'_>,
) -> Result<(), InvalidMeasurement> {
    // No wildcard: every new IR kind must make an explicit export decision here.
    let compatible = match source.kind() {
        FragmentKind::Heading { .. }
        | FragmentKind::Paragraph
        | FragmentKind::Text
        | FragmentKind::Code
        | FragmentKind::List
        | FragmentKind::Blockquote
        | FragmentKind::Footnotes { .. } => matches!(content, MeasuredContent::Text { .. }),
        FragmentKind::Table => matches!(content, MeasuredContent::Table { .. }),
        FragmentKind::Math { .. }
        | FragmentKind::EmbedCard { .. }
        | FragmentKind::GenericEmbedCard { .. } => matches!(content, MeasuredContent::Raster {}),
        FragmentKind::Image { src, .. } => {
            let needs_conversion = src.as_str().rsplit_once('.').is_some_and(|(_, extension)| {
                extension.eq_ignore_ascii_case("svg") || extension.eq_ignore_ascii_case("webp")
            });
            matches!(content, MeasuredContent::Picture { .. })
                || (needs_conversion && matches!(content, MeasuredContent::Raster {}))
        }
        FragmentKind::SlotGroup { .. } => {
            return Err(context.error("unexpanded slot group in retained IR"))
        }
    };
    if !compatible {
        return Err(context.error(format!(
            "incompatible content kind for {}",
            source.kind().removal_noun()
        )));
    }
    match content {
        MeasuredContent::Text { paragraphs } => {
            validate_paragraphs(paragraphs, context)?;
            let has_content = paragraphs.iter().any(|p| {
                p.list.is_some()
                    || p.runs
                        .iter()
                        .any(|r| !r.text.is_empty() || r.break_before > 0)
            });
            let empty_code =
                matches!(source.kind(), FragmentKind::Code) && source.code_text().trim().is_empty();
            if !(has_content || empty_code) {
                return Err(context.error("text payload contains no content"));
            }
            if matches!(source.kind(), FragmentKind::List) {
                let expected = visible_list_levels(source, step, mode);
                let actual: Vec<_> = paragraphs
                    .iter()
                    .filter(|p| p.list.as_ref().is_some_and(|marker| !marker.continuation))
                    .map(|p| p.level)
                    .collect();
                if actual != expected {
                    return Err(context.error(format!(
                        "visible list items: expected levels {expected:?}, got {actual:?}"
                    )));
                }
            }
            if let FragmentKind::Footnotes { entries } = source.kind() {
                let expected = entries
                    .iter()
                    .filter(|entry| {
                        mode == PublicReveal::Final
                            || entry.reveal_step().is_none_or(|start| start <= step)
                    })
                    .count();
                let actual = paragraphs
                    .iter()
                    .filter(|p| {
                        p.level == 0 && p.list.as_ref().is_some_and(|marker| !marker.continuation)
                    })
                    .count();
                if actual != expected {
                    return Err(context.error(format!(
                        "visible footnotes: expected {expected}, got {actual}"
                    )));
                }
            }
        }
        MeasuredContent::Table { columns, rows } => {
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
                return Err(context.error("table dimensions differ from retained IR"));
            }
            for &column in columns {
                positive(column, "table column width", context)?;
            }
            for row in rows {
                positive(row.height_px, "table row height", context)?;
                if row.cells.len() != columns.len() {
                    return Err(context.error("table row has wrong cell count"));
                }
                for cell in &row.cells {
                    validate_rect(cell.rect, true, "cell rect", context)?;
                    for padding in [
                        cell.padding.l,
                        cell.padding.t,
                        cell.padding.r,
                        cell.padding.b,
                    ] {
                        nonnegative(padding, "cell padding", context)?;
                    }
                    validate_optional_text(cell.fill.as_deref(), "cell fill", context)?;
                    for border in &cell.borders {
                        validate_border(border.as_ref(), context)?;
                    }
                    validate_paragraphs(&cell.paragraphs, context)?;
                }
            }
        }
        MeasuredContent::Picture { src } => {
            if let FragmentKind::Image { src: expected, .. } = source.kind() {
                if src != expected.as_str() {
                    return Err(context.error("picture source differs from resolved IR asset"));
                }
            }
        }
        MeasuredContent::Raster {} => {}
    }
    Ok(())
}

fn visible_list_levels(
    source: &SourceFragment<ResolvedImagePath>,
    step: usize,
    mode: PublicReveal,
) -> Vec<usize> {
    let mut levels = Vec::new();
    let mut depth = 0;
    let mut top_index = 0;
    let mut item_visible = true;
    // Use the parser/renderer walker, including its Markdown options and its
    // definition of top-level items. Nested items reveal with their parent.
    walk_body_markdown_list_items(source.markdown(), |event, top_level_item| {
        if top_level_item {
            item_visible = mode == PublicReveal::Final
                || source
                    .reveal_span()
                    .is_none_or(|span| span.start + top_index <= step);
            top_index += 1;
        }
        match event {
            Event::Start(Tag::List(_)) => depth += 1,
            Event::End(TagEnd::List(_)) => depth -= 1,
            Event::Start(Tag::Item) if item_visible => levels.push(depth - 1),
            _ => {}
        }
    });
    levels
}

fn validate_rect(
    rect: Rect,
    content: bool,
    label: &str,
    context: &Context<'_>,
) -> Result<(), InvalidMeasurement> {
    for value in [rect.x, rect.y, rect.w, rect.h] {
        if !value.is_finite() {
            return Err(context.error(format!("{label} coordinates must be finite")));
        }
    }
    if rect.w < 0.0 || rect.h < 0.0 || (content && (rect.w == 0.0 || rect.h == 0.0)) {
        return Err(context.error(format!(
            "{label} size must be {}",
            if content { "positive" } else { "nonnegative" }
        )));
    }
    Ok(())
}

fn nonnegative(value: f64, label: &str, context: &Context<'_>) -> Result<(), InvalidMeasurement> {
    if !value.is_finite() || value < 0.0 {
        return Err(context.error(format!("{label} must be finite and nonnegative")));
    }
    Ok(())
}

fn positive(value: f64, label: &str, context: &Context<'_>) -> Result<(), InvalidMeasurement> {
    if !value.is_finite() || value <= 0.0 {
        return Err(context.error(format!("{label} must be finite and positive")));
    }
    Ok(())
}

fn nonempty(value: &str, label: &str, context: &Context<'_>) -> Result<(), InvalidMeasurement> {
    if value.trim().is_empty() {
        return Err(context.error(format!("{label} must not be empty")));
    }
    Ok(())
}

fn validate_optional_text(
    value: Option<&str>,
    label: &str,
    context: &Context<'_>,
) -> Result<(), InvalidMeasurement> {
    if let Some(value) = value {
        nonempty(value, label, context)?;
    }
    Ok(())
}

fn validate_border(
    border: Option<&MeasuredBorder>,
    context: &Context<'_>,
) -> Result<(), InvalidMeasurement> {
    if let Some(border) = border {
        positive(border.width_px, "border width", context)?;
        nonempty(&border.color, "border color", context)?;
    }
    Ok(())
}

fn validate_paragraphs(
    paragraphs: &[MeasuredParagraph],
    context: &Context<'_>,
) -> Result<(), InvalidMeasurement> {
    if paragraphs.is_empty() {
        return Err(context.error("missing text paragraphs"));
    }
    for paragraph in paragraphs {
        if !matches!(
            paragraph.align.as_str(),
            "left" | "center" | "right" | "justify" | "start" | "end"
        ) {
            return Err(context.error("unsupported paragraph alignment"));
        }
        nonnegative(paragraph.space_before_px, "paragraph space before", context)?;
        positive(paragraph.line_pitch_px, "paragraph line pitch", context)?;
        if let Some(marker) = &paragraph.list {
            if marker.start.is_some() && (!marker.ordered || marker.continuation) {
                return Err(context.error("list start requires an ordered, non-continuation item"));
            }
        }
        for run in &paragraph.runs {
            validate_run(run, context)?;
        }
    }
    Ok(())
}

fn validate_run(run: &MeasuredRun, context: &Context<'_>) -> Result<(), InvalidMeasurement> {
    nonempty(&run.font_family, "computed font family", context)?;
    nonempty(&run.color, "run color", context)?;
    positive(run.size_px, "run font size", context)?;
    if !run.letter_spacing_px.is_finite() {
        return Err(context.error("letter spacing must be finite"));
    }
    validate_optional_text(run.highlight.as_deref(), "run highlight", context)?;
    Ok(())
}

fn uses_family(content: &MeasuredContent, family: &str) -> bool {
    let paragraphs_use_family = |paragraphs: &[MeasuredParagraph]| {
        paragraphs
            .iter()
            .any(|p| p.runs.iter().any(|run| run.font_family == family))
    };
    match content {
        MeasuredContent::Text { paragraphs } => paragraphs_use_family(paragraphs),
        MeasuredContent::Table { rows, .. } => rows
            .iter()
            .any(|r| r.cells.iter().any(|c| paragraphs_use_family(&c.paragraphs))),
        MeasuredContent::Picture { .. } | MeasuredContent::Raster {} => false,
    }
}

fn validate_fonts(
    deck: &Deck<Rendered>,
    measurement: &PptxMeasurement,
) -> Result<(), InvalidMeasurement> {
    let mut seen = BTreeSet::new();
    for font in &measurement.fonts {
        let first = deck.slides().first();
        let first_step = match deck.settings().public_reveal() {
            PublicReveal::Final => first.map_or(0, RenderedSlide::reveal_steps),
            PublicReveal::Steps => 0,
        };
        let mut context = Context::page(first, first_step);
        'pages: for (slide, page) in deck.slides().iter().flat_map(|slide| {
            measurement
                .pages
                .iter()
                .filter(move |page| page.key == slide.key().as_str())
                .map(move |page| (slide, page))
        }) {
            for slot in &page.slots {
                for fragment in &slot.fragments {
                    if uses_family(&fragment.content, &font.css_family) {
                        context = Context::measured(slide, page.step, &slot.name, &fragment.id);
                        break 'pages;
                    }
                }
            }
            if page
                .page_number
                .as_ref()
                .is_some_and(|number| number.style.font_family == font.css_family)
            {
                context = Context::page(Some(slide), page.step);
                context.slot = "<pageNumber>";
                context.fragment = "<pageNumber>".into();
                break;
            }
        }
        nonempty(&font.css_family, "font CSS family", &context)?;
        if !seen.insert(&font.css_family) {
            return Err(context.error("duplicate font resolution"));
        }
        for resolved in std::iter::once(&font.latin).chain(font.east_asian.iter()) {
            nonempty(&resolved.family, "resolved font family", &context)?;
            if resolved.family.starts_with('+') {
                return Err(context.error("resolved font must not be a theme-font reference"));
            }
        }
    }
    Ok(())
}
