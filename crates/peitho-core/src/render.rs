use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, BTreeSet},
    error::Error,
    fmt::Write as _,
    ops::Range,
};

use html_escape::{encode_double_quoted_attribute, encode_text};
use lol_html::{
    doc_comments, element, errors::RewritingError, html_content::ContentType, rewrite_str,
    HtmlRewriter, RewriteStrSettings, Settings,
};
use pulldown_cmark::{
    html, Alignment, CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd,
};

use crate::{
    domain::{
        Accepts, AspectRatio, ContainerCodeLanguage, EditableSpan, FootnoteEntry, FragmentKind,
        RenderedSlide, ResolvedImagePath, RevealSpan, SlotMap, SlotName, SourceFragment,
        SourceSpan,
    },
    embed_card::{generic_embed_card_css, EmbedCardAssets},
    emphasis::{emphasis_code, EmphasisMark, LineEmphasis, LineMark},
    error::{BuildError, ErrorKind, Result},
    export::measured::measure::{
        measurement_content_kind, measurement_fragments, measurement_pages, measurement_slots,
        ContentKind,
    },
    fence_info::CodeTitle,
    highlight::{render_plain_lines, Highlighter},
    layout::LayoutAssets,
    math::MathAssets,
    phase::{
        Checked, CheckedSlide, CheckedSlot, Deck, DeckLang, PageNumberFormat, PublicReveal,
        Rendered,
    },
    theme::{build_font_scope_css, ThemeCss},
};

const PDF_FLATTEN_JS: &str = include_str!("pdf_flatten.js");
const DISTRIBUTION_VIEWER_JS: &str =
    include_str!("../../../packages/peitho-present/dist/viewer.js");
const EXPORT_MEASURE_JS: &str =
    include_str!("../../../packages/peitho-present/dist/export-measure.js");
// An identity transform keeps absolute/fixed layout children anchored to the
// slide even without page-number positioning, just as on the fitted surfaces.
const UNSCALED_SLIDE_RULE: &str = ".peitho-slide { transform: scale(1); }";
// Chrome dithers gradients in raster-tile coordinates, and tiles are laid out
// from the origin of the composited layer they belong to (measured in software
// raster: a 254 device-pixel pitch, which a 720px slide at 2x is not a multiple
// of). In one document-wide layer the same background therefore has other
// pixels on every page, and no two captures share a pixel hash (Issue #871). A
// layer per canvas-sized wrap starts every slide's tiles at the slide's own
// origin. It must be the clipping wrap, not the slide: content overflowing the
// slide to the top or left moves a slide layer's origin (measured).
const EXPORT_SLIDE_LAYER_RULE: &str = ".peitho-slide-wrap { will-change: transform; }";
const LINT_MEASURE_JS: &str = include_str!("lint_measure.js");
const CODE_EMPHASIS_CSS: &str = include_str!("../assets/code-emphasis.css");
const CODE_TITLE_CSS: &str = include_str!("../assets/code-title.css");
const EDIT_SOURCE_SPAN_ATTRIBUTE: &str = "data-peitho-src";
const EDIT_MARKDOWN_ATTRIBUTE: &str = "data-peitho-md";
/// Prefix of preview-only edit marker comment contents (without HTML delimiters).
pub const EDIT_COMMENT_PREFIX: &str = "peitho-edit ";

#[cfg_attr(any(test, feature = "ts-bindings"), derive(ts_rs::TS))]
#[cfg_attr(
    any(test, feature = "ts-bindings"),
    ts(export, export_to = "../../bindings/")
)]
#[derive(serde::Serialize)]
struct EditCommentPayload<'a> {
    start: usize,
    end: usize,
    md: &'a str,
}

/// Private preview or export measurement metadata found in distribution HTML.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrivateAnnotationHit {
    EditSourceSpanAttribute,
    EditMarkdownAttribute,
    EditMarkerComment,
    MeasureFragmentAttribute,
    MeasureSlotAttribute,
    MeasureAcceptsAttribute,
    MeasureRasterAttribute,
    MeasureMarkerComment,
}

impl PrivateAnnotationHit {
    fn html_token(self) -> (&'static str, &'static str) {
        match self {
            Self::EditSourceSpanAttribute => ("attribute", EDIT_SOURCE_SPAN_ATTRIBUTE),
            Self::EditMarkdownAttribute => ("attribute", EDIT_MARKDOWN_ATTRIBUTE),
            Self::EditMarkerComment => ("comment", EDIT_COMMENT_PREFIX.trim_end()),
            Self::MeasureFragmentAttribute => ("attribute", "data-peitho-frag"),
            Self::MeasureSlotAttribute => ("attribute", "data-peitho-slot"),
            Self::MeasureAcceptsAttribute => ("attribute", "data-peitho-accepts"),
            Self::MeasureRasterAttribute => ("attribute", "data-peitho-export-raster"),
            Self::MeasureMarkerComment => ("comment", "peitho-frag"),
        }
    }

    /// Describe the real HTML attribute or comment for a publish diagnostic.
    pub fn display_name(self) -> String {
        let (kind, name) = self.html_token();
        format!("{kind} {name}")
    }

    /// Name the private surface without changing existing preview diagnostics.
    pub fn surface(self) -> &'static str {
        match self {
            Self::EditSourceSpanAttribute
            | Self::EditMarkdownAttribute
            | Self::EditMarkerComment => "preview-only",
            Self::MeasureFragmentAttribute
            | Self::MeasureSlotAttribute
            | Self::MeasureAcceptsAttribute
            | Self::MeasureRasterAttribute
            | Self::MeasureMarkerComment => "private export measurement",
        }
    }
}

pub(crate) fn code_emphasis_css() -> &'static str {
    CODE_EMPHASIS_CSS
}

pub(crate) fn code_title_css() -> &'static str {
    CODE_TITLE_CSS
}

pub(crate) const BODY_MARKDOWN_OPTIONS: Options = Options::ENABLE_OLD_FOOTNOTES
    .union(Options::ENABLE_STRIKETHROUGH)
    .union(Options::ENABLE_TABLES);

/// Controls whether rendered blocks expose parser-authorized editing metadata.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditAnnotations {
    /// Preserve the ordinary rendered HTML byte-for-byte.
    Off,
    /// Annotate exact renderer/parser range matches for preview editing.
    On,
}

/// Private projection switch: no public render entry point accepts this mode.
#[derive(Clone, Copy)]
enum MeasureAnnotations<T = ()> {
    Off,
    On(T),
}

impl<T> MeasureAnnotations<T> {
    fn is_on(&self) -> bool {
        matches!(self, Self::On(_))
    }
    fn as_ref(&self) -> MeasureAnnotations<&T> {
        match self {
            Self::Off => MeasureAnnotations::Off,
            Self::On(value) => MeasureAnnotations::On(value),
        }
    }
}

/// Retain the original rendering inputs for projections of checked IR. The
/// highlighter shares its loaded syntax set; projection never loads another.
#[derive(Clone)]
pub(crate) struct RenderResources {
    highlighter: Highlighter,
    layout_assets: LayoutAssets,
}

impl std::fmt::Debug for RenderResources {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RenderResources")
            .field("layout_assets", &self.layout_assets)
            .finish_non_exhaustive()
    }
}

struct MeasureFragment<'a> {
    key: &'a str,
    slot: &'a str,
    id: String,
    source: &'a SourceFragment<ResolvedImagePath>,
    content: ContentKind<'a>,
}

struct MeasureSlot<'a> {
    key: &'a str,
    name: &'a SlotName,
    source: &'a CheckedSlot<ResolvedImagePath>,
    fragments: Vec<MeasureFragment<'a>>,
}

impl<'a> MeasureSlot<'a> {
    fn new(
        key: &'a str,
        name: &'a SlotName,
        source: &'a CheckedSlot<ResolvedImagePath>,
    ) -> Result<Self> {
        let fragments = measurement_fragments(name, source)
            .map(|(id, fragment)| {
                let mut annotation = MeasureFragment {
                    key,
                    slot: name.as_str(),
                    id,
                    source: fragment,
                    content: ContentKind::Text,
                };
                annotation.content = measurement_content_kind(fragment)
                    .map_err(|message| annotation.error(message))?;
                Ok(annotation)
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(Self {
            key,
            name,
            source,
            fragments,
        })
    }
}

impl<'a> MeasureAnnotations<&'a MeasureSlot<'a>> {
    fn fragment(self, index: usize) -> MeasureAnnotations<&'a MeasureFragment<'a>> {
        match self {
            Self::Off => MeasureAnnotations::Off,
            // On contains the exact checked-slot walker output. An absent
            // annotation can never be interpreted as Off.
            Self::On(slot) => MeasureAnnotations::On(&slot.fragments[index]),
        }
    }

    fn slot_attributes(self) -> String {
        match self {
            Self::Off => String::new(),
            Self::On(slot) => format!(
                r#" data-peitho-slot="{}" data-peitho-accepts="{}""#,
                slot.name.as_str(),
                slot.source.contract().accepts
            ),
        }
    }
}

impl MeasureFragment<'_> {
    fn error(&self, message: impl std::fmt::Display) -> BuildError {
        BuildError::new(
            ErrorKind::Layout,
            Some(self.source.line()),
            format!(
                "slide '{}', slot '{}', fragment '{}': {message}",
                self.key, self.slot, self.id
            ),
            "report this issue with the slide Markdown and layout that triggered it",
        )
    }

    fn attributes(&self) -> String {
        format!(
            r#" data-peitho-frag="{}"{}"#,
            self.id,
            match &self.content {
                ContentKind::Raster {
                    reason: Some(reason),
                } => format!(
                    " data-peitho-export-raster=\"{}\"",
                    encode_double_quoted_attribute(
                        &serde_json::to_string(
                            &crate::export::measured::measure::RasterReason::Fragment(
                                reason.clone()
                            )
                        )
                        .expect("raster reason serializes")
                    )
                ),
                ContentKind::Raster { reason: None } => " data-peitho-export-raster".into(),
                ContentKind::Text | ContentKind::Table | ContentKind::Picture { .. } =>
                    String::new(),
            }
        )
    }
}

/// Stamp a root at its render seam, never recover fragments from finished HTML.
fn measure_root(
    html: &mut String,
    annotation: MeasureAnnotations<&MeasureFragment<'_>>,
) -> Result<()> {
    if let MeasureAnnotations::On(annotation) = annotation {
        let end = html
            .find('>')
            .filter(|_| html.starts_with('<'))
            .ok_or_else(|| annotation.error("fragment produced no annotatable element root"))?;
        html.insert_str(end, &annotation.attributes());
    }
    Ok(())
}

/// Audit annotations only, never infer IR from HTML. Every slot emission seam
/// must prove total coverage against the same walker used by validation.
fn verify_measure_slot_annotations(
    html: &str,
    key: &str,
    name: &SlotName,
    slot: &CheckedSlot<ResolvedImagePath>,
) -> Result<()> {
    let expected = measurement_fragments(name, slot).collect::<Vec<_>>();
    let error = |id: &str, message: String| {
        BuildError::new(
            ErrorKind::Layout,
            expected
                .iter()
                .find(|(candidate, _)| candidate == id)
                .map(|(_, source)| source.line()),
            format!(
                "slide '{key}', slot '{}', fragment '{id}': {message}",
                name.as_str()
            ),
            "report this issue with the slide Markdown and layout that triggered it",
        )
    };
    let emitted = RefCell::new(BTreeSet::new());
    rewrite_str(
        html,
        RewriteStrSettings {
            element_content_handlers: vec![element!("[data-peitho-frag]", |element| {
                emitted
                    .borrow_mut()
                    .insert(element.get_attribute("data-peitho-frag").unwrap());
                Ok(())
            })],
            document_content_handlers: vec![doc_comments!(|comment| {
                if let Some(id) = comment.text().strip_prefix("peitho-frag ") {
                    emitted.borrow_mut().insert(id.to_owned());
                }
                Ok(())
            })],
            ..RewriteStrSettings::new()
        },
    )
    .map_err(|cause| {
        error(
            expected.first().map_or("<none>", |(id, _)| id),
            format!("annotation audit failed: {cause}"),
        )
    })?;
    let emitted = emitted.into_inner();
    for (id, _) in &expected {
        if !emitted.contains(id) {
            return Err(error(
                id,
                "missing fragment annotation at slot emission seam".into(),
            ));
        }
    }
    for id in emitted {
        if !expected.iter().any(|(expected, _)| *expected == id) {
            return Err(error(
                &id,
                "unexpected fragment annotation at slot emission seam".into(),
            ));
        }
    }
    Ok(())
}

pub(crate) fn walk_body_markdown_list_items<'a>(
    markdown: &'a str,
    mut visit: impl FnMut(Event<'a>, bool),
) {
    walk_body_markdown_list_items_with_ranges(markdown, |event, _range, top_level_item| {
        visit(event, top_level_item);
    });
}

pub(crate) fn walk_body_markdown_list_items_with_ranges<'a>(
    markdown: &'a str,
    mut visit: impl FnMut(Event<'a>, Range<usize>, bool),
) {
    let mut list_depth = 0usize;
    for (event, range) in Parser::new_ext(markdown, BODY_MARKDOWN_OPTIONS).into_offset_iter() {
        match event {
            Event::Start(Tag::List(kind)) => {
                list_depth += 1;
                visit(Event::Start(Tag::List(kind)), range, false);
            }
            Event::End(TagEnd::List(kind)) => {
                visit(Event::End(TagEnd::List(kind)), range, false);
                list_depth = list_depth.saturating_sub(1);
            }
            Event::Start(Tag::Item) if list_depth == 1 => {
                visit(Event::Start(Tag::Item), range, true);
            }
            event => visit(event, range, false),
        }
    }
}

/// Render a checked deck whose image paths have already been resolved.
///
/// The `ResolvedImagePath` type parameter is part of the safety boundary:
/// callers cannot pass `Deck<Checked<RawImagePath>>`, so raw Markdown paths
/// cannot reach `<img src>` generation by convention or accident.
pub fn render_deck(
    deck: Deck<Checked<ResolvedImagePath>>,
    highlighter: &Highlighter,
    theme_css: ThemeCss,
    edit_annotations: EditAnnotations,
    layout_assets: &LayoutAssets,
) -> Result<Deck<Rendered>> {
    let (settings, checked_slides) = deck.into_checked_parts();
    let breaks = settings.breaks();
    let page_numbers = settings.page_numbers();
    let slide_count = checked_slides.len();
    let mut slides = Vec::new();
    let mut uses_math = false;
    let mut uses_embed_card = false;
    let mut uses_generic_embed_card = false;
    let mut uses_static_emphasis = false;
    let mut uses_code_title = false;
    for slide in checked_slides {
        uses_math |= slide_uses_math(slide.slots());
        uses_embed_card |= slide_uses_embed_card(slide.slots());
        uses_generic_embed_card |= slide_uses_generic_embed_card(slide.slots());
        uses_static_emphasis |= slide_uses_static_emphasis(slide.slots());
        uses_code_title |= slide_uses_code_title(slide.slots());
        let html = render_slide(
            &slide,
            breaks,
            SlideRenderAttributes::for_slide(&slide, page_numbers, slide_count),
            DeckRenderContext {
                highlighter,
                edit_annotations,
                layout_assets,
            },
        )?;
        slides.push(RenderedSlide::new(slide, html));
    }
    let math_assets = uses_math.then_some(MathAssets::katex());
    let embed_card_assets =
        (uses_embed_card || uses_generic_embed_card).then_some(EmbedCardAssets::builtin());
    let mut css_parts = Vec::new();
    if let Some(math) = math_assets.as_ref() {
        css_parts.push(math.css());
    }
    if let Some(card) = embed_card_assets.as_ref() {
        css_parts.push(card.css());
    }
    if uses_generic_embed_card {
        css_parts.push(generic_embed_card_css());
    }
    if uses_static_emphasis {
        css_parts.push(code_emphasis_css());
    }
    if uses_code_title {
        css_parts.push(code_title_css());
    }
    let css = if css_parts.is_empty() {
        theme_css.as_str().to_owned()
    } else {
        let (prelude, rest) = theme_css.split_at_prelude();
        let mut parts = Vec::with_capacity(css_parts.len() + 2);
        if !prelude.is_empty() {
            parts.push(prelude);
        }
        parts.extend(css_parts);
        parts.push(rest);
        parts.join("\n")
    };
    let font_scope_css = build_font_scope_css(&theme_css, &css);
    Ok(Deck::rendered(
        settings,
        slides,
        css,
        font_scope_css,
        theme_css.into_stylesheet_imports(),
        math_assets,
        RenderResources {
            highlighter: highlighter.clone(),
            layout_assets: layout_assets.clone(),
        },
    ))
}

fn slide_uses_math(slots: &SlotMap<CheckedSlot<ResolvedImagePath>>) -> bool {
    slots.values().any(|slot| {
        slot.fragments()
            .iter()
            .any(|fragment| matches!(fragment.kind(), FragmentKind::Math { .. }))
    })
}

fn slide_uses_embed_card(slots: &SlotMap<CheckedSlot<ResolvedImagePath>>) -> bool {
    slots.values().any(|slot| {
        slot.fragments()
            .iter()
            .any(|fragment| matches!(fragment.kind(), FragmentKind::EmbedCard { .. }))
    })
}

fn slide_uses_generic_embed_card(slots: &SlotMap<CheckedSlot<ResolvedImagePath>>) -> bool {
    slots.values().any(|slot| {
        slot.fragments()
            .iter()
            .any(|fragment| matches!(fragment.kind(), FragmentKind::GenericEmbedCard { .. }))
    })
}

fn slide_uses_static_emphasis(slots: &SlotMap<CheckedSlot<ResolvedImagePath>>) -> bool {
    slots.values().any(|slot| {
        slot.fragments()
            .iter()
            .any(|fragment| fragment.emphasis().is_some_and(LineEmphasis::is_static))
    })
}

fn slide_uses_code_title(slots: &SlotMap<CheckedSlot<ResolvedImagePath>>) -> bool {
    slots.values().any(|slot| {
        slot.fragments()
            .iter()
            .any(|fragment| fragment.code_title().is_some())
    })
}

#[derive(Clone, Copy)]
struct SlideRenderAttributes {
    page_number: Option<usize>,
    page_total: Option<usize>,
    reveal_steps: usize,
}

impl SlideRenderAttributes {
    fn for_slide(
        slide: &CheckedSlide<ResolvedImagePath>,
        page_numbers: Option<PageNumberFormat>,
        slide_count: usize,
    ) -> Self {
        let (page_number, page_total) = match (slide.page_number_hidden(), page_numbers) {
            (true, _) | (false, None) => (None, None),
            (false, Some(PageNumberFormat::Current)) => (Some(slide.index() + 1), None),
            (false, Some(PageNumberFormat::CurrentOfTotal)) => {
                (Some(slide.index() + 1), Some(slide_count))
            }
        };
        Self {
            page_number,
            page_total,
            reveal_steps: slide.step_count(),
        }
    }
}

/// Deck-wide rendering inputs, the same for every slide in one `render_deck`
/// call — unlike [`SlideRenderAttributes`], which differs per slide.
#[derive(Clone, Copy)]
struct DeckRenderContext<'a> {
    highlighter: &'a Highlighter,
    edit_annotations: EditAnnotations,
    layout_assets: &'a LayoutAssets,
}

fn render_slide(
    slide: &CheckedSlide<ResolvedImagePath>,
    breaks: bool,
    attrs: SlideRenderAttributes,
    context: DeckRenderContext<'_>,
) -> Result<String> {
    render_slide_with_annotations(slide, breaks, attrs, context, MeasureAnnotations::Off)
}

fn render_slide_with_annotations(
    slide: &CheckedSlide<ResolvedImagePath>,
    breaks: bool,
    attrs: SlideRenderAttributes,
    context: DeckRenderContext<'_>,
    measure_annotations: MeasureAnnotations,
) -> Result<String> {
    let DeckRenderContext {
        highlighter,
        edit_annotations,
        layout_assets,
    } = context;
    let slots = slide.slots();
    let layout = slide.layout();
    let mut output = Vec::new();
    let key_value = slide.key().as_str().to_owned();
    let footnote_numbers = collect_footnote_numbers(slots);
    let page_number_value = attrs.page_number.map(|number| number.to_string());
    let page_total_value = attrs.page_total.map(|total| total.to_string());
    let reveal_steps_value = (attrs.reveal_steps > 0).then(|| attrs.reveal_steps.to_string());
    let mut empty_slot_names = slots
        .iter()
        .filter(|(_, slot)| slot.fragments().is_empty())
        .map(|(name, _)| name.as_str())
        .collect::<Vec<_>>();
    // Preserve the existing HTML attribute bytes independently of slot order.
    empty_slot_names.sort_unstable();
    let empty_slots_value = (!empty_slot_names.is_empty()).then(|| empty_slot_names.join(" "));
    let slot_values = slots.clone();
    let mut handlers = vec![
        element!("section", move |el| {
            el.set_attribute("data-slide-key", &key_value)?;
            if let Some(empty_slots) = &empty_slots_value {
                el.set_attribute("data-empty-slots", empty_slots)?;
            }
            if let Some(number) = &page_number_value {
                el.set_attribute("data-peitho-page-number", number)?;
            }
            if let Some(total) = &page_total_value {
                el.set_attribute("data-peitho-page-total", total)?;
            }
            if let Some(total) = &reveal_steps_value {
                el.set_attribute("data-reveal-steps", total)?;
            }
            if measure_annotations.is_on() {
                el.set_attribute("data-peitho-step", &attrs.reveal_steps.to_string())?;
            }
            let existing = el.get_attribute("class").unwrap_or_default();
            let class = if existing
                .split_whitespace()
                .any(|part| part == "peitho-slide")
            {
                existing
            } else if existing.is_empty() {
                "peitho-slide".to_owned()
            } else {
                format!("{existing} peitho-slide")
            };
            el.set_attribute("class", &class)?;
            Ok(())
        }),
        element!("slot", move |el| {
            let raw_name = el.get_attribute("name").ok_or_else(|| {
                box_build_error(BuildError::new(
                    ErrorKind::Layout,
                    None,
                    "slot is missing 'name'",
                    "add a name attribute to the slot",
                ))
            })?;
            let slot = SlotName::new(raw_name).map_err(|message| {
                box_build_error(BuildError::new(
                    ErrorKind::Layout,
                    None,
                    message,
                    "rename the slot",
                ))
            })?;
            let checked_slot = slot_values
                .get(&slot)
                .expect("checked slides contain every layout slot");
            let html = render_slot(
                &slot,
                checked_slot,
                BodyRenderContext {
                    breaks,
                    footnote_numbers: &footnote_numbers,
                    highlighter,
                    edit_annotations,
                    measure_fragment: MeasureAnnotations::Off,
                },
                measure_annotations,
                slide.key().as_str(),
            )
            .map_err(box_build_error)?;
            el.replace(&html, ContentType::Html);
            Ok(())
        }),
    ];

    // Point the layout's own asset references at the copies the resolver placed
    // under `assets/`. Skipped entirely for a layout that references nothing, so
    // such decks emit byte-identical HTML.
    if layout_assets.has_any(layout.name()) {
        for (tag, attributes) in crate::layout::ASSET_ATTRIBUTES {
            let layout_name = layout.name().to_owned();
            handlers.push(element!(*tag, move |el| {
                for attribute in *attributes {
                    let Some(raw) = el.get_attribute(attribute) else {
                        continue;
                    };
                    // A reference the resolver did not register (external, data:,
                    // fragment, rooted) is left exactly as the author wrote it.
                    if let Some(resolved) = layout_assets.get(&layout_name, &raw) {
                        el.set_attribute(attribute, resolved.as_str())?;
                    }
                }
                Ok(())
            }));
        }
    }

    let mut rewriter = HtmlRewriter::new(
        Settings {
            element_content_handlers: handlers,
            ..Settings::default()
        },
        |chunk: &[u8]| output.extend_from_slice(chunk),
    );
    rewriter
        .write(layout.html().as_bytes())
        .map_err(render_error)?;
    rewriter.end().map_err(render_error)?;
    String::from_utf8(output).map_err(|err| {
        BuildError::new(
            ErrorKind::Layout,
            None,
            format!("rendered HTML is not UTF-8: {err}"),
            "keep layouts and generated fragments as UTF-8",
        )
    })
}

fn render_slot(
    slot: &SlotName,
    checked_slot: &CheckedSlot<ResolvedImagePath>,
    context: BodyRenderContext<'_>,
    measure_annotations: MeasureAnnotations,
    slide_key: &str,
) -> Result<String> {
    let BodyRenderContext {
        breaks,
        footnote_numbers,
        highlighter,
        edit_annotations,
        ..
    } = context;
    let accepts = checked_slot.contract().accepts;
    let fragments = checked_slot.fragments();
    let annotations = match measure_annotations {
        MeasureAnnotations::Off => MeasureAnnotations::Off,
        MeasureAnnotations::On(()) => {
            MeasureAnnotations::On(MeasureSlot::new(slide_key, slot, checked_slot)?)
        }
    };
    let measure = annotations.as_ref();
    let slot_attrs = measure.slot_attributes();
    if fragments.is_empty() {
        if let MeasureAnnotations::On(slot) = measure {
            verify_measure_slot_annotations("", slot.key, slot.name, slot.source)?;
        }
        return Ok(String::new());
    }

    let class_name = slot.class_name();
    let html = match accepts {
        Accepts::Inline => {
            let rendered_fragments = fragments
                .iter()
                .map(|fragment| {
                    render_heading_inline_fragment(fragment, footnote_numbers, edit_annotations)
                })
                .collect::<Result<Vec<_>>>()?;
            let mut html = format!(r#"<span class="{class_name}""#);
            html.push_str(&slot_attrs);
            if let Some(span) = fragments.iter().find_map(SourceFragment::reveal_span) {
                // check.rs rejects revealed fragments that share an inline
                // slot with other content, so render can rely on this shape.
                if fragments.len() > 1 {
                    unreachable!("revealed inline slots carry exactly one fragment");
                }
                write!(html, r#" data-reveal-step="{}""#, span.start).unwrap();
            }
            if let [(_, Some(annotation))] = rendered_fragments.as_slice() {
                push_edit_annotation_attributes(&mut html, annotation);
            }
            html.push('>');
            for (index, (body, annotation)) in rendered_fragments.iter().enumerate() {
                if index > 0 {
                    if edit_annotations == EditAnnotations::On {
                        push_edit_annotation_comment(&mut html, None);
                    }
                    html.push(' ');
                }
                if edit_annotations == EditAnnotations::On && rendered_fragments.len() > 1 {
                    push_edit_annotation_comment(&mut html, annotation.as_ref());
                }
                if let MeasureAnnotations::On(annotation) = measure.fragment(index) {
                    write!(html, "<!--peitho-frag {}-->", annotation.id).unwrap();
                }
                html.push_str(body);
                if measure.is_on() {
                    html.push_str("<!--peitho-frag-->");
                }
            }
            html.push_str("</span>");
            html
        }
        Accepts::Code => render_code_slot(
            &class_name,
            fragments,
            highlighter,
            edit_annotations,
            measure,
        )?,
        Accepts::Image => {
            let context = BodyRenderContext {
                breaks,
                footnote_numbers,
                highlighter,
                edit_annotations,
                measure_fragment: MeasureAnnotations::Off,
            };
            let body = fragments
                .iter()
                .enumerate()
                .map(|(index, fragment)| {
                    let context = BodyRenderContext {
                        measure_fragment: measure.fragment(index),
                        ..context
                    };
                    let mut html = String::new();
                    if let Some(span) = fragment.reveal_span() {
                        ensure_fragment_matches_contract(Accepts::Image, fragment)?;
                        render_revealed_fragment(&mut html, &class_name, fragment, span, context)?;
                    } else {
                        html = render_image_fragment(fragment)?;
                        measure_root(&mut html, context.measure_fragment)?;
                    }
                    Ok(html)
                })
                .collect::<Result<Vec<_>>>()?
                .join("\n");
            format!(r#"<div class="{class_name}"{slot_attrs}>{body}</div>"#)
        }
        Accepts::Blocks | Accepts::Text | Accepts::List => render_block_slot_with_annotations(
            &class_name,
            accepts,
            fragments,
            BodyRenderContext {
                breaks,
                footnote_numbers,
                highlighter,
                edit_annotations,
                measure_fragment: MeasureAnnotations::Off,
            },
            measure,
        )?,
    };
    let html = open_external_links_in_new_tab(&html, fragments[0].line())?;
    if let MeasureAnnotations::On(slot) = measure {
        verify_measure_slot_annotations(&html, slot.key, slot.name, slot.source)?;
    }
    Ok(html)
}

fn open_external_links_in_new_tab(html: &str, line: usize) -> Result<String> {
    rewrite_str(
        html,
        RewriteStrSettings {
            element_content_handlers: vec![element!("a[href]", |el| {
                let href = el
                    .get_attribute("href")
                    .expect("a[href] selector guarantees an href attribute");
                let has_http_scheme = href.split_once(':').is_some_and(|(scheme, _)| {
                    scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https")
                });
                if !has_http_scheme {
                    return Ok(());
                }
                el.set_attribute("target", "_blank")?;
                if el.get_attribute("rel").is_none() {
                    el.set_attribute("rel", "noopener")?;
                }
                Ok(())
            })],
            ..RewriteStrSettings::new()
        },
    )
    .map_err(|err| link_post_process_error(err, line))
}

fn link_post_process_error(err: RewritingError, line: usize) -> BuildError {
    let message = err.to_string();
    BuildError::new(
        ErrorKind::Layout,
        Some(line),
        format!("internal render error: link post-processing failed: {message}"),
        "report this issue with the slide Markdown that triggered it",
    )
}

fn collect_footnote_numbers(
    slots: &SlotMap<CheckedSlot<ResolvedImagePath>>,
) -> BTreeMap<String, usize> {
    let mut numbers = BTreeMap::new();
    for slot in slots.values() {
        for fragment in slot.fragments() {
            if let FragmentKind::Footnotes { entries } = fragment.kind() {
                for entry in entries {
                    numbers.insert(entry.label().to_owned(), entry.number());
                }
            }
        }
    }
    numbers
}

fn render_code_slot(
    class_name: &str,
    fragments: &[SourceFragment<ResolvedImagePath>],
    highlighter: &Highlighter,
    edit_annotations: EditAnnotations,
    measure: MeasureAnnotations<&MeasureSlot<'_>>,
) -> Result<String> {
    let mut body = String::new();
    let footnote_numbers = BTreeMap::new();
    let context = BodyRenderContext {
        breaks: false,
        footnote_numbers: &footnote_numbers,
        highlighter,
        edit_annotations,
        measure_fragment: MeasureAnnotations::Off,
    };
    for (index, fragment) in fragments.iter().enumerate() {
        let context = BodyRenderContext {
            measure_fragment: measure.fragment(index),
            ..context
        };
        append_code_separator(&mut body);
        let mut rendered = String::new();
        if let Some(span) = fragment.reveal_span() {
            ensure_fragment_matches_contract(Accepts::Code, fragment)?;
            render_revealed_fragment(&mut rendered, class_name, fragment, span, context)?;
        } else {
            rendered.push_str(&render_code_block(
                class_name,
                &render_code_fragment(fragment, highlighter)?,
                fragment.language(),
                fragment.code_title(),
                None,
            ));
            measure_root(&mut rendered, context.measure_fragment)?;
        }
        if measure.is_on() {
            let end = rendered.find('>').expect("code has a rendered root");
            rendered.insert_str(end, &measure.slot_attributes());
        }
        body.push_str(&rendered);
    }
    Ok(body)
}

fn render_code_block(
    class_name: &str,
    code: &str,
    language: Option<&str>,
    title: Option<&CodeTitle>,
    reveal_step: Option<usize>,
) -> String {
    let mut pre = format!(r#"<pre class="{class_name}""#);
    if title.is_none() {
        if let Some(step) = reveal_step {
            pre.push_str(&format!(r#" data-reveal-step="{step}""#));
        }
    }
    pre.push_str("><code");
    if let Some(language) = language {
        pre.push_str(r#" class="language-"#);
        pre.push_str(&encode_double_quoted_attribute(language));
        pre.push('"');
    }
    pre.push('>');
    pre.push_str(code);
    pre.push_str("</code></pre>");

    let Some(title) = title else {
        return pre;
    };

    let mut figure = String::from(r#"<figure class="code-block""#);
    if let Some(step) = reveal_step {
        figure.push_str(&format!(r#" data-reveal-step="{step}""#));
    }
    figure.push_str(r#"><figcaption class="code-title">"#);
    figure.push_str(title.html());
    figure.push_str("</figcaption>");
    figure.push_str(&pre);
    figure.push_str("</figure>");
    figure
}

fn append_code_separator(body: &mut String) {
    if !body.is_empty() {
        body.push('\n');
    }
}

#[derive(Clone, Copy)]
struct BodyMarkdownFragment<'a> {
    markdown: &'a str,
    line: usize,
    code_languages: &'a [ContainerCodeLanguage],
    source_span: Option<SourceSpan>,
    editable_spans: &'a [EditableSpan],
    measure_fragment: MeasureAnnotations<&'a MeasureFragment<'a>>,
}

impl<'a> BodyMarkdownFragment<'a> {
    fn from_source(fragment: &'a SourceFragment<ResolvedImagePath>) -> Self {
        Self {
            markdown: fragment.markdown(),
            line: fragment.line(),
            code_languages: fragment.container_code_languages(),
            source_span: fragment.source_span(),
            editable_spans: fragment.editable_spans(),
            measure_fragment: MeasureAnnotations::Off,
        }
    }

    fn plain(markdown: &'a str, line: usize) -> Self {
        Self {
            markdown,
            line,
            code_languages: &[],
            source_span: None,
            editable_spans: &[],
            measure_fragment: MeasureAnnotations::Off,
        }
    }
}

fn render_block_slot_with_annotations(
    class_name: &str,
    accepts: Accepts,
    fragments: &[SourceFragment<ResolvedImagePath>],
    context: BodyRenderContext<'_>,
    measure: MeasureAnnotations<&MeasureSlot<'_>>,
) -> Result<String> {
    for fragment in fragments {
        ensure_fragment_matches_contract(accepts, fragment)?;
    }
    let mut body = String::new();
    let mut markdown_run = Vec::new();
    for (index, fragment) in fragments.iter().enumerate() {
        let context = BodyRenderContext {
            measure_fragment: measure.fragment(index),
            ..context
        };
        if let Some(span) = fragment.reveal_span() {
            render_markdown_run(&mut body, &markdown_run, context)?;
            markdown_run.clear();
            render_revealed_fragment(&mut body, class_name, fragment, span, context)?;
            continue;
        }
        match fragment.kind() {
            FragmentKind::Math { html } => {
                render_markdown_run(&mut body, &markdown_run, context)?;
                markdown_run.clear();
                body.push_str(r#"<div class="peitho-math""#);
                push_measure_attributes(&mut body, context.measure_fragment);
                body.push('>');
                body.push_str(html);
                body.push_str("</div>");
            }
            FragmentKind::EmbedCard { html } => {
                render_markdown_run(&mut body, &markdown_run, context)?;
                markdown_run.clear();
                body.push_str(r#"<div class="peitho-embed-card""#);
                push_measure_attributes(&mut body, context.measure_fragment);
                body.push('>');
                body.push_str(html);
                body.push_str("</div>");
            }
            FragmentKind::GenericEmbedCard {
                image,
                image_alt_attr,
                title_html,
                author_html,
                provider_html,
                permalink_attr,
            } => {
                render_markdown_run(&mut body, &markdown_run, context)?;
                markdown_run.clear();
                body.push_str(r#"<div class="peitho-embed-card""#);
                push_measure_attributes(&mut body, context.measure_fragment);
                body.push('>');
                body.push_str(&render_generic_embed_card_content(
                    image.as_ref(),
                    image_alt_attr,
                    title_html.as_deref(),
                    author_html.as_deref(),
                    provider_html.as_deref(),
                    permalink_attr,
                ));
                body.push_str("</div>");
            }
            FragmentKind::Footnotes { entries } => {
                render_markdown_run(&mut body, &markdown_run, context)?;
                markdown_run.clear();
                render_footnotes_block(&mut body, entries, context)?;
            }
            FragmentKind::Heading { .. }
            | FragmentKind::Paragraph
            | FragmentKind::Text
            | FragmentKind::List
            | FragmentKind::Blockquote
            | FragmentKind::Table => {
                markdown_run.push(BodyMarkdownFragment {
                    measure_fragment: context.measure_fragment,
                    ..BodyMarkdownFragment::from_source(fragment)
                });
            }
            FragmentKind::Code | FragmentKind::Image { .. } | FragmentKind::SlotGroup { .. } => {
                unreachable!("validated by contract guard")
            }
        }
    }
    render_markdown_run(&mut body, &markdown_run, context)?;
    let slot_attrs = measure.slot_attributes();
    Ok(format!(
        r#"<div class="{class_name}"{slot_attrs}>{body}</div>"#
    ))
}

fn render_generic_embed_card_content(
    image: Option<&ResolvedImagePath>,
    image_alt_attr: &str,
    title_html: Option<&str>,
    author_html: Option<&str>,
    provider_html: Option<&str>,
    permalink_attr: &str,
) -> String {
    let mut html =
        String::from(r#"<article class="peitho-embed-card__content peitho-generic-embed-card">"#);
    html.push_str(r#"<a class="peitho-embed-card__permalink" href=""#);
    html.push_str(permalink_attr);
    html.push_str(r#"" rel="noopener noreferrer">"#);
    if let Some(image) = image {
        html.push_str(r#"<img class="peitho-generic-embed-card__thumbnail" src=""#);
        html.push_str(&encode_double_quoted_attribute(image.as_str()));
        html.push_str(r#"" alt=""#);
        html.push_str(image_alt_attr);
        html.push_str(r#"">"#);
    }

    let meta_fields = [
        ("peitho-generic-embed-card__author", author_html),
        ("peitho-generic-embed-card__provider", provider_html),
    ];
    let has_meta = meta_fields.iter().any(|(_, value)| value.is_some());
    if title_html.is_some() || has_meta {
        html.push_str(r#"<span class="peitho-generic-embed-card__caption">"#);
        if let Some(title_html) = title_html {
            html.push_str(r#"<span class="peitho-generic-embed-card__title">"#);
            html.push_str(title_html);
            html.push_str("</span>");
        }
        if has_meta {
            html.push_str(r#"<span class="peitho-generic-embed-card__meta">"#);
        }
        for (index, (class, value)) in meta_fields
            .into_iter()
            .filter_map(|(class, value)| value.map(|value| (class, value)))
            .enumerate()
        {
            if index > 0 {
                html.push_str(
                    r#"<span class="peitho-generic-embed-card__separator" aria-hidden="true"> · </span>"#,
                );
            }
            html.push_str(r#"<span class=""#);
            html.push_str(class);
            html.push_str(r#"">"#);
            html.push_str(value);
            html.push_str("</span>");
        }
        if has_meta {
            html.push_str("</span>");
        }
        html.push_str("</span>");
    }
    html.push_str("</a></article>");
    html
}

#[derive(Clone, Copy)]
struct BodyRenderContext<'a> {
    breaks: bool,
    footnote_numbers: &'a BTreeMap<String, usize>,
    highlighter: &'a Highlighter,
    edit_annotations: EditAnnotations,
    measure_fragment: MeasureAnnotations<&'a MeasureFragment<'a>>,
}

fn push_measure_attributes(
    html: &mut String,
    annotation: MeasureAnnotations<&MeasureFragment<'_>>,
) {
    if let MeasureAnnotations::On(annotation) = annotation {
        html.push_str(&annotation.attributes());
    }
}

fn render_revealed_fragment(
    body: &mut String,
    class_name: &str,
    fragment: &SourceFragment<ResolvedImagePath>,
    span: RevealSpan,
    context: BodyRenderContext<'_>,
) -> Result<()> {
    let mut rendered = String::new();
    render_revealed_fragment_content(&mut rendered, class_name, fragment, span, context)?;
    match fragment.kind() {
        FragmentKind::Code
        | FragmentKind::Image { .. }
        | FragmentKind::Math { .. }
        | FragmentKind::EmbedCard { .. }
        | FragmentKind::GenericEmbedCard { .. } => {
            measure_root(&mut rendered, context.measure_fragment)?;
        }
        FragmentKind::Heading { .. }
        | FragmentKind::Paragraph
        | FragmentKind::Text
        | FragmentKind::List
        | FragmentKind::Blockquote
        | FragmentKind::Table
        | FragmentKind::Footnotes { .. }
        | FragmentKind::SlotGroup { .. } => {}
    }
    body.push_str(&rendered);
    Ok(())
}

fn render_revealed_fragment_content(
    body: &mut String,
    class_name: &str,
    fragment: &SourceFragment<ResolvedImagePath>,
    span: RevealSpan,
    context: BodyRenderContext<'_>,
) -> Result<()> {
    match fragment.kind() {
        FragmentKind::Heading { .. } => render_revealed_markdown_root(
            body,
            fragment,
            RevealedMarkdownRoot::Heading,
            span.start,
            context,
        ),
        FragmentKind::Paragraph => render_revealed_markdown_root(
            body,
            fragment,
            RevealedMarkdownRoot::Paragraph,
            span.start,
            context,
        ),
        FragmentKind::Blockquote => render_revealed_markdown_root(
            body,
            fragment,
            RevealedMarkdownRoot::Blockquote,
            span.start,
            context,
        ),
        FragmentKind::Table => render_revealed_markdown_root(
            body,
            fragment,
            RevealedMarkdownRoot::Table,
            span.start,
            context,
        ),
        FragmentKind::Text => unreachable!("revealed Text fragments are not renderable"),
        FragmentKind::Code => {
            let code = render_code_fragment(fragment, context.highlighter)?;
            body.push_str(&render_code_block(
                class_name,
                &code,
                fragment.language(),
                fragment.code_title(),
                Some(span.start),
            ));
            Ok(())
        }
        FragmentKind::Math { html } => {
            body.push_str(&format!(
                r#"<div class="peitho-math" data-reveal-step="{}">"#,
                span.start
            ));
            body.push_str(html);
            body.push_str("</div>");
            Ok(())
        }
        FragmentKind::EmbedCard { html } => {
            body.push_str(&format!(
                r#"<div class="peitho-embed-card" data-reveal-step="{}">"#,
                span.start
            ));
            body.push_str(html);
            body.push_str("</div>");
            Ok(())
        }
        FragmentKind::GenericEmbedCard {
            image,
            image_alt_attr,
            title_html,
            author_html,
            provider_html,
            permalink_attr,
        } => {
            body.push_str(&format!(
                r#"<div class="peitho-embed-card" data-reveal-step="{}">"#,
                span.start
            ));
            body.push_str(&render_generic_embed_card_content(
                image.as_ref(),
                image_alt_attr,
                title_html.as_deref(),
                author_html.as_deref(),
                provider_html.as_deref(),
                permalink_attr,
            ));
            body.push_str("</div>");
            Ok(())
        }
        FragmentKind::Footnotes { .. } => {
            // The parser collects footnote definitions slide-wide and appends
            // the Footnotes fragment after reveal groups dissolve, so this
            // variant cannot carry a real reveal span from Markdown.
            unreachable!("revealed Footnotes fragments are not renderable")
        }
        FragmentKind::Image { .. } => {
            body.push_str(&render_image_fragment_with_reveal_step(
                fragment, span.start,
            )?);
            Ok(())
        }
        FragmentKind::List => render_revealed_list_fragment(body, fragment, span, context),
        FragmentKind::SlotGroup { .. } => {
            unreachable!("revealed SlotGroup fragments are not renderable")
        }
    }
}

#[derive(Clone, Copy)]
enum RevealedMarkdownRoot {
    Heading,
    Paragraph,
    Blockquote,
    Table,
}

fn render_revealed_markdown_root(
    body: &mut String,
    fragment: &SourceFragment<ResolvedImagePath>,
    root: RevealedMarkdownRoot,
    step: usize,
    context: BodyRenderContext<'_>,
) -> Result<()> {
    let mut events = Vec::new();
    let mut root_stamped = false;
    for (event, range) in
        Parser::new_ext(fragment.markdown(), BODY_MARKDOWN_OPTIONS).into_offset_iter()
    {
        let reveal_step = match (root, root_stamped, &event) {
            (
                RevealedMarkdownRoot::Heading,
                false,
                Event::Start(Tag::Heading {
                    id, classes, attrs, ..
                }),
            ) => {
                if id.is_some() || !classes.is_empty() || !attrs.is_empty() {
                    unreachable!("heading attributes are not enabled in BODY_MARKDOWN_OPTIONS");
                }
                root_stamped = true;
                Some(step)
            }
            (RevealedMarkdownRoot::Paragraph, false, Event::Start(Tag::Paragraph)) => {
                root_stamped = true;
                Some(step)
            }
            (RevealedMarkdownRoot::Blockquote, false, Event::Start(Tag::BlockQuote(_kind))) => {
                root_stamped = true;
                Some(step)
            }
            (RevealedMarkdownRoot::Heading, _, _)
            | (RevealedMarkdownRoot::Paragraph, _, _)
            | (RevealedMarkdownRoot::Blockquote, _, _)
            | (RevealedMarkdownRoot::Table, _, _) => None,
        };
        events.push(BodyMarkdownEvent {
            event,
            range,
            reveal_step,
        });
    }
    let missing_root = match (root, root_stamped) {
        (RevealedMarkdownRoot::Heading, false) => Some("heading"),
        (RevealedMarkdownRoot::Paragraph, false) => Some("paragraph"),
        (RevealedMarkdownRoot::Blockquote, false) => Some("blockquote"),
        (RevealedMarkdownRoot::Heading, true)
        | (RevealedMarkdownRoot::Paragraph, true)
        | (RevealedMarkdownRoot::Blockquote, true)
        | (RevealedMarkdownRoot::Table, _) => None,
    };
    if let Some(label) = missing_root {
        unreachable!("revealed {label} fragment produced no {label} root");
    }

    let mut rendered = String::new();
    let sources = [BodyMarkdownSource {
        range: 0..fragment.markdown().len(),
        fragment: BodyMarkdownFragment {
            measure_fragment: context.measure_fragment,
            ..BodyMarkdownFragment::from_source(fragment)
        },
    }];
    render_body_markdown_events(&mut rendered, &sources, events, context)?;
    if matches!(root, RevealedMarkdownRoot::Table) {
        stamp_revealed_table_root(&mut rendered, step, fragment.line())?;
    }
    body.push_str(&rendered);
    Ok(())
}

fn stamp_revealed_table_root(rendered: &mut String, step: usize, line: usize) -> Result<()> {
    let Some(root_tag_end) = rendered.find('>').filter(|_| rendered.starts_with('<')) else {
        return Err(BuildError::new(
            ErrorKind::Layout,
            Some(line),
            "internal render error: revealed table has no root HTML tag",
            "report this issue with the table Markdown that triggered it",
        ));
    };
    rendered.insert_str(root_tag_end, &format!(r#" data-reveal-step="{step}""#));
    Ok(())
}

fn render_revealed_list_fragment(
    body: &mut String,
    fragment: &SourceFragment<ResolvedImagePath>,
    span: RevealSpan,
    context: BodyRenderContext<'_>,
) -> Result<()> {
    let mut raw_events = Vec::new();
    let mut top_level_item_index = 0usize;
    walk_body_markdown_list_items_with_ranges(
        fragment.markdown(),
        |event, range, top_level_item| {
            let reveal_step = if top_level_item {
                let step = span.list_item_step(top_level_item_index);
                top_level_item_index += 1;
                Some(step)
            } else {
                None
            };
            raw_events.push(BodyMarkdownEvent {
                event,
                range,
                reveal_step,
            });
        },
    );
    if top_level_item_index != span.len {
        unreachable!(
            "revealed list span length mismatch: stamped {top_level_item_index} top-level items but span.len is {}",
            span.len
        );
    }
    let sources = [BodyMarkdownSource {
        range: 0..fragment.markdown().len(),
        fragment: BodyMarkdownFragment {
            measure_fragment: context.measure_fragment,
            ..BodyMarkdownFragment::from_source(fragment)
        },
    }];
    render_body_markdown_events(body, &sources, raw_events, context)
}

fn render_footnotes_block(
    body: &mut String,
    entries: &[FootnoteEntry],
    context: BodyRenderContext<'_>,
) -> Result<()> {
    let mut opening = String::new();
    if let Some(step) = wrapper_reveal_step(entries) {
        opening.push_str(&format!(
            r#"<div class="peitho-footnotes" data-reveal-step="{step}"><ol>"#
        ));
    } else {
        opening.push_str(r#"<div class="peitho-footnotes"><ol>"#);
    }
    measure_root(&mut opening, context.measure_fragment)?;
    body.push_str(&opening);
    let context = BodyRenderContext {
        measure_fragment: MeasureAnnotations::Off,
        ..context
    };
    for entry in entries {
        if let Some(step) = entry.reveal_step() {
            body.push_str(&format!(r#"<li data-reveal-step="{step}">"#));
        } else {
            body.push_str("<li>");
        }
        render_markdown_run(
            body,
            &[BodyMarkdownFragment {
                source_span: entry.source_span(),
                editable_spans: entry.editable_spans(),
                ..BodyMarkdownFragment::plain(entry.markdown(), entry.line())
            }],
            context,
        )?;
        body.push_str("</li>");
    }
    body.push_str("</ol></div>");
    Ok(())
}

fn wrapper_reveal_step(entries: &[FootnoteEntry]) -> Option<usize> {
    if entries.iter().any(|entry| entry.reveal_step().is_none()) {
        return None;
    }
    entries.iter().filter_map(FootnoteEntry::reveal_step).min()
}

fn render_markdown_run(
    body: &mut String,
    markdown_run: &[BodyMarkdownFragment<'_>],
    context: BodyRenderContext<'_>,
) -> Result<()> {
    if markdown_run.is_empty() {
        return Ok(());
    }
    let mut markdown = String::new();
    let mut sources = Vec::with_capacity(markdown_run.len());
    for (index, fragment) in markdown_run.iter().copied().enumerate() {
        if index > 0 {
            markdown.push_str("\n\n");
        }
        let start = markdown.len();
        markdown.push_str(fragment.markdown);
        let end = markdown.len();
        sources.push(BodyMarkdownSource {
            range: start..end,
            fragment,
        });
    }
    let events = Parser::new_ext(&markdown, BODY_MARKDOWN_OPTIONS)
        .into_offset_iter()
        .map(|(event, range)| BodyMarkdownEvent {
            event,
            range,
            reveal_step: None,
        });
    render_body_markdown_events(body, &sources, events, context)
}

struct BodyMarkdownSource<'a> {
    range: Range<usize>,
    fragment: BodyMarkdownFragment<'a>,
}

struct BodyMarkdownEvent<'a> {
    event: Event<'a>,
    range: Range<usize>,
    reveal_step: Option<usize>,
}

#[derive(Debug)]
struct EditAnnotation {
    source_span: SourceSpan,
    markdown: String,
}

fn edit_annotation_plan(
    sources: &[BodyMarkdownSource<'_>],
    events: &[BodyMarkdownEvent<'_>],
) -> Vec<Option<EditAnnotation>> {
    let mut annotations = (0..events.len()).map(|_| None).collect::<Vec<_>>();
    for (opening_event, _kind, range) in crate::parser::editable_inline_ranges(
        events
            .iter()
            .map(|event| (&event.event, event.range.clone())),
        |event_start| body_markdown_inline_start(sources, event_start),
    ) {
        annotations[opening_event] = authorize_edit_annotation(sources, range);
    }
    annotations
}

/// Match roots while the original Markdown event ranges still refer to their
/// retained IR fragments. Joined lists keep one identity per source fragment,
/// even when pulldown-cmark coalesces their list containers.
fn measure_annotation_plan<'a>(
    sources: &[BodyMarkdownSource<'a>],
    events: &[BodyMarkdownEvent<'_>],
) -> Result<Vec<MeasureAnnotations<&'a MeasureFragment<'a>>>> {
    let mut annotations = vec![MeasureAnnotations::Off; events.len()];
    let mut depth = 0usize;
    for (index, event) in events.iter().enumerate() {
        if let Some((_, source)) = body_markdown_source_for_offset(sources, event.range.start) {
            if let MeasureAnnotations::On(annotation) = source.fragment.measure_fragment {
                let root = match annotation.source.kind() {
                    FragmentKind::List => {
                        depth == 1 && matches!(event.event, Event::Start(Tag::Item))
                    }
                    FragmentKind::Heading { .. }
                    | FragmentKind::Paragraph
                    | FragmentKind::Text
                    | FragmentKind::Blockquote
                    | FragmentKind::Table => {
                        depth == 0
                            && matches!(
                                event.event,
                                Event::Start(
                                    Tag::Paragraph
                                        | Tag::Heading { .. }
                                        | Tag::BlockQuote(_)
                                        | Tag::Table(_)
                                )
                            )
                    }
                    FragmentKind::Code
                    | FragmentKind::Image { .. }
                    | FragmentKind::Math { .. }
                    | FragmentKind::EmbedCard { .. }
                    | FragmentKind::GenericEmbedCard { .. }
                    | FragmentKind::Footnotes { .. }
                    | FragmentKind::SlotGroup { .. } => false,
                };
                if root {
                    annotations[index] = MeasureAnnotations::On(annotation);
                }
            }
        }
        match event.event {
            Event::Start(_) => depth += 1,
            Event::End(_) => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    for source in sources {
        if let MeasureAnnotations::On(annotation) = source.fragment.measure_fragment {
            if !annotations.iter().any(|root| match root {
                MeasureAnnotations::Off => false,
                MeasureAnnotations::On(root) => std::ptr::eq(*root, annotation),
            }) {
                return Err(annotation.error("fragment produced no annotatable Markdown root"));
            }
        }
    }
    Ok(annotations)
}

fn body_markdown_inline_start(sources: &[BodyMarkdownSource<'_>], offset: usize) -> usize {
    let Some((_, source)) = body_markdown_source_for_offset(sources, offset) else {
        return offset;
    };
    let local_offset = offset - source.range.start;
    source.range.start
        + crate::parser::editable_inline_start(source.fragment.markdown, local_offset)
}

fn authorize_edit_annotation(
    sources: &[BodyMarkdownSource<'_>],
    range: Range<usize>,
) -> Option<EditAnnotation> {
    let source = sources
        .iter()
        .find(|source| source.range.start <= range.start && range.end <= source.range.end)?;
    let fragment_span = source.fragment.source_span?;
    let local_start = range.start.checked_sub(source.range.start)?;
    let local_end = range.end.checked_sub(source.range.start)?;
    let source_span = SourceSpan {
        start: fragment_span.start + local_start,
        end: fragment_span.start + local_end,
    };
    // Authorization is intentionally range-only. Joining adjacent fragments
    // can make the renderer emit a loose-list paragraph for a range the parser
    // saw as a tight item; the exact, non-overlapping source range remains the
    // parser's authority in either element shape.
    source
        .fragment
        .editable_spans
        .iter()
        .any(|authorized| authorized.source_span() == source_span)
        .then(|| EditAnnotation {
            source_span,
            markdown: source.fragment.markdown[local_start..local_end].to_owned(),
        })
}

#[derive(Default)]
struct TableRenderContext {
    alignments: Vec<Alignment>,
    in_head: bool,
    cell_index: usize,
}

impl TableRenderContext {
    fn observe(&mut self, event: &Event<'_>) {
        match event {
            Event::Start(Tag::Table(alignments)) => {
                self.alignments.clone_from(alignments);
                self.in_head = false;
                self.cell_index = 0;
            }
            Event::Start(Tag::TableHead) => {
                self.in_head = true;
                self.cell_index = 0;
            }
            Event::Start(Tag::TableRow) => self.cell_index = 0,
            Event::End(TagEnd::TableHead) => self.in_head = false,
            Event::End(TagEnd::TableCell) => self.cell_index += 1,
            Event::End(TagEnd::Table) => {
                self.alignments.clear();
                self.in_head = false;
                self.cell_index = 0;
            }
            Event::Start(_)
            | Event::End(_)
            | Event::Text(_)
            | Event::Code(_)
            | Event::Html(_)
            | Event::InlineHtml(_)
            | Event::FootnoteReference(_)
            | Event::SoftBreak
            | Event::HardBreak
            | Event::Rule
            | Event::TaskListMarker(_)
            | Event::InlineMath(_)
            | Event::DisplayMath(_) => {}
        }
    }

    fn cell_name(&self) -> &'static str {
        if self.in_head {
            "th"
        } else {
            "td"
        }
    }

    fn cell_alignment(&self) -> Option<Alignment> {
        self.alignments.get(self.cell_index).copied()
    }
}

enum MarkdownOpeningTagName<'a> {
    Static(&'static str),
    Heading(&'a HeadingLevel),
}

fn annotated_markdown_opening_tag(
    event: &Event<'_>,
    reveal_step: Option<usize>,
    annotation: Option<&EditAnnotation>,
    measure: MeasureAnnotations<&MeasureFragment<'_>>,
    measure_table_cells: bool,
    table_context: &TableRenderContext,
    writer_at_fresh_line: bool,
) -> Option<String> {
    if reveal_step.is_none()
        && annotation.is_none()
        && !measure.is_on()
        && !(measure_table_cells && matches!(event, Event::Start(Tag::TableCell)))
    {
        return None;
    }

    let (name, alignment, requires_fresh_line) = match event {
        Event::Start(Tag::Paragraph) => (MarkdownOpeningTagName::Static("p"), None, true),
        Event::Start(Tag::Heading { level, .. }) => {
            (MarkdownOpeningTagName::Heading(level), None, true)
        }
        Event::Start(Tag::Item) => (MarkdownOpeningTagName::Static("li"), None, true),
        Event::Start(Tag::TableCell) => (
            MarkdownOpeningTagName::Static(table_context.cell_name()),
            table_context.cell_alignment(),
            false,
        ),
        Event::Start(Tag::BlockQuote(_)) if reveal_step.is_some() || measure.is_on() => {
            (MarkdownOpeningTagName::Static("blockquote"), None, true)
        }
        Event::Start(Tag::Table(_)) if measure.is_on() => {
            (MarkdownOpeningTagName::Static("table"), None, false)
        }
        Event::Start(_)
        | Event::End(_)
        | Event::Text(_)
        | Event::Code(_)
        | Event::Html(_)
        | Event::InlineHtml(_)
        | Event::FootnoteReference(_)
        | Event::SoftBreak
        | Event::HardBreak
        | Event::Rule
        | Event::TaskListMarker(_)
        | Event::InlineMath(_)
        | Event::DisplayMath(_) => return None,
    };

    let mut html = String::new();
    if requires_fresh_line && !writer_at_fresh_line {
        html.push('\n');
    }
    html.push('<');
    match name {
        MarkdownOpeningTagName::Static(name) => html.push_str(name),
        MarkdownOpeningTagName::Heading(level) => {
            write!(&mut html, "{level}").expect("writing to a String cannot fail");
        }
    }
    match alignment {
        Some(Alignment::Left) => html.push_str(r#" style="text-align: left""#),
        Some(Alignment::Center) => html.push_str(r#" style="text-align: center""#),
        Some(Alignment::Right) => html.push_str(r#" style="text-align: right""#),
        Some(Alignment::None) | None => {}
    }
    if let Some(step) = reveal_step {
        html.push_str(&format!(r#" data-reveal-step="{step}""#));
    }
    if let Some(annotation) = annotation {
        push_edit_annotation_attributes(&mut html, annotation);
    }
    push_measure_attributes(&mut html, measure);
    html.push('>');
    if measure.is_on() && reveal_step.is_none() && matches!(event, Event::Start(Tag::BlockQuote(_)))
    {
        // pulldown's ordinary blockquote opening ends with a newline, unlike
        // the pre-existing revealed-root seam. A following table does not add
        // its own fresh line, so retain this byte here when replacing that tag.
        html.push('\n');
    }
    Some(html)
}

// Mirrors pulldown-cmark's HtmlWriter newline state so an opening tag replaced
// by raw HTML can preserve the original block-start formatting.
fn markdown_event_leaves_writer_at_fresh_line(event: &Event<'_>, was_fresh: bool) -> bool {
    match event {
        Event::Start(tag) => match tag {
            Tag::HtmlBlock | Tag::MetadataBlock(_) => was_fresh,
            Tag::BlockQuote(_) | Tag::List(_) | Tag::DefinitionList => true,
            Tag::Paragraph
            | Tag::Heading { .. }
            | Tag::CodeBlock(_)
            | Tag::Item
            | Tag::Table(_)
            | Tag::TableHead
            | Tag::TableRow
            | Tag::TableCell
            | Tag::Emphasis
            | Tag::Strong
            | Tag::Strikethrough
            | Tag::Link { .. }
            | Tag::Image { .. }
            | Tag::DefinitionListTitle
            | Tag::DefinitionListDefinition
            | Tag::Superscript
            | Tag::Subscript
            | Tag::FootnoteDefinition(_) => false,
        },
        Event::End(tag) => match tag {
            TagEnd::HtmlBlock | TagEnd::Image | TagEnd::MetadataBlock(_) => was_fresh,
            TagEnd::Paragraph
            | TagEnd::Heading(_)
            | TagEnd::BlockQuote(_)
            | TagEnd::CodeBlock
            | TagEnd::List(_)
            | TagEnd::Item
            | TagEnd::FootnoteDefinition
            | TagEnd::Table
            | TagEnd::TableHead
            | TagEnd::TableRow
            | TagEnd::DefinitionList
            | TagEnd::DefinitionListTitle
            | TagEnd::DefinitionListDefinition => true,
            TagEnd::TableCell
            | TagEnd::Emphasis
            | TagEnd::Strong
            | TagEnd::Strikethrough
            | TagEnd::Link
            | TagEnd::Superscript
            | TagEnd::Subscript => false,
        },
        Event::Text(text) => text.ends_with('\n'),
        Event::Html(html) | Event::InlineHtml(html) => {
            if html.is_empty() {
                was_fresh
            } else {
                html.ends_with('\n')
            }
        }
        Event::SoftBreak | Event::HardBreak | Event::Rule | Event::TaskListMarker(_) => true,
        Event::Code(_)
        | Event::FootnoteReference(_)
        | Event::InlineMath(_)
        | Event::DisplayMath(_) => false,
    }
}

fn push_normalized_markdown_event<'a>(
    normalized: &mut Vec<Event<'a>>,
    event: Event<'a>,
    writer_at_fresh_line: &mut bool,
) {
    *writer_at_fresh_line =
        markdown_event_leaves_writer_at_fresh_line(&event, *writer_at_fresh_line);
    normalized.push(event);
}

fn push_edit_annotation_attributes(html: &mut String, annotation: &EditAnnotation) {
    html.push_str(&format!(
        r#" {EDIT_SOURCE_SPAN_ATTRIBUTE}="{}-{}" {EDIT_MARKDOWN_ATTRIBUTE}="{}""#,
        annotation.source_span.start,
        annotation.source_span.end,
        encode_edit_markdown_attribute(&annotation.markdown)
    ));
}

fn push_edit_annotation_comment(html: &mut String, annotation: Option<&EditAnnotation>) {
    let payload = annotation.map(|annotation| EditCommentPayload {
        start: annotation.source_span.start,
        end: annotation.source_span.end,
        md: &annotation.markdown,
    });
    let json = serde_json::to_string(&payload)
        .expect("edit marker numbers and strings serialize")
        .replace('-', r"\u002d")
        .replace('>', r"\u003e");
    write!(html, "<!--{EDIT_COMMENT_PREFIX}{json}-->").unwrap();
}

/// Finds the first private annotation on real HTML attributes or marker comments
/// in one parser pass. Escaped examples and raw-text elements are not metadata;
/// runtime-only `data-peitho-step` is not a private annotation hit.
pub fn find_private_annotation(html: &str) -> Result<Option<PrivateAnnotationHit>> {
    let found: Cell<Option<PrivateAnnotationHit>> = Cell::new(None);

    rewrite_str(
        html,
        RewriteStrSettings {
            document_content_handlers: vec![doc_comments!(|comment| {
                if found.get().is_none() {
                    let text = comment.text();
                    if text.starts_with(EDIT_COMMENT_PREFIX) {
                        found.set(Some(PrivateAnnotationHit::EditMarkerComment));
                    } else if text == "peitho-frag" || text.starts_with("peitho-frag ") {
                        found.set(Some(PrivateAnnotationHit::MeasureMarkerComment));
                    }
                }
                Ok(())
            })],
            element_content_handlers: vec![element!("*", |element| {
                if found.get().is_none() {
                    for hit in [
                        PrivateAnnotationHit::EditSourceSpanAttribute,
                        PrivateAnnotationHit::EditMarkdownAttribute,
                        PrivateAnnotationHit::MeasureFragmentAttribute,
                        PrivateAnnotationHit::MeasureSlotAttribute,
                        PrivateAnnotationHit::MeasureAcceptsAttribute,
                        PrivateAnnotationHit::MeasureRasterAttribute,
                    ] {
                        if element.has_attribute(hit.html_token().1) {
                            found.set(Some(hit));
                            break;
                        }
                    }
                }
                Ok(())
            })],
            ..RewriteStrSettings::new()
        },
    )
    .map_err(private_annotation_detection_error)?;

    Ok(found.get())
}

fn private_annotation_detection_error(err: RewritingError) -> BuildError {
    BuildError::new(
        ErrorKind::Layout,
        None,
        format!("internal render error: private annotation detection failed: {err}"),
        "report this issue with the HTML that triggered it",
    )
}

fn encode_edit_markdown_attribute(markdown: &str) -> String {
    // Numeric line-ending references survive HTML parsing without CRLF
    // normalization, so getAttribute() returns the exact Markdown slice.
    let mut encoded = String::with_capacity(markdown.len());
    for character in markdown.chars() {
        match character {
            '&' => encoded.push_str("&amp;"),
            '"' => encoded.push_str("&quot;"),
            '<' => encoded.push_str("&lt;"),
            '\r' => encoded.push_str("&#13;"),
            '\n' => encoded.push_str("&#10;"),
            character => encoded.push(character),
        }
    }
    encoded
}

struct HighlightedContainerCode<'a> {
    kind: CodeBlockKind<'a>,
    language: String,
    text: String,
    line: usize,
}

fn render_body_markdown_events<'a>(
    body: &mut String,
    sources: &[BodyMarkdownSource<'_>],
    events: impl IntoIterator<Item = BodyMarkdownEvent<'a>>,
    context: BodyRenderContext<'_>,
) -> Result<()> {
    let events = events.into_iter().collect::<Vec<_>>();
    let annotations = match context.edit_annotations {
        EditAnnotations::Off => None,
        EditAnnotations::On => Some(edit_annotation_plan(sources, &events)),
    };
    let measure_annotations = if sources
        .iter()
        .any(|source| source.fragment.measure_fragment.is_on())
    {
        Some(measure_annotation_plan(sources, &events)?)
    } else {
        None
    };
    let measure_table_cells = measure_annotations.is_some();
    let mut normalized = Vec::new();
    let mut in_html_comment = false;
    let mut highlighted_code: Option<HighlightedContainerCode<'a>> = None;
    let mut consumed_code_languages = vec![0usize; sources.len()];
    let mut writer_at_fresh_line = true;

    let mut table_context = TableRenderContext::default();
    for (event_index, render_event) in events.into_iter().enumerate() {
        let BodyMarkdownEvent {
            mut event,
            range,
            reveal_step,
        } = render_event;
        let annotation = annotations
            .as_ref()
            .and_then(|annotations| annotations[event_index].as_ref());
        if let Some(opening) = annotated_markdown_opening_tag(
            &event,
            reveal_step,
            annotation,
            match &measure_annotations {
                Some(plan) => plan[event_index],
                None => MeasureAnnotations::Off,
            },
            measure_table_cells,
            &table_context,
            writer_at_fresh_line,
        ) {
            table_context.observe(&event);
            event = Event::Html(opening.into());
        } else {
            table_context.observe(&event);
        }

        if highlighted_code.is_some() {
            match event {
                Event::Text(text) => {
                    highlighted_code
                        .as_mut()
                        .expect("highlighted code state is open")
                        .text
                        .push_str(text.as_ref());
                    continue;
                }
                Event::End(TagEnd::CodeBlock) => {
                    let code = highlighted_code
                        .take()
                        .expect("highlighted code state is open");
                    let highlighted = render_highlighted_code(
                        context.highlighter,
                        &code.text,
                        &code.language,
                        code.line,
                    )?;
                    push_normalized_markdown_event(
                        &mut normalized,
                        Event::Start(Tag::CodeBlock(code.kind)),
                        &mut writer_at_fresh_line,
                    );
                    push_normalized_markdown_event(
                        &mut normalized,
                        Event::Html(highlighted.into()),
                        &mut writer_at_fresh_line,
                    );
                    push_normalized_markdown_event(
                        &mut normalized,
                        Event::End(TagEnd::CodeBlock),
                        &mut writer_at_fresh_line,
                    );
                    continue;
                }
                _ => {
                    let line = highlighted_code
                        .as_ref()
                        .expect("highlighted code state is open")
                        .line;
                    return Err(container_code_metadata_mismatch_error(Some(line)));
                }
            }
        }

        match event {
            Event::Start(Tag::CodeBlock(kind)) => {
                let Some((source_index, source)) =
                    body_markdown_source_for_offset(sources, range.start)
                else {
                    return Err(container_code_metadata_mismatch_error(
                        sources.first().map(|source| source.fragment.line),
                    ));
                };
                let line = body_markdown_line_for_offset(source, range.start);
                let language_index = consumed_code_languages[source_index];
                let Some(language) = source.fragment.code_languages.get(language_index) else {
                    return Err(container_code_metadata_mismatch_error(Some(line)));
                };
                consumed_code_languages[source_index] += 1;

                match language {
                    ContainerCodeLanguage::Highlighted(language) => {
                        highlighted_code = Some(HighlightedContainerCode {
                            kind,
                            language: language.clone(),
                            text: String::new(),
                            line,
                        });
                    }
                    ContainerCodeLanguage::Plain => {
                        if let Some(event) = normalize_markdown_event(
                            Event::Start(Tag::CodeBlock(kind)),
                            context.breaks,
                            context.footnote_numbers,
                            &mut in_html_comment,
                        )? {
                            push_normalized_markdown_event(
                                &mut normalized,
                                event,
                                &mut writer_at_fresh_line,
                            );
                        }
                    }
                }
            }
            event => {
                if let Some(event) = normalize_markdown_event(
                    event,
                    context.breaks,
                    context.footnote_numbers,
                    &mut in_html_comment,
                )? {
                    push_normalized_markdown_event(
                        &mut normalized,
                        event,
                        &mut writer_at_fresh_line,
                    );
                }
            }
        }
    }

    if let Some(code) = highlighted_code {
        return Err(container_code_metadata_mismatch_error(Some(code.line)));
    }

    for (source, consumed) in sources.iter().zip(consumed_code_languages) {
        if consumed != source.fragment.code_languages.len() {
            return Err(container_code_metadata_mismatch_error(Some(
                source.fragment.line,
            )));
        }
    }

    html::push_html(body, normalized.into_iter());
    Ok(())
}

fn body_markdown_source_for_offset<'a, 'source>(
    sources: &'a [BodyMarkdownSource<'source>],
    offset: usize,
) -> Option<(usize, &'a BodyMarkdownSource<'source>)> {
    sources
        .iter()
        .enumerate()
        .find(|(_, source)| source.range.contains(&offset))
}

fn body_markdown_line_for_offset(source: &BodyMarkdownSource<'_>, offset: usize) -> usize {
    let local_offset = offset - source.range.start;
    source.fragment.line
        + source.fragment.markdown.as_bytes()[..local_offset]
            .iter()
            .filter(|byte| **byte == b'\n')
            .count()
}

fn container_code_metadata_mismatch_error(line: Option<usize>) -> BuildError {
    BuildError::new(
        ErrorKind::Layout,
        line,
        "internal render error: container code metadata count/order mismatch",
        "report this issue with the container Markdown that triggered it",
    )
}

fn normalize_markdown_event<'a>(
    event: Event<'a>,
    breaks: bool,
    footnote_numbers: &BTreeMap<String, usize>,
    in_html_comment: &mut bool,
) -> Result<Option<Event<'a>>> {
    if drop_html_comment_event(&event, in_html_comment) {
        return Ok(None);
    }
    let event = match (breaks, event) {
        (true, Event::SoftBreak) => Event::HardBreak,
        (_, event) => event,
    };
    match event {
        Event::FootnoteReference(label) => {
            let Some(number) = footnote_numbers.get(label.as_ref()).copied() else {
                return Err(missing_footnote_render_error(label.as_ref()));
            };
            Ok(Some(Event::Html(render_footnote_reference(number).into())))
        }
        Event::Start(Tag::FootnoteDefinition(label)) => {
            Err(unexpected_footnote_definition_render_error(label.as_ref()))
        }
        Event::End(TagEnd::FootnoteDefinition) => {
            Err(unexpected_footnote_definition_render_error(""))
        }
        event => Ok(Some(event)),
    }
}

pub(crate) fn drop_html_comment_event(event: &Event<'_>, in_html_comment: &mut bool) -> bool {
    let raw = if let Event::Html(raw) = event {
        Some(raw.as_ref())
    } else if let Event::InlineHtml(raw) = event {
        Some(raw.as_ref())
    } else {
        None
    };
    let Some(raw) = raw else {
        return false;
    };

    if *in_html_comment {
        if raw.contains("-->") {
            *in_html_comment = false;
        }
        return true;
    }
    if !raw.trim_start().starts_with("<!--") {
        return false;
    }
    *in_html_comment = !raw.contains("-->");
    true
}

fn render_heading_inline_fragment(
    fragment: &SourceFragment<ResolvedImagePath>,
    footnote_numbers: &BTreeMap<String, usize>,
    edit_annotations: EditAnnotations,
) -> Result<(String, Option<EditAnnotation>)> {
    ensure_fragment_matches_contract(Accepts::Inline, fragment)?;
    let rendered = render_heading_inline(fragment.markdown(), footnote_numbers)?;
    if edit_annotations == EditAnnotations::Off {
        return Ok((rendered, None));
    }

    let sources = [BodyMarkdownSource {
        range: 0..fragment.markdown().len(),
        fragment: BodyMarkdownFragment::from_source(fragment),
    }];
    let events = Parser::new_ext(fragment.markdown(), BODY_MARKDOWN_OPTIONS)
        .into_offset_iter()
        .map(|(event, range)| BodyMarkdownEvent {
            event,
            range,
            reveal_step: None,
        })
        .collect::<Vec<_>>();
    let annotation = edit_annotation_plan(&sources, &events)
        .into_iter()
        .flatten()
        .next();
    Ok((rendered, annotation))
}

/// A tagged code block is highlighted at build time into `hl-*` classed
/// spans (colors live in theme CSS); an untagged block stays escaped plain
/// text.
///
/// A block carrying line emphasis is additionally wrapped line by line (see
/// [`wrap_emphasis_lines`]). Blocks without emphasis take the original path
/// untouched, so decks that do not use the notation render byte-identically.
fn render_code_fragment(
    fragment: &SourceFragment<ResolvedImagePath>,
    highlighter: &Highlighter,
) -> Result<String> {
    ensure_fragment_matches_contract(Accepts::Code, fragment)?;

    let Some(emphasis) = fragment.emphasis() else {
        return match fragment.language() {
            Some(language) => render_highlighted_code(
                highlighter,
                fragment.code_text(),
                language,
                fragment.line(),
            ),
            None => Ok(encode_text(fragment.code_text().trim_end()).into_owned()),
        };
    };

    let code = emphasis_code(fragment.code_text());
    let line_marks = (1..=code.lines().count())
        .map(|line| emphasis.mark_for_line(line))
        .collect::<Vec<_>>();
    let lines: Vec<String> = match fragment.language() {
        Some(language) => {
            highlighter.highlight_lines(code, language, fragment.line(), &line_marks)?
        }
        None => render_plain_lines(code, &line_marks),
    };

    Ok(wrap_emphasis_lines(&lines, &line_marks))
}

/// The one non-emphasis highlighting seam for top-level and container code.
/// Trim a trailing newline only when it ends the HTML. If a scope covers it
/// (for example, a final Markdown heading), it stays inside closing spans; this
/// is inert because one trailing newline at a `<pre>`'s end renders no line.
fn render_highlighted_code(
    highlighter: &Highlighter,
    code: &str,
    language: &str,
    line: usize,
) -> Result<String> {
    highlighter
        .highlight_html(code, language, line)
        .map(|html| html.trim_end().to_owned())
}

/// Wrap each code line in a `code-line` span, marking emphasized lines.
///
/// Static emphasis (no `|` in the spec) emits the `code-line-emphasis` class
/// directly, so it survives into PDF, preview, and `dist/`. Stepped emphasis
/// emits every containing group's step in a space-separated
/// `data-emphasis-step` token list; step-aware surfaces activate a token only
/// when it equals the current slide step.
fn wrap_emphasis_lines(lines: &[String], line_marks: &[LineMark]) -> String {
    debug_assert_eq!(lines.len(), line_marks.len());
    let mut out = String::new();
    for (offset, (line_html, mark)) in lines.iter().zip(line_marks).enumerate() {
        match mark.whole() {
            EmphasisMark::None => out.push_str(r#"<span class="code-line">"#),
            EmphasisMark::Static => {
                out.push_str(r#"<span class="code-line code-line-emphasis">"#);
            }
            EmphasisMark::Stepped(steps) => {
                let steps = steps
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join(" ");
                out.push_str(&format!(
                    r#"<span class="code-line" data-emphasis-step="{steps}">"#,
                ));
            }
        }
        out.push_str(line_html);
        out.push_str("</span>");
        if offset + 1 < lines.len() {
            out.push('\n');
        }
    }
    // parse_emphasis_spec bounds every group to an existing line, so every group is stamped.
    out
}

fn render_image_fragment(fragment: &SourceFragment<ResolvedImagePath>) -> Result<String> {
    render_image_fragment_inner(fragment, None)
}

fn render_image_fragment_with_reveal_step(
    fragment: &SourceFragment<ResolvedImagePath>,
    step: usize,
) -> Result<String> {
    render_image_fragment_inner(fragment, Some(step))
}

fn render_image_fragment_inner(
    fragment: &SourceFragment<ResolvedImagePath>,
    reveal_step: Option<usize>,
) -> Result<String> {
    ensure_fragment_matches_contract(Accepts::Image, fragment)?;
    match fragment.kind() {
        FragmentKind::Image { alt, src } => {
            let reveal_attr = reveal_step
                .map(|step| format!(r#" data-reveal-step="{step}""#))
                .unwrap_or_default();
            Ok(format!(
                r#"<img src="{}" alt="{}"{}>"#,
                encode_double_quoted_attribute(src.as_str()),
                encode_double_quoted_attribute(alt),
                reveal_attr,
            ))
        }
        FragmentKind::Heading { .. }
        | FragmentKind::Paragraph
        | FragmentKind::Text
        | FragmentKind::Code
        | FragmentKind::Math { .. }
        | FragmentKind::EmbedCard { .. }
        | FragmentKind::GenericEmbedCard { .. }
        | FragmentKind::Footnotes { .. }
        | FragmentKind::List
        | FragmentKind::Blockquote
        | FragmentKind::Table
        | FragmentKind::SlotGroup { .. } => unreachable!("validated by contract guard"),
    }
}

fn ensure_fragment_matches_contract(
    accepts: Accepts,
    fragment: &SourceFragment<ResolvedImagePath>,
) -> Result<()> {
    if accepts_fragment(accepts, fragment) {
        return Ok(());
    }
    let expected = expected_fragment_label(accepts);
    Err(BuildError::new(
        ErrorKind::Layout,
        Some(fragment.line()),
        format!("expected {expected} fragment, got {}", fragment.kind()),
        format!("keep {accepts} slots mapped only to {expected} fragments"),
    ))
}

fn expected_fragment_label(accepts: Accepts) -> &'static str {
    match accepts {
        Accepts::Inline => "heading",
        Accepts::Blocks => "block",
        Accepts::Text => "text",
        Accepts::Code => "code",
        Accepts::Image => "image",
        Accepts::List => "list",
    }
}

fn accepts_fragment(accepts: Accepts, fragment: &SourceFragment<ResolvedImagePath>) -> bool {
    matches!(
        (accepts, fragment.kind()),
        (Accepts::Inline, FragmentKind::Heading { .. })
            | (Accepts::Blocks, FragmentKind::Heading { .. })
            | (Accepts::Blocks, FragmentKind::Paragraph)
            | (Accepts::Blocks, FragmentKind::List)
            | (Accepts::Blocks, FragmentKind::Blockquote)
            | (Accepts::Blocks, FragmentKind::Table)
            | (Accepts::Blocks, FragmentKind::Math { .. })
            | (Accepts::Blocks, FragmentKind::EmbedCard { .. })
            | (Accepts::Blocks, FragmentKind::GenericEmbedCard { .. })
            | (Accepts::Blocks, FragmentKind::Footnotes { .. })
            | (Accepts::Text, FragmentKind::Text)
            | (Accepts::Code, FragmentKind::Code)
            | (Accepts::Image, FragmentKind::Image { .. })
            | (Accepts::List, FragmentKind::List)
    )
}

fn render_heading_inline(
    markdown: &str,
    footnote_numbers: &BTreeMap<String, usize>,
) -> Result<String> {
    let mut events = Vec::new();
    let mut in_heading = false;
    let mut in_html_comment = false;
    for event in Parser::new_ext(markdown, BODY_MARKDOWN_OPTIONS) {
        match event {
            Event::Start(Tag::Heading { .. }) => in_heading = true,
            Event::End(TagEnd::Heading(_)) => break,
            event => {
                if in_heading {
                    if let Some(event) = normalize_markdown_event(
                        event,
                        false,
                        footnote_numbers,
                        &mut in_html_comment,
                    )? {
                        events.push(event);
                    }
                }
            }
        }
    }
    let mut rendered = String::new();
    html::push_html(&mut rendered, events.into_iter());
    Ok(rendered)
}

fn render_footnote_reference(number: usize) -> String {
    format!(r#"<sup class="peitho-footnote-ref">{number}</sup>"#)
}

fn missing_footnote_render_error(label: &str) -> BuildError {
    BuildError::new(
        ErrorKind::Layout,
        None,
        format!("footnote reference `[^{label}]` has no render mapping"),
        "keep footnote references synchronized with parsed footnote definitions",
    )
}

fn unexpected_footnote_definition_render_error(label: &str) -> BuildError {
    let message = if label.is_empty() {
        "unexpected footnote definition end during render".to_owned()
    } else {
        format!("unexpected footnote definition `[^{label}]` during render")
    };
    BuildError::new(
        ErrorKind::Layout,
        None,
        message,
        "keep footnote definitions collected by the parser before rendering",
    )
}

fn box_build_error(err: BuildError) -> Box<dyn Error + Send + Sync> {
    Box::new(err)
}

fn render_error(err: RewritingError) -> BuildError {
    match err {
        RewritingError::ContentHandlerError(inner) => match inner.downcast::<BuildError>() {
            Ok(build_error) => *build_error,
            Err(inner) => BuildError::new(
                ErrorKind::Layout,
                None,
                format!("render content handler failed: {inner}"),
                "keep slot elements well-formed and avoid malformed HTML in the layout",
            ),
        },
        other => BuildError::new(
            ErrorKind::Layout,
            None,
            format!("failed to render layout: {other}"),
            "keep slot elements well-formed and avoid malformed HTML in the layout",
        ),
    }
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct DistributionViewerConfig {
    walk_reveal_steps: bool,
}

pub fn render_distribution_index(
    aspect_ratio: AspectRatio,
    lang: &DeckLang,
    public_reveal: PublicReveal,
) -> String {
    let viewer_config = serde_json::to_string(&DistributionViewerConfig {
        walk_reveal_steps: matches!(public_reveal, PublicReveal::Steps),
    })
    .expect("distribution viewer config is serializable");
    const TEMPLATE: &str = r#"<!doctype html>
<html lang="__PEITHO_LANG__">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <link rel="stylesheet" href="peitho.css">
  <title>Peitho Deck</title>
  <style>
    :root { --peitho-canvas-width: __PEITHO_CANVAS_WIDTH__px; --peitho-canvas-height: __PEITHO_CANVAS_HEIGHT__px; --peitho-canvas-aspect: __PEITHO_CANVAS_ASPECT__; }
    html, body { margin: 0; width: 100%; height: 100%; background: #000; overflow: hidden; touch-action: pan-y; }
    #peitho-slides { position: fixed; inset: 0; overflow: hidden; background: #000; touch-action: pan-y; }
    #peitho-canvas { position: absolute; left: 0; top: 0; width: __PEITHO_CANVAS_WIDTH__px; height: __PEITHO_CANVAS_HEIGHT__px; transform-origin: top left; }
  </style>
</head>
<body>
  <main id="peitho-slides">
    <div id="peitho-canvas"></div>
  </main>
  <script>
(() => {
__PEITHO_DISTRIBUTION_VIEWER_JS__
    const viewerConfig = __PEITHO_DISTRIBUTION_VIEWER_CONFIG__;
    const CANVAS_WIDTH = __PEITHO_CANVAS_WIDTH__;
    const CANVAS_HEIGHT = __PEITHO_CANVAS_HEIGHT__;
    let slides = [];
    let navigator = null;
    let currentPosition = { index: 0, step: 0 };
    let mountedIndex = null;
    if (viewerConfig.walkRevealSteps) {
      document.head.appendChild(PeithoViewer.createStepStateStyle(document));
    }
    PeithoViewer.shadowMountedBacklog(window);

    function showError(message) {
      const root = document.getElementById('peitho-slides');
      root.textContent = message;
    }

    async function fetchOk(url) {
      const response = await fetch(url);
      if (!response.ok) {
        throw new Error(`Failed to load ${url}: ${response.status}`);
      }
      return response;
    }

    function resizeCanvas() {
      const canvas = document.getElementById('peitho-canvas');
      const scale = Math.min(window.innerWidth / CANVAS_WIDTH, window.innerHeight / CANVAS_HEIGHT);
      const width = CANVAS_WIDTH * scale;
      const height = CANVAS_HEIGHT * scale;
      const left = (window.innerWidth - width) / 2;
      const top = (window.innerHeight - height) / 2;
      canvas.style.transform = `translate(${left}px, ${top}px) scale(${scale})`;
    }

    function writePositionToUrl(position) {
      const nextUrl = PeithoViewer.writeViewerPosition(
        new URL(window.location.href),
        position,
        navigator
      );
      history.replaceState(null, '', nextUrl.pathname + nextUrl.search + nextUrl.hash);
    }

    function showPosition(position) {
      if (slides.length === 0) {
        document.getElementById('peitho-canvas').replaceChildren();
        return;
      }
      const next = navigator.direct(position.index, position.step);
      const indexChanged = mountedIndex === null || next.index !== mountedIndex;
      const positionChanged =
        next.index !== currentPosition.index || next.step !== currentPosition.step;
      if (!indexChanged && !positionChanged) return;
      currentPosition = next;
      writePositionToUrl(currentPosition);
      const canvas = document.getElementById('peitho-canvas');
      let sections = [];
      if (indexChanged) {
        canvas.innerHTML = slides[next.index].html;
        sections = Array.from(canvas.querySelectorAll('.peitho-slide'));
        mountedIndex = next.index;
        PeithoViewer.dropDisconnectedShadowMounted(window);
        PeithoViewer.executeInlineScripts(canvas, document);
      }
      if (viewerConfig.walkRevealSteps) {
        PeithoViewer.applyStepState(canvas, next.step);
      }
      if (indexChanged) {
        const key = slides[next.index].key;
        const slideIndex = slides[next.index].index;
        for (const section of sections) {
          if (!section.isConnected) continue;
          PeithoViewer.announceShadowMounted(
            section,
            { root: section, key, index: slideIndex },
            window
          );
        }
      }
    }

    function navigate(to) {
      if (navigator === null) return;
      let next = currentPosition;
      if (to === 'next') next = navigator.move(currentPosition, 1);
      if (to === 'prev') next = navigator.move(currentPosition, -1);
      if (to === 'first') next = navigator.direct(0);
      if (to === 'last') next = navigator.direct(slides.length - 1);
      showPosition(next);
    }

    async function loadDeck() {
      try {
        const manifest = await fetchOk('manifest.json').then((response) => response.json());
        document.title = manifest.title || 'Peitho Deck';
        slides = await Promise.all(
          manifest.slides.map(async (slide) => ({
            index: slide.index,
            key: slide.key,
            revealSteps: slide.revealSteps,
            html: await fetchOk(slide.src).then((response) => response.text())
          }))
        );
        navigator = PeithoViewer.createViewerNavigator({
          slides: slides.map(({ revealSteps }) => ({ revealSteps })),
          walkRevealSteps: viewerConfig.walkRevealSteps
        });
        showPosition(
          PeithoViewer.readViewerPosition(new URL(window.location.href), navigator)
        );
        resizeCanvas();
      } catch (error) {
        showError(error.message);
      }
    }

    // A same-origin referrer is the only evidence this deck was reached from a
    // page worth returning to. peitho generates the deck directory and nothing
    // above it, so there is no site root it can assume exists; a deck published
    // under a subdirectory would otherwise strand viewers on an unrelated page.
    // Without that evidence, Escape does nothing.
    function exitToIndex() {
      const referrer = document.referrer;
      if (referrer === '') return;
      try {
        if (new URL(referrer).origin === window.location.origin) {
          window.history.back();
        }
      } catch (_error) {}
    }

    document.addEventListener('keydown', (event) => {
      if (PeithoViewer.keyBelongsToTarget(event)) return;
      if (event.key === 'ArrowRight' || event.key === 'PageDown' || event.key === ' ') {
        event.preventDefault();
        navigate('next');
      }
      if (event.key === 'ArrowLeft' || event.key === 'PageUp') {
        event.preventDefault();
        navigate('prev');
      }
      if (event.key === 'Home') navigate('first');
      if (event.key === 'End') navigate('last');
      if (event.key === 'Escape' && !event.metaKey && !event.ctrlKey && !event.altKey) {
        event.preventDefault();
        exitToIndex();
      }
    });
    // Click-selection guard. Kept in sync with
    // packages/peitho-present/src/clickNavigationGuard.ts.
    let __clickStart = null;
    document.addEventListener('mousedown', (event) => {
      __clickStart = { x: event.clientX, y: event.clientY };
    });
    function hasNonCollapsedSelection() {
      const selection = window.getSelection();
      return selection !== null && !selection.isCollapsed;
    }
    function shouldIgnoreNavigationClick(event) {
      const start = __clickStart;
      __clickStart = null;
      if (PeithoViewer.pointerBelongsToTarget(event)) return true;
      if (hasNonCollapsedSelection()) {
        return true;
      }
      if (start === null) return false;
      return Math.hypot(event.clientX - start.x, event.clientY - start.y) > 5;
    }
    document.addEventListener('click', (event) => {
      if (shouldIgnoreNavigationClick(event)) return;
      navigate(event.clientX < window.innerWidth / 4 ? 'prev' : 'next');
    });
    let __swipeState = null;
    document.addEventListener('touchstart', (event) => {
      if (__swipeState !== null) return;
      if (event.touches.length !== 1) return;
      if (PeithoViewer.pointerBelongsToTarget(event)) return;
      const t = event.touches[0];
      __swipeState = { x: t.clientX, y: t.clientY, t: performance.now() };
    }, { passive: true });
    document.addEventListener('touchend', (event) => {
      if (__swipeState === null) return;
      const state = __swipeState;
      __swipeState = null;
      const t = event.changedTouches[0];
      if (!t) return;
      const dx = t.clientX - state.x;
      const dy = t.clientY - state.y;
      const dt = performance.now() - state.t;
      // Click-suppress: half the swipe threshold. Kept in sync with
      // installSwipeNavigation's `clickSuppressPx = minHorizontalPx / 2`.
      if (Math.abs(dx) >= 25) event.preventDefault();
      if (Math.abs(dx) < 50) return;
      if (Math.abs(dx) / Math.max(Math.abs(dy), 1) <= 1.5) return;
      if (dt > 800) return;
      navigate(dx < 0 ? 'next' : 'prev');
    }, { passive: false });
    document.addEventListener('touchcancel', () => { __swipeState = null; });
    window.addEventListener('popstate', () => {
      if (navigator === null) return;
      showPosition(PeithoViewer.readViewerPosition(new URL(window.location.href), navigator));
    });
    window.addEventListener('resize', resizeCanvas);
    loadDeck();
})();
  </script>
</body>
</html>"#;

    fill_canvas_tokens(TEMPLATE, aspect_ratio, lang)
        .replace("__PEITHO_DISTRIBUTION_VIEWER_JS__", DISTRIBUTION_VIEWER_JS)
        .replace("__PEITHO_DISTRIBUTION_VIEWER_CONFIG__", &viewer_config)
}

fn embedded_distribution_viewer_script(body: &str) -> String {
    format!(
        r#"  <script>
(() => {{
{DISTRIBUTION_VIEWER_JS}{body}
}})();
  </script>
"#
    )
}

fn shadow_mounted_backlog_script() -> String {
    embedded_distribution_viewer_script("    PeithoViewer.shadowMountedBacklog(window);\n")
}

#[derive(serde::Serialize)]
struct ShadowMountedSlide<'a> {
    key: &'a str,
    index: usize,
    #[serde(rename = "revealSteps", skip_serializing_if = "Option::is_none")]
    reveal_steps: Option<usize>,
}

fn shadow_mounted_announce_script(slides: &[RenderedSlide]) -> String {
    shadow_mounted_announce_script_from_entries(
        slides
            .iter()
            .map(|slide| (slide.key().as_str(), slide.index())),
    )
}

fn shadow_mounted_announce_script_from_entries<'a>(
    slides: impl IntoIterator<Item = (&'a str, usize)>,
) -> String {
    let slides = slides
        .into_iter()
        .map(|(key, index)| ShadowMountedSlide {
            key,
            index,
            reveal_steps: None,
        })
        .collect::<Vec<_>>();
    let slides_json = serde_json::to_string(&slides)
        .expect("slide keys and indices serialize as JSON")
        .replace('<', "\\u003c");
    let body = format!(
        r#"    try {{
      PeithoViewer.announceParsedSlides(document, window, {slides_json});
    }} catch (error) {{
      const message = error instanceof Error ? error.message : String(error);
      document.documentElement.setAttribute("data-peitho-shadow-mounted-error", message);
      throw error;
    }}
"#
    );
    embedded_distribution_viewer_script(&body)
}

#[derive(serde::Serialize)]
struct PdfStepPageSlide<'a> {
    key: &'a str,
    #[serde(rename = "revealSteps")]
    reveal_steps: usize,
}

fn pdf_step_pages_script(slides: &[RenderedSlide]) -> String {
    pdf_step_pages_script_from_entries(
        slides
            .iter()
            .map(|slide| (slide.key().as_str(), slide.reveal_steps())),
    )
}

fn pdf_step_pages_script_from_entries<'a>(
    slides: impl IntoIterator<Item = (&'a str, usize)>,
) -> String {
    let slides = slides
        .into_iter()
        .map(|(key, reveal_steps)| PdfStepPageSlide { key, reveal_steps })
        .collect::<Vec<_>>();
    let slides_json = serde_json::to_string(&slides)
        .expect("slide keys and reveal-step counts serialize as JSON")
        .replace('<', "\\u003c");
    let body = format!(
        r#"    try {{
      document.head.appendChild(PeithoViewer.createStepStateStyle(document));
      PeithoViewer.expandRevealStepPages(document, {slides_json});
    }} catch (error) {{
      const message = error instanceof Error ? error.message : String(error);
      document.documentElement.setAttribute("data-peitho-pdf-step-pages-error", message);
      throw error;
    }}
"#
    );
    embedded_distribution_viewer_script(&body)
}

/// Render the private, unscaled export measurement projection of retained checked
/// IR, using the original syntax set and resolved layout assets. Public render
/// entry points cannot select measurement annotations.
///
/// The check result supplies its borrowed deck, so checked-import URL ranges can
/// never be applied to a different deck. Only those URLs become `data:text/css,`;
/// their import layers, conditions, and all other CSS bytes are preserved.
///
/// ```compile_fail
/// use peitho_core::{render_export_measure_document, Deck, Rendered};
/// fn unchecked_imports(deck: &Deck<Rendered>) {
///     render_export_measure_document(deck);
/// }
/// ```
///
/// The callable CDP entry point is
/// `document[Symbol.for("peitho.export.measure")]({ timeoutMs, quietPeriodMs })`.
/// The CLI supplies both durations; the quiet period is owned by Rust.
/// It returns a Promise of the complete measurement JSON string. Poll
/// `data-peitho-export-ready` first and reject terminal `data-peitho-export-error`;
/// ready covers parsed-slide announcement and reveal expansion only. The
/// measurer itself waits for fonts and images. The same callable object exposes
/// `isolateRaster({key, step, fragment})` / `restoreRaster()` before terminal
/// `prepareBackground({key, step})`; preparation returns JSON with a document
/// CSS-pixel clip and background decoration diagnostics. Bundle names stay
/// inside the bootstrap IIFE, away from layout-script globals.
///
/// ```compile_fail
/// // Public build/render callers cannot request private measurement annotations.
/// use peitho_core::render::MeasureAnnotations;
/// ```
pub fn render_export_measure_document(
    unavailable_imports: &crate::phase::UnavailableStylesheetImports<'_>,
) -> Result<String> {
    #[derive(serde::Serialize)]
    struct PageRecord<'a> {
        key: &'a str,
        step: usize,
        slots: Vec<SlotRecord<'a>>,
    }
    #[derive(serde::Serialize)]
    struct SlotRecord<'a> {
        name: &'a str,
        empty: bool,
        /// IR authority, independent of tables injected by layout scripts.
        #[serde(skip_serializing_if = "Vec::is_empty")]
        tables: Vec<String>,
    }

    let deck = unavailable_imports.deck();
    let settings = deck.settings();
    let aspect_ratio = settings.aspect_ratio();
    let pages = measurement_pages(deck)
        .map(|(slide, step)| PageRecord {
            key: slide.key().as_str(),
            step,
            slots: measurement_slots(slide)
                .map(|(name, source, empty)| SlotRecord {
                    name: name.as_str(),
                    empty,
                    tables: measurement_fragments(name, source)
                        .filter(|(_, fragment)| matches!(fragment.kind(), FragmentKind::Table))
                        .map(|(id, _)| id)
                        .collect(),
                })
                .collect(),
        })
        .collect::<Vec<_>>();
    let pages_json = serde_json::to_string(&pages)
        .expect("page records serialize")
        .replace('<', "\\u003c");
    let slide_records = deck
        .slides()
        .iter()
        .map(|slide| ShadowMountedSlide {
            key: slide.key().as_str(),
            index: slide.index(),
            reveal_steps: Some(slide.reveal_steps()),
        })
        .collect::<Vec<_>>();
    let slide_json = serde_json::to_string(&slide_records)
        .expect("slide records serialize")
        .replace('<', "\\u003c");
    let expansion = match settings.public_reveal() {
        PublicReveal::Final => "",
        PublicReveal::Steps => "        document.head.appendChild(PeithoViewer.createStepStateStyle(document));\n        PeithoViewer.expandRevealStepPages(document, slides);",
    };
    let bootstrap = include_str!("export_measure_bootstrap.js")
        .replace("__PEITHO_VIEWER_JS__", DISTRIBUTION_VIEWER_JS)
        .replace("__PEITHO_EXPORT_SLIDES__", &slide_json)
        .replace("__PEITHO_EXPORT_EXPAND__", expansion)
        .replace("__PEITHO_EXPORT_MEASURE_JS__", EXPORT_MEASURE_JS);
    // Inline CSS keeps its CSSOM readable on file:// and resolves relative URLs
    // in the measurement workspace. CSS escapes protect HTML raw-text end tags.
    let css = unavailable_imports.measurement_css();
    let mut theme_css = String::with_capacity(css.len());
    for (offset, ch) in css.char_indices() {
        theme_css.push(ch);
        if ch == '<'
            && css[offset..]
                .get(..7)
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case("</style"))
        {
            theme_css.push('\\');
        }
    }
    let resources = deck.render_resources();
    let mut slides = String::new();
    for slide in deck.slides() {
        let html = render_slide_with_annotations(
            slide.checked(),
            settings.breaks(),
            SlideRenderAttributes::for_slide(
                slide.checked(),
                settings.page_numbers(),
                deck.slide_count(),
            ),
            DeckRenderContext {
                highlighter: &resources.highlighter,
                edit_annotations: EditAnnotations::Off,
                layout_assets: &resources.layout_assets,
            },
            MeasureAnnotations::On(()),
        )?;
        slides.push_str("  <div class=\"peitho-slide-wrap\">");
        slides.push_str(&html);
        slides.push_str("</div>\n");
    }
    Ok(format!(
        r#"<!doctype html>
<html lang="{lang}">
<head>
  <meta charset="utf-8">
  <script type="application/json" id="peitho-export-pages">{pages_json}</script>
  <script>
{bootstrap}  </script>
  <style data-peitho-export-capture>
    @layer peitho-export-capture {{
    }}
  </style>
  <style>
{theme_css}
  </style>
  <title>Peitho Export Measurement</title>
  <style>
    :root {{ --peitho-canvas-width: {canvas_width}px; --peitho-canvas-height: {canvas_height}px; --peitho-canvas-aspect: {canvas_aspect}; }}
    html {{ scrollbar-width: none; }}
    html, body {{ margin: 0; padding: 0; }}
    body, .peitho-slide-wrap {{ width: {canvas_width}px; }}
    .peitho-slide-wrap {{ height: {canvas_height}px; overflow: hidden; }}
    {EXPORT_SLIDE_LAYER_RULE}
    {UNSCALED_SLIDE_RULE}
  </style>
</head>
<body>
{slides}</body>
</html>"#,
        lang = settings.lang().as_str(),
        canvas_width = aspect_ratio.width(),
        canvas_height = aspect_ratio.height(),
        canvas_aspect = aspect_ratio.css_aspect_value()
    ))
}

pub fn render_pdf_document(deck: &Deck<Rendered>) -> String {
    let settings = deck.settings();
    let aspect_ratio = settings.aspect_ratio();
    let resolution = settings.resolution();
    let scale = format_pdf_scale(resolution.width(), aspect_ratio.width());
    let backlog_script = shadow_mounted_backlog_script();
    let announce_script = shadow_mounted_announce_script(deck.slides());
    let step_pages_script = match settings.public_reveal() {
        PublicReveal::Final => String::new(),
        PublicReveal::Steps => pdf_step_pages_script(deck.slides()),
    };
    let mut slides = String::new();
    for slide in deck.slides() {
        slides.push_str(r#"  <div class="peitho-slide-wrap">"#);
        slides.push_str(slide.html());
        slides.push_str("</div>\n");
    }

    format!(
        r#"<!doctype html>
<html lang="{lang}">
<head>
  <meta charset="utf-8">
  <link rel="stylesheet" href="peitho.css">
  <title>Peitho PDF Export</title>
  <style>
    @page {{ size: {page_width}px {page_height}px; margin: 0; }}
    :root {{ --peitho-canvas-width: {canvas_width}px; --peitho-canvas-height: {canvas_height}px; --peitho-canvas-aspect: {canvas_aspect}; }}
    html, body {{ margin: 0; padding: 0; background: #fff; }}
    body {{ width: {page_width}px; }}
    .peitho-slide-wrap {{ width: {page_width}px; height: {page_height}px; page-break-after: always; page-break-inside: avoid; break-after: page; break-inside: avoid; overflow: hidden; }}
    .peitho-slide-wrap:last-child {{ page-break-after: auto; break-after: auto; }}
    .peitho-slide {{ transform: scale({scale}); transform-origin: top left; }}
  </style>
{backlog_script}
</head>
<body>
{slides}{announce_script}{step_pages_script}  <script>
{pdf_flatten_js}
  </script>
</body>
</html>"#,
        page_width = resolution.width(),
        page_height = resolution.height(),
        canvas_width = aspect_ratio.width(),
        canvas_height = aspect_ratio.height(),
        canvas_aspect = aspect_ratio.css_aspect_value(),
        pdf_flatten_js = PDF_FLATTEN_JS,
        lang = settings.lang().as_str(),
    )
}

/// Open Graph settings for the scroll export: where the page and its preview
/// image will be served, as absolute URLs, and the image's pixel size.
pub struct ScrollOg {
    pub page_url: url::Url,
    pub image_url: url::Url,
    pub image_width: u32,
    pub image_height: u32,
}

impl ScrollOg {
    fn meta_tags(&self, title: Option<&str>) -> String {
        let title_tags = title.map_or_else(String::new, |title| {
            let title = encode_double_quoted_attribute(title);
            format!(
                r#"  <meta property="og:title" content="{title}">
  <meta name="twitter:title" content="{title}">
"#
            )
        });
        let page = encode_double_quoted_attribute(self.page_url.as_str());
        let image = encode_double_quoted_attribute(self.image_url.as_str());
        format!(
            r#"  <meta property="og:type" content="website">
  <meta property="og:url" content="{page}">
  <meta property="og:image" content="{image}">
  <meta property="og:image:width" content="{width}">
  <meta property="og:image:height" content="{height}">
  <meta name="twitter:card" content="summary_large_image">
  <meta name="twitter:image" content="{image}">
{title_tags}"#,
            width = self.image_width,
            height = self.image_height,
        )
    }
}

#[derive(serde::Serialize)]
struct EmbeddedSlide<'a> {
    key: &'a str,
    index: usize,
    html: &'a str,
}

fn embedded_slide_records(slides: &[RenderedSlide]) -> String {
    let entries = slides
        .iter()
        .map(|slide| EmbeddedSlide {
            key: slide.key().as_str(),
            index: slide.index(),
            html: slide.html(),
        })
        .collect::<Vec<_>>();
    let json = serde_json::to_string(&entries)
        .expect("rendered slide records serialize as JSON")
        .replace('<', "\\u003c");
    format!(
        r#"  <script id="peitho-slide-data" type="application/json">{json}</script>
"#
    )
}

/// A page showing only slide `number` (1-based) at the deck's export
/// resolution, for capturing as a preview image. `None` when out of range.
pub fn render_slide_capture_document(deck: &Deck<Rendered>, number: usize) -> Option<String> {
    let slide = deck.slides().get(number.checked_sub(1)?)?;
    let settings = deck.settings();
    let aspect_ratio = settings.aspect_ratio();
    let resolution = settings.resolution();
    let records = embedded_slide_records(std::slice::from_ref(slide));
    let bootstrap = embedded_distribution_viewer_script(&format!(
        r#"    PeithoViewer.initializeSlideCapture({{
      root: document.getElementById("peitho-capture"),
      slideData: document.getElementById("peitho-slide-data"),
      canvasWidth: {canvas_width},
      width: {page_width}, document, window
    }});
"#,
        canvas_width = aspect_ratio.width(),
        page_width = resolution.width(),
    ));
    Some(format!(
        r#"<!doctype html>
<html lang="{lang}">
<head>
  <meta charset="utf-8">
  <link rel="stylesheet" href="peitho.css">
  <title>Peitho Slide Capture</title>
  <style>
    :root {{ --peitho-canvas-width: {canvas_width}px; --peitho-canvas-height: {canvas_height}px; --peitho-canvas-aspect: {canvas_aspect}; }}
    html, body {{ margin: 0; padding: 0; background: #000; overflow: hidden; }}
    .peitho-capture {{ width: {page_width}px; height: {page_height}px; overflow: hidden; }}
  </style>
</head>
<body>
  <div id="peitho-capture" class="peitho-capture"></div>
{records}{bootstrap}</body>
</html>"#,
        lang = settings.lang().as_str(),
        canvas_width = aspect_ratio.width(),
        canvas_height = aspect_ratio.height(),
        canvas_aspect = aspect_ratio.css_aspect_value(),
        page_width = resolution.width(),
        page_height = resolution.height(),
    ))
}

/// One scrollable page holding every slide in order, each scaled to fit the
/// window. Slides show their final state (no reveal steps) and speaker
/// notes are not part of `Rendered` slide HTML.
pub fn render_scroll_document(
    deck: &Deck<Rendered>,
    title: Option<&str>,
    og: Option<&ScrollOg>,
) -> String {
    let settings = deck.settings();
    let og_meta = og.map(|og| og.meta_tags(title)).unwrap_or_default();
    let title_text = encode_text(title.unwrap_or("Peitho Scroll Export"));
    let aspect_ratio = settings.aspect_ratio();
    let records = embedded_slide_records(deck.slides());
    let bootstrap = embedded_distribution_viewer_script(&format!(
        r#"    PeithoViewer.installScrollPage({{
      root: document.getElementById("peitho-scroll"),
      slideData: document.getElementById("peitho-slide-data"),
      canvasWidth: {canvas_width}, canvasHeight: {canvas_height}, document, window
    }});
"#,
        canvas_width = aspect_ratio.width(),
        canvas_height = aspect_ratio.height(),
    ));

    format!(
        r#"<!doctype html>
<html lang="{lang}">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <link rel="stylesheet" href="peitho.css">
  <title>{title_text}</title>
{og_meta}  <style>
    :root {{ --peitho-canvas-width: {canvas_width}px; --peitho-canvas-height: {canvas_height}px; --peitho-canvas-aspect: {canvas_aspect}; }}
    html, body {{ margin: 0; padding: 0; background: #000; }}
    .peitho-scroll-wrap {{ display: flex; align-items: center; justify-content: center; overflow: hidden; cursor: pointer; }}
    .peitho-scroll-stage {{ position: relative; flex: none; overflow: hidden; }}
    .peitho-scroll-fit {{ width: {canvas_width}px; transform-origin: top left; }}
    .peitho-scroll-error {{ color: #fff; padding: 1rem; white-space: pre-wrap; }}
  </style>
</head>
<body>
  <main id="peitho-scroll"></main>
{records}{bootstrap}</body>
</html>"#,
        canvas_width = aspect_ratio.width(),
        canvas_height = aspect_ratio.height(),
        canvas_aspect = aspect_ratio.css_aspect_value(),
        lang = settings.lang().as_str(),
    )
}

pub fn render_lint_document(deck: &Deck<Rendered>) -> String {
    let settings = deck.settings();
    let aspect_ratio = settings.aspect_ratio();
    let backlog_script = shadow_mounted_backlog_script();
    let announce_script = shadow_mounted_announce_script(deck.slides());
    let mut slides = String::new();
    for slide in deck.slides() {
        slides.push_str(slide.html());
        slides.push('\n');
    }

    format!(
        r#"<!doctype html>
<html lang="{lang}">
<head>
  <meta charset="utf-8">
  <link rel="stylesheet" href="peitho.css">
  <title>Peitho Lint</title>
  <style>
    :root {{ --peitho-canvas-width: {canvas_width}px; --peitho-canvas-height: {canvas_height}px; --peitho-canvas-aspect: {canvas_aspect}; }}
    html, body {{ margin: 0; padding: 0; }}
    {UNSCALED_SLIDE_RULE}
  </style>
{backlog_script}
</head>
<body>
{slides}{announce_script}  <script>
{lint_measure_js}
  </script>
</body>
</html>"#,
        canvas_width = aspect_ratio.width(),
        canvas_height = aspect_ratio.height(),
        canvas_aspect = aspect_ratio.css_aspect_value(),
        lint_measure_js = LINT_MEASURE_JS,
        lang = settings.lang().as_str(),
    )
}

fn format_pdf_scale(page_width: u32, canvas_width: u32) -> String {
    let scale = f64::from(page_width) / f64::from(canvas_width);
    scale.to_string()
}

fn fill_canvas_tokens(template: &str, aspect_ratio: AspectRatio, lang: &DeckLang) -> String {
    template
        .replace("__PEITHO_CANVAS_WIDTH__", &aspect_ratio.width().to_string())
        .replace(
            "__PEITHO_CANVAS_HEIGHT__",
            &aspect_ratio.height().to_string(),
        )
        .replace("__PEITHO_CANVAS_ASPECT__", aspect_ratio.css_aspect_value())
        .replace("__PEITHO_LANG__", lang.as_str())
}

pub fn render_present_index(aspect_ratio: AspectRatio, lang: &DeckLang) -> String {
    const TEMPLATE: &str = r#"<!doctype html>
<html lang="__PEITHO_LANG__">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>Peitho Present</title>
  <style>
    :root { --peitho-canvas-width: __PEITHO_CANVAS_WIDTH__px; --peitho-canvas-height: __PEITHO_CANVAS_HEIGHT__px; --peitho-canvas-aspect: __PEITHO_CANVAS_ASPECT__; }
    html, body { margin: 0; width: 100%; height: 100%; background: #000; overflow: hidden; touch-action: pan-y; }
    #peitho-present-root { position: fixed; inset: 0; overflow: hidden; background: #000; touch-action: pan-y; }
    .peitho-control-bar { position: fixed; left: 16px; bottom: 16px; z-index: 10; display: flex; gap: 8px; align-items: center; padding: 8px; background: rgba(0, 0, 0, 0.72); color: #fff; border-radius: 6px; }
    .peitho-control-bar[hidden] { display: none; }
    .peitho-time-tracker { position: absolute; left: 0; right: 0; bottom: 0; height: 6px; z-index: 5; pointer-events: none; background: rgba(255, 255, 255, 0.18); }
    .peitho-time-tracker [data-peitho-marker] { position: absolute; transition: left 120ms linear, transform 120ms linear; font-size: 18px; line-height: 1; }
    .peitho-time-tracker [data-peitho-marker="rabbit"],
    .peitho-time-tracker [data-peitho-marker="turtle"] { bottom: 8px; }
    .peitho-time-tracker[data-peitho-overrun] { background: rgba(255, 92, 92, 0.35); }
  </style>
</head>
<body>
  <script>__PEITHO_PRESENT_DIAGNOSTICS__</script>
  <main id="peitho-present-root"></main>
  <!-- Runtime controls include data-peitho-action="close". -->
  <script type="module">
    import * as peitho from './shell.js';

    function showError(message) {
      window.__peithoDiagnostic?.('boot-failed', { message });
      const root = document.getElementById('peitho-present-root');
      root.textContent = message;
    }

    async function fetchOk(url) {
      const response = await fetch(url);
      if (!response.ok) throw new Error(`Failed to load ${url}: ${response.status}`);
      return response;
    }

    async function main() {
      const root = document.getElementById('peitho-present-root');
      try {
        window.peithoNotes = await fetchOk('notes.json').then((response) => response.json());
        const configPromise = fetchOk('present.json')
          .then((response) => response.json())
          .then((config) => {
            window.__peithoDiagnostic?.('config-loaded');
            return config;
          })
          .catch((_error) => {
            console.error("failed to load present.json; time tracker and display swap disabled");
            return null;
          });
        peitho.installCloseOnEscape(window);
        peitho.installKeyboardNavigation(window);
        peitho.installPresentationControls({ root, window, document });
        peitho.installCanvasClickNavigation({ root, window });
        peitho.installSwipeNavigation({ root, window });
        peitho.installFullscreenShortcut({ window, document });
        const shell = await peitho.mountPresentShell({ root });
        window.__peithoDiagnostic?.('mounted');
        if (shell.manifest) document.title = shell.manifest.title;
        if (typeof shell.adoptTimerState !== 'function') {
          throw new Error("shell bundle does not provide adoptTimerState; run npm run build or provide a current --shell bundle");
        }
        peitho.installSyncBridge(
          window,
          peitho.serverSyncChannelFactory(),
          window,
          { adoptTimerState: (state) => shell.adoptTimerState(state) }
        );
        const config = await configPromise;
        if (config != null && config.presenterOpen) {
          if (typeof peitho.installSwapShortcut === 'function') {
            peitho.installSwapShortcut(window);
          } else {
            console.error("shell bundle does not provide installSwapShortcut; display swap disabled");
          }
        }
        const rawPlannedDurationMs = shell.manifest?.plannedDurationMs ?? null;
        const plannedDurationMs =
          rawPlannedDurationMs != null && peitho.isValidDurationMs(rawPlannedDurationMs)
            ? rawPlannedDurationMs
            : null;
        if (rawPlannedDurationMs != null && plannedDurationMs == null) {
          console.error("Invalid plannedDurationMs in manifest.json");
        }
        if (plannedDurationMs != null) {
          if (typeof peitho.installTimeTracker === 'function') {
            if (config != null && !config.presenterOpen) {
              peitho.installTimeTracker({
                root,
                shell,
                plannedDurationMs,
                window,
                document,
                variant: 'present'
              });
            }
          } else {
            console.error("shell bundle does not provide installTimeTracker; time tracker disabled");
          }
        }
      } catch (error) {
        showError(error.message);
      }
    }

    main();
  </script>
</body>
</html>"#;

    fill_canvas_tokens(TEMPLATE, aspect_ratio, lang).replace(
        "__PEITHO_PRESENT_DIAGNOSTICS__",
        include_str!("present_diagnostics.js"),
    )
}

pub fn render_preview_index(aspect_ratio: AspectRatio, lang: &DeckLang) -> String {
    const TEMPLATE: &str = r#"<!doctype html>
<html lang="__PEITHO_LANG__">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>Peitho Preview</title>
  <style>
    :root { --peitho-canvas-width: __PEITHO_CANVAS_WIDTH__px; --peitho-canvas-height: __PEITHO_CANVAS_HEIGHT__px; --peitho-canvas-aspect: __PEITHO_CANVAS_ASPECT__; }
    html, body { margin: 0; width: 100%; height: 100%; overflow: hidden; }
    /* The black ground is painted only once the shell has slides in the DOM. A reload
       otherwise commits a fully black frame for the ~100ms mount, which reads as a flash;
       painting nothing lets Chrome hold the previous document's frame until content lands. */
    html[data-peitho-ready], html[data-peitho-ready] body { background: #000; }
    #peitho-preview-root { position: fixed; inset: 0; overflow: hidden; }
    html[data-peitho-ready] #peitho-preview-root { background: #000; }
  </style>
</head>
<body>
  <main id="peitho-preview-root"></main>
  <script type="module">
    import * as peitho from './preview.js';

    window.addEventListener('pageshow', (event) => {
      if (event.persisted) location.reload();
    });

    function showError(message) {
      const root = document.getElementById('peitho-preview-root');
      root.textContent = message;
      document.documentElement.dataset.peithoReady = '';
    }

    async function main() {
      const root = document.getElementById('peitho-preview-root');
      const cleanups = [];
      const dispose = () => {
        while (cleanups.length > 0) cleanups.pop()();
      };
      try {
        cleanups.push(peitho.installPreviewKeyboard(window));
        const shell = await peitho.mountPreviewShell({ root });
        cleanups.push(() => shell.destroy());
        cleanups.push(peitho.installPreviewReload(shell));
        window.addEventListener('pagehide', dispose, { once: true });
      } catch (error) {
        dispose();
        showError(error.message);
      }
    }

    main();
  </script>
</body>
</html>"#;

    fill_canvas_tokens(TEMPLATE, aspect_ratio, lang)
}

pub fn render_remote_index(aspect_ratio: AspectRatio) -> String {
    const TEMPLATE: &str = r#"<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover">
  <meta name="apple-mobile-web-app-capable" content="yes">
  <meta name="mobile-web-app-capable" content="yes">
  <meta name="apple-mobile-web-app-status-bar-style" content="black-translucent">
  <meta name="apple-mobile-web-app-title" content="Peitho Remote">
  <link rel="manifest" href="remote.webmanifest">
  <link rel="apple-touch-icon" href="remote-icon.png">
  <title>Peitho Remote</title>
  <style>
    :root { color-scheme: dark; font-family: system-ui, -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif; --peitho-canvas-width: __PEITHO_CANVAS_WIDTH__px; --peitho-canvas-height: __PEITHO_CANVAS_HEIGHT__px; --peitho-canvas-aspect: __PEITHO_CANVAS_ASPECT__; }
    html, body { margin: 0; height: 100%; background: #101216; color: #f5f7fb; }
    body { height: 100vh; height: 100svh; height: 100dvh; overflow: hidden; }
    #peitho-remote-root { height: 100vh; height: 100svh; height: 100dvh; display: flex; flex-direction: column; gap: 12px; padding: 14px 14px 8px; padding-top: calc(14px + env(safe-area-inset-top, 0px)); padding-bottom: calc(8px + env(safe-area-inset-bottom, 0px)); box-sizing: border-box; }
    .peitho-remote-error { align-self: center; justify-self: center; max-width: 32rem; padding: 16px; border: 1px solid #7f1d1d; background: #2a1215; color: #ffd7d7; border-radius: 6px; line-height: 1.4; }
    .peitho-remote { width: 100%; max-width: 32rem; margin: 0 auto; flex: 1; min-height: 0; display: flex; flex-direction: column; gap: 12px; }
    .peitho-remote-dim-on-end { transition: opacity 120ms ease; }
    .peitho-remote[data-peitho-ended="true"] .peitho-remote-dim-on-end { opacity: 0.28; }
    .peitho-remote-preview { position: relative; aspect-ratio: var(--peitho-canvas-aspect); border-radius: 10px; border: 1px solid #2a3240; background: #fff; overflow: hidden; flex: 0 1 auto; min-height: 0; }
    .peitho-remote-preview > * { position: absolute; inset: 0; }
    .peitho-remote-preview[data-peitho-pointer-mode="pointer"] { cursor: crosshair; touch-action: none; }
    .peitho-remote-titlebar, .peitho-remote-chase, .peitho-remote-pace, .peitho-remote-pointer-mode { flex: none; }
    .peitho-remote-titlebar { display: flex; align-items: baseline; gap: 12px; }
    .peitho-remote-title { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-size: 16px; font-weight: 700; line-height: 1.2; color: #f5f7fb; }
    .peitho-remote-counter { flex: 0 0 auto; margin-left: auto; font-size: 16px; font-weight: 700; line-height: 1.2; color: #aab3c2; font-variant-numeric: tabular-nums; }
    .peitho-remote-chase { position: relative; height: 34px; overflow: visible; touch-action: none; }
    .peitho-remote-chase::before { content: ""; position: absolute; inset: -10px 0; }
    .peitho-remote-chase[data-peitho-chase="slide"] { height: 6px; }
    .peitho-remote-chase-track { position: absolute; left: 0; right: 0; bottom: 0; height: 6px; border-radius: 999px; background: #232935; overflow: hidden; }
    .peitho-remote-chase-fill { position: absolute; inset: 0 auto 0 0; width: 0%; border-radius: inherit; background: #38bdf8; }
    .peitho-remote-chase[data-peitho-chase="time"] .peitho-remote-chase-fill { background: rgba(56,189,248,0.55); }
    .peitho-remote-chase-overrun .peitho-remote-chase-track { box-shadow: 0 0 0 1px rgba(239,68,68,0.35); }
    .peitho-remote-chase.peitho-remote-chase-overrun .peitho-remote-chase-fill { background: rgba(239,68,68,0.6); }
    .peitho-remote-chase-marker { position: absolute; bottom: 8px; font-size: 17px; line-height: 1; filter: saturate(0.9); transition: left 120ms linear, transform 120ms linear; }
    .peitho-remote-chase-marker[hidden] { display: none; }
    .peitho-remote[data-peitho-scrubbing="true"] .peitho-remote-chase-marker { transition: none; }
    .peitho-remote[data-peitho-scrubbing="true"] [data-peitho-remote="marker-rabbit"] { font-size: 24px; }
    .peitho-remote[data-peitho-scrubbing="true"] .peitho-remote-counter { color: #38bdf8; }
    .peitho-remote-pace { display: flex; align-items: center; gap: 10px; font-size: 14px; font-variant-numeric: tabular-nums; }
    .peitho-remote-timer-button { width: 44px; height: 44px; border-radius: 50%; border: 0; background: #232935; color: #fff; display: inline-grid; place-items: center; flex: 0 0 auto; touch-action: manipulation; }
    .peitho-remote-timer-button[data-peitho-running="true"] { background: rgba(56,189,248,0.18); color: #38bdf8; }
    .peitho-remote-reset-button { width: 40px; height: 40px; border-radius: 50%; border: 1px solid #2f3644; background: transparent; color: #aab3c2; font-size: 18px; display: inline-grid; place-items: center; flex: 0 0 auto; touch-action: manipulation; }
    .peitho-remote-timer-icon { display: inline-block; position: relative; width: 16px; height: 16px; }
    .peitho-remote-timer-icon[data-peitho-icon="play"] { width: 0; height: 0; margin-left: 3px; border-top: 8px solid transparent; border-bottom: 8px solid transparent; border-left: 11px solid currentColor; }
    .peitho-remote-timer-icon[data-peitho-icon="pause"]::before,
    .peitho-remote-timer-icon[data-peitho-icon="pause"]::after { content: ""; position: absolute; top: 1px; width: 3px; height: 13px; border-radius: 2px; background: currentColor; }
    .peitho-remote-timer-icon[data-peitho-icon="pause"]::before { left: 4px; }
    .peitho-remote-timer-icon[data-peitho-icon="pause"]::after { right: 4px; }
    .peitho-remote-elapsed-row { flex: 1; min-width: 0; color: #f5f7fb; }
    .peitho-remote-elapsed { font-weight: 600; }
    .peitho-remote-time-separator { color: #6b7484; margin: 0 4px; }
    .peitho-remote-planned { color: #c3ccd9; font-weight: 500; }
    .peitho-remote-pace-delta { flex: 0 0 auto; font-size: 13px; font-weight: 600; line-height: 1.2; white-space: nowrap; color: #aab3c2; }
    .peitho-remote-pace-delta[data-peitho-pace="behind"],
    .peitho-remote-pace-delta[data-peitho-pace="overrun"] { color: #e8c07a; }
    .peitho-remote-pace-delta[data-peitho-pace="ahead"] { color: #8fd9a0; }
    .peitho-remote-pace-delta[data-peitho-pace="paused"] { color: #aab3c2; }
    .peitho-remote-pace-delta[data-peitho-pace="onpace"] { color: #aab3c2; }
    .peitho-remote-section { font-size: 12.5px; color: #aab3c2; line-height: 1.35; }
    .peitho-remote-section b { color: #dde3ec; font-weight: 600; }
    .peitho-remote-notes { flex: 1; min-height: 0; background: #181c23; border: 1px solid #2a3240; border-radius: 12px; padding: 14px 16px; display: flex; flex-direction: column; gap: 8px; }
    .peitho-remote-notes-caption { flex: 0 0 auto; font-size: 11px; font-weight: 600; line-height: 1.2; letter-spacing: 0.08em; color: #6b7484; text-transform: uppercase; }
    .peitho-remote-notes-body { font-size: 15px; line-height: 1.65; color: #dde3ec; white-space: pre-wrap; overflow-y: auto; min-height: 0; }
    .peitho-remote-notes-body[data-peitho-empty="true"] { color: #5a6473; font-size: 14px; font-style: italic; }
    .peitho-remote-pointer-mode { display: grid; grid-template-columns: 1fr 1fr; gap: 6px; padding: 4px; border: 1px solid #2f3644; border-radius: 999px; background: #181c23; }
    .peitho-remote-pointer-mode button { min-height: 38px; border: 0; border-radius: 999px; background: transparent; color: #aab3c2; font: 600 13px system-ui, -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif; touch-action: manipulation; }
    .peitho-remote-pointer-mode button[aria-pressed="true"] { background: rgba(255,42,42,0.16); color: #ff9a9a; }
    .peitho-remote-actions { display: flex; flex-direction: column; gap: 10px; flex: none; }
    .peitho-remote-actions button { border-radius: 999px; font: 600 17px system-ui, -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif; touch-action: manipulation; display: inline-flex; align-items: center; justify-content: center; gap: 6px; }
    .peitho-remote-actions [data-peitho-direction="prev"] { min-height: 48px; border: 1px solid #2f3644; background: transparent; color: #dde3ec; font-size: 15px; }
    .peitho-remote-actions [data-peitho-direction="next"] { min-height: 60px; border: 1px solid transparent; background: rgba(56,189,248,0.14); color: #38bdf8; font-size: 17px; }
    .peitho-remote-actions button:disabled,
    .peitho-remote-timer-button:disabled,
    .peitho-remote-reset-button:disabled { opacity: 0.32; }
    .peitho-remote-action-arrow { font-size: 20px; font-weight: 400; line-height: 1; opacity: 0.85; }
    @media (orientation: landscape) and (max-height: 520px) {
      #peitho-remote-root { padding: 12px 14px; padding-top: calc(12px + env(safe-area-inset-top, 0px)); padding-left: calc(14px + env(safe-area-inset-left, 0px)); padding-right: calc(14px + env(safe-area-inset-right, 0px)); padding-bottom: calc(12px + env(safe-area-inset-bottom, 0px)); }
      .peitho-remote { max-width: none; display: grid; grid-template-columns: minmax(0, 1.55fr) minmax(0, 1fr) 104px; grid-template-columns: min(calc((100dvh - 151px - env(safe-area-inset-top, 0px) - env(safe-area-inset-bottom, 0px)) * __PEITHO_CANVAS_ASPECT__), 52%) minmax(0, 1fr) 104px; grid-template-rows: minmax(0, 1fr) auto auto auto; gap: 10px 14px; }
      .peitho-remote-preview { grid-area: 1 / 1 / 2 / 2; max-height: 100%; min-height: 0; }
      .peitho-remote-titlebar { grid-area: 2 / 1 / 3 / 2; }
      .peitho-remote-chase { grid-area: 3 / 1 / 4 / 2; align-self: end; }
      .peitho-remote-pace { grid-area: 4 / 1 / 5 / 2; flex-wrap: wrap; }
      .peitho-remote-notes { grid-area: 1 / 2 / 4 / 3; }
      .peitho-remote-section { grid-area: 4 / 2 / 5 / 3; align-self: end; }
      .peitho-remote-pointer-mode { grid-area: 1 / 3 / 2 / 4; align-self: start; grid-template-columns: 1fr; border-radius: 20px; z-index: 1; }
      .peitho-remote-pointer-mode button { min-height: 30px; }
      .peitho-remote-actions { grid-area: 1 / 3 / 5 / 4; min-height: 0; padding-top: 78px; }
      .peitho-remote-actions button { flex-direction: column; border-radius: 20px; }
      .peitho-remote-actions [data-peitho-direction="prev"] { flex: 1; min-height: 0; }
      .peitho-remote-actions [data-peitho-direction="next"] { flex: 1.35; min-height: 0; }
      .peitho-remote-action-arrow { order: -1; font-size: 26px; }
      .peitho-remote-action-label { font-size: 13px; font-weight: 600; }
    }
    @media (display-mode: standalone) {
      body, #peitho-remote-root { height: 100vh; }
    }
    @media (display-mode: standalone) and (orientation: landscape) and (max-height: 520px) {
      .peitho-remote { grid-template-columns: min(calc((100vh - 151px - env(safe-area-inset-top, 0px) - env(safe-area-inset-bottom, 0px)) * __PEITHO_CANVAS_ASPECT__), 52%) minmax(0, 1fr) 104px; }
    }
  </style>
</head>
<body>
  <main id="peitho-remote-root"></main>
  <script type="module">
    import * as peitho from './remote.js';

    function showError(message) {
      const root = document.getElementById('peitho-remote-root');
      root.className = 'peitho-remote-error';
      root.textContent = message;
    }

    async function main() {
      const root = document.getElementById('peitho-remote-root');
      try {
        if (
          typeof peitho.mountRemoteView === 'function' &&
          typeof peitho.mountPresentShell === 'function' &&
          typeof peitho.serverSyncChannelFactory === 'function'
        ) {
          await peitho.mountRemoteView({
            root,
            manifestUrl: 'manifest.json',
            notesUrl: 'notes.json',
            mountPresentShell: peitho.mountPresentShell,
            syncChannelFactory: peitho.serverSyncChannelFactory()
          });
        } else {
          throw new Error("remote bundle does not provide mountRemoteView; run npm run build");
        }
      } catch (error) {
        showError(error instanceof Error ? error.message : String(error));
      }
    }

    main();
  </script>
</body>
</html>"#;

    // The remote controller is peitho UI in English, not deck content.
    fill_canvas_tokens(TEMPLATE, aspect_ratio, &DeckLang::default())
}

pub fn render_preview_error_index(generation: u64, error: &str) -> String {
    format!(
        r#"<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>Peitho Preview Error</title>
  <style>
    html, body {{ margin: 0; min-height: 100%; background: #111; color: #f5f5f5; font: 16px/1.5 ui-monospace, SFMono-Regular, Menlo, monospace; }}
    main {{ box-sizing: border-box; min-height: 100vh; padding: 24px; white-space: pre-wrap; }}
  </style>
</head>
<body>
  <main>{}</main>
  <script>
    const baselineGeneration = {};
    let baselineSession = null;
    let seq = null;
    async function poll() {{
      try {{
        const response = seq === null ? await fetch('/sync') : await fetch(`/sync?seq=${{seq}}`);
        if (response.status === 204) {{
          seq = null;
          poll();
          return;
        }}
        const body = await response.json();
        seq = body.seq;
        if (baselineSession === null) {{
          baselineSession = body.session;
        }}
        if (body.session !== baselineSession || body.generation !== baselineGeneration) {{
          location.reload();
          return;
        }}
      }} catch (_error) {{
        seq = null;
        await new Promise((resolve) => setTimeout(resolve, 1000));
      }}
      poll();
    }}
    poll();
  </script>
</body>
</html>"#,
        encode_text(error),
        generation
    )
}

pub fn render_presenter_index(aspect_ratio: AspectRatio, lang: &DeckLang) -> String {
    const TEMPLATE: &str = r#"<!doctype html>
<html lang="__PEITHO_LANG__">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <link rel="preconnect" href="https://fonts.googleapis.com">
  <link rel="preconnect" href="https://fonts.gstatic.com" crossorigin>
  <link href="https://fonts.googleapis.com/css2?family=Geist:wght@400;500;600;700&family=Geist+Mono:wght@400;500;600&display=swap" rel="stylesheet">
  <title>Peitho Presenter</title>
  <style>
    :root {
      --bg: oklch(15% 0.01 250);
      --bg-elev: oklch(19% 0.012 250);
      --bg-slide: oklch(8% 0.005 250);
      --line: oklch(28% 0.015 250);
      --line-soft: oklch(24% 0.012 250);
      --fg: oklch(96% 0.005 250);
      --fg-mute: oklch(72% 0.01 250);
      --fg-dim: oklch(52% 0.012 250);
      --accent: oklch(78% 0.14 195);
      --accent-soft: oklch(78% 0.14 195 / 0.14);
      --warn: oklch(72% 0.19 30);
      --warn-soft: oklch(72% 0.19 30 / 0.18);
      --pause: oklch(82% 0.15 90);
      --stage-gap: 12px;
      --colhead-h: 18px;
      --kbdbar-h: 22px;
      --notes-h: 24vh;
      --peitho-canvas-width: __PEITHO_CANVAS_WIDTH__px;
      --peitho-canvas-height: __PEITHO_CANVAS_HEIGHT__px;
      --peitho-canvas-aspect: __PEITHO_CANVAS_ASPECT__;
    }
    html, body { margin: 0; width: 100%; height: 100%; background: var(--bg); color: var(--fg); overflow: hidden; }
    body { font-family: "Geist", ui-sans-serif, system-ui, -apple-system, "Hiragino Kaku Gothic ProN", sans-serif; font-size: 14px; letter-spacing: 0; }
    [hidden] { display: none !important; }
    .mono { font-family: "Geist Mono", ui-monospace, monospace; font-variant-numeric: tabular-nums; }
    #peitho-presenter-root { min-height: 100vh; height: 100vh; }
    .app { display: grid; grid-template-columns: minmax(0, 1.7fr) minmax(400px, 1fr); gap: 20px; padding: 20px; box-sizing: border-box; height: 100vh; max-height: 100vh; }
    .left { container-type: size; min-height: 0; min-width: 0; display: flex; justify-content: center; }
    .stage { display: flex; flex-direction: column; gap: var(--stage-gap); height: 100%; min-width: 0; width: max(280px, min(100%, calc((100cqh - var(--colhead-h) - var(--kbdbar-h) - var(--notes-h) - 3 * var(--stage-gap)) * var(--peitho-canvas-aspect)))); }
    .right { display: grid; grid-template-rows: auto minmax(0, 1fr); gap: 16px; min-height: 0; min-width: 0; }
    .colhead { display: flex; align-items: center; justify-content: space-between; gap: 12px; padding: 0 2px; min-width: 0; height: var(--colhead-h); }
    .status-line { display: inline-flex; align-items: center; gap: 10px; color: var(--fg-dim); font-size: 11px; letter-spacing: 0.14em; text-transform: uppercase; min-width: 0; }
    .status-line .sep { width: 3px; height: 3px; border-radius: 50%; background: var(--line); flex: 0 0 auto; }
    .deck-title { font-size: 12px; color: var(--fg-mute); letter-spacing: 0; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
    .slide-frame { min-width: 0; }
    .slide-pane { position: relative; width: 100%; box-sizing: border-box; aspect-ratio: var(--peitho-canvas-aspect); background: var(--bg-slide); border: 1px solid var(--line-soft); box-shadow: 0 20px 60px -30px rgba(0, 0, 0, 0.6); overflow: hidden; }
    .peitho-presenter-pane { position: relative; overflow: hidden; background: var(--bg-slide); min-height: 0; }
    .kbdbar { display: flex; align-items: center; justify-content: space-between; gap: 12px; padding: 0 2px; color: var(--fg-dim); font-size: 12px; height: var(--kbdbar-h); flex: 0 0 auto; }
    .kbdbar .pos { color: var(--fg-mute); font-family: "Geist Mono", ui-monospace, monospace; font-variant-numeric: tabular-nums; }
    .kbd { display: inline-flex; align-items: center; padding: 2px 6px; border: 1px solid var(--line); border-bottom-width: 2px; border-radius: 4px; font-family: "Geist Mono", ui-monospace, monospace; font-size: 11px; color: var(--fg-mute); line-height: 1.2; }
    .kbdbar .grp { display: inline-flex; align-items: center; gap: 6px; margin-left: 14px; white-space: nowrap; }
    .kbdbar .grp:first-of-type { margin-left: 0; }
    .notes { background: var(--bg-elev); border: 1px solid var(--line-soft); display: grid; grid-template-rows: auto minmax(0, 1fr); flex: 1 0 var(--notes-h); max-height: 42vh; overflow: hidden; }
    .notes-head { display: flex; align-items: center; justify-content: space-between; padding: 6px 14px; border-bottom: 1px solid var(--line-soft); color: var(--fg-dim); font-size: 10px; letter-spacing: 0.16em; text-transform: uppercase; }
    .notes-head .badge { color: var(--fg-mute); letter-spacing: 0; text-transform: none; font-size: 11px; }
    .notes-body { overflow: auto; padding: 10px 16px 12px; font-size: 16px; line-height: 1.4; color: var(--fg); white-space: pre-wrap; }
    .notes-body.is-empty { color: var(--fg-dim); font-style: italic; }
    .card { background: var(--bg-elev); border: 1px solid var(--line-soft); display: flex; flex-direction: column; min-height: 0; }
    .card-head { display: flex; align-items: center; justify-content: space-between; padding: 8px 14px; border-bottom: 1px solid var(--line-soft); color: var(--fg-dim); font-size: 10px; letter-spacing: 0.16em; text-transform: uppercase; }
    .card-head .badge { color: var(--fg-mute); letter-spacing: 0; text-transform: none; font-size: 11px; }
    .next-wrap { padding: 12px; }
    .next-preview { position: relative; aspect-ratio: var(--peitho-canvas-aspect); background: var(--bg-slide); border: 1px solid var(--line-soft); overflow: hidden; container-type: inline-size; }
    .next-preview > [data-peitho-presenter="preview"] { position: absolute; inset: 0; }
    [data-peitho-presenter="preview-end"] { position: absolute; inset: 0; margin: 0; box-sizing: border-box; padding: 9.6% 13.5%; display: flex; flex-direction: column; background: var(--bg-slide); color: var(--fg); }
    [data-peitho-presenter="preview-end"] .eod-top,
    [data-peitho-presenter="preview-end"] .eod-bottom { display: flex; justify-content: space-between; font-size: 10px; line-height: 1; letter-spacing: 0.16em; text-transform: uppercase; color: var(--fg-dim); }
    [data-peitho-presenter="preview-end"] .eod-center { flex: 1; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 4.5%; }
    [data-peitho-presenter="preview-end"] .eod-fin { display: flex; align-items: center; gap: 16px; font-size: 10px; line-height: 1; letter-spacing: 0.24em; text-transform: uppercase; color: var(--fg-dim); }
    [data-peitho-presenter="preview-end"] .eod-rule { display: block; width: 42px; height: 1px; background: var(--line); }
    [data-peitho-presenter="preview-end"] .eod-title { font-size: 8.3cqi; font-weight: 600; line-height: 1; letter-spacing: -0.015em; color: var(--fg); }
    @media (prefers-reduced-motion: no-preference) {
      [data-peitho-presenter="preview-end"]:not([hidden]) { animation: eod-fade-in 500ms ease-out both; }
      [data-peitho-presenter="preview-end"]:not([hidden]) .eod-rule:first-child { transform-origin: right center; animation: eod-rule-in 500ms cubic-bezier(0.6, 0, 0.2, 1) 150ms both; }
      [data-peitho-presenter="preview-end"]:not([hidden]) .eod-rule:last-child { transform-origin: left center; animation: eod-rule-in 500ms cubic-bezier(0.6, 0, 0.2, 1) 150ms both; }
      [data-peitho-presenter="preview-end"]:not([hidden]) .eod-title { animation: eod-title-in 550ms cubic-bezier(0.2, 0, 0.2, 1) 350ms both; }
    }
    @keyframes eod-fade-in { from { opacity: 0; } to { opacity: 1; } }
    @keyframes eod-rule-in { from { transform: scaleX(0); } to { transform: scaleX(1); } }
    @keyframes eod-title-in { from { opacity: 0; transform: translateY(4px); } to { opacity: 1; transform: none; } }
    .clock { display: flex; flex-direction: column; min-height: 0; }
    .clock-row { display: grid; grid-template-columns: minmax(0, 1fr) auto; align-items: end; gap: 12px; padding: 12px 16px 6px; }
    .timer { display: block; font-size: 48px; font-weight: 500; letter-spacing: 0; line-height: 1; color: var(--fg); transition: color 200ms ease; font-variant-numeric: tabular-nums; }
    .timer .planned { color: var(--fg-dim); font-weight: 400; margin-left: 8px; font-size: 18px; letter-spacing: 0; transition: color 200ms ease; }
    .timer .overrun { color: var(--warn); font-weight: 500; margin-left: 8px; font-size: 18px; letter-spacing: 0; }
    .clock[data-peitho-state="paused"] .timer { color: var(--fg-dim); }
    .clock[data-peitho-state="stopped"] .timer { color: var(--fg-dim); }
    .clock[data-peitho-state="running"][data-peitho-urgency="warning"] .timer,
    .clock[data-peitho-state="running"][data-peitho-urgency="warning"] .timer .planned { color: var(--pause); }
    .clock[data-peitho-state="running"][data-peitho-urgency="urgent"] .timer,
    .clock[data-peitho-state="running"][data-peitho-urgency="urgent"] .timer .planned { color: var(--warn); }
    .clock[data-peitho-state][data-peitho-urgency="overrun"] .timer,
    .clock[data-peitho-state][data-peitho-urgency="overrun"] .timer .planned { color: var(--warn); }
    .state-pill { display: inline-flex; align-items: center; gap: 8px; padding: 6px 10px; border: 1px solid var(--line); font-size: 10px; letter-spacing: 0.16em; text-transform: uppercase; color: var(--fg-mute); transition: color 150ms ease, border-color 150ms ease; white-space: nowrap; }
    .state-dot { width: 6px; height: 6px; background: var(--fg-dim); border-radius: 50%; transition: background 150ms ease, box-shadow 150ms ease; }
    .state-pill[data-peitho-state="running"] { color: var(--accent); border-color: color-mix(in oklch, var(--accent) 45%, var(--line)); }
    .state-pill[data-peitho-state="running"] .state-dot { background: var(--accent); box-shadow: 0 0 0 3px var(--accent-soft); animation: pulse 1.4s ease-in-out infinite; }
    .state-pill[data-peitho-state="paused"] { color: var(--pause); border-color: color-mix(in oklch, var(--pause) 45%, var(--line)); }
    .state-pill[data-peitho-state="paused"] .state-dot { background: var(--pause); animation: none; box-shadow: none; }
    .state-pill[data-peitho-state="stopped"] { color: var(--fg-dim); }
    .state-pill[data-peitho-state="stopped"] .state-dot { background: var(--fg-dim); animation: none; box-shadow: none; }
    .clock[data-peitho-rehearsal-audio="true"] { container-type: inline-size; }
    .clock[data-peitho-rehearsal-audio="true"] .timer { white-space: nowrap; }
    .rehearsal-audio-status { display: inline-flex; align-items: center; justify-content: flex-end; position: relative; }
    .pill-seg { display: inline-flex; align-items: center; gap: 8px; padding-left: 10px; margin-left: 2px; border-left: 1px solid var(--line); }
    .pill-seg[data-peitho-audio-state="pending"],
    .pill-seg[data-peitho-audio-state="ready"] { color: var(--fg-dim); }
    .pill-seg[data-peitho-audio-state="pending"] .rehearsal-audio-dot,
    .pill-seg[data-peitho-audio-state="ready"] .rehearsal-audio-dot { background: transparent; box-shadow: inset 0 0 0 1px currentColor; animation: none; }
    .pill-seg[data-peitho-audio-state="recording"] { color: var(--warn); }
    .pill-seg[data-peitho-audio-state="recording"] .rehearsal-audio-dot { background: currentColor; box-shadow: 0 0 0 3px var(--warn-soft); animation: pulse 1.4s ease-in-out infinite; }
    .pill-seg[data-peitho-audio-state="paused"] { color: var(--pause); }
    .pill-seg[data-peitho-audio-state="paused"] .rehearsal-audio-dot { background: currentColor; box-shadow: none; animation: none; }
    .pill-seg[data-peitho-audio-state="error"] { color: var(--warn); }
    .pill-seg[data-peitho-audio-state="error"] .rehearsal-audio-dot { background: transparent; box-shadow: inset 0 0 0 1px currentColor; animation: none; }
    .rehearsal-audio-detail { position: absolute; right: 0; bottom: calc(100% + 5px); width: max-content; max-width: 36ch; color: var(--warn); font-size: 10px; line-height: 1.3; text-align: right; overflow-wrap: anywhere; display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 2; overflow: hidden; }
    .rehearsal-audio-detail:empty { display: none; }
    @container (max-width: 440px) { .state-word { display: none; } }
    @keyframes pulse { 50% { box-shadow: 0 0 0 6px transparent; } }
    .tracker-wrap { padding: 4px 16px 14px; }
    .tracker-wrap:empty { display: none; }
    .peitho-time-tracker[data-peitho-time-tracker="presenter"] { display: block; pointer-events: none; }
    .tracker-legend { display: flex; justify-content: space-between; color: var(--fg-dim); font-size: 10px; letter-spacing: 0.14em; text-transform: uppercase; margin-bottom: 6px; }
    .tracker { position: relative; height: 30px; background: color-mix(in oklch, var(--fg) 8%, transparent); border: 1px solid var(--line-soft); }
    .tracker-fill { position: absolute; top: 0; bottom: 0; left: 0; background: linear-gradient(90deg, color-mix(in oklch, var(--accent) 22%, transparent), color-mix(in oklch, var(--accent) 8%, transparent)); }
    .peitho-time-tracker[data-peitho-overrun] .tracker { border-color: color-mix(in oklch, var(--warn) 45%, var(--line)); background: var(--warn-soft); }
    .peitho-time-tracker[data-peitho-overrun] .tracker-fill { background: linear-gradient(90deg, color-mix(in oklch, var(--warn) 24%, transparent), color-mix(in oklch, var(--warn) 10%, transparent)); }
    .tracker [data-peitho-marker="rabbit"],
    .tracker [data-peitho-marker="turtle"] { position: absolute; transition: left 120ms linear, transform 120ms linear; font-size: 18px; line-height: 1; }
    .tracker [data-peitho-marker="rabbit"] { top: -6px; }
    .tracker [data-peitho-marker="turtle"] { bottom: -6px; }
    .tracker-scale { position: relative; height: 12px; margin-top: 6px; color: var(--fg-dim); font-size: 10px; letter-spacing: 0.08em; }
    .tracker-scale span { position: absolute; top: 0; white-space: nowrap; }
    [data-peitho-agenda] { overflow: hidden; padding: 0 16px 14px; display: grid; grid-template-columns: 10px minmax(0, 1fr) auto auto; column-gap: 8px; align-content: start; }
    [data-peitho-agenda-head], [data-peitho-agenda-list], [data-peitho-agenda-row] { grid-column: 1 / -1; display: grid; grid-template-columns: subgrid; }
    [data-peitho-agenda-head] { align-items: center; margin-bottom: 4px; }
    [data-peitho-agenda-title], [data-peitho-agenda-hint] { color: var(--fg-dim); font-size: 10px; letter-spacing: 0.14em; text-transform: uppercase; }
    [data-peitho-agenda-title] { grid-column: 1 / 3; color: var(--fg-mute); }
    [data-peitho-agenda-hint] { grid-column: 3 / 5; text-align: center; white-space: nowrap; }
    [data-peitho-presenter="agenda-slot"] { min-height: 0; overflow: hidden; }
    [data-peitho-agenda-row] { align-items: center; min-height: 28px; padding: 6px 0; }
    [data-peitho-agenda-row] + [data-peitho-agenda-row] { border-top: 1px solid var(--line-soft); }
    [data-peitho-agenda-marker] { width: 8px; height: 8px; border-radius: 50%; border: 1px solid var(--fg-dim); box-sizing: border-box; }
    [data-peitho-agenda-state="done"] [data-peitho-agenda-marker] { background: var(--fg-dim); border-color: var(--fg-dim); }
    [data-peitho-agenda-state="current"] [data-peitho-agenda-marker] { background: var(--accent); border-color: var(--accent); box-shadow: 0 0 0 3px var(--accent-soft); }
    [data-peitho-agenda-state="upcoming"] [data-peitho-agenda-marker] { background: transparent; border-color: var(--fg-dim); }
    [data-peitho-agenda-label] { min-width: 0; display: flex; align-items: baseline; gap: 8px; }
    [data-peitho-agenda-name] { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; color: var(--fg-mute); }
    [data-peitho-agenda-state="done"] [data-peitho-agenda-name] { color: var(--fg-dim); }
    [data-peitho-agenda-state="current"] [data-peitho-agenda-name] { color: var(--fg); font-weight: 600; }
    [data-peitho-agenda-range] { color: var(--fg-dim); font-size: 10px; letter-spacing: 0.08em; flex-shrink: 0; white-space: nowrap; }
    [data-peitho-agenda-time],
    [data-peitho-agenda-delta] { font-family: "Geist Mono", ui-monospace, monospace; font-variant-numeric: tabular-nums; white-space: nowrap; color: var(--fg-dim); }
    [data-peitho-agenda-delta] { min-width: 6ch; text-align: right; }
    [data-peitho-agenda-state="current"] [data-peitho-agenda-time] { color: var(--accent); }
    [data-peitho-agenda-state="done"][data-peitho-agenda-outcome="under"] [data-peitho-agenda-time],
    [data-peitho-agenda-state="done"][data-peitho-agenda-outcome="under"] [data-peitho-agenda-delta] { color: color-mix(in oklch, var(--accent) 72%, var(--fg-mute)); }
    [data-peitho-agenda-state][data-peitho-agenda-outcome="over"] [data-peitho-agenda-time],
    [data-peitho-agenda-state][data-peitho-agenda-outcome="over"] [data-peitho-agenda-delta] { color: var(--warn); }
    .controls { display: grid; grid-template-columns: minmax(max-content, 1fr) auto auto auto auto auto; align-items: center; gap: 6px; padding: 10px 8px; border-top: 1px solid var(--line-soft); background: color-mix(in oklch, var(--bg-elev) 92%, transparent); margin-top: auto; }
    .btn { appearance: none; border: 1px solid var(--line); background: transparent; color: var(--fg-mute); padding: 4px 8px; font: inherit; font-size: 11px; letter-spacing: 0.06em; text-transform: uppercase; cursor: pointer; display: inline-flex; align-items: center; justify-content: center; gap: 6px; white-space: nowrap; transition: background 90ms ease, color 90ms ease, border-color 90ms ease, transform 60ms ease, box-shadow 90ms ease; min-width: 0; position: relative; overflow: hidden; -webkit-tap-highlight-color: transparent; }
    .btn .k { color: var(--fg-dim); font-family: "Geist Mono", ui-monospace, monospace; font-size: 10px; letter-spacing: 0.04em; text-transform: none; }
    .btn:hover { color: var(--fg); border-color: color-mix(in oklch, var(--fg) 35%, var(--line)); background: color-mix(in oklch, var(--fg) 6%, transparent); }
    .btn:focus-visible { outline: none; border-color: var(--accent); box-shadow: 0 0 0 2px var(--accent-soft); }
    .btn:active { transform: translateY(2px); background: var(--accent); border-color: var(--accent); color: var(--bg); box-shadow: 0 0 24px var(--accent-soft), inset 0 2px 4px rgba(0, 0, 0, 0.2); }
    .btn:active .k { color: var(--bg); }
    .btn.primary { color: var(--bg); background: var(--accent); border-color: var(--accent); font-weight: 600; min-width: max-content; }
    .btn.primary .k { color: color-mix(in oklch, var(--bg) 60%, var(--accent)); }
    .btn.primary:hover { background: color-mix(in oklch, var(--accent) 88%, white); }
    .btn.primary:active { background: color-mix(in oklch, var(--accent) 60%, black); border-color: color-mix(in oklch, var(--accent) 60%, black); color: white; box-shadow: inset 0 3px 6px rgba(0, 0, 0, 0.4); }
    .btn.primary:active .k { color: color-mix(in oklch, white 60%, var(--accent)); }
    .clock[data-peitho-state="paused"] .btn.play.primary { background: var(--pause); border-color: var(--pause); color: var(--bg); }
    .clock[data-peitho-state="paused"] .btn.play.primary .k { color: color-mix(in oklch, var(--bg) 60%, var(--pause)); }
    .btn.danger { color: var(--warn); border-color: color-mix(in oklch, var(--warn) 45%, var(--line)); }
    .btn.danger:hover { background: color-mix(in oklch, var(--warn) 12%, transparent); color: var(--warn); }
    .btn.danger:active { background: var(--warn); color: var(--bg); border-color: var(--warn); box-shadow: 0 0 24px color-mix(in oklch, var(--warn) 30%, transparent); }
    .btn::before { content: ""; position: absolute; inset: 0; background: radial-gradient(circle at var(--rx, 50%) var(--ry, 50%), color-mix(in oklch, white 60%, transparent) 0%, transparent 45%); opacity: 0; pointer-events: none; transform: scale(0.3); }
    .btn.primary::before { background: radial-gradient(circle at var(--rx, 50%) var(--ry, 50%), color-mix(in oklch, black 55%, transparent) 0%, transparent 45%); }
    .btn.danger::before { background: radial-gradient(circle at var(--rx, 50%) var(--ry, 50%), color-mix(in oklch, white 55%, transparent) 0%, transparent 45%); }
    .btn.pressed::before { animation: btn-ripple 500ms ease-out; }
    @keyframes btn-ripple { 0% { opacity: 0.85; transform: scale(0.3); } 100% { opacity: 0; transform: scale(1.6); } }
    @media (max-width: 1100px) {
      html, body { overflow: auto; }
      .app { grid-template-columns: 1fr; grid-template-rows: minmax(0, 1fr) auto; min-height: 100vh; height: auto; }
      .right { grid-template-rows: auto auto; }
    }
    @media (prefers-reduced-motion: reduce) {
      *, *::before, *::after { animation-duration: 0.001ms !important; animation-iteration-count: 1 !important; transition-duration: 0.001ms !important; scroll-behavior: auto !important; }
      .btn:active { transform: none; }
      .btn.pressed::before { animation: none; }
      .tracker [data-peitho-marker] { transition: none; }
    }
  </style>
</head>
<body>
  <script>__PEITHO_PRESENT_DIAGNOSTICS__</script>
  <main id="peitho-presenter-root"></main>
  <!-- Runtime presenter controls include data-peitho-action="playpause" and data-peitho-action="close". -->
  <script type="module">
    import * as peitho from './shell.js';

    function showError(message) {
      window.__peithoDiagnostic?.('boot-failed', { message });
      const root = document.getElementById('peitho-presenter-root');
      root.textContent = message;
    }

    async function fetchOk(url) {
      const response = await fetch(url);
      if (!response.ok) throw new Error(`Failed to load ${url}: ${response.status}`);
      return response;
    }

    async function main() {
      const root = document.getElementById('peitho-presenter-root');
      try {
        const notes = await fetchOk('notes.json').then((response) => response.json());
        const config = await fetchOk('present.json').then((response) => response.json());
        window.__peithoDiagnostic?.('config-loaded');
        const rehearsalAudio = config?.rehearsalAudio === true;
        if (rehearsalAudio && typeof peitho.installRehearsalAudio !== 'function') {
          throw new Error("shell bundle does not provide installRehearsalAudio; run npm run build or provide a current --shell bundle");
        }
        peitho.installCloseOnEscape(window);
        await peitho.mountPresenterView({
          root,
          notes,
          rehearsalAudio,
          syncChannelFactory: peitho.serverSyncChannelFactory()
        });
        window.__peithoDiagnostic?.('mounted');
        if (typeof peitho.installSwapShortcut === 'function') {
          peitho.installSwapShortcut(window);
        } else {
          console.error("shell bundle does not provide installSwapShortcut; display swap disabled");
        }
      } catch (error) {
        showError(error.message);
      }
    }

    main();
  </script>
</body>
</html>"#;

    fill_canvas_tokens(TEMPLATE, aspect_ratio, lang).replace(
        "__PEITHO_PRESENT_DIAGNOSTICS__",
        include_str!("present_diagnostics.js"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        check::check_deck,
        domain::{Arity, AspectRatio, FootnoteEntry, RawImagePath, RevealSpan, SlideKey},
        embed_card::{build_embed_card_html, EmbedCardAssets, OEmbedDocument},
        layout::{parse_layout, Layout, LayoutAssets},
        mapping::map_by_convention,
        parser::{parse_frontmatter, parse_markdown as parse_markdown_impl},
        phase::{DeckSettings, PlannedTime, PublicReveal},
    };

    fn parse_markdown(
        source: &str,
        highlighter: &crate::highlight::Highlighter,
    ) -> crate::error::Result<Deck<crate::phase::Parsed>> {
        let frontmatter = parse_frontmatter(source)?;
        parse_markdown_impl(source, frontmatter, highlighter)
    }

    fn highlight_class_vocabulary(html: &str) -> std::collections::BTreeSet<String> {
        let mut classes = std::collections::BTreeSet::new();
        let mut rest = html;
        while let Some(start) = rest.find("class=\"") {
            rest = &rest[start + "class=\"".len()..];
            let Some(end) = rest.find('"') else {
                break;
            };
            for class in rest[..end].split_ascii_whitespace() {
                if class.starts_with("hl-") {
                    classes.insert(class.to_owned());
                }
            }
            rest = &rest[end + 1..];
        }
        classes
    }

    fn first_pre_block(html: &str) -> &str {
        let start = html.find("<pre").expect("rendered pre block");
        let end = html[start..].find("</pre>").expect("closed pre block") + start + "</pre>".len();
        &html[start..end]
    }

    fn embedded_script_body<'a>(html: &'a str, needle: &str) -> &'a str {
        let needle_index = html.find(needle).expect("embedded script content");
        let body_start = html[..needle_index]
            .rfind("<script>\n")
            .expect("opening script tag")
            + "<script>\n".len();
        let body_end = needle_index
            + html[needle_index..]
                .find("\n  </script>")
                .expect("closing script tag");
        &html[body_start..body_end]
    }

    fn assert_embedded_viewer_bundles_are_iife_scoped(html: &str) {
        assert_eq!(html.matches(DISTRIBUTION_VIEWER_JS).count(), 2);

        let mut rest = html;
        for _ in 0..2 {
            let bundle_index = rest
                .find(DISTRIBUTION_VIEWER_JS)
                .expect("embedded viewer bundle");
            let body_start = rest[..bundle_index]
                .rfind("<script>\n")
                .expect("viewer bundle opening script tag")
                + "<script>\n".len();
            let body_end = bundle_index
                + rest[bundle_index..]
                    .find("\n  </script>")
                    .expect("viewer bundle closing script tag");
            let body = &rest[body_start..body_end];
            let scoped_body = body
                .strip_prefix("(() => {\n")
                .and_then(|body| body.strip_suffix("\n})();"))
                .expect("viewer bundle is scoped by one outer IIFE");

            assert!(scoped_body.contains(DISTRIBUTION_VIEWER_JS));
            assert_eq!(scoped_body.matches("var PeithoViewer =").count(), 1);

            rest = &rest[bundle_index + DISTRIBUTION_VIEWER_JS.len()..];
        }

        assert!(!html.contains("<script>\n\"use strict\";\nvar PeithoViewer ="));
    }

    #[test]
    fn present_diagnostics_boots_before_modules_and_reports_module_stages_only_on_present_pages() {
        for html in [
            render_present_index(AspectRatio::Ratio16To9, &DeckLang::default()),
            render_presenter_index(AspectRatio::Ratio16To9, &DeckLang::default()),
        ] {
            let body = html.split("<body>\n").nth(1).unwrap();
            assert!(body.trim_start().starts_with("<script>"));
            let inline = body
                .find("window.__peithoDiagnostic =")
                .expect("classic reporter");
            let module = body.find("<script type=\"module\">").unwrap();
            assert!(inline < module);
            let module = &body[module..];
            for event in ["config-loaded", "mounted", "boot-failed"] {
                assert!(
                    module.contains(&format!("__peithoDiagnostic?.('{event}'")),
                    "missing {event}"
                );
            }
            assert!(module.find("'mounted'").unwrap() > module.find("await peitho.mount").unwrap());
        }
        for html in [
            render_preview_index(AspectRatio::Ratio16To9, &DeckLang::default()),
            render_remote_index(AspectRatio::Ratio16To9),
        ] {
            assert!(!html.contains("__peithoDiagnostic"));
        }
    }

    #[test]
    fn shadow_mounted_announce_script_embeds_script_safe_round_trippable_json() {
        let hostile_key = "quoted\"</script><!--";
        let script = shadow_mounted_announce_script_from_entries([(hostile_key, 7)]);
        let body = embedded_script_body(&script, "PeithoViewer.announceParsedSlides(");
        let json_prefix = "PeithoViewer.announceParsedSlides(document, window, ";
        let json_start = body.find(json_prefix).unwrap() + json_prefix.len();
        let json_end = json_start + body[json_start..].find(");").unwrap();
        let slides_json = &body[json_start..json_end];

        assert!(!body.to_ascii_lowercase().contains("</script"));
        assert!(!slides_json.contains('<'));
        assert!(slides_json.contains(r#"\u003c/script>"#));
        assert!(slides_json.contains(r#"\""#));
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(slides_json).unwrap(),
            serde_json::json!([{ "key": hostile_key, "index": 7 }])
        );
    }

    #[test]
    fn pdf_step_pages_script_embeds_script_safe_round_trippable_json() {
        let hostile_key = "quoted\"</script><!--";
        let script = pdf_step_pages_script_from_entries([(hostile_key, 3)]);
        let body = embedded_script_body(&script, "PeithoViewer.expandRevealStepPages(");
        let json_prefix = "PeithoViewer.expandRevealStepPages(document, ";
        let json_start = body.find(json_prefix).unwrap() + json_prefix.len();
        let json_end = json_start + body[json_start..].find(");").unwrap();
        let slides_json = &body[json_start..json_end];

        assert!(!body.to_ascii_lowercase().contains("</script"));
        assert!(!slides_json.contains('<'));
        assert!(slides_json.contains(r#"\u003c/script>"#));
        assert!(slides_json.contains(r#"\""#));
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(slides_json).unwrap(),
            serde_json::json!([{ "key": hostile_key, "revealSteps": 3 }])
        );
    }

    fn opening_tag<'a>(html: &'a str, prefix: &str) -> &'a str {
        let start = html
            .find(prefix)
            .unwrap_or_else(|| panic!("opening tag with prefix {prefix:?}"));
        let end = start
            + html[start..]
                .find('>')
                .unwrap_or_else(|| panic!("opening tag with prefix {prefix:?} is not closed"));
        &html[start..=end]
    }

    fn javascript_timeout_ms(source: &str, name: &str) -> u64 {
        let prefix = format!("var {name} = ");
        source
            .lines()
            .map(str::trim)
            .find_map(|line| line.strip_prefix(&prefix))
            .and_then(|value| value.strip_suffix(';'))
            .unwrap_or_else(|| panic!("missing JavaScript timeout constant {name}"))
            .parse()
            .unwrap_or_else(|_| panic!("invalid JavaScript timeout constant {name}"))
    }

    struct UnusedSvgRunner;

    impl crate::code_images::SvgRunner for UnusedSvgRunner {
        fn run(
            &self,
            _command: &crate::domain::CodeImageCommand,
            _stdin: &str,
        ) -> crate::error::Result<Vec<u8>> {
            panic!("unexpected external code image runner call")
        }
    }

    struct UnusedEmbedRenderer;

    impl crate::code_images::EmbedRenderer for UnusedEmbedRenderer {
        fn render(
            &self,
            _normalized_url: &str,
            _params: crate::code_images::EmbedRenderParams,
        ) -> crate::error::Result<Vec<u8>> {
            panic!("unexpected embed renderer call")
        }
    }

    struct UnusedOEmbedFetcher;

    impl crate::code_images::OEmbedFetcher for UnusedOEmbedFetcher {
        fn fetch(&self, _normalized_url: &str) -> crate::error::Result<String> {
            panic!("unexpected oEmbed fetcher call")
        }

        fn fetch_discovery_page(&self, _page_url: &str) -> crate::error::Result<Vec<u8>> {
            panic!("unexpected generic discovery fetcher call")
        }

        fn fetch_discovered_oembed(&self, _endpoint_url: &str) -> crate::error::Result<Vec<u8>> {
            panic!("unexpected generic endpoint fetcher call")
        }

        fn fetch_thumbnail(&self, _image_url: &str) -> crate::error::Result<Vec<u8>> {
            panic!("unexpected generic thumbnail fetcher call")
        }
    }

    fn render_image_slot_html(
        slot_name: &str,
        fragments: Vec<SourceFragment<ResolvedImagePath>>,
    ) -> String {
        let layout_html = format!(
            r#"<section><figure><slot name="{slot_name}" accepts="image" arity="0..*"></slot></figure></section>"#
        );
        let layout = parse_layout("visual", &layout_html).unwrap();
        let slot = SlotName::new(slot_name).unwrap();
        let step_count = fragments
            .iter()
            .filter_map(SourceFragment::reveal_span)
            .map(|span| span.start + span.len - 1)
            .max()
            .unwrap_or(0);
        let fragments_by_slot = BTreeMap::from([(slot, fragments)]);
        let checked = Deck::checked(
            DeckSettings::default(),
            vec![CheckedSlide::new(
                0,
                0,
                SlideKey::new("visual").unwrap(),
                layout,
                fragments_by_slot,
                false,
                step_count,
                false,
                None,
            )
            .unwrap()],
        );

        render_deck(
            checked,
            &crate::highlight::Highlighter::defaults(),
            ThemeCss::new(String::new()),
            EditAnnotations::Off,
            &LayoutAssets::default(),
        )
        .unwrap()
        .slides()[0]
            .html()
            .to_owned()
    }

    #[test]
    fn export_rendered_ir_preserves_slots_and_declaration_order() {
        let layout_html = r#"<section class="slide">
  <h1><slot name="title" accepts="inline" arity="1"></slot></h1>
  <slot name="zeta" accepts="blocks" arity="1..*"></slot>
  <slot name="alpha" accepts="image" arity="1"></slot>
</section>"#;
        let layout = parse_layout("ordered", layout_html).unwrap();
        let markdown = r#"---
page_numbers: current_of_total
---
# Ordered

::: {slot=zeta}

First paragraph.

Second **paragraph**.

:::

::: {reveal}

![Diagram](images/diagram.png)

:::

<!-- Speaker note. -->
"#;
        let highlighter = crate::highlight::Highlighter::defaults();
        let checked = check_deck(
            map_by_convention(parse_markdown(markdown, &highlighter).unwrap(), &layout).unwrap(),
        )
        .unwrap();
        let image_path =
            ResolvedImagePath::from_string("assets/0123456789abcdef-diagram.png".to_owned());
        let (resolved, assets) = crate::phase::resolve_image_paths(checked, |request| {
            assert_eq!(request.raw.as_str(), "images/diagram.png");
            Ok(crate::domain::ResolvedImageAsset {
                source_abs: std::path::PathBuf::from("images/diagram.png"),
                dist_rel: image_path.clone(),
            })
        })
        .unwrap();
        assert_eq!(assets.len(), 1);
        let rendered = render_deck(
            resolved,
            &highlighter,
            ThemeCss::new(String::new()),
            EditAnnotations::Off,
            &LayoutAssets::default(),
        )
        .unwrap();
        let slide = &rendered.slides()[0];

        assert_eq!(slide.layout().name(), "ordered");
        assert_eq!(slide.layout().html(), layout_html);
        assert_eq!(
            slide
                .slots()
                .keys()
                .map(SlotName::as_str)
                .collect::<Vec<_>>(),
            ["title", "zeta", "alpha"]
        );
        assert_eq!(
            slide
                .layout()
                .slots()
                .keys()
                .map(SlotName::as_str)
                .collect::<Vec<_>>(),
            ["title", "zeta", "alpha"]
        );
        assert_eq!(slide.slots().len(), 3);
        for (name, accepts, arity) in [
            ("title", Accepts::Inline, Arity::ExactlyOne),
            ("zeta", Accepts::Blocks, Arity::OneOrMore),
            ("alpha", Accepts::Image, Arity::ExactlyOne),
        ] {
            let name = SlotName::new(name).unwrap();
            for contract in [
                slide.layout().slot_by_name(&name).unwrap(),
                slide.slots().get(&name).unwrap().contract(),
            ] {
                assert_eq!(contract.name, name);
                assert_eq!(contract.accepts, accepts);
                assert_eq!(contract.arity, arity);
            }
        }
        let title = slide.slots().get(&SlotName::new("title").unwrap()).unwrap();
        assert_eq!(title.fragments().len(), 1);
        assert_eq!(title.fragments()[0].markdown(), "# Ordered");
        let zeta = slide.slots().get(&SlotName::new("zeta").unwrap()).unwrap();
        assert_eq!(zeta.fragments().len(), 2);
        assert_eq!(zeta.fragments()[0].markdown(), "First paragraph.");
        assert_eq!(zeta.fragments()[1].markdown(), "Second **paragraph**.");
        assert!(zeta.fragments().iter().all(|f| f.reveal_span().is_none()));
        let alpha = slide.slots().get(&SlotName::new("alpha").unwrap()).unwrap();
        assert_eq!(alpha.fragments().len(), 1);
        assert!(matches!(
            alpha.fragments()[0].kind(),
            FragmentKind::Image { src, alt } if src == &image_path && alt == "Diagram"
        ));
        assert_eq!(
            alpha.fragments()[0].reveal_span(),
            Some(RevealSpan { start: 1, len: 1 })
        );
        assert_eq!(slide.reveal_steps(), 1);
        assert!(!slide.page_number_hidden());
        assert!(slide.html().contains(r#"data-peitho-page-number="1""#));
        assert!(slide.html().contains(r#"data-peitho-page-total="1""#));
        assert_eq!(slide.notes(), Some("Speaker note."));
        assert!(!slide.html().contains("Speaker note."));
    }

    #[test]
    fn renders_checked_slide_with_key_and_slot_classes() {
        let markdown = "<!-- {\"key\":\"arch-1\"} -->\n# **Architecture** `Phase`\n\nBody\n\n```rust\nfn main() {}\n```";
        let layout = parse_layout(
            "title-body-code",
            r#"<section class="slide">
  <h1><slot name="title" accepts="inline" arity="1"></slot></h1>
  <div class="body"><slot name="body" accepts="blocks" arity="0..*"></slot></div>
  <figure class="code"><slot name="code" accepts="code" arity="0..1"></slot></figure>
</section>"#,
        )
        .unwrap();
        let checked = check_deck(
            map_by_convention(
                parse_markdown(markdown, &crate::highlight::Highlighter::defaults()).unwrap(),
                &layout,
            )
            .unwrap(),
        )
        .unwrap();

        let rendered = render_checked(checked);
        let html = rendered.slides()[0].html();

        assert!(html.contains(r#"data-slide-key="arch-1""#));
        assert!(html.contains(r#"class="slot-title""#));
        assert!(html.contains(r#"class="slot-body""#));
        assert!(html.contains(r#"class="slot-code""#));
        assert!(html.contains("<strong>Architecture</strong>"));
        assert!(html.contains("<code>Phase</code>"));
        // The tagged rust block is highlighted into hl-* classed spans.
        assert!(html.contains("hl-"));
        assert!(html.contains("main"));
    }

    #[test]
    fn renders_strikethrough_in_paragraph() {
        let markdown = "# Title\n\nThis is ~~deleted~~ text.";
        let layout = title_body_layout();
        let checked = check_deck(
            map_by_convention(
                parse_markdown(markdown, &crate::highlight::Highlighter::defaults()).unwrap(),
                &layout,
            )
            .unwrap(),
        )
        .unwrap();

        let text = crate::plain::slide_text(&checked.checked_slides()[0]);
        assert_eq!(text.body(), "This is deleted text.");

        let rendered = render_checked(checked);
        let html = rendered.slides()[0].html();

        assert!(
            html.contains("<p>This is <del>deleted</del> text.</p>"),
            "{html}"
        );
        assert!(!html.contains("~~deleted~~"), "{html}");
    }

    #[test]
    fn opens_only_http_links_in_new_tabs_and_preserves_other_html() {
        let cases = [
            (
                "https",
                r#"<a href="https://example.com/">https</a>"#,
                r#"<a href="https://example.com/" target="_blank" rel="noopener">https</a>"#,
            ),
            (
                "http",
                r#"<a href="http://example.com/">http</a>"#,
                r#"<a href="http://example.com/" target="_blank" rel="noopener">http</a>"#,
            ),
            (
                "uppercase scheme",
                r#"<a href="HTTPS://example.com/">uppercase</a>"#,
                r#"<a href="HTTPS://example.com/" target="_blank" rel="noopener">uppercase</a>"#,
            ),
            (
                "href entity",
                r#"<a href="https://x/?a=1&amp;b=2">query</a>"#,
                r#"<a href="https://x/?a=1&amp;b=2" target="_blank" rel="noopener">query</a>"#,
            ),
            (
                "mailto",
                r#"<a href="mailto:a@b.c">mail</a>"#,
                r#"<a href="mailto:a@b.c">mail</a>"#,
            ),
            (
                "telephone",
                r#"<a href="tel:+12025550123">call</a>"#,
                r#"<a href="tel:+12025550123">call</a>"#,
            ),
            (
                "relative",
                r#"<a href="other.html">relative</a>"#,
                r#"<a href="other.html">relative</a>"#,
            ),
            (
                "absolute path",
                r#"<a href="/abs/path">path</a>"#,
                r#"<a href="/abs/path">path</a>"#,
            ),
            (
                "fragment",
                r##"<a href="#top">top</a>"##,
                r##"<a href="#top">top</a>"##,
            ),
            (
                "existing rel",
                r#"<a href="https://example.com/" rel="noopener noreferrer">external</a>"#,
                r#"<a href="https://example.com/" rel="noopener noreferrer" target="_blank">external</a>"#,
            ),
            (
                "title",
                r#"<a href="https://example.com/" title="Reference &amp; notes">external</a>"#,
                r#"<a href="https://example.com/" title="Reference &amp; notes" target="_blank" rel="noopener">external</a>"#,
            ),
            (
                "no anchors",
                r#"<p>plain &amp; byte-identical</p>"#,
                r#"<p>plain &amp; byte-identical</p>"#,
            ),
        ];

        for (name, input, expected) in cases {
            assert_eq!(
                open_external_links_in_new_tab(input, 1).unwrap(),
                expected,
                "{name}"
            );
        }
    }

    #[test]
    fn external_link_post_process_error_reports_internal_error_with_line() {
        let err = open_external_links_in_new_tab("<select><xmp><script>", 17).unwrap_err();

        assert_eq!(err.kind, ErrorKind::Layout);
        assert_eq!(err.line, Some(17));
        assert!(
            err.message
                .starts_with("internal render error: link post-processing failed:"),
            "{}",
            err.message
        );
        assert_eq!(
            err.help,
            "report this issue with the slide Markdown that triggered it"
        );
    }

    #[test]
    fn render_slot_opens_paragraph_http_link_in_new_tab() {
        let rendered = render_checked_deck_with_layout(
            "# Title\n\n[text](https://example.com/)",
            title_body_layout(),
        );
        let html = rendered.slides()[0].html();

        assert!(
            html.contains(
                r#"<a href="https://example.com/" target="_blank" rel="noopener">text</a>"#
            ),
            "{html}"
        );
    }

    #[test]
    fn render_slot_opens_heading_http_link_in_new_tab() {
        let rendered = render_checked_deck_with_layout(
            "# See [docs](https://example.com/)",
            title_body_layout(),
        );
        let html = rendered.slides()[0].html();

        assert!(
            html.contains(
                r#"<span class="slot-title">See <a href="https://example.com/" target="_blank" rel="noopener">docs</a></span>"#
            ),
            "{html}"
        );
    }

    #[test]
    fn render_slot_opens_footnote_body_http_link_in_new_tab() {
        let rendered = render_checked_deck_with_layout(
            "# Title\n\nClaim[^source].\n\n[^source]: [reference](https://example.com/)",
            title_body_layout(),
        );
        let html = rendered.slides()[0].html();

        assert!(
            html.contains(
                r#"<li><p><a href="https://example.com/" target="_blank" rel="noopener">reference</a></p>"#
            ),
            "{html}"
        );
    }

    #[test]
    fn render_heading_drops_html_comment_from_title_slot() {
        let rendered =
            render_checked_deck_with_layout("# Title <!-- secret -->", title_body_layout());
        let html = rendered.slides()[0].html();

        assert!(
            html.contains(r#"<span class="slot-title">Title </span>"#),
            "{html}"
        );
        assert!(!html.contains("secret"), "{html}");
        assert!(!html.contains("<!--"), "{html}");
    }

    #[test]
    fn renders_blockquotes_with_nested_blocks_and_inline_markup() {
        let rendered = render_checked_deck_with_layout(
            "# Title\n\n> Quoted *emphasis* and ~~deleted~~.\n>\n> - nested item\n>\n> > nested quote\n",
            title_body_layout(),
        );
        let html = rendered.slides()[0].html();

        assert_eq!(html.matches("<blockquote>").count(), 2, "{html}");
        assert!(
            html.contains("<p>Quoted <em>emphasis</em> and <del>deleted</del>.</p>"),
            "{html}"
        );
        assert!(html.contains("<ul>\n<li>nested item</li>\n</ul>"), "{html}");
        assert!(html.contains("<p>nested quote</p>"), "{html}");
    }

    #[test]
    fn container_code_matches_top_level_highlighted_block_html() {
        let top_level = render_code_html(
            "# Title\n\n```rust\nfn example(value: usize) -> usize { value + 1 }\n```",
        );
        let expected =
            first_pre_block(&top_level).replacen(r#"<pre class="slot-code">"#, "<pre>", 1);
        assert!(expected.contains("hl-"), "{expected}");
        assert!(
            expected.contains(r#"<code class="language-rust">"#),
            "{expected}"
        );

        for (container, markdown) in [
            (
                "list",
                "# Title\n\n- ```rust\n  fn example(value: usize) -> usize { value + 1 }\n  ```",
            ),
            (
                "blockquote",
                "# Title\n\n> ```rust\n> fn example(value: usize) -> usize { value + 1 }\n> ```",
            ),
        ] {
            let rendered = render_checked_deck_with_layout(markdown, title_body_layout());
            let html = rendered.slides()[0].html();

            assert_eq!(first_pre_block(html), expected, "{container}: {html}");
            assert_eq!(
                highlight_class_vocabulary(html),
                highlight_class_vocabulary(&top_level),
                "{container}: {html}"
            );
        }
    }

    #[test]
    fn container_code_untagged_stays_plain_and_is_never_markdown_parsed() {
        for markdown in [
            "# Title\n\n- ```\n  **literal** <!-- code comment -->\n  ```",
            "# Title\n\n> ```\n> **literal** <!-- code comment -->\n> ```",
        ] {
            let rendered = render_checked_deck_with_layout(markdown, title_body_layout());
            let html = rendered.slides()[0].html();

            assert!(
                html.contains("**literal** &lt;!-- code comment --&gt;"),
                "{html}"
            );
            assert!(!html.contains("<strong>literal</strong>"), "{html}");
            assert!(!html.contains("hl-"), "{html}");
        }
    }

    #[test]
    fn container_code_highlights_list_nested_in_blockquote() {
        let rendered = render_checked_deck_with_layout(
            "# Title\n\n> - ```rust\n>   fn nested() {}\n>   ```",
            title_body_layout(),
        );
        let html = rendered.slides()[0].html();

        assert!(html.contains("<blockquote>"), "{html}");
        assert!(html.contains("<ul>"), "{html}");
        assert!(html.contains(r#"<code class="language-rust">"#), "{html}");
        assert!(html.contains("hl-"), "{html}");
    }

    #[test]
    fn indented_code_inside_blockquote_renders_as_plain_block() {
        let rendered = render_checked_deck_with_layout(
            "# Title\n\n>     plain <code>\n>     second line",
            title_body_layout(),
        );
        let html = rendered.slides()[0].html();

        assert!(
            html.contains("<pre><code>plain &lt;code&gt;\nsecond line</code></pre>"),
            "{html}"
        );
        assert!(!html.contains("hl-"), "{html}");
    }

    #[test]
    fn container_code_reveal_list_keeps_item_steps_and_highlighting() {
        let rendered = render_checked_deck_with_layout(
            "# Title\n\n::: {reveal}\n\n- first\n\n  ```rust\n  fn inside() {}\n  ```\n\n- second\n\n:::",
            title_body_layout(),
        );
        let html = rendered.slides()[0].html();

        assert!(html.contains(r#"data-reveal-steps="2""#), "{html}");
        assert!(html.contains(r#"<li data-reveal-step="1">"#), "{html}");
        assert!(html.contains(r#"<li data-reveal-step="2">"#), "{html}");
        assert!(html.contains("hl-"), "{html}");
    }

    #[test]
    fn renders_table_structure_alignment_and_inline_markup() {
        let rendered = render_checked_deck_with_layout(
            "# Title\n\n| Name | Score |\n| :--- | ---: |\n| *Ada* | `10` |",
            title_body_layout(),
        );
        let html = rendered.slides()[0].html();

        assert!(html.contains("<table>"), "{html}");
        assert!(html.contains("<thead>"), "{html}");
        assert!(html.contains("<tbody>"), "{html}");
        assert!(html.contains(r#"style="text-align: right""#), "{html}");
        assert!(html.contains("<em>Ada</em>"), "{html}");
        assert!(html.contains("<code>10</code>"), "{html}");

        let revealed = render_checked_deck_with_layout(
            "# Title\n\n::: {reveal}\n\n| Name | Score |\n| :--- | ---: |\n| *Ada* | `10` |\n\n:::\n",
            title_body_layout(),
        );
        let revealed_html = revealed.slides()[0].html();

        assert!(
            revealed_html.contains(r#"<table data-reveal-step="1">"#),
            "{revealed_html}"
        );
        assert!(
            revealed_html.contains(r#"style="text-align: right""#),
            "{revealed_html}"
        );
    }

    #[test]
    fn revealed_table_stamp_tolerates_root_attributes_and_names_missing_root() {
        let mut rendered = r#"<table class="wide"><tbody></tbody></table>"#.to_owned();

        stamp_revealed_table_root(&mut rendered, 3, 7).unwrap();

        assert_eq!(
            rendered,
            r#"<table class="wide" data-reveal-step="3"><tbody></tbody></table>"#
        );

        let err = stamp_revealed_table_root(&mut String::new(), 3, 7).unwrap_err();
        assert_eq!(err.kind, ErrorKind::Layout);
        assert_eq!(err.line, Some(7));
        assert!(err.message.contains("revealed table"));
    }

    #[test]
    fn renders_tables_inside_list_items_and_blockquotes() {
        let cases = [
            (
                "# Title\n\n- Comparison:\n\n  | A | B |\n  | - | - |\n  | 1 | 2 |",
                "<ul>",
            ),
            (
                "# Title\n\n> Comparison:\n>\n> | A | B |\n> | - | - |\n> | 1 | 2 |",
                "<blockquote>",
            ),
        ];

        for (markdown, outer_tag) in cases {
            let rendered = render_checked_deck_with_layout(markdown, title_body_layout());
            let html = rendered.slides()[0].html();

            assert!(html.contains(outer_tag), "{html}");
            assert!(html.contains("<table>"), "{html}");
            assert!(html.contains("<thead>"), "{html}");
            assert!(html.contains("<tbody>"), "{html}");
        }
    }

    #[test]
    fn renders_gfm_alert_marker_literally_as_quote_text() {
        let rendered = render_checked_deck_with_layout(
            "# Title\n\n::: {reveal}\n\n> [!NOTE]\n> Alert body.\n\n:::\n",
            title_body_layout(),
        );
        let html = rendered.slides()[0].html();

        assert!(html.contains(r#"data-reveal-steps="1""#), "{html}");
        assert!(
            html.contains(r#"<blockquote data-reveal-step="1">"#),
            "{html}"
        );
        assert!(html.contains("[!NOTE]"), "{html}");
        assert!(!html.contains("markdown-alert-"), "{html}");
    }

    #[test]
    fn blockquote_comment_is_collected_as_notes_but_not_rendered() {
        let rendered = render_checked_deck_with_layout(
            "# Title\n\n::: {reveal}\n\n> Visible quote.\n>\n> <!-- blockquote speaker secret -->\n\n:::",
            title_body_layout(),
        );
        let slide = &rendered.slides()[0];

        assert_eq!(slide.notes(), Some("blockquote speaker secret"));
        assert!(slide.html().contains("Visible quote."), "{}", slide.html());
        assert!(
            !slide.html().contains("blockquote speaker secret"),
            "{}",
            slide.html()
        );
    }

    #[test]
    fn multiline_blockquote_comment_is_collected_as_joined_note_but_not_rendered() {
        let rendered = render_checked_deck_with_layout(
            "# Title\n\n> Visible quote.\n>\n> <!--\n> blockquote speaker\n> secret\n> -->",
            title_body_layout(),
        );
        let slide = &rendered.slides()[0];

        assert_eq!(slide.notes(), Some("blockquote speaker\nsecret"));
        assert!(slide.html().contains("Visible quote."), "{}", slide.html());
        assert!(
            !slide.html().contains("blockquote speaker"),
            "{}",
            slide.html()
        );
        assert!(!slide.html().contains("secret"), "{}", slide.html());
    }

    #[test]
    fn list_comment_is_collected_as_notes_but_not_rendered() {
        let rendered = render_checked_deck_with_layout(
            "# Title\n\n- Visible item.\n  <!-- list speaker secret -->",
            title_body_layout(),
        );
        let slide = &rendered.slides()[0];

        assert_eq!(slide.notes(), Some("list speaker secret"));
        assert!(slide.html().contains("Visible item."), "{}", slide.html());
        assert!(
            !slide.html().contains("list speaker secret"),
            "{}",
            slide.html()
        );
    }

    #[test]
    fn multiline_list_comment_is_collected_as_joined_note_but_not_rendered() {
        let rendered = render_checked_deck_with_layout(
            "# Title\n\n- Visible item.\n  <!--\n  list speaker\n  secret\n  -->",
            title_body_layout(),
        );
        let slide = &rendered.slides()[0];

        assert_eq!(slide.notes(), Some("list speaker\nsecret"));
        assert!(slide.html().contains("Visible item."), "{}", slide.html());
        assert!(!slide.html().contains("list speaker"), "{}", slide.html());
        assert!(!slide.html().contains("secret"), "{}", slide.html());
    }

    #[test]
    fn renders_unclosed_strikethrough_delimiters_literally() {
        let rendered =
            render_checked_deck_with_layout("# Title\n\nThis is a ~~ b", title_body_layout());
        let html = rendered.slides()[0].html();

        assert!(html.contains("<p>This is a ~~ b</p>"), "{html}");
    }

    /// Render a deck whose layout has a code slot, returning slide 0's HTML.
    fn render_code_html(markdown: &str) -> String {
        let layout = parse_layout(
            "title-code",
            r#"<section class="slide">
  <h1><slot name="title" accepts="inline" arity="1"></slot></h1>
  <figure class="code"><slot name="code" accepts="code" arity="0..*"></slot></figure>
</section>"#,
        )
        .unwrap();
        render_checked_deck_with_layout(markdown, layout).slides()[0]
            .html()
            .to_owned()
    }

    fn parsed_code_title(info: &str) -> crate::fence_info::CodeTitle {
        let (_, rest) = crate::fence_info::split_language(info);
        crate::fence_info::parse_attributes(rest, 1)
            .unwrap()
            .title
            .expect("fence info has a title")
    }

    #[test]
    fn titled_code_block_renders_the_exact_figure_shape() {
        let title = parsed_code_title("hcl title=main.tf");

        assert_eq!(
            render_code_block("slot-code", "name = value", Some("hcl"), Some(&title), None,),
            r#"<figure class="code-block"><figcaption class="code-title">main.tf</figcaption><pre class="slot-code"><code class="language-hcl">name = value</code></pre></figure>"#
        );
    }

    #[test]
    fn code_title_renders_a_markdown_link() {
        let title = parsed_code_title(r#"rust title="[docs](https://example.com/)""#);

        let html = render_code_block("slot-code", "x", Some("rust"), Some(&title), None);

        assert_eq!(
            html,
            r#"<figure class="code-block"><figcaption class="code-title"><a href="https://example.com/">docs</a></figcaption><pre class="slot-code"><code class="language-rust">x</code></pre></figure>"#
        );
    }

    #[test]
    fn code_title_renders_a_markdown_code_span() {
        let title = parsed_code_title(r#"rust title="`main.rs`""#);

        let html = render_code_block("slot-code", "x", Some("rust"), Some(&title), None);

        assert_eq!(
            html,
            r#"<figure class="code-block"><figcaption class="code-title"><code>main.rs</code></figcaption><pre class="slot-code"><code class="language-rust">x</code></pre></figure>"#
        );
    }

    #[test]
    fn untitled_code_block_keeps_the_existing_bytes() {
        assert_eq!(
            render_code_block("slot-code", "fn main() {}", Some("rust"), None, Some(4),),
            r#"<pre class="slot-code" data-reveal-step="4"><code class="language-rust">fn main() {}</code></pre>"#
        );
    }

    #[test]
    fn code_title_is_html_escaped() {
        let title = parsed_code_title(r#"rust title="<&>""#);

        let html = render_code_block("slot-code", "x", Some("rust"), Some(&title), None);

        assert_eq!(
            html,
            r#"<figure class="code-block"><figcaption class="code-title">&lt;&amp;&gt;</figcaption><pre class="slot-code"><code class="language-rust">x</code></pre></figure>"#
        );
    }

    #[test]
    fn render_slot_opens_code_title_https_link_in_new_tab() {
        let html = render_code_html(
            "# T\n\n```rust title=\"[docs](https://example.com/)\"\nfn main() {}\n```",
        );

        assert!(
            html.contains(
                r#"<figcaption class="code-title"><a href="https://example.com/" target="_blank" rel="noopener">docs</a></figcaption>"#
            ),
            "{html}"
        );
    }

    #[test]
    fn titled_reveal_step_moves_to_the_figure() {
        let title = parsed_code_title("rust title=main.rs");

        let html = render_code_block("slot-code", "x", Some("rust"), Some(&title), Some(3));

        assert_eq!(
            html,
            r#"<figure class="code-block" data-reveal-step="3"><figcaption class="code-title">main.rs</figcaption><pre class="slot-code"><code class="language-rust">x</code></pre></figure>"#
        );
        assert!(!html.contains(r#"<pre class="slot-code" data-reveal-step="#));
    }

    #[test]
    fn revealed_titled_fragment_stamps_the_figure_not_the_pre() {
        let html = render_code_html(
            "# T\n\n::: {reveal}\n\n```rust title=revealed.rs\nfn revealed() {}\n```\n\n:::",
        );

        assert!(
            html.contains(
                r#"<figure class="code-block" data-reveal-step="1"><figcaption class="code-title">revealed.rs</figcaption><pre class="slot-code">"#
            ),
            "{html}"
        );
        assert!(!html.contains(r#"<pre class="slot-code" data-reveal-step="#));
    }

    #[test]
    fn stepped_emphasis_and_title_render_together_without_stamping_the_block() {
        let html =
            render_code_html("# T\n\n```rust {1|2} title=steps.rs\nlet a = 1;\nlet b = 2;\n```");

        assert!(
            html.contains(
                r#"<figure class="code-block"><figcaption class="code-title">steps.rs</figcaption><pre class="slot-code"><code class="language-rust">"#
            ),
            "{html}"
        );
        assert!(html.contains(r#"data-emphasis-step="1""#), "{html}");
        assert!(html.contains(r#"data-emphasis-step="2""#), "{html}");
        assert!(!html.contains(r#"<figure class="code-block" data-reveal-step="#));
        assert!(!html.contains(r#"<pre class="slot-code" data-reveal-step="#));
    }

    #[test]
    fn multiple_titled_blocks_keep_their_own_captions() {
        let html = render_code_html(
            "# T\n\n```rust title=first.rs\nfn first() {}\n```\n\n```rust title=second.rs\nfn second() {}\n```",
        );

        let figures = html
            .match_indices(r#"<figure class="code-block""#)
            .map(|(index, _)| index)
            .collect::<Vec<_>>();
        let first = html.find(">first.rs</figcaption>").unwrap();
        let second = html.find(">second.rs</figcaption>").unwrap();
        assert_eq!(figures.len(), 2, "{html}");
        assert!(
            figures[0] < first && first < figures[1] && figures[1] < second,
            "{html}"
        );
        assert_eq!(html.matches(r#"<figcaption class="code-title""#).count(), 2);
    }

    /// Extract each `code-line` span's *inner* HTML, excluding the wrapper's
    /// own tags.
    ///
    /// Lines are separated by a literal newline in the emitted `<code>`, and
    /// the wrapper's `</span>` sits immediately before that newline (or before
    /// `</code>` for the last line), so trimming one trailing `</span>` yields
    /// exactly the highlighted content the balance check is about.
    fn extract_line_spans(html: &str) -> Vec<String> {
        // Isolate the <code> body first: line spans are newline-separated
        // there, so splitting on '\n' yields exactly one wrapper per line.
        let code_start = html.find("<code").expect("rendered code slot");
        let start = code_start
            + html[code_start..]
                .find('>')
                .expect("closed code opening tag")
            + 1;
        let end = html[start..].find("</code>").expect("closed code slot") + start;

        html[start..end]
            .split('\n')
            .map(|line| {
                let open_end = line.find('>').expect("line span opening tag");
                line[open_end + 1..]
                    .strip_suffix("</span>")
                    .expect("a code-line span closes at the end of its line")
                    .to_owned()
            })
            .collect()
    }

    fn assert_no_empty_highlight_spans(line: &str) {
        let mut remainder = line;
        while let Some(opening) = remainder.find(r#"<span class="hl-"#) {
            remainder = &remainder[opening..];
            let opening_end = remainder.find('>').expect("closed highlight span opening");
            assert!(
                !remainder[opening_end + 1..].starts_with("</span>"),
                "empty highlight span: {line}"
            );
            remainder = &remainder[opening_end + 1..];
        }

        assert_eq!(
            line.matches("<span").count(),
            line.matches("</span>").count(),
            "unbalanced line span: {line}"
        );
    }

    #[test]
    fn code_without_emphasis_is_not_line_wrapped() {
        // Decks that do not use the notation must render exactly as before.
        let untagged = render_code_html("# T\n\n```\nplain\n```");
        assert!(untagged.contains("<code>plain</code>"), "{untagged}");
        assert!(!untagged.contains("code-line"), "{untagged}");

        let tagged = render_code_html("# T\n\n```rust\nfn main() {}\n```");
        assert!(tagged.contains("hl-"), "{tagged}");
        assert!(!tagged.contains("code-line"), "{tagged}");
    }

    #[test]
    fn static_emphasis_emits_classes_and_no_steps() {
        let html = render_code_html("# T\n\n```{2}\na\nb\nc\n```");

        assert!(
            html.contains(r#"<span class="code-line">a</span>"#),
            "{html}"
        );
        assert!(
            html.contains(r#"<span class="code-line code-line-emphasis">b</span>"#),
            "{html}"
        );
        assert!(
            html.contains(r#"<span class="code-line">c</span>"#),
            "{html}"
        );
        // Static emphasis rides no step: it is present in every output.
        assert!(!html.contains("data-emphasis-step"), "{html}");
    }

    #[test]
    fn static_partial_emphasis_wraps_only_the_escaped_matching_text() {
        let html = render_code_html("# T\n\n```{1:\"<middle>\"}\nprefix <middle> suffix\n```");

        assert!(
            html.contains(
                r#"<span class="code-line">prefix <span class="code-range code-range-emphasis">&lt;middle&gt;</span> suffix</span>"#
            ),
            "{html}"
        );
        assert!(!html.contains("code-line-emphasis"), "{html}");
        assert!(!html.contains("data-emphasis-step"), "{html}");
    }

    #[test]
    fn partial_text_keeps_equals_and_open_brace_literal_during_fence_extraction() {
        let html = render_code_html("# T\n\n```{1:\"a = {b\"}\nx a = {b y\n```");

        assert!(
            html.contains(
                r#"<span class="code-line">x <span class="code-range code-range-emphasis">a = {b</span> y</span>"#
            ),
            "{html}"
        );
    }

    #[test]
    fn multibyte_partial_boundaries_work_in_plain_and_highlighted_code() {
        let plain = render_code_html("# T\n\n```{1:\"界🌍\"}\n前界🌍後\n```");
        assert!(
            plain.contains(
                r#"<span class="code-line">前<span class="code-range code-range-emphasis">界🌍</span>後</span>"#
            ),
            "{plain}"
        );

        let highlighted =
            render_code_html("# T\n\n```rust {1:\"界🌍\"}\nlet s = \"前界🌍後\";\n```");
        let line = &extract_line_spans(&highlighted)[0];
        assert_eq!(
            line.matches(r#"class="code-range code-range-emphasis""#)
                .count(),
            1,
            "{line}"
        );
        let range = extract_span_inner(line, r#"class="code-range code-range-emphasis""#);
        assert!(range.contains("界🌍"), "{range}");
        assert!(!range.contains('前'), "{range}");
        assert!(!range.contains('後'), "{range}");
    }

    #[test]
    fn stepped_and_overlapping_partial_emphasis_emit_segment_token_sets() {
        let html = render_code_html("# T\n\n```{1:\"abcd\"|1:\"cdef\"}\nabcdef\n```");

        assert!(
            html.contains(
                r#"<span class="code-line"><span class="code-range" data-emphasis-step="1">ab</span><span class="code-range" data-emphasis-step="1 2">cd</span><span class="code-range" data-emphasis-step="2">ef</span></span>"#
            ),
            "{html}"
        );
        assert!(!html.contains("code-range-emphasis"), "{html}");
        assert!(!html.contains("code-line-emphasis"), "{html}");
    }

    #[test]
    fn equal_partial_marks_render_as_one_box() {
        let static_html = render_code_html("# T\n\n```{1:\"abcd\",1:\"cd\"}\nabcd\n```");
        assert_eq!(
            static_html
                .matches(r#"class="code-range code-range-emphasis""#)
                .count(),
            1,
            "{static_html}"
        );
        assert!(
            static_html.contains(r#"<span class="code-range code-range-emphasis">abcd</span>"#),
            "{static_html}"
        );

        let stepped_html = render_code_html("# T\n\n```{|1:\"ab\",1:\"cd\"@1}\nabcd\n```");
        assert_eq!(
            stepped_html.matches(r#"class="code-range""#).count(),
            1,
            "{stepped_html}"
        );
        assert!(
            stepped_html.contains(r#"<span class="code-range" data-emphasis-step="1">abcd</span>"#),
            "{stepped_html}"
        );
    }

    #[test]
    fn whole_line_emphasis_is_not_repeated_on_partial_ranges() {
        let static_html = render_code_html("# T\n\n```{1,1:\"x\"}\nxy\n```");
        assert!(static_html.contains("code-line-emphasis"), "{static_html}");
        assert!(!static_html.contains("code-range"), "{static_html}");

        let stepped_html = render_code_html("# T\n\n```{1,1:\"x\"@1|1:\"y\"@2}\nxy\n```");
        assert!(
            stepped_html.contains(
                r#"<span class="code-line" data-emphasis-step="1">x<span class="code-range" data-emphasis-step="2">y</span></span>"#
            ),
            "{stepped_html}"
        );
        assert_eq!(
            stepped_html.matches(r#"data-emphasis-step="1""#).count(),
            1,
            "{stepped_html}"
        );
    }

    #[test]
    fn highlighted_partial_emphasis_is_one_balanced_box_across_highlight_spans() {
        let html = render_code_html(
            "# T\n\n```rust {1:\"Option<String>\"}\nlet value: Option<String> = None;\n```",
        );
        let line = &extract_line_spans(&html)[0];
        let range = extract_span_inner(line, r#"class="code-range code-range-emphasis""#);

        assert_eq!(
            line.matches(r#"class="code-range code-range-emphasis""#)
                .count(),
            1,
            "{line}"
        );
        assert!(
            range.matches(r#"<span class="hl-"#).count() >= 2,
            "the match should cross syntax spans: {range}"
        );
        assert_eq!(
            range.matches("<span").count(),
            range.matches("</span>").count(),
            "highlight spans inside the range must balance: {range}"
        );
    }

    #[test]
    fn token_end_partial_boundary_emits_no_empty_highlight_span() {
        let html =
            render_code_html("# T\n\n```rust {1:\"let\"}\nlet value: Option<String> = None;\n```");
        let line = &extract_line_spans(&html)[0];

        assert_no_empty_highlight_spans(line);
    }

    #[test]
    fn operator_and_comment_partial_boundaries_emit_no_empty_highlight_spans() {
        let html = render_code_html(
            "# T\n\n```rust {2:\"s =\",3:\"//\"}\nfn main() {\n    let s = 1;\n    // comment\n}\n```",
        );
        let lines = extract_line_spans(&html);

        assert_no_empty_highlight_spans(&lines[1]);
        assert_no_empty_highlight_spans(&lines[2]);
    }

    #[test]
    fn stepped_emphasis_emits_step_attributes_and_no_classes() {
        let html = render_code_html("# T\n\n```{1|3}\na\nb\nc\n```");

        assert!(
            html.contains(r#"<span class="code-line" data-emphasis-step="1">a</span>"#),
            "{html}"
        );
        assert!(
            html.contains(r#"<span class="code-line">b</span>"#),
            "{html}"
        );
        assert!(
            html.contains(r#"<span class="code-line" data-emphasis-step="2">c</span>"#),
            "{html}"
        );
        // Stepped emphasis is present-only: no baked-in emphasis class.
        assert!(!html.contains("code-line-emphasis"), "{html}");
        // The block itself is never hidden — only the emphasis moves. (The
        // section still carries `data-reveal-steps`, the plural total.)
        assert!(!html.contains(r#"data-reveal-step=""#), "{html}");
        assert!(html.contains(r#"data-reveal-steps="2""#), "{html}");
    }

    #[test]
    fn overlapping_stepped_emphasis_emits_every_step_membership() {
        let html = render_code_html("# T\n\n```{1-5|3}\na\nb\nc\nd\ne\n```");

        for line in ['a', 'b', 'd', 'e'] {
            assert!(
                html.contains(&format!(
                    r#"<span class="code-line" data-emphasis-step="1">{line}</span>"#
                )),
                "{html}"
            );
        }
        assert!(
            html.contains(r#"<span class="code-line" data-emphasis-step="1 2">c</span>"#),
            "{html}"
        );
    }

    #[test]
    fn explicit_emphasis_steps_render_interleaved_blocks_without_revealing_them() {
        let html = render_code_html(
            "# T\n\n```{1-3@1|8@3}\na1\na2\na3\na4\na5\na6\na7\na8\n```\n\n```{|1-8@2}\nb1\nb2\nb3\nb4\nb5\nb6\nb7\nb8\n```",
        );

        assert!(
            html.contains(r#"<span class="code-line" data-emphasis-step="1">a1</span>"#),
            "{html}"
        );
        assert!(
            html.contains(r#"<span class="code-line" data-emphasis-step="3">a8</span>"#),
            "{html}"
        );
        for line in 4..=7 {
            assert!(
                html.contains(&format!(r#"<span class="code-line">a{line}</span>"#)),
                "{html}"
            );
        }
        assert!(
            html.contains(r#"<span class="code-line" data-emphasis-step="2">b4</span>"#),
            "{html}"
        );
        assert_eq!(html.matches(r#"<pre class="slot-code">"#).count(), 2);
        assert!(!html.contains(r#"<pre class="slot-code" data-reveal-step="#));
        assert!(!html.contains(r#"<figure class="code-block" data-reveal-step="#));
        assert!(html.contains(r#"data-reveal-steps="3""#), "{html}");
    }

    #[test]
    fn single_group_stepped_emphasis_emits_step_attributes_and_no_classes() {
        let html = render_code_html("# T\n\n```{|1}\na\nb\nc\n```");

        assert!(
            html.contains(r#"<span class="code-line" data-emphasis-step="1">a</span>"#),
            "{html}"
        );
        assert!(
            html.contains(r#"<span class="code-line">b</span>"#),
            "{html}"
        );
        assert!(
            html.contains(r#"<span class="code-line">c</span>"#),
            "{html}"
        );
        assert!(!html.contains("code-line-emphasis"), "{html}");
        assert!(!html.contains(r#"data-reveal-step=""#), "{html}");
        assert!(html.contains(r#"data-reveal-steps="1""#), "{html}");
    }

    #[test]
    fn emphasis_escapes_html_in_the_line_text() {
        let html = render_code_html("# T\n\n```{1}\n<script>\n```");

        assert!(html.contains("&lt;script&gt;"), "{html}");
        assert!(!html.contains("<script>"), "{html}");
    }

    #[test]
    fn highlighted_lines_are_individually_wrapped() {
        let html = render_code_html("# T\n\n```rust {2}\nfn main() {}\nlet x = 1;\n```");

        assert!(html.contains(r#"<span class="code-line">"#), "{html}");
        assert!(
            html.contains(r#"<span class="code-line code-line-emphasis">"#),
            "{html}"
        );
        // Syntax classes survive the wrapping.
        assert!(html.contains("hl-keyword"), "{html}");
    }

    #[test]
    fn emphasized_markdown_lines_exclude_line_endings() {
        let html = render_code_html("# T\n\n```markdown {1|2}\n# 見出し\n本文\n```");

        let code_body = html
            .split_once("<code ")
            .and_then(|(_, html)| html.split_once('>'))
            .and_then(|(_, html)| html.split_once("</code>"))
            .map(|(body, _)| body)
            .expect("rendered code body");
        assert_eq!(
            code_body.matches('\n').count(),
            1,
            "expected one code-body newline: {html}"
        );
    }

    #[test]
    fn scopes_spanning_lines_stay_balanced() {
        // Adversarial: a multi-line string and a block comment both leave
        // scopes open at end of line. Each line span must be independently
        // balanced, or the wrapping emits unbalanced <span> tags.
        let html = render_code_html(
            "# T\n\n```rust {1}\nlet s = \"aaa\nbbb\";\n/* c1\n   c2 */\nlet y = 2;\n```",
        );

        let spans = extract_line_spans(&html);
        assert_eq!(spans.len(), 5, "one span per source line: {html}");
        for span in &spans {
            let opens = span.matches("<span").count();
            let closes = span.matches("</span>").count();
            assert_eq!(opens, closes, "unbalanced line span: {span:?}");
        }
    }

    #[test]
    fn a_scope_inherited_across_lines_keeps_its_classes() {
        // The continuation line of a multi-line string must still carry the
        // string's highlight classes: reopening the inherited scope stack is
        // what preserves them.
        let html = render_code_html("# T\n\n```rust {1}\nlet s = \"aaa\nbbb\";\nlet y = 2;\n```");

        let spans = extract_line_spans(&html);
        assert!(
            spans[1].contains("hl-string"),
            "continuation line lost its string scope: {:?}",
            spans[1]
        );
    }

    #[test]
    fn partial_boundary_inside_an_inherited_open_scope_preserves_exact_nesting() {
        let html = render_code_html(
            "# T\n\n```rust {2:\"world\"}\n/* a\nhello world */\nlet s = \"x y\";\n```",
        );
        let lines = extract_line_spans(&html);

        assert_eq!(
            lines[1],
            r#"<span class="hl-source hl-rust"><span class="hl-comment hl-block hl-rust">hello </span></span><span class="code-range code-range-emphasis"><span class="hl-source hl-rust"><span class="hl-comment hl-block hl-rust">world</span></span></span><span class="hl-source hl-rust"><span class="hl-comment hl-block hl-rust"> <span class="hl-punctuation hl-definition hl-comment hl-rust">*/</span></span></span>"#
        );
    }

    fn extract_span_inner<'a>(html: &'a str, opening_attribute: &str) -> &'a str {
        let attribute = html
            .find(opening_attribute)
            .expect("target span opening attribute");
        let opening = html[..attribute]
            .rfind("<span")
            .expect("target span opening");
        let content = html[attribute..]
            .find('>')
            .map(|offset| attribute + offset + 1)
            .expect("target span opening end");
        let mut cursor = content;
        let mut depth = 1usize;
        while depth > 0 {
            let next_open = html[cursor..].find("<span").map(|offset| cursor + offset);
            let next_close = html[cursor..].find("</span>").map(|offset| cursor + offset);
            match (next_open, next_close) {
                (Some(open), Some(close)) if open < close => {
                    depth += 1;
                    cursor = open + "<span".len();
                }
                (_, Some(close)) => {
                    depth -= 1;
                    if depth == 0 {
                        return &html[content..close];
                    }
                    cursor = close + "</span>".len();
                }
                _ => panic!("unclosed target span starting at {opening}: {html}"),
            }
        }
        unreachable!()
    }

    #[test]
    fn render_current_page_numbers_adds_number_attribute_to_each_slide() {
        let rendered = render_checked_deck(
            "---\npage_numbers: current\n---\n\
             # One\n\n---\n# Two\n\n---\n# Three",
        );

        for (index, slide) in rendered.slides().iter().enumerate() {
            assert!(slide
                .html()
                .contains(&format!(r#"data-peitho-page-number="{}""#, index + 1)));
            assert!(!slide.html().contains("data-peitho-page-total"));
        }
    }

    #[test]
    fn render_current_of_total_page_numbers_adds_number_and_total_attributes() {
        let rendered = render_checked_deck(
            "---\npage_numbers: current_of_total\n---\n\
             # One\n\n---\n# Two\n\n---\n# Three",
        );

        for (index, slide) in rendered.slides().iter().enumerate() {
            assert!(slide
                .html()
                .contains(&format!(r#"data-peitho-page-number="{}""#, index + 1)));
            assert!(slide.html().contains(r#"data-peitho-page-total="3""#));
        }
    }

    #[test]
    fn render_hidden_page_number_slide_has_no_page_number_attributes() {
        let rendered = render_checked_deck(
            "---\npage_numbers: current_of_total\n---\n\
             # One\n\n---\n\
             <!-- {\"page_number\":false} -->\n# Two\n\n---\n\
             # Three",
        );

        let html = rendered.slides()[1].html();

        assert!(rendered.slides()[1].page_number_hidden());
        assert!(!html.contains("data-peitho-page-number"));
        assert!(!html.contains("data-peitho-page-total"));
    }

    #[test]
    fn render_page_numbers_include_skip_slides_in_sequence_and_total() {
        let rendered = render_checked_deck(
            "---\npage_numbers: current_of_total\n---\n\
             # One\n\n---\n\
             <!-- {\"skip\":true} -->\n# Appendix\n\n---\n\
             # Three",
        );
        let skip_html = rendered.slides()[1].html();

        assert!(skip_html.contains(r#"data-peitho-page-number="2""#));
        assert!(skip_html.contains(r#"data-peitho-page-total="3""#));
    }

    #[test]
    fn render_page_numbers_exclude_draft_slides_from_total() {
        let rendered = render_checked_deck(
            "---\npage_numbers: current_of_total\n---\n\
             # One\n\n---\n\
             <!-- {\"draft\":true} -->\n# Draft\n\n---\n\
             # Three",
        );

        assert_eq!(rendered.slide_count(), 2);
        assert!(rendered.slides()[0]
            .html()
            .contains(r#"data-peitho-page-number="1""#));
        assert!(rendered.slides()[0]
            .html()
            .contains(r#"data-peitho-page-total="2""#));
        assert!(rendered.slides()[1]
            .html()
            .contains(r#"data-peitho-page-number="2""#));
        assert!(rendered.slides()[1]
            .html()
            .contains(r#"data-peitho-page-total="2""#));
    }

    #[test]
    fn render_reveal_stamps_blocks_lists_code_and_section_total() {
        let rendered = render_checked_deck_with_layout(
            "# T\n\n::: {reveal}\n\n## Sub\n\nBody paragraph.\n\n- one\n- two\n\n```rust\nfn main() {}\n```\n\n:::\n",
            parse_layout(
                "title-body-code",
                r#"<section><slot name="title" accepts="inline" arity="1"></slot><slot name="body" accepts="blocks" arity="1..*"></slot><slot name="code" accepts="code" arity="1"></slot></section>"#,
            )
            .unwrap(),
        );
        let html = rendered.slides()[0].html();

        assert!(html.contains(r#"data-reveal-steps="5""#), "{html}");
        assert!(
            html.contains(r#"<h2 data-reveal-step="1">Sub</h2>"#),
            "{html}"
        );
        assert!(
            html.contains(r#"<p data-reveal-step="2">Body paragraph.</p>"#),
            "{html}"
        );
        assert!(
            html.contains(r#"<li data-reveal-step="3">one</li>"#),
            "{html}"
        );
        assert!(
            html.contains(r#"<li data-reveal-step="4">two</li>"#),
            "{html}"
        );
        assert!(
            html.contains(r#"<pre class="slot-code" data-reveal-step="5"><code"#),
            "{html}"
        );
        assert!(!html.contains("data-reveal-hidden"), "{html}");

        let plain = render_checked_deck_with_layout("# Plain\n\nBody", title_body_layout());
        let plain_html = plain.slides()[0].html();
        assert!(
            !plain_html.contains("data-reveal-steps") && !plain_html.contains("data-reveal-step"),
            "{plain_html}"
        );
    }

    #[test]
    fn render_code_slot_keeps_one_pre_per_fence_without_reveal() {
        let rendered = render_checked_deck_with_layout(
            "# T\n\n```rust\nfn first() {}\n```\n\n```\nplain second\n```\n",
            parse_layout(
                "title-code",
                r#"<section><slot name="title" accepts="inline" arity="1"></slot><slot name="code" accepts="code" arity="1..*"></slot></section>"#,
            )
            .unwrap(),
        );
        let html = rendered.slides()[0].html();

        let first_prefix = r#"<pre class="slot-code"><code class="language-rust">"#;
        let second_prefix = r#"<pre class="slot-code"><code>"#;
        let first_start = html.find(first_prefix).unwrap();
        let second_start = html.find(second_prefix).unwrap();
        let first_close = first_start + html[first_start..].find("</code></pre>").unwrap();

        assert!(first_start < second_start, "{html}");
        assert_eq!(
            html.matches(r#"<pre class="slot-code""#).count(),
            2,
            "{html}"
        );
        assert_eq!(&html[first_close..second_start], "</code></pre>\n");
        assert_eq!(html.matches(r#"class="language-rust""#).count(), 1);
    }

    #[test]
    fn render_code_slot_keeps_one_pre_per_fence_with_reveal() {
        let rendered = render_checked_deck_with_layout(
            "# T\n\n```rust\nfn first() {}\n```\n\n```\nplain second\n```\n\n::: {reveal}\n\n```rust\nfn third() {}\n```\n\n:::\n",
            parse_layout(
                "title-code",
                r#"<section><slot name="title" accepts="inline" arity="1"></slot><slot name="code" accepts="code" arity="1..*"></slot></section>"#,
            )
            .unwrap(),
        );
        let html = rendered.slides()[0].html();

        assert_eq!(
            html.matches(r#"<pre class="slot-code""#).count(),
            3,
            "{html}"
        );
        assert_eq!(
            html.matches("</code></pre>\n<pre class=\"slot-code\"")
                .count(),
            2,
            "{html}"
        );
        assert_eq!(
            html.matches(
                r#"<pre class="slot-code" data-reveal-step="1"><code class="language-rust">"#
            )
            .count(),
            1,
            "{html}"
        );
    }

    #[test]
    fn render_reveal_keeps_mixed_code_slot_order_and_highlighting() {
        let rendered = render_checked_deck_with_layout(
            "# T\n\n```rust\nfn same() {}\n```\n\n::: {reveal}\n\n```rust\nfn same() {}\n```\n\n:::\n",
            parse_layout(
                "title-code",
                r#"<section><slot name="title" accepts="inline" arity="1"></slot><slot name="code" accepts="code" arity="1..*"></slot></section>"#,
            )
            .unwrap(),
        );
        let html = rendered.slides()[0].html();

        let plain_prefix = r#"<pre class="slot-code"><code class="language-rust">"#;
        let revealed_prefix =
            r#"<pre class="slot-code" data-reveal-step="1"><code class="language-rust">"#;
        let plain_start = html.find(plain_prefix).unwrap();
        let revealed_start = html.find(revealed_prefix).unwrap();
        assert!(plain_start < revealed_start, "{html}");
        assert_eq!(
            html.matches(r#"<pre class="slot-code""#).count(),
            2,
            "{html}"
        );

        let plain_body_start = plain_start + plain_prefix.len();
        let plain_body_end =
            plain_body_start + html[plain_body_start..].find("</code></pre>").unwrap();
        let revealed_body_start = revealed_start + revealed_prefix.len();
        let revealed_body_end =
            revealed_body_start + html[revealed_body_start..].find("</code></pre>").unwrap();

        assert_eq!(&html[plain_body_end..revealed_start], "</code></pre>\n");
        assert_eq!(
            &html[plain_body_start..plain_body_end],
            &html[revealed_body_start..revealed_body_end],
            "{html}"
        );
        assert!(
            html[plain_body_start..plain_body_end].contains("hl-"),
            "{html}"
        );
    }

    #[test]
    fn render_reveal_stamps_inline_title_slot_span() {
        let rendered = render_checked_deck("::: {reveal}\n\n# Revealed Title\n\n:::\n");
        let html = rendered.slides()[0].html();

        assert!(html.contains(r#"data-reveal-steps="1""#), "{html}");
        assert!(
            html.contains(
                r#"<h1><span class="slot-title" data-reveal-step="1">Revealed Title</span></h1>"#
            ),
            "{html}"
        );
        assert!(!html.contains("data-reveal-hidden"), "{html}");
    }

    #[test]
    fn render_reveal_flushes_plain_run_before_revealed_fragment() {
        let rendered = render_checked_deck_with_layout(
            "# T\n\nBefore.\n\n::: {reveal}\n\nDuring.\n\n:::\n\nAfter.",
            title_body_layout(),
        );
        let html = rendered.slides()[0].html();

        assert!(
            html.contains(concat!(
                r#"<div class="slot-body"><p>Before.</p>"#,
                "\n",
                r#"<p data-reveal-step="1">During.</p>"#,
                "\n",
                r#"<p>After.</p>"#
            )),
            "{html}"
        );
    }

    #[test]
    fn render_reveal_stamps_image_fragments() {
        let fragments = resolve_fragments(vec![SourceFragment::image(
            3,
            "Diagram",
            RawImagePath::new_unchecked("assets/diagram.png".to_owned()),
        )
        .with_reveal_span(RevealSpan { start: 1, len: 1 })]);

        let html = render_image_slot_html("hero", fragments);

        assert!(html.contains(r#"data-reveal-steps="1""#), "{html}");
        assert!(
            html.contains(r#"<img src="assets/diagram.png" alt="Diagram" data-reveal-step="1">"#),
            "{html}"
        );
        assert!(!html.contains("data-reveal-hidden"), "{html}");
    }

    #[test]
    fn render_reveal_stages_slide_wide_footnotes_from_references() {
        let rendered = render_checked_deck_with_layout(
            "# T\n\n::: {reveal}\n\nClaim[^a].\n\n[^a]: Footnote **body**.\n\n:::\n",
            title_body_layout(),
        );
        let html = rendered.slides()[0].html();

        assert!(
            html.contains(
                r#"<p data-reveal-step="1">Claim<sup class="peitho-footnote-ref">1</sup>.</p>"#
            ),
            "{html}"
        );
        assert!(
            html.contains(
                r#"<div class="peitho-footnotes" data-reveal-step="1"><ol><li data-reveal-step="1"><p>Footnote <strong>body</strong>.</p>"#
            ),
            "{html}"
        );
    }

    #[test]
    #[should_panic(expected = "revealed Footnotes fragments are not renderable")]
    fn revealed_footnotes_fragment_is_unreachable() {
        let fragments = resolve_fragments(vec![SourceFragment::footnotes(
            5,
            vec![FootnoteEntry::new(1, "note", "Footnote body.", 5, None)],
        )
        .with_reveal_span(RevealSpan { start: 1, len: 1 })]);
        let footnote_numbers = footnote_numbers_for_fragments(&fragments);

        render_block_slot_with_annotations(
            "slot-body",
            Accepts::Blocks,
            &fragments,
            off_body_render_context(
                false,
                &footnote_numbers,
                &crate::highlight::Highlighter::defaults(),
            ),
            MeasureAnnotations::Off,
        )
        .unwrap();
    }

    #[test]
    fn render_reveal_stamps_transformed_math_fragment() {
        let rendered = render_checked_deck_with_code_images(
            "# T\n\n::: {reveal}\n\n```math\n\\frac{1}{2}\n```\n\n:::\n",
            title_body_layout(),
        );
        let html = rendered.slides()[0].html();

        assert!(html.contains(r#"data-reveal-steps="1""#), "{html}");
        assert!(
            html.contains(r#"<div class="peitho-math" data-reveal-step="1">"#),
            "{html}"
        );
        assert!(html.contains("katex"), "{html}");
        assert!(!html.contains("data-reveal-hidden"), "{html}");
    }

    #[test]
    fn render_reveal_stamps_only_top_level_nested_list_items() {
        let rendered = render_checked_deck_with_layout(
            "# T\n\n::: {reveal}\n\n- parent\n  - child\n- sibling\n\n:::\n",
            title_body_layout(),
        );
        let html = rendered.slides()[0].html();

        assert!(html.contains(r#"data-reveal-steps="2""#), "{html}");
        assert!(
            html.contains(r#"<li data-reveal-step="1">parent"#),
            "{html}"
        );
        assert!(
            html.contains(r#"<li data-reveal-step="2">sibling</li>"#),
            "{html}"
        );
        assert!(html.contains("<li>child</li>"), "{html}");
        assert_eq!(html.matches(r#"data-reveal-step=""#).count(), 2, "{html}");
        assert!(!html.contains("data-reveal-hidden"), "{html}");
    }

    #[test]
    fn breaks_true_renders_hard_break() {
        let rendered = render_checked_deck_with_layout(
            "---\nbreaks: true\n---\n# Intro\n\nfirst\nsecond",
            title_body_layout(),
        );
        let html = rendered.slides()[0].html();

        assert!(html.contains("<p>first<br />\nsecond</p>"), "{html}");
    }

    #[test]
    fn breaks_false_renders_soft_break_as_space() {
        let rendered = render_checked_deck_with_layout(
            "---\nbreaks: false\n---\n# Intro\n\nfirst\nsecond",
            title_body_layout(),
        );
        let html = rendered.slides()[0].html();

        assert!(!html.contains("<br"), "{html}");
        assert!(html.contains("<p>first\nsecond</p>"), "{html}");
    }

    #[test]
    fn block_slot_without_math_renders_byte_identical_markdown_run() {
        let fragments = resolve_fragments(vec![
            SourceFragment::paragraph(3, "First paragraph."),
            SourceFragment::list(5, "- One\n- Two"),
            SourceFragment::paragraph(8, "Final paragraph."),
        ]);
        let footnote_numbers = footnote_numbers_for_fragments(&fragments);

        let html = render_block_slot_with_annotations(
            "slot-body",
            Accepts::Blocks,
            &fragments,
            off_body_render_context(
                false,
                &footnote_numbers,
                &crate::highlight::Highlighter::defaults(),
            ),
            MeasureAnnotations::Off,
        )
        .unwrap();

        assert_eq!(
            html,
            "<div class=\"slot-body\"><p>First paragraph.</p>\n<ul>\n<li>One</li>\n<li>Two</li>\n</ul>\n<p>Final paragraph.</p>\n</div>"
        );
    }

    #[test]
    fn container_code_metadata_count_mismatches_share_one_internal_error() {
        let cases = [
            SourceFragment::list(7, "- ```rust\n  fn missing() {}\n  ```"),
            SourceFragment::list(7, "- plain item")
                .with_container_code_languages(vec![ContainerCodeLanguage::Plain]),
        ];

        for fragment in cases {
            let fragments = resolve_fragments(vec![fragment]);
            let err = render_block_slot_with_annotations(
                "slot-body",
                Accepts::Blocks,
                &fragments,
                off_body_render_context(false, &BTreeMap::new(), &Highlighter::defaults()),
                MeasureAnnotations::Off,
            )
            .unwrap_err();

            assert_eq!(err.kind, ErrorKind::Layout);
            assert_eq!(err.line, Some(7));
            assert_eq!(
                err.message,
                "internal render error: container code metadata count/order mismatch"
            );
        }
    }

    #[test]
    fn container_highlight_error_uses_own_fragment_line_in_joined_run() {
        // The source-line gap models a speaker-note comment between these
        // fragments. Joined-buffer newline counts must not collapse that gap.
        let fragments = resolve_fragments(vec![
            SourceFragment::paragraph(3, "Before."),
            SourceFragment::list(10, "- intro\n\n  ```rust\n  fn highlighted() {}\n  ```")
                .with_container_code_languages(vec![ContainerCodeLanguage::Highlighted(
                    "notalang".to_owned(),
                )]),
        ]);

        let err = render_block_slot_with_annotations(
            "slot-body",
            Accepts::Blocks,
            &fragments,
            off_body_render_context(false, &BTreeMap::new(), &Highlighter::defaults()),
            MeasureAnnotations::Off,
        )
        .unwrap_err();

        assert_eq!(err.kind, ErrorKind::Parse);
        assert_eq!(err.line, Some(12));
        assert_eq!(err.message, "unknown code language 'notalang'");
    }

    #[test]
    fn block_slot_splices_math_between_markdown_runs() {
        let fragments = resolve_fragments(vec![
            SourceFragment::paragraph(3, "Before."),
            SourceFragment::math(
                5,
                r#"<span class="katex-display">math html</span>"#,
                r#"\frac{1}{2}"#,
            ),
            SourceFragment::paragraph(8, "After."),
        ]);
        let footnote_numbers = footnote_numbers_for_fragments(&fragments);

        let html = render_block_slot_with_annotations(
            "slot-body",
            Accepts::Blocks,
            &fragments,
            off_body_render_context(
                false,
                &footnote_numbers,
                &crate::highlight::Highlighter::defaults(),
            ),
            MeasureAnnotations::Off,
        )
        .unwrap();

        assert_eq!(
            html,
            concat!(
                r#"<div class="slot-body"><p>Before.</p>"#,
                "\n",
                r#"<div class="peitho-math"><span class="katex-display">math html</span></div><p>After.</p>"#,
                "\n",
                "</div>"
            )
        );
    }

    #[test]
    fn render_block_slot_splices_embed_card_between_markdown_runs() {
        let fragments = resolve_fragments(vec![
            SourceFragment::paragraph(3, "Before."),
            SourceFragment::embed_card(5, "<article>card html</article>", "tweet text"),
            SourceFragment::paragraph(8, "After."),
        ]);
        let footnote_numbers = footnote_numbers_for_fragments(&fragments);

        let html = render_block_slot_with_annotations(
            "slot-body",
            Accepts::Blocks,
            &fragments,
            off_body_render_context(
                false,
                &footnote_numbers,
                &crate::highlight::Highlighter::defaults(),
            ),
            MeasureAnnotations::Off,
        )
        .unwrap();

        assert_eq!(
            html,
            concat!(
                r#"<div class="slot-body"><p>Before.</p>"#,
                "\n",
                r#"<div class="peitho-embed-card"><article>card html</article></div><p>After.</p>"#,
                "\n",
                "</div>"
            )
        );
    }

    #[test]
    fn render_revealed_embed_card_stamps_its_wrapper() {
        let fragments = resolve_fragments(vec![SourceFragment::embed_card(
            5,
            "<article>card html</article>",
            "tweet text",
        )
        .with_reveal_span(RevealSpan { start: 3, len: 1 })]);

        let html = render_block_slot_with_annotations(
            "slot-body",
            Accepts::Blocks,
            &fragments,
            off_body_render_context(
                false,
                &BTreeMap::new(),
                &crate::highlight::Highlighter::defaults(),
            ),
            MeasureAnnotations::Off,
        )
        .unwrap();

        assert_eq!(
            html,
            r#"<div class="slot-body"><div class="peitho-embed-card" data-reveal-step="3"><article>card html</article></div></div>"#
        );
    }

    #[test]
    fn block_slot_renders_footnotes_after_markdown_run() {
        let fragments = resolve_fragments(vec![
            SourceFragment::paragraph(3, "Before[^note]."),
            SourceFragment::footnotes(
                5,
                vec![FootnoteEntry::new(1, "note", "Footnote **body**.", 5, None)],
            ),
        ]);
        let footnote_numbers = footnote_numbers_for_fragments(&fragments);

        let html = render_block_slot_with_annotations(
            "slot-body",
            Accepts::Blocks,
            &fragments,
            off_body_render_context(
                false,
                &footnote_numbers,
                &crate::highlight::Highlighter::defaults(),
            ),
            MeasureAnnotations::Off,
        )
        .unwrap();

        assert_eq!(
            html,
            concat!(
                r#"<div class="slot-body"><p>Before<sup class="peitho-footnote-ref">1</sup>.</p>"#,
                "\n",
                r#"<div class="peitho-footnotes"><ol><li><p>Footnote <strong>body</strong>.</p>"#,
                "\n",
                "</li></ol></div></div>"
            )
        );
    }

    #[test]
    fn footnote_block_stamps_entries_and_wrapper_min_step_when_all_entries_are_revealed() {
        let entries = vec![
            FootnoteEntry::new(1, "first", "First note.", 10, Some(1)),
            FootnoteEntry::new(2, "second", "Second note.", 12, Some(2)),
        ];
        let mut body = String::new();

        render_footnotes_block(
            &mut body,
            &entries,
            off_body_render_context(
                false,
                &BTreeMap::new(),
                &crate::highlight::Highlighter::defaults(),
            ),
        )
        .unwrap();

        assert_eq!(
            body,
            concat!(
                r#"<div class="peitho-footnotes" data-reveal-step="1"><ol>"#,
                r#"<li data-reveal-step="1"><p>First note.</p>"#,
                "\n",
                r#"</li><li data-reveal-step="2"><p>Second note.</p>"#,
                "\n",
                "</li></ol></div>"
            )
        );
    }

    #[test]
    fn footnote_block_does_not_stamp_wrapper_when_any_entry_is_always_visible() {
        let entries = vec![
            FootnoteEntry::new(1, "revealed", "Revealed note.", 10, Some(3)),
            FootnoteEntry::new(2, "plain", "Plain note.", 12, None),
        ];
        let mut body = String::new();

        render_footnotes_block(
            &mut body,
            &entries,
            off_body_render_context(
                false,
                &BTreeMap::new(),
                &crate::highlight::Highlighter::defaults(),
            ),
        )
        .unwrap();

        assert_eq!(
            body,
            concat!(
                r#"<div class="peitho-footnotes"><ol>"#,
                r#"<li data-reveal-step="3"><p>Revealed note.</p>"#,
                "\n",
                r#"</li><li><p>Plain note.</p>"#,
                "\n",
                "</li></ol></div>"
            )
        );
    }

    #[test]
    fn block_slot_breaks_true_applies_to_markdown_runs_around_math() {
        let fragments = resolve_fragments(vec![
            SourceFragment::paragraph(3, "first\nsecond"),
            SourceFragment::math(
                5,
                r#"<span class="katex-display">math html</span>"#,
                r#"\frac{1}{2}"#,
            ),
            SourceFragment::paragraph(8, "third\nfourth"),
        ]);
        let footnote_numbers = footnote_numbers_for_fragments(&fragments);

        let html = render_block_slot_with_annotations(
            "slot-body",
            Accepts::Blocks,
            &fragments,
            off_body_render_context(
                true,
                &footnote_numbers,
                &crate::highlight::Highlighter::defaults(),
            ),
            MeasureAnnotations::Off,
        )
        .unwrap();

        assert!(html.contains("<p>first<br />\nsecond</p>"), "{html}");
        assert!(html.contains("<p>third<br />\nfourth</p>"), "{html}");
        assert!(
            html.contains(
                r#"<div class="peitho-math"><span class="katex-display">math html</span></div>"#
            ),
            "{html}"
        );
    }

    #[test]
    fn renders_body_footnote_references_and_block() {
        let rendered = render_checked_deck_with_layout(
            "<!-- {\"key\":\"deck-one\"} -->\n# Title\n\nBody note[^alpha].\n\n[^alpha]: Footnote **body**.",
            title_body_layout(),
        );
        let html = rendered.slides()[0].html();

        assert!(html.contains(r#"<sup class="peitho-footnote-ref">1</sup>"#));
        assert!(html.contains(
            r#"<div class="peitho-footnotes"><ol><li><p>Footnote <strong>body</strong>.</p>"#
        ));
        assert!(!html.contains("<a href=\"#fn-"), "{html}");
        assert!(!html.contains(r#"<li id="fn-"#), "{html}");
    }

    #[test]
    fn renders_strikethrough_in_footnote_definition() {
        let rendered = render_checked_deck_with_layout(
            "# Title\n\nClaim[^a].\n\n[^a]: ~~Deleted~~ note.",
            title_body_layout(),
        );
        let html = rendered.slides()[0].html();

        assert!(
            html.contains("<li><p><del>Deleted</del> note.</p>"),
            "{html}"
        );
        assert!(!html.contains("~~Deleted~~"), "{html}");
    }

    #[test]
    fn deck_without_footnotes_renders_no_footnotes_block() {
        let rendered = render_checked_deck_with_layout(
            "# Title\n\nBody only.",
            title_body_code_footnotes_layout(),
        );
        let html = rendered.slides()[0].html();

        assert!(!html.contains("peitho-footnotes"), "{html}");
        assert!(!html.contains("peitho-footnote-ref"), "{html}");
        assert!(
            html.contains(r#"data-empty-slots="code footnotes""#),
            "{html}"
        );
        assert!(
            html.contains(r#"<footer class="footnotes"></footer>"#),
            "{html}"
        );
    }

    #[test]
    fn default_layout_renders_footnotes_in_footer_after_code_figure() {
        let rendered = render_checked_deck_with_layout(
            "# Title\n\nClaim[^a].\n\n```rust\nfn main() {}\n```\n\n[^a]: Supporting note.",
            title_body_code_footnotes_layout(),
        );
        let html = rendered.slides()[0].html();

        let body_start = html.find(r#"<div class="body">"#).unwrap();
        let figure_start = html.find(r#"<figure class="code">"#).unwrap();
        let footer_start = html.find(r#"<footer class="footnotes">"#).unwrap();
        let slot_footnotes_start = html
            .find(r#"<div class="slot-footnotes"><div class="peitho-footnotes">"#)
            .unwrap();

        assert!(body_start < figure_start, "{html}");
        assert!(figure_start < footer_start, "{html}");
        assert!(footer_start < slot_footnotes_start, "{html}");
        let body_region = &html[body_start..figure_start];
        assert!(body_region.contains(r#"<sup class="peitho-footnote-ref">1</sup>"#));
        assert!(!body_region.contains("peitho-footnotes"), "{html}");
        assert!(
            html.contains(r#"<pre class="slot-code"><code class="language-rust">"#),
            "{html}"
        );
        assert!(html.contains(r#"<li><p>Supporting note.</p>"#), "{html}");
        assert!(!html.contains("data-empty-slots"), "{html}");
    }

    #[test]
    fn breaks_true_applies_inside_footnote_bodies() {
        let rendered = render_checked_deck_with_layout(
            "---\nbreaks: true\n---\n<!-- {\"key\":\"breaks-note\"} -->\n# Title\n\nBody[^a].\n\n[^a]: first\nsecond",
            title_body_layout(),
        );
        let html = rendered.slides()[0].html();

        assert!(
            html.contains(r#"<div class="peitho-footnotes"><ol><li><p>first<br />"#),
            "{html}"
        );
        assert!(html.contains("second</p>"), "{html}");
    }

    #[test]
    fn renders_heading_footnote_reference_with_same_slide_map() {
        let rendered = render_checked_deck_with_layout(
            "<!-- {\"key\":\"heading-slide\"} -->\n# Heading[^h]\n\n[^h]: Heading note.",
            title_body_layout(),
        );
        let html = rendered.slides()[0].html();

        assert!(html.contains(
            r#"<span class="slot-title">Heading<sup class="peitho-footnote-ref">1</sup></span>"#
        ));
        assert!(html.contains(r#"<li><p>Heading note.</p>"#));
        assert!(!html.contains("<a href=\"#fn-"), "{html}");
    }

    #[test]
    fn footnote_markers_are_plain_superscripts_across_rendered_slides() {
        let rendered = render_checked_deck_with_layout(
            "<!-- {\"key\":\"one\"} -->\n# One\n\nSame label[^a].\n\n[^a]: First.\n\n---\n<!-- {\"key\":\"two\"} -->\n# Two\n\nSame label[^a].\n\n[^a]: Second.",
            title_body_layout(),
        );

        let first = rendered.slides()[0].html();
        let second = rendered.slides()[1].html();

        assert!(first.contains(r#"<sup class="peitho-footnote-ref">1</sup>"#));
        assert!(second.contains(r#"<sup class="peitho-footnote-ref">1</sup>"#));
        assert!(!first.contains("<a href=\"#fn-"), "{first}");
        assert!(!second.contains("<a href=\"#fn-"), "{second}");
        assert!(!first.contains(r#"<li id="fn-"#), "{first}");
        assert!(!second.contains(r#"<li id="fn-"#), "{second}");
    }

    #[test]
    fn footnote_label_text_does_not_leak_into_rendered_html() {
        let rendered = render_checked_deck_with_layout(
            "# Title\n\nBody[^raw<label>].\n\n[^raw<label>]: Safe text.",
            title_body_layout(),
        );
        let html = rendered.slides()[0].html();

        assert!(html.contains(r#"<sup class="peitho-footnote-ref">1</sup>"#));
        assert!(!html.contains("raw<label>"));
        assert!(!html.contains("raw&lt;label&gt;"));
    }

    #[test]
    fn rendered_deck_exposes_math_assets_only_when_math_is_present() {
        let with_math = render_checked(checked_deck_with_math_body());
        let without_math = render_checked_deck_with_layout("# Intro\n\nBody", title_body_layout());

        assert!(with_math.math_assets().is_some());
        assert!(without_math.math_assets().is_none());
    }

    #[test]
    fn rendered_deck_places_katex_css_before_theme_rules_only_for_math_decks() {
        let theme_css = ".katex { font-size: 1.6em; }\n.peitho-slide { color: red; }\n";
        let with_math = render_checked_with_css(checked_deck_with_math_body(), theme_css);
        let without_math = render_checked_deck_with_layout_and_css(
            "# Intro\n\nBody",
            title_body_layout(),
            theme_css,
        );

        assert!(with_math.css().starts_with(MathAssets::katex().css()));
        assert!(with_math.css().ends_with(theme_css));
        assert_eq!(without_math.css(), theme_css);
    }

    #[test]
    fn rendered_deck_exposes_font_scope_from_theme_and_full_rendered_css() {
        let theme_css = concat!(
            "@import url(https://example.com/fonts.css);\n",
            "@font-face { font-family: Theme; src: url(theme.woff2); font-display: swap; }\n",
            ".peitho-slide { color: red; }"
        );
        let rendered = render_checked_with_css(checked_deck_with_math_body(), theme_css);
        let font_scope = rendered.font_scope_css();

        assert!(
            font_scope.starts_with("@import url(https://example.com/fonts.css);\n@font-face"),
            "{font_scope}"
        );
        assert!(
            font_scope.contains("font-family:KaTeX_Main"),
            "{font_scope}"
        );
        assert!(font_scope.contains("font-family: Theme"), "{font_scope}");
        assert!(!font_scope.contains("font-display: swap"), "{font_scope}");
        assert!(!font_scope.contains(".peitho-slide"), "{font_scope}");
        for (index, _) in font_scope.match_indices("font-display:block;") {
            assert!(
                matches!(
                    font_scope[..index].trim_end().chars().next_back(),
                    Some(';' | '{')
                ),
                "forced font-display must follow a declaration terminator: {font_scope}"
            );
        }
    }

    #[test]
    fn rendered_deck_exposes_empty_font_scope_when_nothing_is_hoisted() {
        let rendered = render_checked_deck_with_layout_and_css(
            "# Intro\n\nBody",
            title_body_layout(),
            ".peitho-slide { color: red; }",
        );

        assert_eq!(rendered.font_scope_css(), "");
    }

    #[test]
    fn rendered_deck_places_card_css_before_theme_rules_only_when_used() {
        let theme_css = ".peitho-slide { color: red; }\n";
        let with_card = render_checked_with_css(
            checked_deck_with_card_body(false, TEST_CARD_HTML),
            theme_css,
        );
        let without_card = render_checked_deck_with_layout_and_css(
            "# Intro\n\nBody",
            title_body_layout(),
            theme_css,
        );
        let card_css = EmbedCardAssets::builtin().css();

        assert_eq!(with_card.css(), format!("{card_css}\n{theme_css}"));
        assert_eq!(without_card.css(), theme_css);
        assert_eq!(with_card.css().matches(".peitho-embed-card {").count(), 1);
        for line in card_css.lines().map(str::trim) {
            if line.starts_with("color:")
                || line.starts_with("background:")
                || line.starts_with("border-color:")
                || line.starts_with("font-family:")
            {
                assert!(line.contains("var(--peitho-embed-card-"), "{line}");
            }
        }
        assert!(!card_css.contains("url("));
        assert!(!card_css.contains("@font-face"));
        assert!(!card_css.contains("background-image"));
    }

    #[test]
    fn rendered_deck_places_emphasis_css_before_theme_rules_only_when_used() {
        let theme_css = ".peitho-slide { color: red; }\n";
        let with_static_emphasis = render_checked_deck_with_layout_and_css(
            "# Intro\n\n```rust {2}\nlet a = 1;\nlet b = 2;\n```\n",
            title_body_code_layout(),
            theme_css,
        );
        let with_stepped_emphasis = render_checked_deck_with_layout_and_css(
            "# Intro\n\n```rust {1|2}\nlet a = 1;\nlet b = 2;\n```\n",
            title_body_code_layout(),
            theme_css,
        );
        let with_static_partial_emphasis = render_checked_deck_with_layout_and_css(
            "# Intro\n\n```rust {1:\"a\"}\nlet a = 1;\n```\n",
            title_body_code_layout(),
            theme_css,
        );
        let without_emphasis = render_checked_deck_with_layout_and_css(
            "# Intro\n\n```rust\nlet a = 1;\n```\n",
            title_body_code_layout(),
            theme_css,
        );
        let emphasis_css = code_emphasis_css();

        assert_eq!(
            with_static_emphasis.css(),
            format!("{emphasis_css}\n{theme_css}")
        );
        assert_eq!(with_stepped_emphasis.css(), theme_css);
        assert_eq!(
            with_static_partial_emphasis.css(),
            format!("{emphasis_css}\n{theme_css}")
        );
        assert_eq!(without_emphasis.css(), theme_css);
        assert_eq!(
            with_static_emphasis
                .css()
                .matches(".code-line-emphasis {")
                .count(),
            1
        );
        assert!(!emphasis_css.contains("url("));
        assert!(!emphasis_css.contains("@font-face"));
        assert!(!emphasis_css.contains("[data-emphasis-active]"));
        assert!(!emphasis_css.contains(".slot-code"));
        assert_eq!(emphasis_css.matches("--peitho-emphasis-").count(), 3);
    }

    #[test]
    fn rendered_deck_places_code_title_css_after_emphasis_only_when_used() {
        let theme_css = ".peitho-slide { color: red; }\n";
        let with_title = render_checked_deck_with_layout_and_css(
            "# Intro\n\n```rust title=main.rs\nfn main() {}\n```\n",
            title_body_code_layout(),
            theme_css,
        );
        let with_title_and_emphasis = render_checked_deck_with_layout_and_css(
            "# Intro\n\n```rust {1} title=main.rs\nfn main() {}\n```\n",
            title_body_code_layout(),
            theme_css,
        );
        let without_title = render_checked_deck_with_layout_and_css(
            "# Intro\n\n```rust\nfn main() {}\n```\n",
            title_body_code_layout(),
            theme_css,
        );
        let title_css = code_title_css();

        assert_eq!(with_title.css(), format!("{title_css}\n{theme_css}"));
        assert_eq!(
            with_title_and_emphasis.css(),
            format!("{}\n{title_css}\n{theme_css}", code_emphasis_css())
        );
        assert_eq!(without_title.css(), theme_css);
        assert_eq!(
            title_css,
            ".code-block {\n  margin: 0;\n}\n\n* + .code-block,\n.code-block + * {\n  margin-top: 1.5em;\n}\n\n.code-title {\n  display: block;\n  margin: 0 0 0.4em;\n  opacity: 0.7;\n}\n"
        );
    }

    #[test]
    fn every_builtin_stylesheet_follows_theme_prelude_and_precedes_theme_rules() {
        let theme_css =
            "@import url(https://example.com/theme.css);\n.theme-rule { color: rebeccapurple; }\n";
        let rendered = render_checked_with_css(
            checked_deck_with_generic_card_body(true, true, true),
            theme_css,
        );
        let css = rendered.css();
        let import = css.find("@import url(").unwrap();
        let math = css.find(MathAssets::katex().css()).unwrap();
        let card = css.find(EmbedCardAssets::builtin().css()).unwrap();
        let generic = css
            .find(crate::embed_card::generic_embed_card_css())
            .unwrap();
        let emphasis = css.find(code_emphasis_css()).unwrap();
        let theme_rule = css.find(".theme-rule {").unwrap();

        assert_eq!(import, 0, "theme import must remain first: {css}");
        assert!(import < math, "KaTeX CSS must follow the prelude: {css}");
        assert!(math < card, "embed-card CSS order changed: {css}");
        assert!(card < generic, "generic-card CSS order changed: {css}");
        assert!(generic < emphasis, "emphasis CSS order changed: {css}");
        assert!(
            emphasis < theme_rule,
            "all built-ins must precede the first theme rule: {css}"
        );
    }

    #[test]
    fn deck_without_builtins_keeps_theme_prelude_bytes_unchanged() {
        let theme_css =
            "@import url(https://example.com/theme.css);\n.theme-rule { color: rebeccapurple; }\n";
        let rendered = render_checked_deck_with_layout_and_css(
            "# Intro\n\nBody",
            title_body_layout(),
            theme_css,
        );

        assert_eq!(rendered.css(), theme_css);
    }

    #[test]
    fn unavailable_stylesheet_imports_check_only_relative_paths_without_query_or_fragment() {
        use crate::StylesheetImportReason::{Missing, OutsideOutput};

        let css = concat!(
            "@import 'fonts/present.css?version=1#face';\n",
            "@import 'fonts/missing.css?version=1#face';\n",
            "@import './fonts/other.css#face?version=1';\n",
            "@import '../sibling.css';\n",
            "@import 'fonts/space%20name.css';\n",
            "@import 'fonts/icon:variant.css';\n",
            "@import 'https://example.com/font.css';\n",
            "@import 'HTTP://example.com/font.css';\n",
            "@import 'custom+v1:font.css';\n",
            "@import 'x:font.css';\n",
            "@import 'data:text/css,h1{}';\n",
            "@import '//example.com/font.css';\n",
            "@import '/root.css';\n",
            "@import '#fragment';\n",
            "@import '?query';\n",
            "h1 { color: red; }\n",
            "@import 'ignored.css';",
        );
        let deck = render_checked_deck_with_layout_and_css("# Intro", title_body_layout(), css);
        let checked_paths = std::cell::RefCell::new(Vec::new());
        let missing = deck.check_stylesheet_imports_with(|path| {
            checked_paths.borrow_mut().push(path.to_owned());
            path == "fonts/present.css"
        });
        assert_eq!(
            *checked_paths.borrow(),
            [
                "fonts/present.css",
                "fonts/missing.css",
                "fonts/other.css",
                "fonts/space name.css",
                "fonts/icon:variant.css",
            ]
        );
        assert_eq!(
            missing.iter().collect::<Vec<_>>(),
            [
                (None, "fonts/missing.css?version=1#face", Missing),
                (None, "./fonts/other.css#face?version=1", Missing),
                (None, "../sibling.css", OutsideOutput),
                (None, "fonts/space%20name.css", Missing),
                (None, "fonts/icon:variant.css", Missing),
            ]
        );
    }

    #[test]
    fn unavailable_stylesheet_imports_preserve_non_ascii_url_whitespace() {
        use crate::StylesheetImportReason::Missing;

        for path in ["fonts/a.css\u{00a0}", "\u{00a0}/fonts/a.css", "\u{00a0}"] {
            let output = tempfile::tempdir().unwrap();
            std::fs::create_dir_all(output.path().join("fonts")).unwrap();
            std::fs::write(output.path().join("fonts/a.css"), "").unwrap();
            let css = format!("@import '{path}';");
            let deck =
                render_checked_deck_with_layout_and_css("# Intro", title_body_layout(), &css);
            let checked_paths = std::cell::RefCell::new(Vec::new());
            let unavailable = deck.check_stylesheet_imports_with(|path| {
                checked_paths.borrow_mut().push(path.to_owned());
                output.path().join(path).is_file()
            });
            assert_eq!(
                unavailable.iter().collect::<Vec<_>>(),
                [(None, path, Missing)]
            );
            assert_eq!(*checked_paths.borrow(), [path]);

            let literal_file = output.path().join(path);
            std::fs::create_dir_all(literal_file.parent().unwrap()).unwrap();
            std::fs::write(literal_file, "").unwrap();
            assert!(deck
                .check_stylesheet_imports_with(|path| output.path().join(path).is_file())
                .iter()
                .next()
                .is_none());
        }
    }

    #[test]
    fn unavailable_stylesheet_imports_preserve_path_spaces_before_url_suffixes() {
        use crate::StylesheetImportReason::Missing;

        let output = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(output.path().join("fonts")).unwrap();
        std::fs::write(output.path().join("fonts/a.css"), "").unwrap();
        for url in ["fonts/a.css ?v=1", " fonts/a.css #face "] {
            let css = format!("@import '{url}';");
            let deck =
                render_checked_deck_with_layout_and_css("# Intro", title_body_layout(), &css);
            let checked_paths = std::cell::RefCell::new(Vec::new());
            let unavailable = deck.check_stylesheet_imports_with(|path| {
                checked_paths.borrow_mut().push(path.to_owned());
                output.path().join(path).is_file()
            });
            assert_eq!(
                unavailable.iter().collect::<Vec<_>>(),
                [(None, url, Missing)]
            );
            assert_eq!(*checked_paths.borrow(), ["fonts/a.css "]);
        }

        std::fs::write(output.path().join("fonts/a.css "), "").unwrap();
        let deck = render_checked_deck_with_layout_and_css(
            "# Intro",
            title_body_layout(),
            "@import ' fonts/a.css ?v=1 ';\n@import ' fonts/a.css ';",
        );
        assert!(deck
            .check_stylesheet_imports_with(|path| output.path().join(path).is_file())
            .iter()
            .next()
            .is_none());
    }

    #[test]
    fn unavailable_stylesheet_imports_decode_paths_and_leave_invalid_encodings_unjudged() {
        use crate::StylesheetImportReason::Missing;

        let css = concat!(
            "@import 'fonts/My%20Font.css?version=%GG#%FF';\n",
            "@import 'fonts/%E6%97%A5%E6%9C%AC.css';\n",
            "@import 'fonts/percent%2520+name.css';\n",
            "@import 'fonts/missing%3F%23.css?version=1#face';\n",
            "@import 'fonts/bad%.css';\n",
            "@import 'fonts/bad%2';\n",
            "@import 'fonts/bad%2G.css';\n",
            "@import 'fonts/bad%GG.css';\n",
            "@import 'fonts/bad%FF.css';\n",
            "@import 'fonts/bad%C3%28.css';\n",
        );
        let deck = render_checked_deck_with_layout_and_css("# Intro", title_body_layout(), css);
        let checked_paths = std::cell::RefCell::new(Vec::new());
        let missing = deck.check_stylesheet_imports_with(|path| {
            checked_paths.borrow_mut().push(path.to_owned());
            path != "fonts/missing?#.css"
        });
        assert_eq!(
            *checked_paths.borrow(),
            [
                "fonts/My Font.css",
                "fonts/日本.css",
                "fonts/percent%20+name.css",
                "fonts/missing?#.css",
            ]
        );
        assert_eq!(
            missing.iter().collect::<Vec<_>>(),
            [(None, "fonts/missing%3F%23.css?version=1#face", Missing)]
        );
    }

    #[test]
    fn stylesheet_imports_leave_percent_encoded_separators_unjudged() {
        let css = concat!(
            "@import 'fonts%2Fmissing.css';\n",
            "@import 'fonts%2fmissing.css';\n",
            "@import 'fonts%5Cmissing.css';\n",
            "@import 'fonts%5cmissing.css';\n",
            "@import '%2Froot.css';\n",
            "@import '%5croot.css';\n",
            "@import '../%2fshared.css';\n",
            "@import 'fonts/%252F.css';\n",
            "@import 'fonts/present.css?encoded=%2f#%5c';\n",
        );
        let deck = render_checked_deck_with_layout_and_css("# Intro", title_body_layout(), css);
        let checked_paths = std::cell::RefCell::new(Vec::new());
        let checked = deck.check_stylesheet_imports_with(|path| {
            checked_paths.borrow_mut().push(path.to_owned());
            true
        });
        assert_eq!(
            *checked_paths.borrow(),
            ["fonts/%2F.css", "fonts/present.css"]
        );
        assert!(checked.iter().next().is_none());
        assert!(render_export_measure_document(&checked)
            .unwrap()
            .contains(css));
    }

    #[test]
    fn unavailable_stylesheet_imports_normalize_paths_and_report_root_escapes_without_io() {
        use crate::StylesheetImportReason::{Missing, OutsideOutput};

        let css = concat!(
            "@import '../sibling.css';\n",
            "@import 'fonts/../../x.css';\n",
            "@import 'a/../b/../../x.css';\n",
            "@import 'fonts/%2e%2e/%2E%2E/x.css';\n",
            "@import './fonts/present.css';\n",
            "@import 'a/../b.css';\n",
            "@import './a/../missing.css?version=1#face';\n",
            "@import 'fonts/../present.css';\n",
        );
        let deck = render_checked_deck_with_layout_and_css("# Intro", title_body_layout(), css);
        let checked_paths = std::cell::RefCell::new(Vec::new());
        let missing = deck.check_stylesheet_imports_with(|path| {
            checked_paths.borrow_mut().push(path.to_owned());
            path != "missing.css"
        });
        assert_eq!(
            *checked_paths.borrow(),
            ["fonts/present.css", "b.css", "missing.css", "present.css"]
        );
        assert_eq!(
            missing.iter().collect::<Vec<_>>(),
            [
                (None, "../sibling.css", OutsideOutput),
                (None, "fonts/../../x.css", OutsideOutput),
                (None, "a/../b/../../x.css", OutsideOutput),
                (None, "fonts/%2e%2e/%2E%2E/x.css", OutsideOutput),
                (None, "./a/../missing.css?version=1#face", Missing),
            ]
        );
    }

    #[test]
    fn stylesheet_imports_report_directory_urls_without_consulting_the_predicate() {
        use crate::StylesheetImportReason::{Missing, OutsideOutput};

        let cases = [
            ("fonts/index.css/", Missing),
            ("fonts/index.css/.", Missing),
            ("fonts/index.css/..", Missing),
            ("fonts/index.css/?version=1#face", Missing),
            ("fonts/index.css/.?version=1#face", Missing),
            ("fonts/index.css/..#face", Missing),
            (".", Missing),
            ("..", OutsideOutput),
            ("../fonts/index.css/", OutsideOutput),
            ("../fonts/index.css/.", OutsideOutput),
            ("../fonts/index.css/..", OutsideOutput),
            ("fonts/../../index.css/.", OutsideOutput),
            ("fonts/%2e%2e/../index.css/..", OutsideOutput),
        ];
        let css = cases
            .iter()
            .map(|(url, _)| format!("@import '{url}';\n"))
            .collect::<String>();
        let deck = render_checked_deck_with_layout_and_css("# Intro", title_body_layout(), &css);
        let unavailable = deck.check_stylesheet_imports_with(|path| {
            panic!("directory URLs and root escapes must not consult the predicate: {path}")
        });
        assert_eq!(
            unavailable.iter().collect::<Vec<_>>(),
            cases.map(|(url, reason)| (None, url, reason))
        );
    }

    #[test]
    fn export_measure_document_replaces_missing_and_outside_import_urls_after_builtin_insertion() {
        use crate::StylesheetImportReason::{Missing, OutsideOutput};

        let first = "@import url(\"fonts/missing.css\") layer(fonts);";
        let second =
            "@import 'fonts/other.css?version=1#face' layer(other) supports(display: grid) screen;";
        let third = "@import URL(  fonts/日本.css  ) layer(unquoted);";
        let fourth = "@import url( 'fonts/single.css' /**/ ) layer;";
        let fifth = "@import \"fonts/double.css\" print;";
        let sixth = "@import '../shared.css' layer(shared) screen;";
        let css = format!("/* Unicode: α */ @charset \"UTF-8\";\n{first}\n@layer base;\n@import 'fonts/present.css';\n@import url(https://example.com/network.css);\n{second}\n{third}\n{fourth}\n{fifth}\n{sixth}\nh1 {{ color: red; }}\n{first}\np::after {{ content: \"</style>\"; }}");
        let theme = crate::build_theme_css(
            &[crate::CssFile {
                name: "00-fonts.css".into(),
                content: css,
            }],
            &crate::OverrideKeys::without_deck(BTreeMap::new()),
            &BTreeSet::new(),
            &BTreeSet::new(),
        )
        .unwrap();
        let deck = render_checked_with_theme(checked_deck_with_math_body(), theme);
        let missing = deck.check_stylesheet_imports_with(|path| path == "fonts/present.css");
        assert_eq!(
            missing.iter().collect::<Vec<_>>(),
            [
                (Some("00-fonts.css"), "fonts/missing.css", Missing),
                (
                    Some("00-fonts.css"),
                    "fonts/other.css?version=1#face",
                    Missing
                ),
                (Some("00-fonts.css"), "fonts/日本.css", Missing),
                (Some("00-fonts.css"), "fonts/single.css", Missing),
                (Some("00-fonts.css"), "fonts/double.css", Missing),
                (Some("00-fonts.css"), "../shared.css", OutsideOutput),
            ]
        );
        assert!(
            deck.css().find(first).unwrap() < deck.css().find(MathAssets::katex().css()).unwrap()
        );
        // `ordinary` already replaces the `..` import because OutsideOutput never consults the predicate.
        let ordinary =
            render_export_measure_document(&deck.check_stylesheet_imports_with(|_| true)).unwrap();
        let filtered = render_export_measure_document(&missing).unwrap();
        assert_eq!(
            filtered,
            ordinary
                .replacen("fonts/missing.css", "data:text/css,", 1)
                .replacen("fonts/other.css?version=1#face", "data:text/css,", 1)
                .replacen("fonts/日本.css", "data:text/css,", 1)
                .replacen("fonts/single.css", "data:text/css,", 1)
                .replacen("fonts/double.css", "data:text/css,", 1)
        );
        assert_eq!(
            missing.measurement_css(),
            deck.css()
                .replacen("fonts/missing.css", "data:text/css,", 1)
                .replacen("fonts/other.css?version=1#face", "data:text/css,", 1)
                .replacen("fonts/日本.css", "data:text/css,", 1)
                .replacen("fonts/single.css", "data:text/css,", 1)
                .replacen("fonts/double.css", "data:text/css,", 1)
                .replacen("../shared.css", "data:text/css,", 1)
        );
        assert!(filtered.contains("@import 'fonts/present.css';"));
        assert!(filtered.contains("@import url(https://example.com/network.css);"));
        assert!(filtered.contains("@import 'data:text/css,' layer(shared) screen;"));
        assert!(
            filtered.contains(first),
            "later ignored import must stay byte-identical"
        );
        assert!(filtered.contains(r#"content: "<\/style>";"#));
    }

    #[test]
    fn static_emphasis_css_covers_code_in_non_code_slot() {
        let layout = parse_layout(
            "snippet",
            r#"<section><h1><slot name="title" accepts="inline" arity="1"></slot></h1><slot name="snippet" accepts="code" arity="1"></slot></section>"#,
        )
        .unwrap();
        let rendered = render_checked_deck_with_layout_and_css(
            "# Intro\n\n::: {slot=snippet}\n\n```rust {2}\nlet a = 1;\nlet b = 2;\n```\n\n:::\n",
            layout,
            include_str!("../../../themes/base.css"),
        );
        let html = rendered.slides()[0].html();
        let css = rendered.css();

        assert!(html.contains(r#"class="slot-snippet""#), "{html}");
        assert!(html.contains("code-line-emphasis"), "{html}");
        assert!(
            css.contains(
                "pre:has(.code-line-emphasis, .code-range-emphasis)\n  .code-line:not(.code-line-emphasis):not(:has(.code-range-emphasis))"
            ),
            "{css}"
        );
        assert!(!css.contains(".slot-code .code-line"), "{css}");
        assert!(
            !css.contains(".slot-code:has(.code-line-emphasis)"),
            "{css}"
        );
    }

    #[test]
    fn x_card_only_render_keeps_issue_398_html_and_css_bytes() {
        let theme_css = ".theme { color: red; }\n";
        let rendered = render_checked_with_css(
            checked_deck_with_card_body(false, TEST_CARD_HTML),
            theme_css,
        );

        assert_eq!(
            rendered.slides()[0].html(),
            r#"<section data-slide-key="intro" class="peitho-slide"><h1><span class="slot-title">Intro</span></h1><div class="slot-body"><div class="peitho-embed-card"><article>card html</article></div></div></section>"#
        );
        assert_eq!(
            rendered.css(),
            format!("{}\n{theme_css}", EmbedCardAssets::builtin().css())
        );
    }

    #[test]
    fn render_slot_opens_x_embed_card_author_link_in_new_tab() {
        let document = OEmbedDocument {
            html: r#"<blockquote class="twitter-tweet"><p>hello</p>&mdash; A (@a) <a href="https://x.com/a/status/1">August 5, 2026</a></blockquote>"#.to_owned(),
            author_name: "A".to_owned(),
            url: "https://x.com/a/status/1".to_owned(),
        };
        let markup = build_embed_card_html(3, "https://x.com/a/status/1", &document).unwrap();
        let rendered = render_checked(checked_deck_with_card_body(false, markup.html));
        let html = rendered.slides()[0].html();
        let author = opening_tag(html, r#"<a class="peitho-embed-card__author""#);

        assert!(author.contains(r#"target="_blank""#), "{author}");
        assert!(author.contains(r#"rel="noopener noreferrer""#), "{author}");
    }

    #[test]
    fn render_generic_thumbnail_card_uses_only_resolved_src_and_author_permalink() {
        let fragment = resolved_generic_card(Some("assets/hashed-thumbnail.jpg"));

        let html = render_block_slot_with_annotations(
            "slot-body",
            Accepts::Blocks,
            &[fragment],
            off_body_render_context(false, &BTreeMap::new(), &Highlighter::defaults()),
            MeasureAnnotations::Off,
        )
        .unwrap();

        assert!(
            html.contains(r#"href="https://example.com/post?a=1&amp;b=2""#),
            "{html}"
        );
        assert!(html.contains(r#"rel="noopener noreferrer""#), "{html}");
        assert!(
            html.contains(r#"src="assets/hashed-thumbnail.jpg""#),
            "{html}"
        );
        assert!(html.contains(r#"alt="Title &amp; alt""#), "{html}");
        assert!(html.contains("Title &lt;safe&gt;"), "{html}");
        assert!(html.contains("Author &amp; Co"), "{html}");
        assert!(html.contains("Provider"), "{html}");
        assert!(html.contains(GENERIC_CARD_FULL_CAPTION_HTML), "{html}");
        assert!(
            !html.contains(
                r#"<span class="peitho-generic-embed-card__title">Title &lt;safe&gt;</span><span class="peitho-generic-embed-card__separator""#
            ),
            "{html}"
        );
        assert!(!html.contains("cdn.example.com"), "{html}");
        assert!(!html.contains(".peitho/embeds-cache"), "{html}");
        assert!(!html.contains("<iframe"), "{html}");
        assert!(!html.contains("<script"), "{html}");
    }

    #[test]
    fn render_slot_opens_generic_card_permalink_in_new_tab() {
        let rendered = render_checked(checked_deck_with_generic_card_body(false, false, false));
        let html = rendered.slides()[0].html();
        let permalink = opening_tag(html, r#"<a class="peitho-embed-card__permalink""#);

        assert!(permalink.contains(r#"target="_blank""#), "{permalink}");
        assert!(
            permalink.contains(r#"rel="noopener noreferrer""#),
            "{permalink}"
        );
    }

    #[test]
    fn render_generic_text_card_omits_img_but_keeps_caption_and_link() {
        let fragment = resolved_generic_card(None);

        let html = render_block_slot_with_annotations(
            "slot-body",
            Accepts::Blocks,
            &[fragment],
            off_body_render_context(false, &BTreeMap::new(), &Highlighter::defaults()),
            MeasureAnnotations::Off,
        )
        .unwrap();

        assert!(!html.contains("<img"), "{html}");
        assert!(html.contains("Title &lt;safe&gt;"), "{html}");
        assert!(html.contains("Author &amp; Co"), "{html}");
        assert!(html.contains("Provider"), "{html}");
        assert!(html.contains(GENERIC_CARD_FULL_CAPTION_HTML), "{html}");
        assert!(
            html.contains(r#"href="https://example.com/post?a=1&amp;b=2""#),
            "{html}"
        );
    }

    #[test]
    fn render_generic_thumbnail_card_with_title_only_omits_meta() {
        let fragment = resolved_generic_card_with_caption(
            Some("assets/hashed-thumbnail.jpg"),
            Some("Title only"),
            None,
            None,
        );

        let html = render_block_slot_with_annotations(
            "slot-body",
            Accepts::Blocks,
            &[fragment],
            off_body_render_context(false, &BTreeMap::new(), &Highlighter::defaults()),
            MeasureAnnotations::Off,
        )
        .unwrap();

        assert!(
            html.contains(
                r#"<span class="peitho-generic-embed-card__caption"><span class="peitho-generic-embed-card__title">Title only</span></span>"#
            ),
            "{html}"
        );
        assert!(!html.contains("peitho-generic-embed-card__meta"), "{html}");
        assert!(
            !html.contains("peitho-generic-embed-card__separator"),
            "{html}"
        );
    }

    #[test]
    fn render_generic_text_card_without_title_renders_meta_only() {
        let fragment = resolved_generic_card_with_caption(
            None,
            None,
            Some("Author &amp; Co"),
            Some("Provider"),
        );

        let html = render_block_slot_with_annotations(
            "slot-body",
            Accepts::Blocks,
            &[fragment],
            off_body_render_context(false, &BTreeMap::new(), &Highlighter::defaults()),
            MeasureAnnotations::Off,
        )
        .unwrap();

        assert!(
            html.contains(
                r#"<span class="peitho-generic-embed-card__caption"><span class="peitho-generic-embed-card__meta"><span class="peitho-generic-embed-card__author">Author &amp; Co</span><span class="peitho-generic-embed-card__separator" aria-hidden="true"> · </span><span class="peitho-generic-embed-card__provider">Provider</span></span></span>"#
            ),
            "{html}"
        );
        assert!(!html.contains("peitho-generic-embed-card__title"), "{html}");
    }

    #[test]
    fn render_generic_card_splices_between_markdown_runs() {
        let fragments = resolve_fragments(vec![
            SourceFragment::paragraph(3, "Before."),
            SourceFragment::generic_embed_card(
                5,
                None::<RawImagePath>,
                "Title",
                Some("Title".to_owned()),
                Some("Author".to_owned()),
                None,
                "https://example.com/post",
                "Title\nAuthor",
            ),
            SourceFragment::paragraph(7, "After."),
        ]);

        let html = render_block_slot_with_annotations(
            "slot-body",
            Accepts::Blocks,
            &fragments,
            off_body_render_context(false, &BTreeMap::new(), &Highlighter::defaults()),
            MeasureAnnotations::Off,
        )
        .unwrap();

        let before = html.find("<p>Before.</p>").unwrap();
        let card = html.find("peitho-generic-embed-card").unwrap();
        let after = html.find("<p>After.</p>").unwrap();
        assert!(before < card && card < after, "{html}");
    }

    #[test]
    fn render_revealed_generic_card_stamps_outer_wrapper() {
        let raw = SourceFragment::generic_embed_card(
            5,
            None::<RawImagePath>,
            "Title",
            Some("Title".to_owned()),
            Some("Author".to_owned()),
            None,
            "https://example.com/post",
            "Title\nAuthor",
        )
        .with_reveal_span(RevealSpan { start: 3, len: 1 });
        let fragment = raw
            .try_map_image_src(|raw| -> Result<ResolvedImagePath> {
                Ok(ResolvedImagePath::from_string(raw.as_str().to_owned()))
            })
            .unwrap();

        let html = render_block_slot_with_annotations(
            "slot-body",
            Accepts::Blocks,
            &[fragment],
            off_body_render_context(false, &BTreeMap::new(), &Highlighter::defaults()),
            MeasureAnnotations::Off,
        )
        .unwrap();

        assert!(
            html.contains(r#"<div class="peitho-embed-card" data-reveal-step="3">"#),
            "{html}"
        );
        assert!(html.contains("peitho-generic-embed-card"), "{html}");
    }

    #[test]
    fn generic_card_css_is_conditional_and_follows_base_card_css() {
        let theme_css = ".theme { color: red; }\n";
        let generic = render_checked_with_css(
            checked_deck_with_generic_card_body(false, false, false),
            theme_css,
        );
        let plain = render_checked_deck_with_layout_and_css(
            "# Intro\n\nBody",
            title_body_layout(),
            theme_css,
        );
        let base = EmbedCardAssets::builtin().css();
        let supplement = crate::embed_card::generic_embed_card_css();

        assert_eq!(generic.css(), format!("{base}\n{supplement}\n{theme_css}"));
        assert_eq!(generic.css().matches(base).count(), 1);
        assert_eq!(generic.css().matches(supplement).count(), 1);
        assert_eq!(plain.css(), theme_css);
        for variable in [
            "--peitho-embed-card-color",
            "--peitho-embed-card-background",
            "--peitho-embed-card-border-color",
            "--peitho-embed-card-link-color",
            "--peitho-embed-card-muted-color",
            "--peitho-embed-card-font-family",
        ] {
            assert!(supplement.contains(variable), "missing {variable}");
        }
        assert!(
            supplement.contains(".peitho-generic-embed-card__title {\n  display: block;"),
            "{supplement}"
        );
        assert!(
            supplement.contains(
                ".peitho-generic-embed-card__meta {\n  display: block;\n  color: var(--peitho-embed-card-muted-color, currentColor);\n}"
            ),
            "{supplement}"
        );
        assert!(!supplement.contains("url("));
        assert!(!supplement.contains("@font-face"));
    }

    #[test]
    fn math_x_and_generic_css_order_keeps_theme_last() {
        let theme_css = ".theme { color: rebeccapurple; }\n";
        let rendered = render_checked_with_css(
            checked_deck_with_generic_card_body(true, true, true),
            theme_css,
        );

        assert_eq!(
            rendered.css(),
            format!(
                "{}\n{}\n{}\n{}\n{theme_css}",
                MathAssets::katex().css(),
                EmbedCardAssets::builtin().css(),
                crate::embed_card::generic_embed_card_css(),
                code_emphasis_css(),
            )
        );
    }

    #[test]
    fn decks_without_generic_cards_keep_existing_css_bytes() {
        let theme_css = ".theme { color: red; }\n";
        let x = render_checked_with_css(
            checked_deck_with_card_body(false, TEST_CARD_HTML),
            theme_css,
        );
        let math = render_checked_with_css(checked_deck_with_math_body(), theme_css);
        let plain = render_checked_deck_with_layout_and_css(
            "# Intro\n\nBody",
            title_body_layout(),
            theme_css,
        );
        let stepped = render_checked_deck_with_layout_and_css(
            "# Intro\n\n```rust {1|2}\nlet a = 1;\nlet b = 2;\n```\n",
            title_body_code_layout(),
            theme_css,
        );

        assert_eq!(
            x.css(),
            format!("{}\n{theme_css}", EmbedCardAssets::builtin().css())
        );
        assert_eq!(
            math.css(),
            format!("{}\n{theme_css}", MathAssets::katex().css())
        );
        assert_eq!(plain.css(), theme_css);
        assert_eq!(stepped.css(), theme_css);
    }

    #[test]
    fn rendered_deck_with_math_and_card_keeps_theme_last() {
        let theme_css = ".theme { color: rebeccapurple; }\n";
        let rendered =
            render_checked_with_css(checked_deck_with_card_body(true, TEST_CARD_HTML), theme_css);

        assert_eq!(
            rendered.css(),
            format!(
                "{}\n{}\n{theme_css}",
                MathAssets::katex().css(),
                EmbedCardAssets::builtin().css()
            )
        );
        assert!(rendered.math_assets().is_some());
    }

    #[test]
    fn render_deck_without_embed_cards_keeps_existing_bytes() {
        let theme_css = ".theme { color: red; }\n";
        let plain = render_checked_deck_with_layout_and_css(
            "# Intro\n\nBody",
            title_body_layout(),
            theme_css,
        );
        let math = render_checked_with_css(checked_deck_with_math_body(), theme_css);
        let screenshot = render_checked_screenshot_with_css(theme_css);

        assert_eq!(
            plain.slides()[0].html(),
            r#"<section data-slide-key="intro" class="peitho-slide"><h1><span class="slot-title">Intro</span></h1><div class="slot-body"><p>Body</p>
</div></section>"#
        );
        assert!(!plain.slides()[0].html().contains("data-empty-slots"));
        assert_eq!(plain.css(), theme_css);
        assert_eq!(
            math.slides()[0].html(),
            r#"<section data-slide-key="intro" class="peitho-slide"><h1><span class="slot-title">Intro</span></h1><div class="slot-body"><div class="peitho-math"><span class="katex-display">math html</span></div></div></section>"#
        );
        assert_eq!(
            math.css(),
            format!("{}\n{theme_css}", MathAssets::katex().css())
        );
        assert_eq!(
            screenshot.slides()[0].html(),
            r#"<section data-slide-key="tweet" class="peitho-slide"><div class="slot-hero"><img src="assets/embed.png" alt="X post by @a"></div></section>"#
        );
        assert_eq!(screenshot.css(), theme_css);
    }

    #[test]
    fn renders_empty_optional_slot_as_no_slot_markup() {
        let markdown = "# Architecture\n\nBody without code.";
        let layout = parse_layout(
            "title-body-code",
            r#"<section class="slide">
  <h1><slot name="title" accepts="inline" arity="1"></slot></h1>
  <div class="body"><slot name="body" accepts="blocks" arity="0..*"></slot></div>
  <figure class="code"><slot name="code" accepts="code" arity="0..1"></slot></figure>
</section>"#,
        )
        .unwrap();
        let checked = check_deck(
            map_by_convention(
                parse_markdown(markdown, &crate::highlight::Highlighter::defaults()).unwrap(),
                &layout,
            )
            .unwrap(),
        )
        .unwrap();

        let rendered = render_checked(checked);
        let html = rendered.slides()[0].html();

        assert!(html.contains(r#"<figure class="code"></figure>"#));
        assert!(!html.contains(r#"class="slot-code""#));
    }

    #[test]
    fn renders_one_empty_slot_on_slide_root() {
        let rendered = render_checked_deck_with_layout(
            "<!-- {\"key\":\"empty-quote\"} -->\n# Architecture",
            title_quote_layout(),
        );
        let html = rendered.slides()[0].html();

        assert!(html.contains(r#"data-empty-slots="quote""#), "{html}");
        assert!(!html.contains(r#"data-empty-slots="title""#), "{html}");
    }

    #[test]
    fn renders_all_empty_slots_on_slide_root() {
        let layout = parse_layout(
            "title-quote-aside",
            r#"<section>
  <h1><slot name="title" accepts="inline" arity="1"></slot></h1>
  <blockquote><slot name="quote" accepts="blocks" arity="0..1"></slot></blockquote>
  <aside><slot name="aside" accepts="blocks" arity="0..1"></slot></aside>
</section>"#,
        )
        .unwrap();

        let rendered = render_checked_deck_with_layout("# Architecture", layout);
        let html = rendered.slides()[0].html();

        assert!(html.contains(r#"data-empty-slots="aside quote""#), "{html}");
    }

    #[test]
    fn empty_slot_state_preserves_slide_key_and_class_stamping() {
        let rendered = render_checked_deck_with_layout(
            "<!-- {\"key\":\"arch-1\"} -->\n# Architecture",
            title_quote_layout(),
        );
        let html = rendered.slides()[0].html();

        assert!(html.contains(r#"data-slide-key="arch-1""#), "{html}");
        assert!(html.contains(r#"class="feature peitho-slide""#), "{html}");
    }

    #[test]
    fn untagged_code_slot_trims_trailing_newline_like_highlighted_code() {
        let markdown = "```\nlet value = 1;\n```";
        let layout = parse_layout(
            "code-only",
            r#"<section><slot name="code" accepts="code" arity="1"></slot></section>"#,
        )
        .unwrap();
        let checked = check_deck(
            map_by_convention(
                parse_markdown(markdown, &crate::highlight::Highlighter::defaults()).unwrap(),
                &layout,
            )
            .unwrap(),
        )
        .unwrap();

        let rendered = render_checked(checked);
        let html = rendered.slides()[0].html();

        assert!(html.contains(r#"<pre class="slot-code"><code>let value = 1;</code></pre>"#));
        assert!(!html.contains("let value = 1;\n</code>"));
    }

    #[test]
    fn renders_inline_markup_in_heading_slot() {
        let markdown = "# **Architecture** `Phase` [docs](https://example.com)";
        let layout = parse_layout(
            "title-only",
            r#"<section><h1><slot name="title" accepts="inline" arity="1"></slot></h1></section>"#,
        )
        .unwrap();
        let checked = check_deck(
            map_by_convention(
                parse_markdown(markdown, &crate::highlight::Highlighter::defaults()).unwrap(),
                &layout,
            )
            .unwrap(),
        )
        .unwrap();

        let rendered = render_checked(checked);
        let html = rendered.slides()[0].html();

        assert!(html.contains("<strong>Architecture</strong>"));
        assert!(html.contains("<code>Phase</code>"));
        assert!(html
            .contains(r#"<a href="https://example.com" target="_blank" rel="noopener">docs</a>"#));
        assert!(!html.contains("<p><strong>Architecture</strong>"));
    }

    #[test]
    fn renders_strikethrough_in_heading_and_derives_key_from_text() {
        let rendered = render_checked_deck("# ~~Obsolete~~ Architecture");
        let slide = &rendered.slides()[0];

        assert_eq!(slide.key().as_str(), "obsolete-architecture");
        assert!(
            slide.html().contains("<del>Obsolete</del> Architecture"),
            "{}",
            slide.html()
        );
        assert!(!slide.html().contains("~~Obsolete~~"), "{}", slide.html());
    }

    #[test]
    fn renders_image_with_resolved_src_and_escaped_alt() {
        let html = render_image_slot_html(
            "image",
            vec![SourceFragment::image(
                3,
                "<Diagram>, \"Notes\" & emoji 🎉",
                ResolvedImagePath::from_string("assets/xxx.png".to_owned()),
            )],
        );

        assert!(html.contains(
            r#"<div class="slot-image"><img src="assets/xxx.png" alt="&lt;Diagram&gt;, &quot;Notes&quot; &amp; emoji 🎉"></div>"#
        ));
    }

    #[test]
    fn renders_image_slot_class_matches_slot_name() {
        let html = render_image_slot_html(
            "hero",
            vec![SourceFragment::image(
                3,
                "Hero image",
                ResolvedImagePath::from_string("assets/hero.png".to_owned()),
            )],
        );

        assert!(html.contains(
            r#"<div class="slot-hero"><img src="assets/hero.png" alt="Hero image"></div>"#
        ));
        assert!(!html.contains(r#"<div class="slot-image">"#));
    }

    #[test]
    fn renders_multiple_images_in_single_image_slot_wrapper() {
        let html = render_image_slot_html(
            "image",
            vec![
                SourceFragment::image(
                    3,
                    "First image",
                    ResolvedImagePath::from_string("assets/first.png".to_owned()),
                ),
                SourceFragment::image(
                    4,
                    "Second image",
                    ResolvedImagePath::from_string("assets/second.png".to_owned()),
                ),
            ],
        );

        assert_eq!(html.matches(r#"<div class="slot-image">"#).count(), 1);
        assert_eq!(html.matches("<img ").count(), 2);
        assert!(html.contains(
            r#"<div class="slot-image"><img src="assets/first.png" alt="First image">
<img src="assets/second.png" alt="Second image"></div>"#
        ));
    }

    #[test]
    fn renders_empty_image_slot_without_slot_image_wrapper() {
        let html = render_image_slot_html("image", Vec::new());

        assert!(!html.contains(r#"class="slot-image""#));
        assert!(!html.contains("<img "));
    }

    #[test]
    fn renders_setext_and_atx_closing_hash_headings_as_inline_html() {
        let layout = parse_layout(
            "title-only",
            r#"<section><h1><slot name="title" accepts="inline" arity="1"></slot></h1></section>"#,
        )
        .unwrap();

        let setext = check_deck(
            map_by_convention(
                parse_markdown(
                    "**Architecture** `Phase`\n====",
                    &crate::highlight::Highlighter::defaults(),
                )
                .unwrap(),
                &layout,
            )
            .unwrap(),
        )
        .unwrap();
        let setext_html = render_checked(setext).slides()[0].html().to_owned();
        assert!(setext_html.contains("<strong>Architecture</strong>"));
        assert!(setext_html.contains("<code>Phase</code>"));
        assert!(!setext_html.contains(r#"<span class="slot-title"><h1>"#));

        let atx = check_deck(
            map_by_convention(
                parse_markdown(
                    "# Architecture #",
                    &crate::highlight::Highlighter::defaults(),
                )
                .unwrap(),
                &layout,
            )
            .unwrap(),
        )
        .unwrap();
        let atx_html = render_checked(atx).slides()[0].html().to_owned();
        assert!(atx_html.contains(r#"<span class="slot-title">Architecture</span>"#));
        assert!(!atx_html.contains("Architecture #"));
    }

    #[test]
    fn renders_heading_paragraph_and_list_in_blocks_slot_as_block_html() {
        let markdown = r#"# Title

::: {slot=left}

## Block Heading

Paragraph after heading.

- First
- Second

:::
"#;
        let layout = parse_layout(
            "two-column",
            r#"<section>
  <h1><slot name="title" accepts="inline" arity="1"></slot></h1>
  <slot name="left" accepts="blocks" arity="1..*"></slot>
</section>"#,
        )
        .unwrap();
        let checked = check_deck(
            map_by_convention(
                parse_markdown(markdown, &crate::highlight::Highlighter::defaults()).unwrap(),
                &layout,
            )
            .unwrap(),
        )
        .unwrap();

        let rendered = render_checked(checked);
        let html = rendered.slides()[0].html();

        assert!(html.contains(r#"<div class="slot-left">"#));
        assert!(html.contains("<h2>Block Heading</h2>"));
        assert!(html.contains("<p>Paragraph after heading.</p>"));
        assert!(html.contains("<ul>"));
        assert!(html.contains("<li>First</li>"));
        assert!(html.contains("<li>Second</li>"));
        assert!(!html.contains(r#"<span class="slot-left">"#));
    }

    #[test]
    fn rendered_slides_have_manifest_fragment_sources() {
        let rendered = render_checked_deck("# Intro\n\n---\n# Details");

        assert_eq!(rendered.slides()[0].src(), "slides/000-intro.html");
        assert_eq!(rendered.slides()[1].src(), "slides/001-details.html");
    }

    #[test]
    fn deck_settings_survive_all_typestate_transitions() {
        let layout = parse_layout(
            "title-only",
            r#"<section><slot name="title" accepts="inline" arity="1"></slot></section>"#,
        )
        .unwrap();
        let parsed = parse_markdown(
            "---\ntime: 15m\npublic_reveal: steps\nlayouts: ./layouts\ncss: ./css\nsyntaxes: ./syntaxes\n---\n# Intro",
            &crate::highlight::Highlighter::defaults(),
        )
        .unwrap();
        let mapped = map_by_convention(parsed, &layout).unwrap();
        let checked = check_deck(mapped).unwrap();
        let rendered = render_checked(checked);

        assert_eq!(
            rendered
                .settings()
                .planned_time()
                .map(PlannedTime::as_millis),
            Some(900_000)
        );
        assert_eq!(
            rendered.settings().layouts().map(|path| path.as_path()),
            Some(std::path::Path::new("./layouts"))
        );
        assert_eq!(
            rendered.settings().css().map(|path| path.as_path()),
            Some(std::path::Path::new("./css"))
        );
        assert_eq!(
            rendered.settings().syntaxes().map(|path| path.as_path()),
            Some(std::path::Path::new("./syntaxes"))
        );
        assert_eq!(rendered.settings().public_reveal(), PublicReveal::Steps);
    }

    #[test]
    fn distribution_index_embeds_typed_viewer_config() {
        let final_html = render_distribution_index(
            AspectRatio::Ratio16To9,
            &DeckLang::default(),
            PublicReveal::Final,
        );
        let steps_html = render_distribution_index(
            AspectRatio::Ratio16To9,
            &DeckLang::default(),
            PublicReveal::Steps,
        );

        assert!(final_html.contains(r#"const viewerConfig = {"walkRevealSteps":false};"#));
        assert!(steps_html.contains(r#"const viewerConfig = {"walkRevealSteps":true};"#));
        assert_eq!(final_html.matches(DISTRIBUTION_VIEWER_JS).count(), 1);
        assert_eq!(steps_html.matches(DISTRIBUTION_VIEWER_JS).count(), 1);
    }

    #[test]
    fn distribution_index_wires_one_viewer_bootstrap() {
        let html = render_distribution_index(
            AspectRatio::Ratio16To9,
            &DeckLang::default(),
            PublicReveal::Steps,
        );
        let bootstrap = html.split_once(DISTRIBUTION_VIEWER_JS).unwrap().1;

        assert_eq!(html.matches("<script>").count(), 1);
        assert_eq!(html.matches(DISTRIBUTION_VIEWER_JS).count(), 1);
        assert!(bootstrap.contains("PeithoViewer.createViewerNavigator({"));
        assert!(bootstrap.contains("PeithoViewer.readViewerPosition("));
        assert!(bootstrap.contains("PeithoViewer.writeViewerPosition("));
        assert!(bootstrap.contains("history.replaceState"));
        assert!(!bootstrap.contains("history.pushState"));
        assert!(bootstrap.contains("PeithoViewer.applyStepState("));
        assert_eq!(
            bootstrap
                .matches("PeithoViewer.createStepStateStyle(document)")
                .count(),
            1,
        );
        assert!(!bootstrap.contains("function parsePositiveInt"));
        assert!(!bootstrap.contains("resolveStepTarget("));
    }

    #[test]
    fn distribution_index_uses_one_slide_canvas_without_shell_bundle() {
        let html = render_distribution_index(
            AspectRatio::Ratio16To9,
            &DeckLang::default(),
            PublicReveal::Final,
        );

        assert!(html.contains(r#"<link rel="stylesheet" href="peitho.css">"#));
        assert!(html.contains(r#"id="peitho-canvas""#));
        assert!(html.contains("--peitho-canvas-width: 1280px;"));
        assert!(html.contains("--peitho-canvas-height: 720px;"));
        assert!(html.contains("width: 1280px; height: 720px;"));
        assert!(html.contains(
            "html, body { margin: 0; width: 100%; height: 100%; background: #000; overflow: hidden; touch-action: pan-y; }"
        ));
        assert!(html.contains(
            "#peitho-slides { position: fixed; inset: 0; overflow: hidden; background: #000; touch-action: pan-y; }"
        ));
        assert!(html.contains("const CANVAS_WIDTH = 1280"));
        assert!(html.contains("const CANVAS_HEIGHT = 720"));
        assert!(html.contains("function resizeCanvas()"));
        assert!(html.contains("function showPosition(position)"));
        assert!(html.contains("document.addEventListener('keydown'"));
        assert!(html.contains("document.addEventListener('click'"));
        assert!(html.contains("__swipeState"));
        assert!(html.contains("document.addEventListener('touchstart'"));
        assert!(html.contains("fetchOk('manifest.json')"));
        assert!(html.contains("fetchOk(slide.src)"));
        assert!(html.contains("response.ok"));
        assert!(!html.contains("shell.js"));
        assert!(!html.contains("installPresentationControls"));
        assert!(!html.contains("data-slide-key="));
    }

    #[test]
    fn distribution_index_viewer_bundle_cannot_change_script_tokenizer_state() {
        let lowercase = DISTRIBUTION_VIEWER_JS.to_ascii_lowercase();

        for forbidden in ["</script", "<!--", "<script"] {
            assert!(
                !lowercase.contains(forbidden),
                "viewer bundle contains forbidden script-data marker {forbidden:?}"
            );
        }
    }

    #[test]
    fn distribution_index_viewer_bundle_excludes_shell_runtime() {
        for forbidden in [
            "peitho:navigate",
            "/sync",
            "notes.json",
            "mountPresentShell",
        ] {
            assert!(
                !DISTRIBUTION_VIEWER_JS.contains(forbidden),
                "viewer bundle contains shell runtime marker {forbidden:?}"
            );
        }
    }

    #[test]
    fn distribution_index_scopes_bundle_and_viewer_code_in_one_iife() {
        let html = render_distribution_index(
            AspectRatio::Ratio16To9,
            &DeckLang::default(),
            PublicReveal::Final,
        );

        assert_eq!(html.matches(DISTRIBUTION_VIEWER_JS).count(), 1);
        assert_eq!(html.matches("<script>").count(), 1);
        let script_body = html
            .split_once("  <script>\n")
            .unwrap()
            .1
            .split_once("\n  </script>")
            .unwrap();
        let scoped_body = script_body
            .0
            .strip_prefix("(() => {\n")
            .unwrap()
            .strip_suffix("\n})();")
            .unwrap();
        let bundle_index = scoped_body.find(DISTRIBUTION_VIEWER_JS).unwrap();
        let viewer_index = scoped_body.find("const CANVAS_WIDTH = 1280;").unwrap();

        assert!(bundle_index < viewer_index);
        assert!(scoped_body.contains("let slides = [];"));
        assert!(scoped_body.contains("function showPosition(position)"));
    }

    #[test]
    fn distribution_index_rehydrates_then_announces_each_injected_slide() {
        let html = render_distribution_index(
            AspectRatio::Ratio16To9,
            &DeckLang::default(),
            PublicReveal::Final,
        );
        let show_position = html
            .split_once("function showPosition(position)")
            .unwrap()
            .1
            .split_once("function navigate(to)")
            .unwrap()
            .0;

        let inner_html_index = show_position
            .find("canvas.innerHTML = slides[next.index].html;")
            .unwrap();
        let sections_index = show_position
            .find("const sections = Array.from(canvas.querySelectorAll('.peitho-slide'));")
            .unwrap_or_else(|| {
                show_position
                    .find("sections = Array.from(canvas.querySelectorAll('.peitho-slide'));")
                    .unwrap()
            });
        let drop_index = show_position
            .find("PeithoViewer.dropDisconnectedShadowMounted(window);")
            .unwrap();
        let execute_index = show_position
            .find("PeithoViewer.executeInlineScripts(canvas, document);")
            .unwrap();
        let apply_index = show_position
            .find("PeithoViewer.applyStepState(canvas, next.step);")
            .unwrap();
        let key_index = show_position
            .find("const key = slides[next.index].key;")
            .unwrap();
        let slide_index = show_position
            .find("const slideIndex = slides[next.index].index;")
            .unwrap();
        let announce_loop_index = show_position
            .find("for (const section of sections)")
            .unwrap();
        let connected_index = show_position
            .find("if (!section.isConnected) continue;")
            .unwrap();
        let announce_index = show_position
            .find("PeithoViewer.announceShadowMounted(")
            .unwrap();

        assert!(inner_html_index < sections_index);
        assert!(inner_html_index < key_index);
        assert!(inner_html_index < slide_index);
        assert!(inner_html_index < drop_index);
        assert!(sections_index < execute_index);
        assert!(drop_index < execute_index);
        assert!(execute_index < apply_index);
        assert!(apply_index < key_index);
        assert!(apply_index < slide_index);
        assert!(key_index < announce_loop_index);
        assert!(slide_index < announce_loop_index);
        assert!(apply_index < announce_loop_index);
        assert!(announce_loop_index < connected_index);
        assert!(connected_index < announce_index);
        assert!(execute_index < announce_index);
        assert!(show_position.contains("{ root: section, key, index: slideIndex }"));
        assert!(!show_position.contains("section.dataset.slide"));
        assert!(!show_position.contains("typeof slides[next.index].index"));
        assert!(!show_position.contains("showError("));
        assert!(html.contains("index: slide.index"));
        assert!(html.contains("key: slide.key"));
        assert!(html.contains("revealSteps: slide.revealSteps"));
        assert!(!html.contains("skip: slide.skip"));
        assert!(DISTRIBUTION_VIEWER_JS.contains("(function () {\n"));
        assert!(DISTRIBUTION_VIEWER_JS.contains("hasAttribute(\"src\")"));
        assert!(DISTRIBUTION_VIEWER_JS.contains("text/javascript"));
    }

    #[test]
    fn distribution_index_creates_backlog_before_showing_the_first_slide() {
        let html = render_distribution_index(
            AspectRatio::Ratio16To9,
            &DeckLang::default(),
            PublicReveal::Final,
        );

        let backlog_index = html
            .find("PeithoViewer.shadowMountedBacklog(window);")
            .unwrap();
        let first_show_index = html
            .find("showPosition(\n          PeithoViewer.readViewerPosition(")
            .unwrap();
        assert!(backlog_index < first_show_index);
    }

    #[test]
    fn distribution_index_click_navigation_ignores_selection_gestures() {
        let html = render_distribution_index(
            AspectRatio::Ratio16To9,
            &DeckLang::default(),
            PublicReveal::Final,
        );

        assert!(html.contains("window.getSelection()"));
        assert!(html.contains("__clickStart"));
        assert!(html.contains("Math.hypot(event.clientX - start.x"));
        assert!(html.contains("return selection !== null && !selection.isCollapsed"));
    }

    #[test]
    fn distribution_index_click_navigation_ignores_interactive_targets() {
        let html = render_distribution_index(
            AspectRatio::Ratio16To9,
            &DeckLang::default(),
            PublicReveal::Final,
        );

        assert!(html.contains("if (PeithoViewer.pointerBelongsToTarget(event)) return true;"));
    }

    #[test]
    fn distribution_index_navigation_defers_to_interactive_slide_content() {
        let html = render_distribution_index(
            AspectRatio::Ratio16To9,
            &DeckLang::default(),
            PublicReveal::Final,
        );
        let keydown = html
            .split_once("document.addEventListener('keydown'")
            .unwrap()
            .1
            .split_once("// Click-selection guard")
            .unwrap()
            .0;
        let click_guard = html
            .split_once("function shouldIgnoreNavigationClick(event)")
            .unwrap()
            .1
            .split_once("document.addEventListener('click'")
            .unwrap()
            .0;
        let touchstart = html
            .split_once("document.addEventListener('touchstart'")
            .unwrap()
            .1
            .split_once("document.addEventListener('touchend'")
            .unwrap()
            .0;

        assert!(keydown.contains("PeithoViewer.keyBelongsToTarget(event)"));
        assert!(click_guard.contains("PeithoViewer.pointerBelongsToTarget(event)"));
        assert!(touchstart.contains("PeithoViewer.pointerBelongsToTarget(event)"));
    }

    #[test]
    fn distribution_index_url_deep_link_leaves_present_and_presenter_alone() {
        let present_html = render_present_index(AspectRatio::Ratio16To9, &DeckLang::default());
        let presenter_html = render_presenter_index(AspectRatio::Ratio16To9, &DeckLang::default());

        assert!(!present_html.contains("?slide="));
        assert!(!present_html.contains("URLSearchParams"));
        assert!(!presenter_html.contains("?slide="));
        assert!(!presenter_html.contains("URLSearchParams"));
    }

    #[test]
    fn distribution_index_uses_deck_aspect_ratio_canvas_dimensions() {
        let html = render_distribution_index(
            AspectRatio::Ratio4To3,
            &DeckLang::default(),
            PublicReveal::Final,
        );

        assert!(html.contains("--peitho-canvas-width: 960px;"));
        assert!(html.contains("--peitho-canvas-height: 720px;"));
        assert!(html.contains("width: 960px; height: 720px;"));
        assert!(html.contains("const CANVAS_WIDTH = 960"));
        assert!(html.contains("const CANVAS_HEIGHT = 720"));
    }

    #[test]
    fn present_index_mounts_shell_controls_keyboard_sync_and_notes() {
        let html = render_present_index(AspectRatio::Ratio16To9, &DeckLang::default());

        assert!(html.contains(r#"<main id="peitho-present-root"></main>"#));
        assert!(html.contains(
            "html, body { margin: 0; width: 100%; height: 100%; background: #000; overflow: hidden; touch-action: pan-y; }"
        ));
        assert!(html.contains(
            "#peitho-present-root { position: fixed; inset: 0; overflow: hidden; background: #000; touch-action: pan-y; }"
        ));
        assert!(html.contains("installPresentationControls"));
        assert!(html.contains("installCanvasClickNavigation"));
        assert!(html.contains("installSwipeNavigation"));
        assert!(html.contains("installFullscreenShortcut"));
        assert!(html.contains("installCloseOnEscape(window)"));
        assert!(html.contains("fetchOk('notes.json')"));
        assert!(html.contains("await peitho.mountPresentShell({ root })"));
        assert!(html.contains("if (shell.manifest) document.title = shell.manifest.title;"));
        assert!(html.contains("typeof shell.adoptTimerState !== 'function'"));
        assert!(html.contains(
            r#""shell bundle does not provide adoptTimerState; run npm run build or provide a current --shell bundle""#
        ));
        assert!(html.contains("installKeyboardNavigation(window)"));
        assert!(html.contains("peitho.installSyncBridge("));
        assert!(html.contains("adoptTimerState: (state) => shell.adoptTimerState(state)"));
        assert!(html.contains("typeof peitho.installSwapShortcut === 'function'"));
        assert!(html.contains("config != null && config.presenterOpen"));
        assert!(html.contains("peitho.installSwapShortcut(window)"));
        assert!(html.contains(
            r#""shell bundle does not provide installSwapShortcut; display swap disabled""#
        ));
        assert!(html.contains(r#"data-peitho-action="close""#));
        let controls_index = html
            .find("peitho.installPresentationControls({ root, window, document })")
            .unwrap();
        let mount_index = html
            .find("await peitho.mountPresentShell({ root })")
            .unwrap();
        let sync_index = html.find("peitho.installSyncBridge(").unwrap();
        let swap_index = html.find("peitho.installSwapShortcut(window)").unwrap();
        assert!(controls_index < mount_index);
        assert!(mount_index < sync_index);
        assert!(sync_index < swap_index);
        assert!(!html.contains("peitho-presenter-link"));
        assert!(!html.contains(">Presenter view</a>"));
        assert!(!html.contains("fetchOk(slide.src)"));
    }

    #[test]
    fn present_index_fetches_present_config_and_mounts_time_tracker_conditionally() {
        let html = render_present_index(AspectRatio::Ratio16To9, &DeckLang::default());

        assert!(html.contains("import * as peitho from './shell.js';"));
        assert!(html.contains("fetchOk('present.json')"));
        assert!(html.contains("typeof peitho.installTimeTracker === 'function'"));
        assert!(html.contains("peitho.installTimeTracker"));
        assert!(html.contains("!config.presenterOpen"));
        assert!(html.contains("rawPlannedDurationMs = shell.manifest?.plannedDurationMs ?? null"));
        assert!(html.contains("peitho.isValidDurationMs(rawPlannedDurationMs)"));
        assert!(html.contains(r#""Invalid plannedDurationMs in manifest.json""#));
        assert!(html.contains(
            r#""shell bundle does not provide installTimeTracker; time tracker disabled""#
        ));
        assert!(html.contains(r#"const configPromise = fetchOk('present.json')"#));
        assert!(html
            .contains(r#""failed to load present.json; time tracker and display swap disabled""#));
        assert!(html.contains("variant: 'present'"));
        assert!(html.contains(".peitho-time-tracker"));
        assert!(html.contains("z-index: 5"));
        assert!(!html.contains("transform: translateX(-50%)"));
        assert!(html.contains("transition: left 120ms linear, transform 120ms linear"));
        assert!(html.contains(concat!(
            r#".peitho-time-tracker [data-peitho-marker="rabbit"],"#,
            "\n",
            r#"    .peitho-time-tracker [data-peitho-marker="turtle"] { bottom: 8px; }"#
        )));
        assert!(!html.contains(r#"[data-peitho-marker="rabbit"] { bottom: 20px; }"#));
        assert!(!html.contains(r#"[data-peitho-marker="turtle"] { bottom: 2px; }"#));
        assert!(!html.contains(r#"[data-peitho-time-tracker="presenter"]"#));
        let mount_index = html
            .find("await peitho.mountPresentShell({ root })")
            .unwrap();
        let sync_index = html.find("peitho.installSyncBridge(").unwrap();
        let config_fetch_index = html
            .find("const configPromise = fetchOk('present.json')")
            .unwrap();
        let config_await_index = html.find("const config = await configPromise").unwrap();
        assert!(config_fetch_index < mount_index);
        assert!(mount_index < sync_index);
        assert!(sync_index < config_await_index);
    }

    #[test]
    fn remote_index_mounts_remote_bundle_with_feature_detection_and_canvas_tokens() {
        let html = render_remote_index(AspectRatio::Ratio4To3);

        assert!(html.contains(
            r#"<meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover">"#
        ));
        assert!(html.contains(r#"<meta name="apple-mobile-web-app-capable" content="yes">"#));
        assert!(html.contains(r#"<meta name="mobile-web-app-capable" content="yes">"#));
        assert!(html.contains(
            r#"<meta name="apple-mobile-web-app-status-bar-style" content="black-translucent">"#
        ));
        assert!(
            html.contains(r#"<meta name="apple-mobile-web-app-title" content="Peitho Remote">"#)
        );
        assert!(html.contains(r#"<link rel="manifest" href="remote.webmanifest">"#));
        assert!(html.contains(r#"<link rel="apple-touch-icon" href="remote-icon.png">"#));
        assert!(html.contains("--peitho-canvas-width: 960px;"));
        assert!(html.contains("--peitho-canvas-height: 720px;"));
        assert!(html.contains("--peitho-canvas-aspect: 4 / 3;"));
        assert!(html.contains("100svh"));
        assert!(html.contains(
            "html, body { margin: 0; height: 100%; background: #101216; color: #f5f7fb; }"
        ));
        assert!(html
            .contains("body { height: 100vh; height: 100svh; height: 100dvh; overflow: hidden; }"));
        assert!(html.contains("padding-top: calc(14px + env(safe-area-inset-top, 0px));"));
        assert!(html.contains("#peitho-remote-root { height: 100vh; height: 100svh; height: 100dvh; display: flex; flex-direction: column; gap: 12px; padding: 14px 14px 8px;"));
        assert!(html.contains("padding-bottom: calc(8px + env(safe-area-inset-bottom, 0px));"));
        assert!(html.contains(".peitho-remote-preview { position: relative; aspect-ratio: var(--peitho-canvas-aspect); border-radius: 10px; border: 1px solid #2a3240; background: #fff; overflow: hidden; flex: 0 1 auto; min-height: 0;"));
        assert!(html.contains(".peitho-remote-preview[data-peitho-pointer-mode=\"pointer\"] { cursor: crosshair; touch-action: none; }"));
        assert!(html.contains(
            ".peitho-remote-titlebar, .peitho-remote-chase, .peitho-remote-pace, .peitho-remote-pointer-mode { flex: none; }"
        ));
        assert!(html.contains(
            ".peitho-remote-title { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-size: 16px; font-weight: 700;"
        ));
        assert!(html.contains(".peitho-remote-chase { position: relative; height: 34px;"));
        assert!(html.contains(".peitho-remote-chase { position: relative; height: 34px; overflow: visible; touch-action: none; }"));
        assert!(html.contains(
            ".peitho-remote-chase::before { content: \"\"; position: absolute; inset: -10px 0; }"
        ));
        assert!(html.contains(".peitho-remote[data-peitho-scrubbing=\"true\"] .peitho-remote-chase-marker { transition: none; }"));
        assert!(html.contains(".peitho-remote[data-peitho-scrubbing=\"true\"] [data-peitho-remote=\"marker-rabbit\"] { font-size: 24px; }"));
        assert!(html.contains(".peitho-remote[data-peitho-scrubbing=\"true\"] .peitho-remote-counter { color: #38bdf8; }"));
        assert!(html.contains(".peitho-remote-chase[data-peitho-chase=\"slide\"] { height: 6px;"));
        assert!(html.contains(".peitho-remote-chase-track { position: absolute; left: 0; right: 0; bottom: 0; height: 6px; border-radius: 999px; background: #232935;"));
        assert!(html.contains(".peitho-remote-chase-fill { position: absolute; inset: 0 auto 0 0; width: 0%; border-radius: inherit; background: #38bdf8;"));
        assert!(html.contains(".peitho-remote-chase[data-peitho-chase=\"time\"] .peitho-remote-chase-fill { background: rgba(56,189,248,0.55);"));
        assert!(html.contains(".peitho-remote-chase-overrun .peitho-remote-chase-track { box-shadow: 0 0 0 1px rgba(239,68,68,0.35);"));
        assert!(html.contains(".peitho-remote-chase.peitho-remote-chase-overrun .peitho-remote-chase-fill { background: rgba(239,68,68,0.6);"));
        assert!(html.contains(".peitho-remote-chase-marker { position: absolute; bottom: 8px; font-size: 17px; line-height: 1; filter: saturate(0.9);"));
        assert!(
            html.contains(".peitho-remote-pace { display: flex; align-items: center; gap: 10px;")
        );
        assert!(html.contains(
            ".peitho-remote-timer-button { width: 44px; height: 44px; border-radius: 50%;"
        ));
        assert!(html.contains(".peitho-remote-timer-button[data-peitho-running=\"true\"] { background: rgba(56,189,248,0.18);"));
        assert!(html.contains(".peitho-remote-reset-button { width: 40px; height: 40px; border-radius: 50%; border: 1px solid #2f3644; background: transparent; color: #aab3c2; font-size: 18px;"));
        assert!(html.contains(
            ".peitho-remote-pace-delta { flex: 0 0 auto; font-size: 13px; font-weight: 600;"
        ));
        assert!(html.contains(".peitho-remote-pace-delta[data-peitho-pace=\"behind\"],"));
        assert!(html
            .contains(".peitho-remote-pace-delta[data-peitho-pace=\"overrun\"] { color: #e8c07a;"));
        assert!(html
            .contains(".peitho-remote-pace-delta[data-peitho-pace=\"ahead\"] { color: #8fd9a0;"));
        assert!(html
            .contains(".peitho-remote-pace-delta[data-peitho-pace=\"paused\"] { color: #aab3c2;"));
        assert!(html
            .contains(".peitho-remote-pace-delta[data-peitho-pace=\"onpace\"] { color: #aab3c2;"));
        assert!(!html.contains(".peitho-remote-status {"));
        assert!(html.contains(
            ".peitho-remote-section { font-size: 12.5px; color: #aab3c2; line-height: 1.35; }"
        ));
        assert!(html.contains(".peitho-remote-section b { color: #dde3ec; font-weight: 600; }"));
        assert!(html.contains(".peitho-remote-notes { flex: 1; min-height: 0; background: #181c23; border: 1px solid #2a3240; border-radius: 12px; padding: 14px 16px;"));
        assert!(html.contains(".peitho-remote-notes-body { font-size: 15px; line-height: 1.65; color: #dde3ec; white-space: pre-wrap; overflow-y: auto;"));
        assert!(html.contains(".peitho-remote-pointer-mode { display: grid; grid-template-columns: 1fr 1fr; gap: 6px;"));
        assert!(html.contains(".peitho-remote-pointer-mode button[aria-pressed=\"true\"] { background: rgba(255,42,42,0.16); color: #ff9a9a; }"));
        assert!(html.contains(
            ".peitho-remote-actions { display: flex; flex-direction: column; gap: 10px; flex: none;"
        ));
        assert!(
            html.contains(".peitho-remote-actions button { border-radius: 999px; font: 600 17px")
        );
        assert!(html.contains(".peitho-remote-actions [data-peitho-direction=\"prev\"] { min-height: 48px; border: 1px solid #2f3644; background: transparent; color: #dde3ec; font-size: 15px;"));
        assert!(html.contains(".peitho-remote-actions [data-peitho-direction=\"next\"] { min-height: 60px; border: 1px solid transparent; background: rgba(56,189,248,0.14); color: #38bdf8; font-size: 17px;"));
        assert!(html.contains("@media (orientation: landscape) and (max-height: 520px)"));
        assert!(html.contains("#peitho-remote-root { padding: 12px 14px; padding-top: calc(12px + env(safe-area-inset-top, 0px)); padding-left: calc(14px + env(safe-area-inset-left, 0px)); padding-right: calc(14px + env(safe-area-inset-right, 0px)); padding-bottom: calc(12px + env(safe-area-inset-bottom, 0px)); }"));
        assert!(html.contains(".peitho-remote { max-width: none; display: grid; grid-template-columns: minmax(0, 1.55fr) minmax(0, 1fr) 104px;"));
        assert!(html.contains("grid-template-columns: min(calc((100dvh - 151px - env(safe-area-inset-top, 0px) - env(safe-area-inset-bottom, 0px)) * 4 / 3), 52%) minmax(0, 1fr) 104px; grid-template-rows: minmax(0, 1fr) auto auto auto; gap: 10px 14px; }"));
        assert!(html.contains(
            ".peitho-remote-preview { grid-area: 1 / 1 / 2 / 2; max-height: 100%; min-height: 0; }"
        ));
        assert!(html.contains(".peitho-remote-titlebar { grid-area: 2 / 1 / 3 / 2; }"));
        assert!(
            html.contains(".peitho-remote-chase { grid-area: 3 / 1 / 4 / 2; align-self: end; }")
        );
        assert!(html.contains(".peitho-remote-pace { grid-area: 4 / 1 / 5 / 2; flex-wrap: wrap; }"));
        assert!(html.contains(".peitho-remote-notes { grid-area: 1 / 2 / 4 / 3; }"));
        assert!(
            html.contains(".peitho-remote-section { grid-area: 4 / 2 / 5 / 3; align-self: end; }")
        );
        assert!(html.contains(".peitho-remote-pointer-mode { grid-area: 1 / 3 / 2 / 4; align-self: start; grid-template-columns: 1fr; border-radius: 20px; z-index: 1; }"));
        assert!(
            html.contains(".peitho-remote-actions { grid-area: 1 / 3 / 5 / 4; min-height: 0; padding-top: 78px; }")
        );
        assert!(html.contains(
            ".peitho-remote-actions button { flex-direction: column; border-radius: 20px; }"
        ));
        assert!(html.contains(
            ".peitho-remote-actions [data-peitho-direction=\"prev\"] { flex: 1; min-height: 0; }"
        ));
        assert!(html.contains(
            ".peitho-remote-actions [data-peitho-direction=\"next\"] { flex: 1.35; min-height: 0; }"
        ));
        assert!(html.contains(".peitho-remote-action-arrow { order: -1; font-size: 26px; }"));
        assert!(html.contains(".peitho-remote-action-label { font-size: 13px; font-weight: 600; }"));
        assert!(html.contains("@media (display-mode: standalone) {"));
        assert!(html.contains("body, #peitho-remote-root { height: 100vh; }"));
        assert!(html.contains(
            "@media (display-mode: standalone) and (orientation: landscape) and (max-height: 520px)"
        ));
        assert!(html.contains("grid-template-columns: min(calc((100vh - 151px - env(safe-area-inset-top, 0px) - env(safe-area-inset-bottom, 0px)) * 4 / 3), 52%) minmax(0, 1fr) 104px;"));
        assert!(html.contains(
            ".peitho-remote[data-peitho-ended=\"true\"] .peitho-remote-dim-on-end { opacity: 0.28;"
        ));
        assert!(html.contains("env(safe-area-inset-bottom"));
        assert!(html.contains("import * as peitho from './remote.js';"));
        assert!(html.contains("typeof peitho.mountRemoteView === 'function'"));
        assert!(
            html.contains(r#""remote bundle does not provide mountRemoteView; run npm run build""#)
        );
        assert!(html.contains("typeof peitho.mountPresentShell === 'function'"));
        assert!(html.contains("showError"));
        assert!(html.contains("manifestUrl: 'manifest.json'"));
        assert!(html.contains("notesUrl: 'notes.json'"));
        assert!(html.contains("mountPresentShell: peitho.mountPresentShell"));
        assert!(html.contains("syncChannelFactory: peitho.serverSyncChannelFactory()"));
        assert!(html.contains("await peitho.mountRemoteView({"));
        assert!(!html.contains("import { mountRemoteView }"));
    }

    #[test]
    fn presenter_index_mounts_presenter_view_with_canvas_panes_and_notes() {
        let html = render_presenter_index(AspectRatio::Ratio16To9, &DeckLang::default());

        assert!(html.contains(r#"<main id="peitho-presenter-root"></main>"#));
        assert!(html.contains("import * as peitho from './shell.js';"));
        assert!(html.contains("fetchOk('notes.json')"));
        assert!(html.contains("installCloseOnEscape(window)"));
        assert!(html.contains("typeof peitho.installSwapShortcut === 'function'"));
        assert!(html.contains("peitho.installSwapShortcut(window)"));
        assert!(html.contains(
            r#""shell bundle does not provide installSwapShortcut; display swap disabled""#
        ));
        assert!(html.contains("await peitho.mountPresenterView({"));
        assert!(html.contains("syncChannelFactory: peitho.serverSyncChannelFactory()"));
        assert!(html.contains(r#"data-peitho-action="close""#));
        assert!(html.contains(r#"data-peitho-action="playpause""#));
        assert!(html.contains("fonts.googleapis.com"));
        assert!(html.contains("family=Geist:wght@400;500;600;700"));
        assert!(html.contains("family=Geist+Mono:wght@400;500;600"));
        assert!(html.contains("display=swap"));
        assert!(html.contains(r#"--accent: oklch(78% 0.14 195)"#));
        assert!(html.contains(
            ".app { display: grid; grid-template-columns: minmax(0, 1.7fr) minmax(400px, 1fr);"
        ));
        assert!(html.contains(".slide-pane"));
        assert!(html.contains(".next-preview"));
        assert!(html.contains("--peitho-canvas-aspect: 16 / 9;"));
        assert!(html.contains(".stage { display: flex; flex-direction: column; gap: var(--stage-gap); height: 100%; min-width: 0; width: max(280px, min(100%, calc((100cqh - var(--colhead-h) - var(--kbdbar-h) - var(--notes-h) - 3 * var(--stage-gap)) * var(--peitho-canvas-aspect)))); }"));
        assert!(html.contains("aspect-ratio: var(--peitho-canvas-aspect);"));
        assert!(
            html.contains(".slide-pane { position: relative; width: 100%; box-sizing: border-box;")
        );
        assert!(html.contains(".notes { background: var(--bg-elev); border: 1px solid var(--line-soft); display: grid; grid-template-rows: auto minmax(0, 1fr); flex: 1 0 var(--notes-h); max-height: 42vh; overflow: hidden; }"));
        assert!(html.contains(".notes-body"));
        assert!(html.contains(".clock { display: flex; flex-direction: column;"));
        assert!(html.contains(".controls {"));
        assert!(html
            .contains("grid-template-columns: minmax(max-content, 1fr) auto auto auto auto auto"));
        assert!(html.contains("margin-top: auto"));
        assert!(html.contains(
            ".btn.primary .k { color: color-mix(in oklch, var(--bg) 60%, var(--accent)); }"
        ));
        assert!(html.contains(".btn.pressed::before"));
        assert!(html.contains("@media (prefers-reduced-motion: reduce)"));
        assert!(!html.contains("grid-layout-columns"));
        assert!(html.contains("overflow: hidden"));
        assert!(html.contains("Failed to load"));
        assert!(!html.contains("fetchOk(slide.src)"));
        assert!(!html.contains(".agenda"));
        assert!(!html.contains("Section —"));
        assert!(!html.contains("data-omelette-injected"));
        let mount_index = html.find("await peitho.mountPresenterView({").unwrap();
        let swap_index = html.find("peitho.installSwapShortcut(window)").unwrap();
        assert!(mount_index < swap_index);
    }

    #[test]
    fn presenter_audio_css_preserves_plain_rules_and_styles_one_segment_and_overlay() {
        let html = render_presenter_index(AspectRatio::Ratio16To9, &DeckLang::default());

        assert!(html.contains(".clock-row { display: grid; grid-template-columns: minmax(0, 1fr) auto; align-items: end; gap: 12px; padding: 12px 16px 6px; }"));
        assert!(html.contains(".state-pill { display: inline-flex; align-items: center; gap: 8px; padding: 6px 10px; border: 1px solid var(--line); font-size: 10px; letter-spacing: 0.16em; text-transform: uppercase; color: var(--fg-mute); transition: color 150ms ease, border-color 150ms ease; white-space: nowrap; }"));
        assert!(!html.contains("grid-template-columns: minmax(0, 1fr) auto auto"));
        assert!(!html.contains(".clock-row[data-peitho-rehearsal-audio"));
        assert!(html.contains(
            ".clock[data-peitho-rehearsal-audio=\"true\"] { container-type: inline-size; }"
        ));
        assert!(html.contains(
            ".clock[data-peitho-rehearsal-audio=\"true\"] .timer { white-space: nowrap; }"
        ));
        assert!(html.contains(".rehearsal-audio-status { display: inline-flex; align-items: center; justify-content: flex-end; position: relative; }"));
        assert!(html.contains(".pill-seg { display: inline-flex; align-items: center; gap: 8px; padding-left: 10px; margin-left: 2px; border-left: 1px solid var(--line); }"));
        assert!(html.contains(".pill-seg[data-peitho-audio-state=\"pending\"],"));
        assert!(html.contains(".pill-seg[data-peitho-audio-state=\"ready\"] .rehearsal-audio-dot { background: transparent; box-shadow: inset 0 0 0 1px currentColor; animation: none; }"));
        assert!(html.contains(".pill-seg[data-peitho-audio-state=\"recording\"] .rehearsal-audio-dot { background: currentColor; box-shadow: 0 0 0 3px var(--warn-soft); animation: pulse 1.4s ease-in-out infinite; }"));
        assert!(html.contains(".pill-seg[data-peitho-audio-state=\"paused\"] .rehearsal-audio-dot { background: currentColor; box-shadow: none; animation: none; }"));
        assert!(html.contains(".pill-seg[data-peitho-audio-state=\"error\"] .rehearsal-audio-dot { background: transparent; box-shadow: inset 0 0 0 1px currentColor; animation: none; }"));
        assert!(html.contains(".rehearsal-audio-detail { position: absolute; right: 0; bottom: calc(100% + 5px); width: max-content; max-width: 36ch; color: var(--warn); font-size: 10px; line-height: 1.3; text-align: right; overflow-wrap: anywhere; display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 2; overflow: hidden; }"));
        assert!(html.contains(".rehearsal-audio-detail:empty { display: none; }"));
        assert!(html.contains("@container (max-width: 440px) { .state-word { display: none; } }"));
        let state_pill_rule = html
            .lines()
            .find(|line| line.trim_start().starts_with(".state-pill {"))
            .expect("presenter CSS must include the base state-pill rule");
        assert!(!state_pill_rule.contains("grid-column"));
        let timer_rule = html
            .lines()
            .find(|line| line.trim_start().starts_with(".timer {"))
            .expect("presenter CSS must include the base timer rule");
        assert!(!timer_rule.contains("white-space"));
        let clock_rule = html
            .lines()
            .find(|line| line.trim_start().starts_with(".clock {"))
            .expect("presenter CSS must include the base clock rule");
        assert!(!clock_rule.contains("container-type"));
    }

    #[test]
    fn presenter_index_uses_deck_aspect_ratio_css_variable() {
        let html = render_presenter_index(AspectRatio::Ratio4To3, &DeckLang::default());

        assert!(html.contains("--peitho-canvas-aspect: 4 / 3;"));
        assert!(html.contains("aspect-ratio: var(--peitho-canvas-aspect);"));
        assert!(html.contains(
            "calc((100cqh - var(--colhead-h) - var(--kbdbar-h) - var(--notes-h) - 3 * var(--stage-gap)) * var(--peitho-canvas-aspect))"
        ));
        assert!(!html.contains("aspect-ratio: 16 / 9"));
    }

    #[test]
    fn present_index_emits_deck_aspect_ratio_css_variable() {
        let html = render_present_index(AspectRatio::Ratio4To3, &DeckLang::default());

        assert!(html.contains("--peitho-canvas-width: 960px;"));
        assert!(html.contains("--peitho-canvas-height: 720px;"));
        assert!(html.contains("--peitho-canvas-aspect: 4 / 3;"));
    }

    #[test]
    fn presenter_index_includes_time_tracker_css() {
        let html = render_presenter_index(AspectRatio::Ratio16To9, &DeckLang::default());

        assert!(html.contains(".peitho-time-tracker"));
        assert!(html.contains(r#"[data-peitho-time-tracker="presenter"]"#));
        assert!(html.contains(".tracker-wrap"));
        assert!(html.contains(".tracker-wrap:empty { display: none; }"));
        assert!(html.contains(".tracker-legend"));
        assert!(html.contains(".tracker { position: relative; height: 30px;"));
        assert!(html.contains(".tracker-fill"));
        assert!(html.contains(".tracker-scale"));
        assert!(html.contains(".tracker-scale { position: relative;"));
        assert!(html.contains(".tracker-scale span { position: absolute;"));
        assert!(!html.contains(".tracker-scale { display: grid;"));
        assert!(!html.contains("transform: translateX(-50%)"));
        assert!(html.contains("transition: left 120ms linear, transform 120ms linear"));
        assert!(html.contains(concat!(
            r#".tracker [data-peitho-marker="rabbit"],"#,
            "\n",
            r#"    .tracker [data-peitho-marker="turtle"] { position: absolute; transition: left 120ms linear, transform 120ms linear; font-size: 18px; line-height: 1; }"#
        )));
        assert!(html.contains(r#".tracker [data-peitho-marker="rabbit"] { top: -6px; }"#));
        assert!(html.contains(r#".tracker [data-peitho-marker="turtle"] { bottom: -6px; }"#));
        assert!(!html.contains(".mark"));
        assert!(html.contains(r#"[data-peitho-urgency="urgent"]"#));
        assert!(!html.contains(r#"[data-peitho-presenter="timer"][data-peitho-overrun]"#));
        assert!(!html.contains(".peitho-time-tracker { position: absolute"));
        assert!(!html.contains("bottom: 0; height: 6px"));
    }

    #[test]
    fn presenter_index_includes_agenda_css_with_data_selectors() {
        let html = render_presenter_index(AspectRatio::Ratio16To9, &DeckLang::default());

        assert!(html.contains(r#"[data-peitho-agenda] { overflow: hidden; padding: 0 16px 14px; display: grid; grid-template-columns: 10px minmax(0, 1fr) auto auto; column-gap: 8px; align-content: start; }"#));
        assert!(html.contains(r#"[data-peitho-agenda-head], [data-peitho-agenda-list], [data-peitho-agenda-row] { grid-column: 1 / -1; display: grid; grid-template-columns: subgrid; }"#));
        assert!(html
            .contains(r#"[data-peitho-agenda-head] { align-items: center; margin-bottom: 4px; }"#));
        assert!(html.contains(r#"[data-peitho-agenda-title], [data-peitho-agenda-hint] { color: var(--fg-dim); font-size: 10px; letter-spacing: 0.14em; text-transform: uppercase; }"#));
        assert!(html.contains(
            r#"[data-peitho-agenda-title] { grid-column: 1 / 3; color: var(--fg-mute); }"#
        ));
        assert!(html
            .contains(r#"[data-peitho-agenda-hint] { grid-column: 3 / 5; text-align: center; white-space: nowrap; }"#));
        assert!(!html.contains(r#"[data-peitho-agenda-head-spacer]"#));
        assert!(html.contains(r#"[data-peitho-agenda-list]"#));
        assert!(html.contains(
            r#"[data-peitho-presenter="agenda-slot"] { min-height: 0; overflow: hidden; }"#
        ));
        assert!(html.contains(r#"[data-peitho-agenda-row]"#));
        assert!(html.contains(
            r#"[data-peitho-agenda-row] { align-items: center; min-height: 28px; padding: 6px 0; }"#
        ));
        assert!(!html.contains(r#"[data-peitho-agenda-row] { display: grid; grid-template-columns: 10px minmax(0, 1fr) auto auto; gap: 8px;"#));
        assert!(html.contains(r#"[data-peitho-agenda-row] + [data-peitho-agenda-row]"#));
        assert!(html.contains(r#"[data-peitho-agenda-marker]"#));
        assert!(html.contains(r#"[data-peitho-agenda-state="done"]"#));
        assert!(html.contains(r#"[data-peitho-agenda-state="current"]"#));
        assert!(html.contains(r#"[data-peitho-agenda-state="upcoming"]"#));
        assert!(html.contains(r#"[data-peitho-agenda-state="done"] [data-peitho-agenda-marker]"#));
        assert!(
            html.contains(r#"[data-peitho-agenda-state="current"] [data-peitho-agenda-marker]"#)
        );
        assert!(
            html.contains(r#"[data-peitho-agenda-state="upcoming"] [data-peitho-agenda-marker]"#)
        );
        assert!(html.contains(r#"[data-peitho-agenda-label]"#));
        assert!(html.contains(r#"[data-peitho-agenda-name]"#));
        assert!(html.contains(r#"[data-peitho-agenda-range]"#));
        assert!(html.contains("flex-shrink: 0"));
        assert!(html.contains(r#"[data-peitho-agenda-time]"#));
        assert!(html.contains(r#"[data-peitho-agenda-delta]"#));
        assert!(!html.contains(r#"[data-peitho-agenda-last]"#));
        assert!(html.contains(r#"[data-peitho-agenda-state="done"] [data-peitho-agenda-name] { color: var(--fg-dim); }"#));
        assert!(html.contains("min-width: 6ch"));
        assert!(html
            .contains(r#"[data-peitho-agenda-state="done"][data-peitho-agenda-outcome="under"]"#));
        assert!(html.contains(
            r#"[data-peitho-agenda-state][data-peitho-agenda-outcome="over"] [data-peitho-agenda-time]"#
        ));
        assert!(html.contains(".clock { display: flex; flex-direction: column;"));
        assert!(
            html.contains(r#".clock[data-peitho-state="paused"] .timer { color: var(--fg-dim); }"#)
        );
        assert!(
            !html.contains(r#".clock[data-peitho-state="paused"] .timer { color: var(--pause); }"#)
        );
        assert!(html.contains(".controls {"));
        assert!(html.contains("margin-top: auto"));
        assert!(!html.contains(".agenda"));
    }

    #[test]
    fn distribution_index_does_not_include_time_tracker() {
        let html = render_distribution_index(
            AspectRatio::Ratio16To9,
            &DeckLang::default(),
            PublicReveal::Final,
        );

        assert!(!html.contains("installTimeTracker"));
        assert!(!html.contains("peitho-time-tracker"));
        assert!(!html.contains("present.json"));
    }

    #[test]
    fn distribution_index_maps_escape_to_index_navigation() {
        let html = render_distribution_index(
            AspectRatio::Ratio16To9,
            &DeckLang::default(),
            PublicReveal::Final,
        );

        assert!(html.contains("event.key === 'Escape'"));
        assert!(html.contains("function exitToIndex()"));
        assert!(html.contains("window.history.back()"));
        assert!(html.contains("new URL(referrer).origin === window.location.origin"));
    }

    #[test]
    fn distribution_index_escape_never_navigates_to_site_root() {
        let html = render_distribution_index(
            AspectRatio::Ratio16To9,
            &DeckLang::default(),
            PublicReveal::Final,
        );

        // peitho only ever generates the deck directory, so it cannot know what
        // (if anything) lives at the origin root. A deck published under a
        // subdirectory of an existing site would send viewers to an unrelated
        // page. Escape leaves the deck only when a same-origin referrer proves
        // there is somewhere to go back to.
        assert!(!html.contains("window.location.assign('/')"));
        assert!(!html.contains("location.assign('/')"));
    }

    #[test]
    fn present_index_uses_server_sync_factory() {
        let html = render_present_index(AspectRatio::Ratio16To9, &DeckLang::default());

        assert!(html.contains("serverSyncChannelFactory"));
        assert!(html.contains("peitho.installSyncBridge("));
        assert!(html.contains("adoptTimerState: (state) => shell.adoptTimerState(state)"));
        assert!(!html.contains("installSyncBridge(window);"));
    }

    #[test]
    fn preview_error_index_escapes_error_and_handshakes_before_polling() {
        let html = render_preview_error_index(3, "bad <deck> & broken");

        assert!(html.contains("bad &lt;deck&gt; &amp; broken"));
        assert!(html.contains("const baselineGeneration = 3;"));
        assert!(html.contains("fetch('/sync')"));
        assert!(html.contains("fetch(`/sync?seq=${seq}`)"));
        assert!(html.contains("body.generation !== baselineGeneration"));
        assert!(!html.contains("seq=now"));
    }

    #[test]
    fn presenter_index_passes_server_sync_factory_to_presenter_view() {
        let html = render_presenter_index(AspectRatio::Ratio16To9, &DeckLang::default());

        assert!(html.contains("serverSyncChannelFactory"));
        assert!(html.contains("syncChannelFactory: peitho.serverSyncChannelFactory()"));
    }

    #[test]
    fn presenter_index_carries_explicit_audio_intent_with_stale_shell_detection() {
        let html = render_presenter_index(AspectRatio::Ratio16To9, &DeckLang::default());

        assert!(html.contains("fetchOk('present.json')"));
        assert!(html.contains("config?.rehearsalAudio === true"));
        assert!(html.contains("rehearsalAudio,"));
        assert!(html.contains("typeof peitho.installRehearsalAudio !== 'function'"));
        assert!(html.contains(
            "shell bundle does not provide installRehearsalAudio; run npm run build or provide a current --shell bundle"
        ));
    }

    #[test]
    fn presenter_index_fetches_notes_without_rehearsal_baseline() {
        let html = render_presenter_index(AspectRatio::Ratio16To9, &DeckLang::default());

        assert!(html.contains("fetchOk('notes.json')"));
        assert!(!html.contains("fetchOk('rehearsal.json')"));
        assert!(!html.contains("rehearsal,"));
    }

    #[test]
    fn present_index_has_no_static_presenter_link() {
        let html = render_present_index(AspectRatio::Ratio16To9, &DeckLang::default());

        assert!(html.contains(r#"<main id="peitho-present-root"></main>"#));
        assert!(!html.contains("peitho-presenter-link"));
        assert!(!html.contains(">Presenter view</a>"));
        assert!(!html.contains("mountPresenterView"));
    }

    #[test]
    fn present_index_keeps_controls_default_display_management_before_mount() {
        let html = render_present_index(AspectRatio::Ratio16To9, &DeckLang::default());

        let controls_index = html
            .find("peitho.installPresentationControls({ root, window, document })")
            .unwrap();
        let mount_index = html
            .find("await peitho.mountPresentShell({ root })")
            .unwrap();
        assert!(controls_index < mount_index);
        assert!(html.contains("peitho.installPresentationControls({ root, window, document })"));
        assert!(!html.contains("openPresenter"));
    }

    #[test]
    fn slide_pages_carry_deck_lang() {
        let ja = DeckLang::parse("ja").unwrap();

        for html in [
            render_distribution_index(AspectRatio::Ratio16To9, &ja, PublicReveal::Final),
            render_present_index(AspectRatio::Ratio16To9, &ja),
            render_preview_index(AspectRatio::Ratio16To9, &ja),
            render_presenter_index(AspectRatio::Ratio16To9, &ja),
        ] {
            assert!(html.contains(r#"<html lang="ja">"#));
        }
    }

    #[test]
    fn slide_pages_default_to_english_lang() {
        for html in [
            render_distribution_index(
                AspectRatio::Ratio16To9,
                &DeckLang::default(),
                PublicReveal::Final,
            ),
            render_present_index(AspectRatio::Ratio16To9, &DeckLang::default()),
            render_preview_index(AspectRatio::Ratio16To9, &DeckLang::default()),
            render_presenter_index(AspectRatio::Ratio16To9, &DeckLang::default()),
        ] {
            assert!(html.contains(r#"<html lang="en">"#));
        }
    }

    #[test]
    fn preview_index_bootstrap_cleans_keyboard_when_mount_fails() {
        let html = render_preview_index(AspectRatio::Ratio16To9, &DeckLang::default());

        let keyboard = html
            .find("cleanups.push(peitho.installPreviewKeyboard(window));")
            .expect("keyboard cleanup is retained");
        let mount = html
            .find("const shell = await peitho.mountPreviewShell({ root });")
            .expect("preview shell is mounted");
        let failure = html
            .find("dispose();\n        showError(error.message);")
            .expect("acquired cleanups run before the mount error is shown");
        assert!(keyboard < mount);
        assert!(mount < failure);
    }

    #[test]
    fn preview_index_bootstrap_disposes_shell_keyboard_and_reload_handles() {
        let html = render_preview_index(AspectRatio::Ratio16To9, &DeckLang::default());

        assert!(html.contains("cleanups.push(peitho.installPreviewKeyboard(window));"));
        assert!(html.contains("cleanups.push(() => shell.destroy());"));
        assert!(html.contains("cleanups.push(peitho.installPreviewReload(shell));"));
        assert!(html.contains("window.addEventListener('pagehide', dispose, { once: true });"));
    }

    #[test]
    fn preview_index_bootstrap_reloads_bfcache_restores() {
        let html = render_preview_index(AspectRatio::Ratio16To9, &DeckLang::default());

        assert!(html.contains(
            "window.addEventListener('pageshow', (event) => {\n      if (event.persisted) location.reload();\n    });"
        ));
    }

    #[test]
    fn remote_and_preview_error_pages_stay_english() {
        assert!(render_remote_index(AspectRatio::Ratio16To9).contains(r#"<html lang="en">"#));
        assert!(render_preview_error_index(1, "boom").contains(r#"<html lang="en">"#));
    }

    #[test]
    fn pdf_and_lint_documents_carry_deck_lang() {
        let rendered = render_checked_deck("---\nlang: ja\n---\n# Intro");

        assert!(render_pdf_document(&rendered).contains(r#"<html lang="ja">"#));
        assert!(render_lint_document(&rendered).contains(r#"<html lang="ja">"#));
    }

    #[test]
    fn pdf_document_inlines_all_slides_with_print_page_css() {
        let rendered =
            render_checked_deck("---\nresolution: 1920x1080\n---\n# Intro\n\n---\n# Details");

        let html = render_pdf_document(&rendered);

        assert!(html.contains(r#"<!doctype html>"#));
        assert!(html.contains(r#"<link rel="stylesheet" href="peitho.css">"#));
        assert!(html.contains("@page { size: 1920px 1080px; margin: 0; }"));
        assert!(html.contains("--peitho-canvas-width: 1280px;"));
        assert!(html.contains("--peitho-canvas-height: 720px;"));
        assert!(html.contains(".peitho-slide-wrap { width: 1920px; height: 1080px;"));
        assert!(html.contains("page-break-after: always;"));
        assert!(html.contains("break-after: page;"));
        assert!(html.contains("transform: scale(1.5);"));
        assert!(html.contains(r#"data-slide-key="intro""#));
        assert!(html.contains(r#"data-slide-key="details""#));
        assert!(html.contains(">Intro</span>"));
        assert!(html.contains(">Details</span>"));
        assert!(!html.contains("fetch("));
        assert!(!html.contains("manifest.json"));
        assert!(!html.contains("notes.json"));
    }

    #[test]
    fn pdf_document_embeds_pdf_flattening_script_after_slides() {
        let rendered = render_checked_deck("# Intro");

        let html = render_pdf_document(&rendered);

        let slide_index = html.find(r#"data-slide-key="intro""#).unwrap();
        let script_index = html.find(PDF_FLATTEN_JS).unwrap();
        assert!(script_index > slide_index);
        assert!(html.contains("flattenGradients"));
        assert!(html.contains("flattenBoxShadows"));
    }

    #[test]
    fn render_pdf_document_backlogs_before_slides_and_announces_before_flattening() {
        let rendered = render_checked_deck("# Intro\n\n---\n# Details");

        let html = render_pdf_document(&rendered);
        let backlog_index = html
            .find("PeithoViewer.shadowMountedBacklog(window);")
            .unwrap();
        let head_end_index = html.find("</head>").unwrap();
        let first_slide_index = html.find(r#"data-slide-key="intro""#).unwrap();
        let last_slide_index = html.rfind(r#"data-slide-key="details""#).unwrap();
        let announce_index = html.find("PeithoViewer.announceParsedSlides(").unwrap();
        let flatten_index = html.find(PDF_FLATTEN_JS).unwrap();
        let announce_script = embedded_script_body(&html, "PeithoViewer.announceParsedSlides(");
        let announce_body = announce_script
            .split_once(DISTRIBUTION_VIEWER_JS)
            .unwrap()
            .1;

        assert!(backlog_index < head_end_index);
        assert!(head_end_index < first_slide_index);
        assert!(last_slide_index < announce_index);
        assert!(announce_index < flatten_index);
        assert!(
            announce_script.contains(r#"[{"key":"intro","index":0},{"key":"details","index":1}]"#)
        );
        assert!(announce_body.contains("PeithoViewer.announceParsedSlides(document, window,"));
        assert!(announce_body.contains("data-peitho-shadow-mounted-error"));
        assert!(announce_body.contains("throw error;"));
        assert!(!announce_body.contains("PeithoViewer.announceShadowMounted("));
        assert!(!announce_body.contains("for (const { key, index } of slides)"));
        assert!(!announce_script.contains("> .peitho-slide"));
        assert!(!html.contains("PeithoViewer.executeInlineScripts("));
        assert_eq!(
            embedded_script_body(&html, "function flattenGradients"),
            PDF_FLATTEN_JS
        );
        assert_embedded_viewer_bundles_are_iife_scoped(&html);
    }

    #[test]
    fn pdf_flatten_script_cannot_close_its_embedding_script_tag() {
        assert!(!PDF_FLATTEN_JS.to_ascii_lowercase().contains("</script"));
    }

    #[test]
    fn pdf_flatten_script_bounds_window_load_wait_with_a_timeout() {
        let wait_for_window_load = PDF_FLATTEN_JS
            .split_once("function waitForWindowLoad")
            .unwrap()
            .1
            .split_once("async function waitForStableLayout")
            .unwrap()
            .0;

        assert!(wait_for_window_load.contains(r#"window.addEventListener("load""#));
        assert!(wait_for_window_load.contains("WINDOW_LOAD_TIMEOUT_MS"));
        assert!(wait_for_window_load.contains("setTimeout"));
        assert!(wait_for_window_load.contains("Promise.race"));
        assert_eq!(
            javascript_timeout_ms(PDF_FLATTEN_JS, "WINDOW_LOAD_TIMEOUT_MS"),
            20_000
        );
    }

    #[test]
    fn pdf_flatten_script_bounds_font_wait_with_a_timeout() {
        // Same class-of-bug as lint_measure.js: see Issue #337.
        assert!(PDF_FLATTEN_JS.contains("document.fonts.ready"));
        assert!(PDF_FLATTEN_JS.contains("FONT_READY_TIMEOUT_MS"));
        assert!(PDF_FLATTEN_JS.contains("Promise.race"));
        assert_eq!(
            javascript_timeout_ms(PDF_FLATTEN_JS, "FONT_READY_TIMEOUT_MS"),
            20_000
        );
    }

    #[test]
    fn pdf_flatten_readiness_timeouts_fit_inside_chrome_deadline() {
        const CHROME_ONE_SHOT_TIMEOUT_MS: u64 = 60_000;
        // After the two serial readiness fallbacks, flattening large visual
        // effects and transferring/decoding/writing the PDF still need a
        // meaningful share of the outer deadline.
        const MINIMUM_FLATTEN_AND_PRINT_BUDGET_MS: u64 = 15_000;

        let window_load_ms = javascript_timeout_ms(PDF_FLATTEN_JS, "WINDOW_LOAD_TIMEOUT_MS");
        let font_ready_ms = javascript_timeout_ms(PDF_FLATTEN_JS, "FONT_READY_TIMEOUT_MS");

        assert!(
            window_load_ms + font_ready_ms + MINIMUM_FLATTEN_AND_PRINT_BUDGET_MS
                <= CHROME_ONE_SHOT_TIMEOUT_MS,
            "serial PDF readiness waits must preserve the flatten-and-print budget inside CHROME_ONE_SHOT_TIMEOUT"
        );
    }

    #[test]
    fn pdf_flatten_script_publishes_a_single_completion_signal() {
        assert!(PDF_FLATTEN_JS.contains("console.log(DONE)"));
        assert!(PDF_FLATTEN_JS.contains(r#""PEITHO_PDF_FLATTEN_" + "DONE""#));
        assert_eq!(PDF_FLATTEN_JS.matches("console.log(DONE)").count(), 1);
    }

    #[test]
    fn pdf_flatten_script_does_not_contain_raw_completion_sentinel() {
        assert!(!PDF_FLATTEN_JS.contains("PEITHO_PDF_FLATTEN_DONE"));
    }

    #[test]
    fn pdf_flatten_shadow_collection_skips_invisible_elements_before_parsing() {
        let collect_shadow_targets = PDF_FLATTEN_JS
            .split_once("function collectShadowTargets()")
            .unwrap()
            .1
            .split_once("function shadowCacheKey")
            .unwrap()
            .0;
        let computed_index = collect_shadow_targets
            .find("var computed = getComputedStyle(element);")
            .unwrap();
        let visibility_index = collect_shadow_targets
            .find(r#"if (computed.visibility !== "visible") return;"#)
            .unwrap();
        let parse_index = collect_shadow_targets
            .find("var shadows = parseShadowList(computed.boxShadow);")
            .unwrap();

        assert!(computed_index < visibility_index);
        assert!(visibility_index < parse_index);
    }

    #[test]
    fn pdf_flatten_outer_shadows_preserve_effective_ancestor_opacity() {
        let opacity_helper = PDF_FLATTEN_JS
            .split_once("function effectiveOpacityBelowSlide(element, slide)")
            .unwrap()
            .1
            .split_once("function hasTransformBeforeSlide")
            .unwrap()
            .0;
        assert!(opacity_helper.contains(
            "for (var node = element; node && node !== slide; node = node.parentElement)"
        ));
        assert!(opacity_helper.contains(
            r#"if (node !== slide) throw new Error(".peitho-slide is not an ancestor");"#
        ));

        let collect_shadow_targets = PDF_FLATTEN_JS
            .split_once("function collectShadowTargets()")
            .unwrap()
            .1
            .split_once("function shadowCacheKey")
            .unwrap()
            .0;
        let opacity_index = collect_shadow_targets
            .find("var opacity = effectiveOpacityBelowSlide(element, slide);")
            .unwrap();
        let zero_skip_index = collect_shadow_targets
            .find("if (opacity === 0) return;")
            .unwrap();
        let target_index = collect_shadow_targets.find("targets.push({").unwrap();
        assert!(opacity_index < zero_skip_index);
        assert!(zero_skip_index < target_index);
        assert!(collect_shadow_targets.contains("opacity: opacity,"));

        let apply_outer_shadow = PDF_FLATTEN_JS
            .split_once("async function applyOuterShadow(target, raster)")
            .unwrap()
            .1
            .split_once("async function applyShadowTarget")
            .unwrap()
            .0;
        assert!(apply_outer_shadow
            .contains("if (target.opacity < 1) image.style.opacity = String(target.opacity);"));
    }

    #[test]
    fn pdf_document_uses_four_by_three_resolution_and_scale() {
        let rendered = render_checked_deck("---\naspect_ratio: 4:3\n---\n# Intro");

        let html = render_pdf_document(&rendered);

        assert!(html.contains("@page { size: 1440px 1080px; margin: 0; }"));
        assert!(html.contains("--peitho-canvas-width: 960px;"));
        assert!(html.contains("--peitho-canvas-height: 720px;"));
        assert!(html.contains(".peitho-slide-wrap { width: 1440px; height: 1080px;"));
        assert!(html.contains("transform: scale(1.5);"));
    }

    #[test]
    fn pdf_document_does_not_include_speaker_notes() {
        let rendered = render_checked_deck("# Intro\n\n<!-- speaker secret -->");

        assert_eq!(rendered.slides()[0].notes(), Some("speaker secret"));

        let html = render_pdf_document(&rendered);

        assert!(!html.contains("speaker secret"));
    }

    #[test]
    fn pdf_document_keeps_reveal_steps_in_final_state() {
        let rendered = render_checked_deck_with_layout(
            "# T\n\n::: {reveal}\n\nBody\n\n:::\n",
            title_body_layout(),
        );
        let html = render_pdf_document(&rendered);
        let slide_body = html
            .split_once("<body>\n")
            .unwrap()
            .1
            .split_once("  <script>\n")
            .unwrap()
            .0;

        assert!(slide_body.contains(r#"data-reveal-step="1""#), "{html}");
        assert!(!slide_body.contains("data-reveal-hidden"), "{html}");
    }

    #[test]
    fn pdf_final_and_omitted_modes_are_byte_identical() {
        const BODY: &str = "# T\n\n::: {reveal}\n\nBody\n\n:::\n";
        let omitted = render_checked_deck_with_layout(BODY, title_body_layout());
        let final_mode = render_checked_deck_with_layout(
            &format!("---\npublic_reveal: final\n---\n{BODY}"),
            title_body_layout(),
        );

        let omitted_html = render_pdf_document(&omitted);
        let final_html = render_pdf_document(&final_mode);

        assert_eq!(omitted_html, final_html);
        assert!(!final_html.contains("PeithoViewer.expandRevealStepPages("));
        assert!(!final_html.contains("data-peitho-pdf-step-pages-error"));
    }

    #[test]
    fn pdf_steps_mode_expands_after_announcement_and_before_flattening() {
        let rendered = render_checked_deck_with_layout(
            "---\npublic_reveal: steps\n---\n# T\n\n::: {reveal}\n\nBody\n\n:::\n",
            title_body_layout(),
        );

        let html = render_pdf_document(&rendered);
        let last_slide_index = html.rfind(r#"data-slide-key="t""#).unwrap();
        let announce_index = html.find("PeithoViewer.announceParsedSlides(").unwrap();
        let style_index = html
            .find("document.head.appendChild(PeithoViewer.createStepStateStyle(document));")
            .unwrap();
        let expand_index = html
            .find("PeithoViewer.expandRevealStepPages(document, ")
            .unwrap();
        let flatten_index = html.find(PDF_FLATTEN_JS).unwrap();
        let expansion_script =
            embedded_script_body(&html, "PeithoViewer.expandRevealStepPages(document, ");
        let expansion_bootstrap = expansion_script
            .split_once(DISTRIBUTION_VIEWER_JS)
            .unwrap()
            .1;

        assert_eq!(
            html.matches(r#"<div class="peitho-slide-wrap">"#).count(),
            1,
        );
        assert!(last_slide_index < announce_index);
        assert!(announce_index < style_index);
        assert!(style_index < expand_index);
        assert!(expand_index < flatten_index);
        assert_eq!(html.matches(DISTRIBUTION_VIEWER_JS).count(), 3);
        assert!(expansion_bootstrap.contains("data-peitho-pdf-step-pages-error"));
        assert!(expansion_bootstrap.contains("throw error;"));
        assert!(!expansion_bootstrap.contains("executeInlineScripts"));
        assert!(expansion_bootstrap.contains(
            r#"PeithoViewer.expandRevealStepPages(document, [{"key":"t","revealSteps":1}]);"#
        ));
    }

    #[test]
    fn lint_document_uses_aspect_ratio_canvas_and_ignores_resolution() {
        let rendered = render_checked_deck("---\nresolution: 1920x1080\n---\n# Intro");

        let html = render_lint_document(&rendered);

        assert!(html.contains("--peitho-canvas-width: 1280px;"));
        assert!(html.contains("--peitho-canvas-height: 720px;"));
        assert!(html.contains("--peitho-canvas-aspect: 16 / 9;"));
        assert!(html.contains("html, body { margin: 0; padding: 0; }"));
        assert!(html.contains(".peitho-slide { transform: scale(1); }"));
        assert!(!html.contains("html, body { margin: 0; padding: 0; background: #fff; }"));
        assert!(!html.contains("1920px"));
        assert!(!html.contains("1080px"));
        assert!(!html.contains(".peitho-slide-wrap {"));
        assert!(!html.contains("transform: scale(1.5"));
    }

    #[test]
    fn lint_document_inlines_slides_in_order_and_embeds_measurement_script() {
        let rendered = render_checked_deck("# Intro\n\n---\n# Details");

        let html = render_lint_document(&rendered);

        let intro_index = html.find(r#"data-slide-key="intro""#).unwrap();
        let details_index = html.find(r#"data-slide-key="details""#).unwrap();
        let script_index = html.find("function measureSlides").unwrap();
        assert!(intro_index < details_index);
        assert!(details_index < script_index);
        assert!(html.contains("PEITHO_LINT_"));
        assert!(html.contains(">Intro</span>"));
        assert!(html.contains(">Details</span>"));
        assert!(!html.contains("flattenGradients"));
        assert!(!html.contains("flattenBoxShadows"));
        assert!(!html.contains(r#"<div class="peitho-slide-wrap">"#));
    }

    #[test]
    fn render_lint_document_backlogs_before_slides_and_announces_before_measurement() {
        let rendered = render_checked_deck("# Intro\n\n---\n# Details");

        let html = render_lint_document(&rendered);
        let backlog_index = html
            .find("PeithoViewer.shadowMountedBacklog(window);")
            .unwrap();
        let head_end_index = html.find("</head>").unwrap();
        let first_slide_index = html.find(r#"data-slide-key="intro""#).unwrap();
        let last_slide_index = html.rfind(r#"data-slide-key="details""#).unwrap();
        let announce_index = html.find("PeithoViewer.announceParsedSlides(").unwrap();
        let measure_index = html.find(LINT_MEASURE_JS).unwrap();
        let announce_script = embedded_script_body(&html, "PeithoViewer.announceParsedSlides(");
        let announce_body = announce_script
            .split_once(DISTRIBUTION_VIEWER_JS)
            .unwrap()
            .1;

        assert!(backlog_index < head_end_index);
        assert!(head_end_index < first_slide_index);
        assert!(last_slide_index < announce_index);
        assert!(announce_index < measure_index);
        assert!(
            announce_script.contains(r#"[{"key":"intro","index":0},{"key":"details","index":1}]"#)
        );
        assert!(announce_body.contains("PeithoViewer.announceParsedSlides(document, window,"));
        assert!(announce_body.contains("data-peitho-shadow-mounted-error"));
        assert!(announce_body.contains("throw error;"));
        assert!(!announce_body.contains("PeithoViewer.announceShadowMounted("));
        assert!(!announce_body.contains("for (const { key, index } of slides)"));
        assert!(!announce_script.contains("> .peitho-slide"));
        assert!(!html.contains("PeithoViewer.executeInlineScripts("));
        assert_embedded_viewer_bundles_are_iife_scoped(&html);
    }

    #[test]
    fn lint_measure_script_cannot_close_script_tag_or_decode_images() {
        let script = LINT_MEASURE_JS.to_ascii_lowercase();

        assert!(!script.contains("</script"));
        assert!(!script.contains(".decode("));
    }

    #[test]
    fn lint_measure_script_publishes_payload_to_console_log() {
        assert!(LINT_MEASURE_JS.contains("console.log("));
        assert!(LINT_MEASURE_JS.contains("CHUNK_SIZE"));
        assert!(LINT_MEASURE_JS.contains(r#""PEITHO_LINT_" + "CHUNK""#));
        assert!(LINT_MEASURE_JS.contains(r#""PEITHO_LINT_" + "DONE""#));
        assert!(LINT_MEASURE_JS.contains("shadowMountedError:"));
        assert!(LINT_MEASURE_JS.contains("data-peitho-shadow-mounted-error"));
        assert!(!LINT_MEASURE_JS.contains("document.title"));
    }

    #[test]
    fn lint_measure_script_bounds_window_load_wait_with_a_timeout() {
        let wait_for_window_load = LINT_MEASURE_JS
            .split_once("function waitForWindowLoad")
            .unwrap()
            .1
            .split_once("function waitForImage")
            .unwrap()
            .0;

        assert!(wait_for_window_load.contains(r#"window.addEventListener("load""#));
        assert!(wait_for_window_load.contains("WINDOW_LOAD_TIMEOUT_MS"));
        assert!(wait_for_window_load.contains("setTimeout"));
        assert!(wait_for_window_load.contains("Promise.race"));
        assert!(LINT_MEASURE_JS.contains("WINDOW_LOAD_TIMEOUT_MS = 2000"));
    }

    #[test]
    fn lint_measure_script_bounds_font_wait_with_a_timeout() {
        // Regression: explicit font loads and document.fonts.ready can hang
        // under Chrome's --virtual-time-budget, so the script must bound the
        // wait instead of awaiting it unconditionally.
        assert!(
            LINT_MEASURE_JS.contains("document.fonts.ready"),
            "expected the script to still reference document.fonts.ready"
        );
        assert!(
            LINT_MEASURE_JS.contains("FONT_READY_TIMEOUT_MS"),
            "expected a named timeout constant so the bound is discoverable"
        );
        assert!(
            LINT_MEASURE_JS.contains("setTimeout"),
            "expected a setTimeout so the wait is bounded"
        );
        assert!(
            LINT_MEASURE_JS.contains("Promise.race"),
            "expected Promise.race around the fonts.ready wait, or the timeout is dead code"
        );
        // The named constant must be reasonable - below the virtual-time
        // budget so publish() still has time to run.
        assert!(
            LINT_MEASURE_JS.contains("FONT_READY_TIMEOUT_MS = 2000"),
            "expected FONT_READY_TIMEOUT_MS to be 2000ms; adjust intentionally if this changes"
        );
    }

    #[test]
    fn lint_measure_script_requests_document_declared_fonts_before_waiting() {
        assert!(LINT_MEASURE_JS.contains("document.fonts.forEach(function (face)"));
        assert!(
            LINT_MEASURE_JS.contains("document.fonts.load(fontShorthand(face))"),
            "expected every declared FontFace to be requested through FontFaceSet.load"
        );
        assert!(
            LINT_MEASURE_JS.contains("settleFontPromise(face.load())"),
            "expected unicode-subset faces to be loaded directly as well"
        );
        assert!(LINT_MEASURE_JS.contains("Promise.all(loads)"));
        assert!(LINT_MEASURE_JS.contains("face.family"));
        assert!(LINT_MEASURE_JS.contains("face.style"));
        assert!(LINT_MEASURE_JS.contains("face.weight"));
        assert!(LINT_MEASURE_JS.contains("face.stretch || face.width"));
        assert!(LINT_MEASURE_JS.contains("return waitForFonts(declaredFontsReady);"));
        assert!(!LINT_MEASURE_JS.contains(r#""Inter""#));
        assert!(!LINT_MEASURE_JS.contains(r#""JetBrains Mono""#));

        let request_index = LINT_MEASURE_JS
            .find("var declaredFontsReady = requestDeclaredFonts();")
            .unwrap();
        let load_wait_index = LINT_MEASURE_JS.find("\n  waitForWindowLoad()\n").unwrap();
        assert!(
            request_index < load_wait_index,
            "declared font fetches must start synchronously before the load-event wait"
        );
    }

    #[test]
    fn lint_measure_script_reads_the_font_size_waiver_property() {
        assert!(LINT_MEASURE_JS.contains(r#""--peitho-lint-min-font-size""#));
        assert!(LINT_MEASURE_JS.contains("fontSizeWaiver:"));
        assert!(LINT_MEASURE_JS.contains("fontSizeWaiverError:"));
    }

    #[test]
    fn lint_measure_script_publishes_before_chrome_prints() {
        // Regression: bounding the readiness waits only shortens the race
        // against Chrome's --print-to-pdf teardown, it does not order it, so
        // the payload could be missing entirely. beforeprint fires after
        // layout settles but before the PDF bytes are written, which orders
        // publication by construction even when a wait never settles.
        assert!(
            LINT_MEASURE_JS.contains(r#"window.addEventListener("beforeprint""#),
            "expected a beforeprint listener so publish cannot lose to the print"
        );
        assert!(
            LINT_MEASURE_JS.contains("published"),
            "expected a latch so the chain and beforeprint cannot both emit a payload"
        );

        let publish_body = LINT_MEASURE_JS
            .split_once("function publish(")
            .unwrap()
            .1
            .split_once("\n  }")
            .unwrap()
            .0;
        assert!(
            publish_body.contains("if (published)"),
            "expected publish() itself to hold the latch, not each call site"
        );
    }

    #[test]
    fn lint_measure_script_does_not_contain_raw_sentinel_strings() {
        assert!(!LINT_MEASURE_JS.contains("PEITHO_LINT_BEGIN"));
        assert!(!LINT_MEASURE_JS.contains("PEITHO_LINT_END"));
        assert!(!LINT_MEASURE_JS.contains("PEITHO_LINT_CHUNK"));
        assert!(!LINT_MEASURE_JS.contains("PEITHO_LINT_DONE"));
    }

    #[test]
    fn lint_measure_script_uses_descendant_rect_union_with_scroll_floor() {
        let content_bounds = LINT_MEASURE_JS
            .split_once("function contentBounds")
            .unwrap()
            .1
            .split_once("function clipsOverflow")
            .unwrap()
            .0;
        assert!(LINT_MEASURE_JS.contains("getBoundingClientRect"));
        assert!(LINT_MEASURE_JS.contains("function walkDescendants"));
        assert!(LINT_MEASURE_JS.contains("Array.prototype.forEach.call(element.children"));
        assert!(!LINT_MEASURE_JS.contains(r#"querySelectorAll("*")"#));
        assert!(!content_bounds.contains(r#"position === "fixed""#));
        assert!(LINT_MEASURE_JS.contains("rect.width === 0 && rect.height === 0"));
        assert!(LINT_MEASURE_JS.contains("bounds.maxRight - bounds.minLeft"));
        assert!(LINT_MEASURE_JS.contains("slide.scrollWidth"));
        assert!(LINT_MEASURE_JS.contains("contentWidth"));
        assert!(LINT_MEASURE_JS.contains("boxWidth"));
    }

    #[test]
    fn lint_measure_script_emits_slot_overflow_payload_fields() {
        assert!(LINT_MEASURE_JS.contains("function measureSlotOverflows"));
        assert!(LINT_MEASURE_JS.contains("slotOverflowAxis"));
        assert!(LINT_MEASURE_JS.contains("slotOverflowPx"));
        assert!(LINT_MEASURE_JS.contains("slotOverflowValue"));
        assert!(LINT_MEASURE_JS.contains("slotOverflowTruncated"));
        assert!(LINT_MEASURE_JS.contains("slotName"));
    }

    #[test]
    fn lint_measure_script_measures_utf8_safe_min_visible_text_font_size() {
        assert!(LINT_MEASURE_JS.contains("NodeFilter.SHOW_TEXT"));
        assert!(LINT_MEASURE_JS.contains("createTreeWalker"));
        assert!(LINT_MEASURE_JS.contains(r#".peitho-footnotes, sup.peitho-footnote-ref"#));
        assert!(LINT_MEASURE_JS.contains("getComputedStyle"));
        assert!(LINT_MEASURE_JS.contains(r#"visibility === "hidden""#));
        assert!(LINT_MEASURE_JS.contains(r#"visibility === "collapse""#));
        assert!(LINT_MEASURE_JS.contains("TextEncoder"));
        assert!(LINT_MEASURE_JS.contains("base64EncodeUtf8"));
        assert!(!LINT_MEASURE_JS.contains("btoa(JSON.stringify(results))"));
        assert!(LINT_MEASURE_JS.contains("minFontSizePx"));
        assert!(LINT_MEASURE_JS.contains("minFontSample"));
        assert!(LINT_MEASURE_JS.contains(r#"Array.from(sample).slice(0, 40).join("") + "…""#));
    }

    fn render_checked_deck(markdown: &str) -> Deck<Rendered> {
        let layout = parse_layout(
            "title-only",
            r#"<section><h1><slot name="title" accepts="inline" arity="1"></slot></h1></section>"#,
        )
        .unwrap();
        render_checked_deck_with_layout(markdown, layout)
    }

    #[test]
    fn scroll_and_capture_embed_script_safe_slide_records() {
        let layout = parse_layout("scripted", r#"<section><slot name="title" accepts="inline" arity="1"></slot><script>const value = "<hostile>";</script><script type="application/json">{"value":"<data>"}</script></section>"#).unwrap();
        let deck = render_checked_deck_with_layout(
            "# First\n\n---\n\n# &lt;/script&gt;&lt;hostile&gt;\n",
            layout,
        );
        for (html, expected, container) in [
            (
                render_scroll_document(&deck, None, None),
                deck.slides().iter().collect::<Vec<_>>(),
                "#peitho-scroll",
            ),
            (
                render_slide_capture_document(&deck, 2).unwrap(),
                vec![&deck.slides()[1]],
                "#peitho-capture",
            ),
        ] {
            let mut slide_count = 0;
            let mut script_count = 0;
            let mut container_count = 0;
            let mut data = String::new();
            rewrite_str(
                &html,
                RewriteStrSettings {
                    element_content_handlers: vec![
                        element!(".peitho-slide", |_| {
                            slide_count += 1;
                            Ok(())
                        }),
                        element!("script:not([type='application/json'])", |_| {
                            script_count += 1;
                            Ok(())
                        }),
                        element!(container, |_| {
                            container_count += 1;
                            Ok(())
                        }),
                        lol_html::text!("#peitho-slide-data", |text| {
                            data.push_str(text.as_str());
                            Ok(())
                        }),
                    ],
                    ..RewriteStrSettings::default()
                },
            )
            .unwrap();
            assert_eq!(slide_count, 0, "slides must be mounted from inert JSON");
            assert_eq!(container_count, 1);
            assert_eq!(script_count, 1, "one viewer bootstrap only");
            assert!(!data.contains('<'));
            let records: serde_json::Value = serde_json::from_str(&data).unwrap();
            let expected = expected
                .into_iter()
                .map(|slide| {
                    serde_json::json!({
                        "key": slide.key().as_str(), "index": slide.index(), "html": slide.html()
                    })
                })
                .collect::<Vec<_>>();
            assert_eq!(records, serde_json::json!(expected));
        }
        assert!(render_slide_capture_document(&deck, 0).is_none());
        assert!(render_slide_capture_document(&deck, 3).is_none());
    }

    #[test]
    fn scroll_metadata_round_trips_escaped_values() {
        let deck = render_checked_deck("# First\n");
        let title = "A &<>\" title";
        let page_url = url::Url::parse("https://example.com/a/b/?a=1&b=\"<>#part").unwrap();
        let image_url = page_url.join("og.png").unwrap();
        assert_eq!(image_url.as_str(), "https://example.com/a/b/og.png");
        let og = ScrollOg {
            page_url,
            image_url,
            image_width: 1280,
            image_height: 720,
        };
        let html = render_scroll_document(&deck, Some(title), Some(&og));
        let mut metadata = BTreeMap::new();
        let mut title_text = String::new();
        rewrite_str(
            &html,
            RewriteStrSettings {
                element_content_handlers: vec![
                    element!("meta[content]", |el| {
                        let name = el
                            .get_attribute("property")
                            .or_else(|| el.get_attribute("name"))
                            .unwrap();
                        let value = el.get_attribute("content").unwrap();
                        metadata
                            .insert(name, html_escape::decode_html_entities(&value).into_owned());
                        Ok(())
                    }),
                    lol_html::text!("title", |text| {
                        title_text.push_str(text.as_str());
                        Ok(())
                    }),
                ],
                ..RewriteStrSettings::default()
            },
        )
        .unwrap();
        assert_eq!(html_escape::decode_html_entities(&title_text), title);
        assert_eq!(metadata["og:title"], title);
        assert_eq!(metadata["twitter:title"], title);
        assert_eq!(metadata["og:url"], og.page_url.as_str());
        assert_eq!(metadata["og:image"], og.image_url.as_str());
        assert_eq!(metadata["twitter:image"], og.image_url.as_str());
        assert_eq!(metadata["og:image:width"], "1280");
        assert_eq!(metadata["og:image:height"], "720");
    }

    fn render_checked_deck_with_layout(markdown: &str, layout: Layout) -> Deck<Rendered> {
        render_checked_deck_with_layout_and_css(markdown, layout, "")
    }

    fn render_checked_deck_with_code_images(markdown: &str, layout: Layout) -> Deck<Rendered> {
        let highlighter = crate::highlight::Highlighter::defaults();
        let frontmatter = parse_frontmatter(markdown).unwrap();
        let parsed = parse_markdown_impl(markdown, frontmatter, &highlighter).unwrap();
        let temp = tempfile::tempdir().unwrap();
        let transformed = crate::code_images::transform_code_images(
            parsed,
            &UnusedSvgRunner,
            &UnusedEmbedRenderer,
            &UnusedOEmbedFetcher,
            &temp.path().join(crate::CODE_IMAGES_CACHE_DIR),
            &temp.path().join(crate::EMBEDS_CACHE_DIR),
        )
        .unwrap();
        let checked = check_deck(map_by_convention(transformed, &layout).unwrap()).unwrap();
        render_checked_with_css(checked, "")
    }

    fn render_checked_deck_with_layout_and_css(
        markdown: &str,
        layout: Layout,
        theme_css: &str,
    ) -> Deck<Rendered> {
        let checked = check_deck(
            map_by_convention(
                parse_markdown(markdown, &crate::highlight::Highlighter::defaults()).unwrap(),
                &layout,
            )
            .unwrap(),
        )
        .unwrap();
        render_checked_with_css(checked, theme_css)
    }

    fn title_body_layout() -> Layout {
        parse_layout(
            "title-body",
            r#"<section><h1><slot name="title" accepts="inline" arity="1"></slot></h1><slot name="body" accepts="blocks" arity="0..*"></slot></section>"#,
        )
        .unwrap()
    }

    fn multi_title_layout() -> Layout {
        parse_layout(
            "multi-title",
            r#"<section><slot name="title" accepts="inline" arity="1..*"></slot></section>"#,
        )
        .unwrap()
    }

    fn strip_export_measure_annotations(html: &str) -> String {
        rewrite_str(
            html,
            RewriteStrSettings {
                element_content_handlers: vec![element!("*", |element| {
                    for attribute in [
                        "data-peitho-slot",
                        "data-peitho-accepts",
                        "data-peitho-frag",
                        "data-peitho-export-raster",
                        "data-peitho-step",
                    ] {
                        element.remove_attribute(attribute);
                    }
                    Ok(())
                })],
                document_content_handlers: vec![doc_comments!(|comment| {
                    if comment.text().starts_with("peitho-frag") {
                        comment.remove();
                    }
                    Ok(())
                })],
                ..RewriteStrSettings::new()
            },
        )
        .unwrap()
    }

    fn assert_export_measure_preserves_html(deck: &Deck<Rendered>) {
        let document =
            render_export_measure_document(&deck.check_stylesheet_imports_with(|_| true)).unwrap();
        let body = export_measure_slide_body(&document);
        let measured = body
            .strip_prefix("  <div class=\"peitho-slide-wrap\">")
            .unwrap()
            .strip_suffix("</div>\n")
            .unwrap();
        assert_eq!(
            strip_export_measure_annotations(measured),
            deck.slides()[0].html()
        );
    }

    fn render_export_fragment_fixture(
        accepts: Accepts,
        fragments: Vec<SourceFragment>,
    ) -> Deck<Rendered> {
        let layout = parse_layout("fragments", &format!(r#"<section><h2><slot name="empty" accepts="inline" arity="0..*"></slot></h2><slot name="body" accepts="{accepts}" arity="0..*"></slot><footer>Static</footer></section>"#)).unwrap();
        let fragments = fragments
            .into_iter()
            .map(|fragment| {
                fragment
                    .try_map_image_src::<ResolvedImagePath, (), _>(|_| {
                        Ok(ResolvedImagePath::from_string(
                            "assets/0123456789abcdef-image.png".to_owned(),
                        ))
                    })
                    .unwrap()
            })
            .collect();
        let checked = CheckedSlide::new(
            0,
            0,
            SlideKey::new("fragments").unwrap(),
            layout,
            BTreeMap::from([(SlotName::new("body").unwrap(), fragments)]),
            false,
            3,
            false,
            None,
        )
        .unwrap();
        render_deck(
            Deck::checked(DeckSettings::default(), vec![checked]),
            &Highlighter::defaults(),
            ThemeCss::new(String::new()),
            EditAnnotations::Off,
            &LayoutAssets::default(),
        )
        .unwrap()
    }

    #[test]
    fn export_measure_annotations_preserve_fragment_html() {
        let inline = render_checked_deck_with_layout(
            "::: {slot=title}\n\n# First\n\n## Second\n\n::: ",
            multi_title_layout(),
        );
        assert_export_measure_preserves_html(&inline);
        for (accepts, fragments) in [
            (
                Accepts::Text,
                vec![SourceFragment::text_for_test(7, "Text **slot**.")],
            ),
            (
                Accepts::List,
                vec![SourceFragment::list(7, "- one\n- two\n")],
            ),
            (
                Accepts::Image,
                vec![SourceFragment::image(
                    7,
                    "Picture",
                    RawImagePath::new("image.png", 7).unwrap(),
                )],
            ),
            (
                Accepts::Image,
                vec![SourceFragment::image(
                    7,
                    "Revealed",
                    RawImagePath::new("image.png", 7).unwrap(),
                )
                .with_reveal_span(RevealSpan { start: 1, len: 1 })],
            ),
            (
                Accepts::Blocks,
                vec![SourceFragment::math(7, "<span>math</span>", "x")],
            ),
            (
                Accepts::Blocks,
                vec![SourceFragment::math(7, "<span>math</span>", "x")
                    .with_reveal_span(RevealSpan { start: 1, len: 1 })],
            ),
            (
                Accepts::Blocks,
                vec![SourceFragment::embed_card(
                    7,
                    "<article>Card</article>",
                    "Card",
                )],
            ),
            (
                Accepts::Blocks,
                vec![
                    SourceFragment::embed_card(7, "<article>Card</article>", "Card")
                        .with_reveal_span(RevealSpan { start: 1, len: 1 }),
                ],
            ),
            (
                Accepts::Blocks,
                vec![SourceFragment::generic_embed_card(
                    7,
                    None::<RawImagePath>,
                    "",
                    Some("Generic".into()),
                    None,
                    None,
                    "https://example.com",
                    "Generic",
                )],
            ),
            (
                Accepts::Blocks,
                vec![SourceFragment::generic_embed_card(
                    7,
                    None::<RawImagePath>,
                    "",
                    Some("Generic".into()),
                    None,
                    None,
                    "https://example.com",
                    "Generic",
                )
                .with_reveal_span(RevealSpan { start: 1, len: 1 })],
            ),
            (
                Accepts::Blocks,
                vec![SourceFragment::heading(7, 2, "## Revealed", "Revealed")
                    .with_reveal_span(RevealSpan { start: 1, len: 1 })],
            ),
            (
                Accepts::Blocks,
                vec![SourceFragment::blockquote(
                    7,
                    "> | A | B |\n> | :- | -: |\n> | a | b |\n",
                )],
            ),
        ] {
            assert_export_measure_preserves_html(&render_export_fragment_fixture(
                accepts, fragments,
            ));
        }
        let breaks = render_checked_deck_with_layout(
            "---\nbreaks: true\n---\n# T\n\nFirst line\nsecond line.\n\n> Quote line\n> next line.",
            title_body_layout(),
        );
        assert!(breaks.slides()[0].html().contains("<br />"));
        assert_export_measure_preserves_html(&breaks);
    }

    #[test]
    fn export_measure_deleted_slots_preserve_structure_and_containing_block() {
        let deck = render_checked_deck_with_layout("# T", title_body_layout());
        let document =
            render_export_measure_document(&deck.check_stylesheet_imports_with(|_| true)).unwrap();
        assert!(document.contains(".peitho-slide { transform: scale(1); }"));
        assert!(document.contains(".peitho-slide-wrap { will-change: transform; }"));
        let records = export_page_records(&document);
        assert_eq!(
            records[0]["slots"],
            serde_json::json!([
                {"name":"title","empty":false},{"name":"body","empty":true}
            ])
        );
        assert!(!export_measure_slide_body(&document).contains("<slot"));
        assert_export_measure_preserves_html(&deck);
    }

    #[test]
    fn export_page_records_identify_ir_tables_independently_of_layout_scripts() {
        let deck = render_checked_deck_with_layout(
            "# Table\n\n| Head |\n| --- |\n| Cell |\n",
            title_body_layout(),
        );
        let document =
            render_export_measure_document(&deck.check_stylesheet_imports_with(|_| true)).unwrap();
        let records = export_page_records(&document);
        assert_eq!(
            records[0]["slots"][1]["tables"],
            serde_json::json!(["body:0"])
        );
        assert!(records[0]["slots"][0].get("tables").is_none());
    }

    #[test]
    fn export_measure_page_records_distinguish_deleted_and_reveal_hidden_slots() {
        let deck = render_checked_deck_with_layout("---\npublic_reveal: steps\n---\n# Reveal\n\n::: {reveal}\n\nFuture.\n\n:::\n\n---\n# Plain\n\n---\n# Emphasis\n\n```rust {|1@2|2@1}\nlet a = 1;\nlet b = 2;\n```", title_body_code_layout());
        let document =
            render_export_measure_document(&deck.check_stylesheet_imports_with(|_| true)).unwrap();
        let records = export_page_records(&document);
        assert_eq!(
            records
                .as_array()
                .unwrap()
                .iter()
                .map(|record| serde_json::json!([record["key"], record["step"]]))
                .collect::<Vec<_>>(),
            vec![
                serde_json::json!(["reveal", 0]),
                serde_json::json!(["reveal", 1]),
                serde_json::json!(["plain", 0]),
                serde_json::json!(["emphasis", 0]),
                serde_json::json!(["emphasis", 1]),
                serde_json::json!(["emphasis", 2])
            ]
        );
        for (page, body_empty, code_empty) in [
            (0, false, true),
            (1, false, true),
            (2, true, true),
            (3, true, false),
            (4, true, false),
            (5, true, false),
        ] {
            assert_eq!(
                records[page]["slots"],
                serde_json::json!([
                    {"name":"title","empty":false},{"name":"body","empty":body_empty},{"name":"code","empty":code_empty}
                ])
            );
        }
    }

    #[test]
    fn export_measure_slot_emission_requires_exact_fragment_ids() {
        let deck = render_export_fragment_fixture(
            Accepts::Blocks,
            vec![SourceFragment::math(7, "<span>math</span>", "x")],
        );
        let name = SlotName::new("body").unwrap();
        let slot = deck.slides()[0].slots().get(&name).unwrap();
        for (html, id) in [
            ("<div>unannotated math</div>", "body:0"),
            (
                r#"<div data-peitho-frag="body:0"></div><div data-peitho-frag="extra:9"></div>"#,
                "extra:9",
            ),
        ] {
            let error =
                verify_measure_slot_annotations(html, "fragments", &name, slot).unwrap_err();
            for expected in [
                "slide 'fragments'",
                "slot 'body'",
                &format!("fragment '{id}'"),
            ] {
                assert!(error.message.contains(expected), "{error}");
            }
        }
        verify_measure_slot_annotations(
            r#"<div data-peitho-frag="body:0"></div>"#,
            "fragments",
            &name,
            slot,
        )
        .unwrap();
    }

    #[test]
    fn export_measure_table_after_inline_output_preserves_pulldown_bytes() {
        let source = SourceFragment::table(7, "| H |\n| - |\n| C |\n")
            .try_map_image_src::<ResolvedImagePath, (), _>(|_| unreachable!())
            .unwrap();
        let annotation = MeasureFragment {
            key: "table",
            slot: "body",
            id: "body:0".into(),
            source: &source,
            content: ContentKind::Text,
        };
        let events = || {
            std::iter::once(BodyMarkdownEvent {
                event: Event::Text("prefix".into()),
                range: 0..0,
                reveal_step: None,
            })
            .chain(
                Parser::new_ext(source.markdown(), BODY_MARKDOWN_OPTIONS)
                    .into_offset_iter()
                    .map(|(event, range)| BodyMarkdownEvent {
                        event,
                        range,
                        reveal_step: None,
                    }),
            )
        };
        let mut ordinary = String::new();
        html::push_html(&mut ordinary, events().map(|event| event.event));
        let sources = [BodyMarkdownSource {
            range: 0..source.markdown().len(),
            fragment: BodyMarkdownFragment {
                measure_fragment: MeasureAnnotations::On(&annotation),
                ..BodyMarkdownFragment::from_source(&source)
            },
        }];
        let mut annotated = String::new();
        render_body_markdown_events(
            &mut annotated,
            &sources,
            events(),
            off_body_render_context(false, &BTreeMap::new(), &Highlighter::defaults()),
        )
        .unwrap();
        assert_eq!(strip_export_measure_annotations(&annotated), ordinary);
    }

    fn render_export_measure_document_fixture() -> String {
        let layout = parse_layout("fixture", r#"<section><h2><slot name="subtitle" accepts="inline" arity="0..*"></slot></h2><slot name="body" accepts="blocks" arity="0..*"></slot><slot name="code" accepts="code" arity="0..*"></slot><img class="logo" src="assets/broken.png"><script>
window.layoutRuns = (window.layoutRuns ?? 0) + 1;
window.hadBacklog = Array.isArray(window.__peithoShadowRoots);
window.addEventListener("peitho:shadow-mounted", (event) => {
  window.announcements = (window.announcements ?? 0) + 1;
  event.detail.root.setAttribute("data-announced", "true");
});
if (window.task7Scenario === "layout-error") {
  window.dispatchEvent(new ErrorEvent("error", { message: "first layout failure" }));
  window.dispatchEvent(new ErrorEvent("error", { message: "later layout failure" }));
}
if (window.task7Scenario === "resource-error") {
  document.querySelector(".logo").dispatchEvent(new Event("error", { bubbles: false }));
}
if (window.task7Scenario === "canvas-error") {
  const canvas = document.createElement("canvas");
  document.querySelector("section").append(canvas);
}
</script></section>"#).unwrap();
        let deck = render_checked_deck_with_layout("---\npublic_reveal: steps\npage_numbers: current\n---\n<!-- {\"key\":\"slide\"} -->\n::: {reveal}\n\nFirst.\n\nSecond.\n\n:::\n", layout);
        render_export_measure_document(&deck.check_stylesheet_imports_with(|_| true)).unwrap()
    }

    #[test]
    fn export_measure_document_fixture_matches_rust_output() {
        // Keep an independently runnable TS fixture, with Rust as the drift authority.
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../packages/peitho-present/test/fixtures/export-measure-document.html");
        let rendered = render_export_measure_document_fixture();
        if std::env::var_os("UPDATE_EXPORT_MEASURE_FIXTURE").is_some() {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, &rendered).unwrap();
        }
        const REGENERATE: &str = "UPDATE_EXPORT_MEASURE_FIXTURE=1 cargo test -p peitho-core --lib render::tests::export_measure_document_fixture_matches_rust_output -- --exact";
        let fixture = std::fs::read_to_string(path).unwrap_or_else(|cause| {
            panic!("Cannot read the export measurement document fixture: {cause}. Regenerate after rebuilding the bundles:\n{REGENERATE}");
        });
        assert!(fixture == rendered,
            "export measurement document fixture drifted. Regenerate after rebuilding the bundles:\n{REGENERATE}");
    }

    #[test]
    fn export_measure_document_emits_one_static_capture_sheet_as_the_first_layer() {
        let css = "@layer theme { p { transition: all .3s; animation: fade .4s both; } }";
        let deck =
            render_checked_deck_with_layout_and_css("# Title\n\nBody", title_body_layout(), css);
        let html =
            render_export_measure_document(&deck.check_stylesheet_imports_with(|_| true)).unwrap();
        assert_eq!(
            html.matches("<style data-peitho-export-capture>").count(),
            1
        );
        let first_style = html.split_once("<style").unwrap().1;
        let (capture, rest) = first_style.split_once("</style>").unwrap();
        assert!(capture.starts_with(" data-peitho-export-capture>"));
        assert_eq!(capture.matches("@layer").count(), 1);
        let (_, layer) = capture
            .split_once("@layer peitho-export-capture {")
            .unwrap();
        assert_eq!(layer.trim(), "}");
        assert!(rest.contains(css));
        assert!(rest.contains("<body>"));
        assert_eq!(deck.css(), css);
    }

    #[test]
    fn export_measure_document_inlines_css_and_escapes_style_end_tags() {
        let css = r#"@font-face { font-family: deck; src: url("fonts/deck.woff2"); }
.peitho-slide { background-image: url("assets/background.png"); }
p::after { content: "日本語 </style></STYLE></StYlE></stylemore> </styling> </stylé> <\/style>"; }"#;
        let expected_css = r#"@font-face { font-family: deck; src: url("fonts/deck.woff2"); }
.peitho-slide { background-image: url("assets/background.png"); }
p::after { content: "日本語 <\/style><\/STYLE><\/StYlE><\/stylemore> </styling> </stylé> <\/style>"; }"#;
        let deck =
            render_checked_deck_with_layout_and_css("# Title\n\nBody", title_body_layout(), css);
        let html =
            render_export_measure_document(&deck.check_stylesheet_imports_with(|_| true)).unwrap();
        assert!(html.contains(&format!(
            "  <style>\n{expected_css}\n  </style>\n  <title>Peitho Export Measurement</title>"
        )));
        assert!(!html.contains(r#"<link rel="stylesheet" href="peitho.css">"#));
        assert_eq!(deck.css(), css);
    }

    fn export_measure_slide_body(document: &str) -> &str {
        document
            .split_once("<body>\n")
            .unwrap()
            .1
            .split_once("</body>")
            .unwrap()
            .0
    }

    fn export_page_records(document: &str) -> serde_json::Value {
        let json = document
            .split_once(r#"id="peitho-export-pages">"#)
            .unwrap()
            .1
            .split_once("</script>")
            .unwrap()
            .0;
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn export_measure_document_is_private_and_reuses_public_steps() {
        let layout = parse_layout("measure", r#"<section><h1><slot name="title" accepts="inline" arity="1..*"></slot></h1><slot name="body" accepts="blocks" arity="0..*"></slot><slot name="code" accepts="code" arity="0..*"></slot><slot name="unused" accepts="text" arity="0..*"></slot></section>"#).unwrap();
        let body = "::: {slot=title}\n\n# First *heading*\n\n## Second **heading**\n\n:::\n\n- one\n\n- two\n\nClaim[^n].\n\n[^n]: Note body.\n\n```rust title=main.rs\nfn main() {}\n```\n\n```text\nplain\n```\n\n::: {reveal}\n\nLater.\n\n:::\n\n<!-- speaker secret -->\n";
        let rendered = render_checked_deck_with_layout(&format!("---\npublic_reveal: steps\npage_numbers: current_of_total\nlang: ja\nresolution: 2560x1440\n---\n{body}"), layout.clone());
        let ordinary = rendered.slides()[0].html().to_owned();
        let pdf = render_pdf_document(&rendered);
        let lint = render_lint_document(&rendered);
        let scroll = render_scroll_document(&rendered, Some("Measure"), None);
        let html =
            render_export_measure_document(&rendered.check_stylesheet_imports_with(|_| true))
                .unwrap();
        let slide = export_measure_slide_body(&html);
        assert_eq!(rendered.slides()[0].html(), ordinary);
        assert_eq!(render_pdf_document(&rendered), pdf);
        assert_eq!(render_lint_document(&rendered), lint);
        assert_eq!(
            render_scroll_document(&rendered, Some("Measure"), None),
            scroll
        );
        for output in [
            &ordinary,
            &pdf,
            &lint,
            &scroll,
            &render_present_index(AspectRatio::default(), rendered.settings().lang()),
            &render_preview_index(AspectRatio::default(), rendered.settings().lang()),
        ] {
            assert!(!output.contains("data-peitho-frag="));
            assert!(!output.contains("<!--peitho-frag"));
            assert!(!output.contains("data-peitho-slot="));
            assert!(!output.contains("scrollbar-width: none;"));
        }
        assert!(slide.contains("<!--peitho-frag title:0-->First <em>heading</em><!--peitho-frag--> <!--peitho-frag title:1-->Second <strong>heading</strong><!--peitho-frag-->"), "{slide}");
        assert!(slide.contains(r#"data-peitho-frag="body:0""#));
        assert!(slide.contains(r#"data-peitho-frag="code:0""#));
        assert!(slide.contains(r#"data-peitho-frag="code:1""#));
        assert!(!slide.contains(r#"data-peitho-slot="unused""#));
        assert!(slide.contains(r#"data-peitho-page-number="1" data-peitho-page-total="1""#));
        assert!(slide.contains(r#"data-peitho-step="1""#));
        assert_eq!(
            export_page_records(&html),
            serde_json::json!([{"key":"slide-1","step":0,"slots":[{"name":"title","empty":false},{"name":"body","empty":false},{"name":"code","empty":false},{"name":"unused","empty":true}]},
                {"key":"slide-1","step":1,"slots":[{"name":"title","empty":false},{"name":"body","empty":false},{"name":"code","empty":false},{"name":"unused","empty":true}]}])
        );
        assert!(html.contains(r#"<html lang="ja">"#));
        assert!(html.contains("--peitho-canvas-width: 1280px;"));
        assert!(html.contains("--peitho-canvas-height: 720px;"));
        // Measurement and captures inside the viewport must share the full canvas
        // width with classic scrollbars. Originally found with captureBeyondViewport;
        // #917 changed the capture method. Removing this rule has not been measured.
        assert_eq!(html.matches("html { scrollbar-width: none; }").count(), 1);
        assert!(!html.contains("2560px"));
        assert!(!html.contains(PDF_FLATTEN_JS));
        assert!(!html.contains("speaker secret"));
        assert_eq!(strip_edit_annotations(&html), html);
        let announce = html.find("PeithoViewer.announceParsedSlides(").unwrap();
        let expand = html.find("PeithoViewer.expandRevealStepPages(").unwrap();
        let measure = html.find("var PeithoExportMeasure =").unwrap();
        assert!(announce < expand && expand < measure);
        assert!(!html.contains("PeithoViewer.executeInlineScripts("));
        let omitted = render_checked_deck_with_layout(body, layout.clone());
        let final_mode = render_checked_deck_with_layout(
            &format!("---\npublic_reveal: final\n---\n{body}"),
            layout,
        );
        let final_html =
            render_export_measure_document(&final_mode.check_stylesheet_imports_with(|_| true))
                .unwrap();
        assert_eq!(
            render_export_measure_document(&omitted.check_stylesheet_imports_with(|_| true))
                .unwrap(),
            final_html
        );
        assert_eq!(
            export_page_records(&final_html),
            serde_json::json!([{"key":"slide-1","step":1,"slots":[{"name":"title","empty":false},{"name":"body","empty":false},{"name":"code","empty":false},{"name":"unused","empty":true}]}])
        );
        assert!(!final_html.contains("PeithoViewer.expandRevealStepPages("));
    }

    #[test]
    fn export_measure_inline_single_fragment_uses_comments() {
        let rendered = render_checked_deck_with_layout("# One *heading*", title_body_layout());
        let html =
            render_export_measure_document(&rendered.check_stylesheet_imports_with(|_| true))
                .unwrap();
        let body = export_measure_slide_body(&html);
        assert!(
            body.contains("<!--peitho-frag title:0-->One <em>heading</em><!--peitho-frag-->"),
            "{body}"
        );
        assert!(!body.contains("data-peitho-frag="));
        assert_eq!(body.matches("<span").count(), 1);
        assert_eq!(body.matches("data-peitho-slot=").count(), 1);
    }

    #[test]
    fn export_measure_annotations_preserve_ordinary_html_bytes_without_wrappers() {
        for source in [
            "# Title\n\nParagraph **one**.\n\n> Quote.\n\n- first\n\n- second\n  - nested\n\n| Left | Center |\n| :--- | :---: |\n| a | b |\n\nClaim[^n].\n\n[^n]: Note.\n\n```rust title=main.rs\nlet x = 1;\n```",
            "# T\n\n::: {reveal}\n\n> Quote.\n\n- first\n- second\n\n| H |\n| - |\n| C |\n\n```rust title=main.rs\nlet x = 1;\n```\n\n:::",
            "# T\n\n```rust {|1|2}\nlet a = 1;\nlet b = 2;\n```",
        ] {
            let rendered = render_checked_deck_with_layout(source, title_body_code_layout());
            let html = render_export_measure_document(&rendered.check_stylesheet_imports_with(|_| true)).unwrap();
            let body = export_measure_slide_body(&html).strip_prefix("  <div class=\"peitho-slide-wrap\">").unwrap().strip_suffix("</div>\n").unwrap();
            let slide = &rendered.slides()[0];
            let stripped = strip_export_measure_annotations(body);
            assert_eq!(stripped, slide.html(), "annotation removal must restore exact bytes for {source}");
        }
    }

    #[test]
    fn export_measure_joined_lists_footnotes_code_and_table_keep_their_roots() {
        let source = "# T\n\n::: {slot=body}\n\n- first\n\n:::\n\n::: {slot=body}\n\n- second\n  - nested\n\n:::\n\nClaim[^n].\n\n[^n]: Note.\n\n| H |\n| - |\n| C |\n\n```rust title=main.rs\nlet x = 1;\n```\n\n```text\nnext\n```";
        let rendered = render_checked_deck_with_layout(source, title_body_code_layout());
        let html =
            render_export_measure_document(&rendered.check_stylesheet_imports_with(|_| true))
                .unwrap();
        let body = export_measure_slide_body(&html);
        assert_eq!(
            body.matches("<ul>").count(),
            rendered.slides()[0].html().matches("<ul>").count()
        );
        assert!(body.contains(r#"<li data-peitho-frag="body:0">"#), "{body}");
        assert!(body.contains(r#"<li data-peitho-frag="body:1">"#), "{body}");
        assert!(body.contains("<li>nested</li>"), "{body}");
        let footnote = opening_tag(body, "<div class=\"peitho-footnotes\"");
        assert!(footnote.contains("data-peitho-frag="));
        let table = opening_tag(body, "<table");
        assert!(table.contains("data-peitho-frag="));
        let titled = opening_tag(body, "<figure class=\"code-block\"");
        assert!(titled.contains(r#"data-peitho-slot="code""#));
        assert!(titled.contains(r#"data-peitho-frag="code:0""#));
        let plain = body.split_once("</figure>").unwrap().1;
        let pre = opening_tag(plain, "<pre");
        assert!(pre.contains(r#"data-peitho-slot="code""#));
        assert!(pre.contains(r#"data-peitho-frag="code:1""#));
    }

    #[test]
    fn export_measure_bootstrap_is_early_scoped_and_preserves_terminal_errors() {
        let layout = parse_layout("script", r#"<section><slot name="body" accepts="blocks" arity="0..*"></slot><script>window.layoutRan = true;</script></section>"#).unwrap();
        let rendered = render_checked_deck_with_layout("Body.", layout);
        let html =
            render_export_measure_document(&rendered.check_stylesheet_imports_with(|_| true))
                .unwrap();
        let listener = html.find("window.addEventListener(\"error\"").unwrap();
        let rejection = html
            .find("window.addEventListener(\"unhandledrejection\"")
            .unwrap();
        let backlog = html
            .find("PeithoViewer.shadowMountedBacklog(window)")
            .unwrap();
        let layout = html.find("window.layoutRan").unwrap();
        assert!(listener < layout && rejection < layout && backlog < layout);
        assert!(listener < html.find("\n  <style>\n").unwrap());
        assert!(html.contains("Symbol.for(\"peitho.export.measure\")"));
        assert!(html.contains("PeithoExportMeasure.measureExport(document, options)"));
        assert!(html.contains("if (!root.hasAttribute(ERROR))"));
        assert!(html.contains("(() => {"));
    }

    #[test]
    fn export_measure_declares_every_empty_slot_in_declaration_order() {
        let layout = parse_layout("empty", r#"<section><slot name="z" accepts="inline" arity="0..*"></slot><slot name="a" accepts="blocks" arity="0..*"></slot><slot name="t" accepts="text" arity="0..*"></slot><slot name="l" accepts="list" arity="0..*"></slot><slot name="c" accepts="code" arity="0..*"></slot><slot name="i" accepts="image" arity="0..*"></slot></section>"#).unwrap();
        let checked = CheckedSlide::new(
            0,
            0,
            SlideKey::new("empty").unwrap(),
            layout,
            BTreeMap::new(),
            false,
            0,
            false,
            None,
        )
        .unwrap();
        let rendered = render_deck(
            Deck::checked(DeckSettings::default(), vec![checked]),
            &Highlighter::defaults(),
            ThemeCss::new(String::new()),
            EditAnnotations::Off,
            &LayoutAssets::default(),
        )
        .unwrap();
        assert_eq!(
            rendered.slides()[0].html(),
            r#"<section data-slide-key="empty" data-empty-slots="a c i l t z" class="peitho-slide"></section>"#
        );
        let html =
            render_export_measure_document(&rendered.check_stylesheet_imports_with(|_| true))
                .unwrap();
        let body = export_measure_slide_body(&html);
        assert!(!body.contains("<slot"));
        assert!(!body.contains("data-peitho-slot="));
        assert_eq!(
            export_page_records(&html)[0]["slots"],
            serde_json::json!([
                {"name":"z","empty":true},{"name":"a","empty":true},{"name":"t","empty":true},
                {"name":"l","empty":true},{"name":"c","empty":true},{"name":"i","empty":true}
            ])
        );
        assert!(!body.contains("data-peitho-frag="));
    }

    #[test]
    fn export_measure_raster_classification_matches_validation() {
        let image = |extension: &str| {
            SourceFragment::image(
                9,
                "picture",
                ResolvedImagePath::from_string(format!(
                    "assets/0123456789abcdef-picture.{extension}"
                )),
            )
        };
        let fragments = BTreeMap::from([
            (
                SlotName::new("body").unwrap(),
                vec![
                    SourceFragment::math(3, "<span>x</span>", "x")
                        .try_map_image_src::<ResolvedImagePath, (), _>(|_| unreachable!())
                        .unwrap(),
                    SourceFragment::embed_card(4, "<article>Card</article>", "Card")
                        .try_map_image_src::<ResolvedImagePath, (), _>(|_| unreachable!())
                        .unwrap(),
                    SourceFragment::generic_embed_card(
                        5,
                        None::<RawImagePath>,
                        "",
                        Some("Generic card".to_owned()),
                        None,
                        None,
                        "https://example.com",
                        "Generic card",
                    )
                    .try_map_image_src::<ResolvedImagePath, (), _>(|_| unreachable!())
                    .unwrap(),
                ],
            ),
            (
                SlotName::new("image").unwrap(),
                vec![
                    image("svg"),
                    image("WEBP"),
                    image("png"),
                    image("jpeg"),
                    image("gif"),
                ],
            ),
        ]);
        let layout = parse_layout("raster", r#"<section><slot name="body" accepts="blocks" arity="0..*"></slot><slot name="image" accepts="image" arity="0..*"></slot></section>"#).unwrap();
        let checked = CheckedSlide::new(
            0,
            0,
            SlideKey::new("raster").unwrap(),
            layout,
            fragments,
            false,
            0,
            false,
            None,
        )
        .unwrap();
        let rendered = render_deck(
            Deck::checked(DeckSettings::default(), vec![checked]),
            &Highlighter::defaults(),
            ThemeCss::new(String::new()),
            EditAnnotations::Off,
            &LayoutAssets::default(),
        )
        .unwrap();
        let html =
            render_export_measure_document(&rendered.check_stylesheet_imports_with(|_| true))
                .unwrap();
        let body = export_measure_slide_body(&html);
        for id in ["body:0", "body:1", "body:2", "image:0", "image:1"] {
            let prefix = format!(r#"data-peitho-frag="{id}""#);
            let after = body
                .split_once(&prefix)
                .unwrap()
                .1
                .split_once('>')
                .unwrap()
                .0;
            assert!(after.contains("data-peitho-export-raster"), "{id}: {body}");
        }
        assert_eq!(body.matches("data-peitho-export-raster").count(), 5);
    }

    #[test]
    fn export_measure_reuses_user_syntax_and_resolved_layout_assets() {
        let _guard = crate::highlight::lock_user_syntax_tests();
        let dir = tempfile::tempdir().unwrap();
        let syntax = dir.path().join("custom.sublime-syntax");
        std::fs::write(&syntax, "name: Measurement Custom\nfile_extensions: [measurecustom]\nscope: source.measurecustom\ncontexts:\n  main:\n    - match: 'HELLO'\n      scope: keyword.control.measurecustom\n").unwrap();
        let highlighter = Highlighter::with_user_files(&[syntax]).unwrap();
        let layout = parse_layout("custom", r#"<section><img src="static.svg"><slot name="body" accepts="blocks" arity="0..*"></slot><slot name="code" accepts="code" arity="0..*"></slot></section>"#).unwrap();
        let checked = check_deck(
            map_by_convention(
                parse_markdown(
                    "```measurecustom\nHELLO\n```\n\n> ```measurecustom\n> HELLO\n> ```",
                    &highlighter,
                )
                .unwrap(),
                &layout,
            )
            .unwrap(),
        )
        .unwrap();
        let (resolved, _) = crate::phase::resolve_image_paths(checked, |_| unreachable!()).unwrap();
        let assets = resolved_layout_assets(&[("custom", "static.svg", "static.svg")]);
        let rendered = render_deck(
            resolved,
            &highlighter,
            ThemeCss::new(".hl-keyword{color:red}".to_owned()),
            EditAnnotations::On,
            &assets,
        )
        .unwrap();
        drop(highlighter);
        drop(dir);
        let html =
            render_export_measure_document(&rendered.check_stylesheet_imports_with(|_| true))
                .unwrap();
        let body = export_measure_slide_body(&html);
        assert!(body.contains(r#"src="assets/0123456789abcdef-static.svg""#));
        assert_eq!(
            highlight_class_vocabulary(body),
            highlight_class_vocabulary(rendered.slides()[0].html())
        );
        assert!(body.contains("hl-measurecustom"));
        assert_eq!(strip_edit_annotations(body), body);
    }

    #[test]
    fn export_measure_unannotatable_fragment_is_a_located_render_error() {
        let layout = parse_layout(
            "broken",
            r#"<section><slot name="body" accepts="list" arity="1"></slot></section>"#,
        )
        .unwrap();
        // Defend the projection boundary even if future retained IR is malformed.
        let checked = CheckedSlide::new(
            0,
            0,
            SlideKey::new("broken").unwrap(),
            layout,
            BTreeMap::from([(
                SlotName::new("body").unwrap(),
                vec![SourceFragment::list(7, "<!-- no list root -->")
                    .try_map_image_src::<ResolvedImagePath, (), _>(|_| unreachable!())
                    .unwrap()],
            )]),
            false,
            0,
            false,
            None,
        )
        .unwrap();
        let rendered = render_deck(
            Deck::checked(DeckSettings::default(), vec![checked]),
            &Highlighter::defaults(),
            ThemeCss::new(String::new()),
            EditAnnotations::Off,
            &LayoutAssets::default(),
        )
        .unwrap();
        let error =
            render_export_measure_document(&rendered.check_stylesheet_imports_with(|_| true))
                .unwrap_err();
        assert!(error.message.contains("slide 'broken'"), "{error}");
        assert!(error.message.contains("slot 'body'"), "{error}");
        assert!(error.message.contains("fragment 'body:0'"), "{error}");
        assert_eq!(error.line, Some(7));
    }

    fn body_only_layout() -> Layout {
        parse_layout(
            "body-only",
            r#"<section><slot name="body" accepts="blocks" arity="0..*"></slot></section>"#,
        )
        .unwrap()
    }

    fn body_code_layout() -> Layout {
        parse_layout(
            "body-code",
            r#"<section><slot name="body" accepts="blocks" arity="0..*"></slot><slot name="code" accepts="code" arity="0..*"></slot></section>"#,
        )
        .unwrap()
    }

    fn title_body_code_layout() -> Layout {
        parse_layout(
            "title-body-code",
            r#"<section><slot name="title" accepts="inline" arity="1"></slot><slot name="body" accepts="blocks" arity="0..*"></slot><slot name="code" accepts="code" arity="0..*"></slot></section>"#,
        )
        .unwrap()
    }

    fn render_with_edit_annotations(
        markdown: &str,
        layout: Layout,
        edit_annotations: EditAnnotations,
    ) -> (Deck<Rendered>, Vec<crate::domain::SourceSpan>) {
        let highlighter = crate::highlight::Highlighter::defaults();
        let parsed = parse_markdown(markdown, &highlighter).unwrap();
        let spans = parsed.parsed_slides()[0]
            .editable_spans()
            .into_iter()
            .map(|span| span.source_span())
            .collect();
        let checked = check_deck(map_by_convention(parsed, &layout).unwrap()).unwrap();
        let (resolved, assets) = crate::phase::resolve_image_paths(checked, |request| {
            panic!(
                "unexpected image resolver call for {} on slide {}",
                request.raw.as_str(),
                request.slide_key.as_str()
            )
        })
        .unwrap();
        assert!(assets.is_empty());
        let rendered = render_deck(
            resolved,
            &highlighter,
            ThemeCss::new(String::new()),
            edit_annotations,
            &LayoutAssets::default(),
        )
        .unwrap();
        (rendered, spans)
    }

    fn span_for_slice(
        source: &str,
        spans: &[crate::domain::SourceSpan],
        expected: &str,
    ) -> crate::domain::SourceSpan {
        spans
            .iter()
            .copied()
            .find(|span| &source[span.start..span.end] == expected)
            .unwrap_or_else(|| panic!("missing editable span for {expected:?}"))
    }

    fn annotated_tag(tag: &str, span: crate::domain::SourceSpan, markdown: &str) -> String {
        format!(
            r#"<{tag} data-peitho-src="{}-{}" data-peitho-md="{}">"#,
            span.start,
            span.end,
            encode_edit_markdown_attribute(markdown)
        )
    }

    fn strip_edit_annotations(html: &str) -> String {
        let stripped = rewrite_str(
            html,
            RewriteStrSettings {
                element_content_handlers: vec![element!("[data-peitho-src]", |element| {
                    assert!(
                        element.get_attribute("data-peitho-md").is_some(),
                        "data-peitho-src must be paired with data-peitho-md"
                    );
                    element.remove_attribute("data-peitho-src");
                    element.remove_attribute("data-peitho-md");
                    Ok(())
                })],
                document_content_handlers: vec![doc_comments!(|comment| {
                    if comment.text().starts_with(EDIT_COMMENT_PREFIX) {
                        comment.remove();
                    }
                    Ok(())
                })],
                ..RewriteStrSettings::new()
            },
        )
        .expect("annotated slide HTML is valid");
        assert!(!stripped.contains("data-peitho-src"), "{html}");
        assert!(!stripped.contains("data-peitho-md"), "{html}");
        stripped
    }

    fn edit_comment_payloads(html: &str) -> Vec<serde_json::Value> {
        let mut payloads = Vec::new();
        rewrite_str(
            html,
            RewriteStrSettings {
                document_content_handlers: vec![doc_comments!(|comment| {
                    if let Some(payload) = comment.text().strip_prefix(EDIT_COMMENT_PREFIX) {
                        assert!(!payload.contains(['-', '>']), "{payload}");
                        payloads.push(serde_json::from_str(payload).unwrap());
                    }
                    Ok(())
                })],
                ..RewriteStrSettings::new()
            },
        )
        .unwrap();
        payloads
    }

    #[test]
    fn edit_comment_prefix_matches_preview_shell() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../packages/peitho-present/src/preview.ts");
        let shell = std::fs::read_to_string(path).unwrap();
        let declaration = format!(
            "export const EDIT_COMMENT_PREFIX = {};",
            serde_json::to_string(EDIT_COMMENT_PREFIX).unwrap()
        );
        assert!(
            shell.lines().any(|line| line == declaration),
            "{declaration}"
        );
    }

    #[test]
    fn find_private_annotation_returns_typed_hits() {
        for (html, expected, display) in [
            (
                r#"<p data-peitho-src="1-2">text</p>"#,
                PrivateAnnotationHit::EditSourceSpanAttribute,
                "attribute data-peitho-src",
            ),
            (
                r#"<p data-peitho-md="text">text</p>"#,
                PrivateAnnotationHit::EditMarkdownAttribute,
                "attribute data-peitho-md",
            ),
            (
                "<!--peitho-edit null-->",
                PrivateAnnotationHit::EditMarkerComment,
                "comment peitho-edit",
            ),
        ] {
            let hit = find_private_annotation(html).unwrap().unwrap();
            assert_eq!(hit, expected);
            assert_eq!(hit.display_name(), display);
            assert_eq!(hit.surface(), "preview-only");
        }
    }

    #[test]
    fn find_private_annotation_returns_typed_measurement_hits() {
        for (html, expected, display) in [
            (
                r#"<p data-peitho-frag="body:0">text</p>"#,
                PrivateAnnotationHit::MeasureFragmentAttribute,
                "attribute data-peitho-frag",
            ),
            (
                r#"<div data-peitho-slot="body">text</div>"#,
                PrivateAnnotationHit::MeasureSlotAttribute,
                "attribute data-peitho-slot",
            ),
            (
                r#"<div DATA-PEITHO-ACCEPTS="blocks">text</div>"#,
                PrivateAnnotationHit::MeasureAcceptsAttribute,
                "attribute data-peitho-accepts",
            ),
            (
                "<img data-peitho-export-raster>",
                PrivateAnnotationHit::MeasureRasterAttribute,
                "attribute data-peitho-export-raster",
            ),
            (
                "<!--peitho-frag body:0-->",
                PrivateAnnotationHit::MeasureMarkerComment,
                "comment peitho-frag",
            ),
            (
                "<!--peitho-frag-->",
                PrivateAnnotationHit::MeasureMarkerComment,
                "comment peitho-frag",
            ),
        ] {
            let hit = find_private_annotation(html).unwrap().unwrap();
            assert_eq!(hit, expected, "{html}");
            assert_eq!(hit.display_name(), display);
            assert_eq!(hit.surface(), "private export measurement");
        }
    }

    #[test]
    fn find_private_annotation_returns_first_nested_edit_or_measurement_hit() {
        for (html, expected) in [
            (
                "<section><div><p data-peitho-slot=body>first</p></div><!--peitho-frag--></section>",
                PrivateAnnotationHit::MeasureSlotAttribute,
            ),
            (
                "<section><span><!--peitho-frag body:0--></span><p data-peitho-md=raw>second</p></section>",
                PrivateAnnotationHit::MeasureMarkerComment,
            ),
            (
                "<section><!--peitho-edit null--><p data-peitho-frag=body:0>second</p></section>",
                PrivateAnnotationHit::EditMarkerComment,
            ),
            (
                "<section><p data-peitho-md=raw>first</p><div data-peitho-slot=body>second</div></section>",
                PrivateAnnotationHit::EditMarkdownAttribute,
            ),
            (
                "<p data-peitho-md=raw data-peitho-frag=body:0 data-peitho-src=1-4>body</p>",
                PrivateAnnotationHit::EditSourceSpanAttribute,
            ),
        ] {
            assert_eq!(find_private_annotation(html).unwrap(), Some(expected), "{html}");
        }
    }

    #[test]
    fn find_private_annotation_ignores_measurement_examples_and_step_attributes() {
        let html = concat!(
            "<p>data-peitho-frag data-peitho-slot data-peitho-accepts data-peitho-export-raster</p>",
            "<pre><code>&lt;p data-peitho-frag=&quot;body:0&quot; ",
            "data-peitho-slot=&quot;body&quot; data-peitho-accepts=&quot;blocks&quot; ",
            "data-peitho-export-raster=&quot;true&quot;&gt;&lt;/p&gt;</code></pre>",
            "<code>&lt;!--peitho-frag body:0--&gt;body&lt;!--peitho-frag--&gt;</code>",
            "<script>const example = '<!--peitho-frag--><p data-peitho-frag=body:0>';</script>",
            "<style>p::after { content: '<!--peitho-frag-->'; }</style>",
            "<p title='<!--peitho-frag--> data-peitho-frag' data-peitho-slot-example=body data-peitho-step=1>text</p>",
            "<!-- Example: peitho-frag body:0 --><!--peitho-fragment--><!--peitho-frag-example-->"
        );

        assert_eq!(find_private_annotation(html).unwrap(), None);
    }

    #[test]
    fn strip_edit_annotations_preserves_elements_and_unrelated_comments() {
        let html =
            r#"<span><!-- ordinary --><!--peitho-edit null--><span><em>text</em></span></span>"#;
        assert_eq!(
            strip_edit_annotations(html),
            r#"<span><!-- ordinary --><span><em>text</em></span></span>"#
        );
    }

    #[test]
    fn find_private_annotation_detects_nested_attribute_and_returns_first_hit() {
        let html = concat!(
            "<section><div><p data-peitho-md=\"raw\">first</p></div>",
            "<p data-peitho-src=\"1-4\">second</p></section>"
        );

        assert_eq!(
            find_private_annotation(html).unwrap(),
            Some(PrivateAnnotationHit::EditMarkdownAttribute)
        );
    }

    #[test]
    fn find_private_annotation_ignores_names_in_text_and_escaped_content() {
        let html = concat!(
            "<p>Attributes data-peitho-src and data-peitho-md are preview-only.</p>",
            "<pre><code>&lt;p data-peitho-src=&quot;1-4&quot; ",
            "data-peitho-md=&quot;raw&quot;&gt;&lt;/p&gt;</code></pre>",
            "<code>&lt;!--peitho-edit null--&gt;</code>",
            "<script>const example = '<!--peitho-edit null-->';</script>",
            "<!-- Example: peitho-edit null -->"
        );

        assert_eq!(find_private_annotation(html).unwrap(), None);
    }

    #[test]
    fn find_private_annotation_detects_marker_comments() {
        for html in [
            "<!--peitho-edit null--><section>body</section>",
            "<section><span><!--peitho-edit {broken}-->body</span></section>",
        ] {
            assert_eq!(
                find_private_annotation(html).unwrap(),
                Some(PrivateAnnotationHit::EditMarkerComment),
                "{html}"
            );
        }
    }

    #[test]
    fn find_private_annotation_propagates_html_rewrite_failure() {
        let err = find_private_annotation("<select><xmp><script>").unwrap_err();

        assert!(
            err.message
                .starts_with("internal render error: private annotation detection failed:"),
            "{}",
            err.message
        );
    }

    #[test]
    fn edit_annotations_on_minus_annotations_equals_off() {
        type LayoutFactory = fn() -> Layout;
        let cases: &[(&str, &str, LayoutFactory)] = &[
            (
                "loose list",
                "1. loose\n\n   second para\n\n2. loose2",
                body_only_layout,
            ),
            (
                "revealed loose list",
                "::: {reveal}\n\n1. loose\n\n   second para\n\n2. loose2\n\n:::",
                body_only_layout,
            ),
            (
                "list item with fenced code",
                "- before\n\n  ```rust\n  fn main() {}\n  ```\n\n- after",
                body_only_layout,
            ),
            (
                "merged adjacent lists",
                "- a\n\n```rust\nfn routed_elsewhere() {}\n```\n\n- b",
                body_code_layout,
            ),
            (
                "revealed blockquote",
                "::: {reveal}\n\n> rq\n\n:::",
                body_only_layout,
            ),
            (
                "nested lists",
                "- parent\n  - child\n    - grandchild",
                body_only_layout,
            ),
            (
                "table with alignments",
                "| Left | Right |\n| :--- | ---: |\n| a | b |",
                body_only_layout,
            ),
            (
                "blockquote paragraphs",
                "> first\n>\n> second",
                body_only_layout,
            ),
            (
                "slot group",
                "::: {slot=body}\n\nslot *text*\n\n:::",
                body_only_layout,
            ),
            (
                "revealed heading",
                "::: {reveal}\n\n## revealed heading\n\n:::",
                title_body_layout,
            ),
            ("inline slot single fragment", "# Title", title_body_layout),
            (
                "inline slot leading emphasis",
                "# *YAPC::Asia 2006 Tokyo* rest",
                title_body_layout,
            ),
            (
                "inline slot multiple fragments",
                "::: {slot=title}\n\n# First\n\n## Second\n\n:::",
                multi_title_layout,
            ),
            (
                "inline slot mixed eligibility",
                "::: {slot=title}\n\n# First\n\n## Second <!-- note -->\n\n:::",
                multi_title_layout,
            ),
            (
                "revealed paragraph",
                "::: {reveal}\n\nrevealed paragraph\n\n:::",
                body_only_layout,
            ),
            (
                "revealed table",
                "::: {reveal}\n\n| A | B |\n| :- | -: |\n| 1 | 2 |\n\n:::",
                body_only_layout,
            ),
            ("CJK", "日本語の **文章** です", body_only_layout),
            ("CRLF", "first\r\nsecond\r\n\r\nthird", body_only_layout),
        ];

        for (name, markdown, layout) in cases {
            let (off, _) = render_with_edit_annotations(markdown, layout(), EditAnnotations::Off);
            let (on, _) = render_with_edit_annotations(markdown, layout(), EditAnnotations::On);
            let off_html = off.slides()[0].html();
            let on_without_annotations = strip_edit_annotations(on.slides()[0].html());

            assert_eq!(on_without_annotations, off_html, "{name}");
        }
    }

    #[test]
    fn edit_annotations_on_marks_paragraphs_atx_setext_and_blockquotes() {
        let markdown = "::: {slot=body}\n\n# One\n\n## Two\n\n### Three\n\n#### Four\n\n##### Five\n\n###### Six\n\nSetext _heading_\n----------------\n\nPlain *paragraph*.\n\n> quoted *one*\n> quoted two\n\n:::";
        let (rendered, spans) =
            render_with_edit_annotations(markdown, body_only_layout(), EditAnnotations::On);
        let html = rendered.slides()[0].html();

        for (tag, source) in [
            ("h1", "One"),
            ("h2", "Two"),
            ("h3", "Three"),
            ("h4", "Four"),
            ("h5", "Five"),
            ("h6", "Six"),
            ("h2", "Setext _heading_"),
            ("p", "Plain *paragraph*."),
            ("p", "quoted *one*\n> quoted two"),
        ] {
            let span = span_for_slice(markdown, &spans, source);
            assert!(
                html.contains(&annotated_tag(tag, span, source)),
                "missing annotation for {source:?}: {html}"
            );
        }
        assert!(html.contains("<blockquote>"), "{html}");
        assert!(!opening_tag(html, "<blockquote").contains("data-peitho-"));
    }

    #[test]
    fn edit_annotations_on_marks_footnote_bodies() {
        let markdown = "# T\n\nBody[^a].\n\n[^a]: The *note* with [link](https://example.org).";
        let (rendered, spans) = render_with_edit_annotations(
            markdown,
            title_body_code_footnotes_layout(),
            EditAnnotations::On,
        );
        let html = rendered.slides()[0].html();
        let source = "The *note* with [link](https://example.org).";
        let span = span_for_slice(markdown, &spans, source);

        assert!(
            html.contains(&format!("<li>{}", annotated_tag("p", span, source))),
            "{html}"
        );
    }

    #[test]
    fn edit_annotations_on_marks_tight_li_but_loose_li_paragraph() {
        let markdown = "- tight one\n- tight two\n\n1. loose one\n\n2. loose two";
        let (rendered, spans) =
            render_with_edit_annotations(markdown, body_only_layout(), EditAnnotations::On);
        let html = rendered.slides()[0].html();

        for source in ["tight one", "tight two"] {
            let span = span_for_slice(markdown, &spans, source);
            assert!(html.contains(&annotated_tag("li", span, source)), "{html}");
        }
        for source in ["loose one", "loose two"] {
            let span = span_for_slice(markdown, &spans, source);
            assert!(html.contains(&annotated_tag("p", span, source)), "{html}");
        }
        assert_eq!(html.matches("<li data-peitho-src=").count(), 2, "{html}");
        assert_eq!(html.matches("<p data-peitho-src=").count(), 2, "{html}");
    }

    #[test]
    fn edit_annotations_on_marks_nested_items_and_table_cells() {
        let markdown = "- parent *one*\n  - child\n    - grandchild\n\n| Name | Value |\n| --- | --- |\n| 日本 | **二** |";
        let (rendered, spans) =
            render_with_edit_annotations(markdown, body_only_layout(), EditAnnotations::On);
        let html = rendered.slides()[0].html();

        for source in ["parent *one*", "child", "grandchild"] {
            let span = span_for_slice(markdown, &spans, source);
            assert!(html.contains(&annotated_tag("li", span, source)), "{html}");
        }
        for (tag, source) in [
            ("th", "Name"),
            ("th", "Value"),
            ("td", "日本"),
            ("td", "**二**"),
        ] {
            let span = span_for_slice(markdown, &spans, source);
            assert!(html.contains(&annotated_tag(tag, span, source)), "{html}");
        }
    }

    #[test]
    fn edit_annotations_on_marks_slot_and_reveal_children_without_losing_reveal() {
        let markdown =
            "::: {slot=body}\n\nslot *text*\n\n:::\n\n::: {reveal}\n\nreveal **text**\n\n:::";
        let (rendered, spans) =
            render_with_edit_annotations(markdown, body_only_layout(), EditAnnotations::On);
        let html = rendered.slides()[0].html();

        let slot_span = span_for_slice(markdown, &spans, "slot *text*");
        assert!(
            html.contains(&annotated_tag("p", slot_span, "slot *text*")),
            "{html}"
        );
        let reveal_span = span_for_slice(markdown, &spans, "reveal **text**");
        let reveal_tag = opening_tag(html, "<p data-reveal-step=");
        assert!(reveal_tag.contains(r#"data-reveal-step="1""#));
        assert!(reveal_tag.contains(&format!(
            r#"data-peitho-src="{}-{}""#,
            reveal_span.start, reveal_span.end
        )));
        assert!(reveal_tag.contains(r#"data-peitho-md="reveal **text**""#));
    }

    #[test]
    fn edit_annotations_on_marks_single_inline_slot_element_directly() {
        let markdown = "# *YAPC::Asia 2006 Tokyo* rest";
        let (rendered, spans) =
            render_with_edit_annotations(markdown, title_body_layout(), EditAnnotations::On);
        let html = rendered.slides()[0].html();
        let source = "*YAPC::Asia 2006 Tokyo* rest";
        let span = span_for_slice(markdown, &spans, source);

        assert!(
            html.contains(&format!(
                r#"<span class="slot-title" data-peitho-src="{}-{}" data-peitho-md="{source}"><em>YAPC::Asia 2006 Tokyo</em> rest</span>"#,
                span.start, span.end
            )),
            "{html}"
        );
        assert_eq!(html.matches("<span").count(), 1, "{html}");
    }

    #[test]
    fn edit_annotations_on_marks_revealed_inline_slot_element_directly() {
        let markdown = "::: {reveal}\n\n## revealed *heading*\n\n:::";
        let (rendered, spans) =
            render_with_edit_annotations(markdown, title_body_layout(), EditAnnotations::On);
        let html = rendered.slides()[0].html();
        let source = "revealed *heading*";
        let span = span_for_slice(markdown, &spans, source);

        assert!(
            html.contains(&format!(
                r#"<span class="slot-title" data-reveal-step="1" data-peitho-src="{}-{}" data-peitho-md="{source}">revealed <em>heading</em></span>"#,
                span.start, span.end
            )),
            "{html}"
        );
        assert_eq!(html.matches("<span").count(), 1, "{html}");
    }

    #[test]
    fn edit_annotations_on_marks_each_multi_inline_fragment_with_comment() {
        let markdown = "::: {slot=title}\n\n# First *heading*\n\n## Second **heading**\n\n:::";
        let (rendered, spans) =
            render_with_edit_annotations(markdown, multi_title_layout(), EditAnnotations::On);
        let html = rendered.slides()[0].html();

        assert!(html.contains(r#"<span class="slot-title">"#), "{html}");
        assert!(!html.contains("data-peitho-src"), "{html}");
        assert!(!html.contains("data-peitho-md"), "{html}");
        let payloads = edit_comment_payloads(html);
        assert_eq!(payloads.len(), 3, "{html}");
        assert!(payloads[1].is_null());
        assert!(
            html.contains("</em><!--peitho-edit null--> <!--peitho-edit "),
            "{html}"
        );
        for (payload, span) in payloads.iter().step_by(2).zip(&spans) {
            assert_eq!(
                *payload,
                serde_json::json!({
                    "start": span.start,
                    "end": span.end,
                    "md": &markdown[span.start..span.end],
                })
            );
        }
        assert_eq!(html.matches("<span").count(), 1, "{html}");
        let (off, _) =
            render_with_edit_annotations(markdown, multi_title_layout(), EditAnnotations::Off);
        assert!(off.slides()[0].html().contains(
            r#"<span class="slot-title">First <em>heading</em> Second <strong>heading</strong></span>"#
        ));
    }

    #[test]
    fn edit_annotations_on_marks_ineligible_inline_fragment_boundary() {
        let markdown = "::: {slot=title}\n\n# First\n\n## Second <!-- note -->\n\n:::";
        let (rendered, spans) =
            render_with_edit_annotations(markdown, multi_title_layout(), EditAnnotations::On);
        assert_eq!(spans.len(), 1);
        let html = rendered.slides()[0].html();
        let payloads = edit_comment_payloads(html);
        assert_eq!(payloads.len(), 3, "{html}");
        assert!(payloads[0].is_object());
        assert!(payloads[1].is_null());
        assert!(payloads[2].is_null());
        assert!(
            html.contains("First<!--peitho-edit null--> <!--peitho-edit null-->Second"),
            "{html}"
        );
    }

    #[test]
    fn edit_annotations_marker_literal() {
        let markdown = "::: {slot=title}\n\n# A - > \"é\"\n\n## Other\n\n:::";
        let (rendered, _) =
            render_with_edit_annotations(markdown, multi_title_layout(), EditAnnotations::On);
        let html = rendered.slides()[0].html();
        let marker = &html[html.find("<!--").unwrap()..html.find("-->").unwrap() + 3];
        // Shared literal with preview.test.ts::inline_slot_marker_literal_matches_rust_renderer.
        let expected = r#"<!--peitho-edit {"start":20,"end":30,"md":"A \u002d \u003e \"é\""}-->"#;
        assert_eq!(marker.as_bytes(), expected.as_bytes());
    }

    #[test]
    fn edit_annotations_marker_json_is_comment_safe_and_round_trips_markdown() {
        let markdown = concat!(
            "::: {slot=title}\r\n\r\n",
            "# `-- --> > - \"quote\" & \\u002d` 日本 -\r\n\r\n",
            "Next\r\nline\r\n====\r\n\r\n:::",
        );
        let (rendered, spans) =
            render_with_edit_annotations(markdown, multi_title_layout(), EditAnnotations::On);
        let payloads = edit_comment_payloads(rendered.slides()[0].html());
        assert_eq!(payloads.len(), 3);
        for (payload, span) in payloads.iter().step_by(2).zip(&spans) {
            assert_eq!(payload["md"], &markdown[span.start..span.end]);
        }
        assert!(payloads[2]["md"].as_str().unwrap().contains("\r\n"));
    }

    #[test]
    fn edit_annotations_escape_markdown_attribute_once() {
        let markdown = r#"\*literal* A "quote" & **mark** and 1 < 2"#;
        let (rendered, spans) =
            render_with_edit_annotations(markdown, body_only_layout(), EditAnnotations::On);
        let html = rendered.slides()[0].html();
        let span = spans[0];

        assert_eq!(&markdown[span.start..span.end], markdown);
        assert!(html.contains(&format!(r#"data-peitho-src="{}-{}""#, span.start, span.end)));
        assert!(html.contains(
            r#"data-peitho-md="\*literal* A &quot;quote&quot; &amp; **mark** and 1 &lt; 2""#
        ));
        assert!(!html.contains("&amp;quot;"), "{html}");
        assert!(!html.contains("&amp;amp;"), "{html}");
        assert!(!html.contains("&amp;lt;"), "{html}");
    }

    #[test]
    fn edit_annotations_encode_crlf_and_lf_for_dom_attribute_round_trip() {
        let markdown = "first\r\nsecond\nthird";
        let (rendered, spans) =
            render_with_edit_annotations(markdown, body_only_layout(), EditAnnotations::On);
        let html = rendered.slides()[0].html();
        let span = spans[0];

        assert!(html.contains(&format!(r#"data-peitho-src="{}-{}""#, span.start, span.end)));
        assert!(html.contains(r#"data-peitho-md="first&#13;&#10;second&#10;third""#));
        assert!(!html.contains("data-peitho-md=\"first\r"), "{html:?}");
        assert!(!html.contains("data-peitho-md=\"first\n"), "{html:?}");
    }

    #[test]
    fn edit_annotations_off_emits_no_attributes_or_title_wrapper() {
        let markdown = "# Title *markup*\n\nBody **markup**.";
        let (rendered, _) =
            render_with_edit_annotations(markdown, title_body_layout(), EditAnnotations::Off);
        let html = rendered.slides()[0].html();

        assert!(!html.contains("data-peitho-src"), "{html}");
        assert!(!html.contains("data-peitho-md"), "{html}");
        assert!(
            html.contains(r#"<span class="slot-title">Title <em>markup</em></span>"#),
            "{html}"
        );
        assert!(
            !html.contains(r#"<span class="slot-title"><span"#),
            "{html}"
        );
    }

    #[test]
    fn edit_annotations_on_marks_merged_adjacent_lists_by_range() {
        let markdown = "- a\n\n```rust\nfn routed_elsewhere() {}\n```\n\n- b";
        let layout = parse_layout(
            "body-code",
            r#"<section><slot name="body" accepts="blocks" arity="0..*"></slot><slot name="code" accepts="code" arity="0..*"></slot></section>"#,
        )
        .unwrap();
        let (rendered, spans) = render_with_edit_annotations(markdown, layout, EditAnnotations::On);
        let html = rendered.slides()[0].html();

        for source in ["a", "b"] {
            let span = span_for_slice(markdown, &spans, source);
            assert!(html.contains(&annotated_tag("p", span, source)), "{html}");
        }
        assert_eq!(
            html.matches("<li>\n<p data-peitho-src=").count(),
            2,
            "{html}"
        );
        assert!(!html.contains("<li data-peitho-src="), "{html}");
    }

    fn title_quote_layout() -> Layout {
        parse_layout(
            "title-quote",
            r#"<section class="feature">
  <h1><slot name="title" accepts="inline" arity="1"></slot></h1>
  <blockquote class="quote"><slot name="quote" accepts="blocks" arity="0..1"></slot></blockquote>
</section>"#,
        )
        .unwrap()
    }

    fn title_body_code_footnotes_layout() -> Layout {
        parse_layout(
            "title-body-code",
            r#"<section class="slide">
  <h1><slot name="title" accepts="inline" arity="1"></slot></h1>
  <div class="body"><slot name="body" accepts="blocks" arity="0..*"></slot></div>
  <figure class="code"><slot name="code" accepts="code" arity="0..1"></slot></figure>
  <footer class="footnotes"><slot name="footnotes" accepts="blocks" arity="0..1"></slot></footer>
</section>"#,
        )
        .unwrap()
    }

    fn resolve_fragments(fragments: Vec<SourceFragment>) -> Vec<SourceFragment<ResolvedImagePath>> {
        fragments
            .into_iter()
            .map(|fragment| {
                fragment.try_map_image_src(|raw| -> Result<ResolvedImagePath> {
                    Ok(ResolvedImagePath::from_string(raw.as_str().to_owned()))
                })
            })
            .collect::<Result<Vec<_>>>()
            .unwrap()
    }

    fn footnote_numbers_for_fragments(
        fragments: &[SourceFragment<ResolvedImagePath>],
    ) -> BTreeMap<String, usize> {
        let mut numbers = BTreeMap::new();
        for fragment in fragments {
            if let FragmentKind::Footnotes { entries } = fragment.kind() {
                for entry in entries {
                    numbers.insert(entry.label().to_owned(), entry.number());
                }
            }
        }
        numbers
    }

    fn off_body_render_context<'a>(
        breaks: bool,
        footnote_numbers: &'a BTreeMap<String, usize>,
        highlighter: &'a Highlighter,
    ) -> BodyRenderContext<'a> {
        BodyRenderContext {
            breaks,
            footnote_numbers,
            highlighter,
            edit_annotations: EditAnnotations::Off,
            measure_fragment: MeasureAnnotations::Off,
        }
    }

    fn checked_deck_with_math_body() -> Deck<Checked> {
        let layout = title_body_layout();
        let title = SlotName::new("title").unwrap();
        let body = SlotName::new("body").unwrap();
        let fragments_by_slot = BTreeMap::from([
            (
                title,
                vec![SourceFragment::heading(1, 1, "# Intro", "Intro")],
            ),
            (
                body,
                vec![SourceFragment::math(
                    3,
                    r#"<span class="katex-display">math html</span>"#,
                    r#"\frac{1}{2}"#,
                )],
            ),
        ]);
        Deck::checked(
            DeckSettings::default(),
            vec![CheckedSlide::new(
                0,
                0,
                SlideKey::new("intro").unwrap(),
                layout,
                fragments_by_slot,
                false,
                0,
                false,
                None,
            )
            .unwrap()],
        )
    }

    const TEST_CARD_HTML: &str = "<article>card html</article>";

    fn checked_deck_with_card_body(
        include_math: bool,
        card_html: impl Into<String>,
    ) -> Deck<Checked> {
        let layout = title_body_layout();
        let title = SlotName::new("title").unwrap();
        let body = SlotName::new("body").unwrap();
        let mut fragments = vec![SourceFragment::embed_card(3, card_html, "tweet text")];
        if include_math {
            fragments.insert(
                0,
                SourceFragment::math(
                    2,
                    r#"<span class="katex-display">math html</span>"#,
                    r#"\frac{1}{2}"#,
                ),
            );
        }
        let fragments_by_slot = BTreeMap::from([
            (
                title,
                vec![SourceFragment::heading(1, 1, "# Intro", "Intro")],
            ),
            (body, fragments),
        ]);
        Deck::checked(
            DeckSettings::default(),
            vec![CheckedSlide::new(
                0,
                0,
                SlideKey::new("intro").unwrap(),
                layout,
                fragments_by_slot,
                false,
                0,
                false,
                None,
            )
            .unwrap()],
        )
    }

    const GENERIC_CARD_FULL_CAPTION_HTML: &str = r#"<span class="peitho-generic-embed-card__caption"><span class="peitho-generic-embed-card__title">Title &lt;safe&gt;</span><span class="peitho-generic-embed-card__meta"><span class="peitho-generic-embed-card__author">Author &amp; Co</span><span class="peitho-generic-embed-card__separator" aria-hidden="true"> · </span><span class="peitho-generic-embed-card__provider">Provider</span></span></span>"#;

    fn resolved_generic_card(image: Option<&str>) -> SourceFragment<ResolvedImagePath> {
        resolved_generic_card_with_caption(
            image,
            Some("Title &lt;safe&gt;"),
            Some("Author &amp; Co"),
            Some("Provider"),
        )
    }

    fn resolved_generic_card_with_caption(
        image: Option<&str>,
        title_html: Option<&str>,
        author_html: Option<&str>,
        provider_html: Option<&str>,
    ) -> SourceFragment<ResolvedImagePath> {
        SourceFragment::generic_embed_card(
            5,
            image.map(|src| ResolvedImagePath::from_string(src.to_owned())),
            "Title &amp; alt",
            title_html.map(str::to_owned),
            author_html.map(str::to_owned),
            provider_html.map(str::to_owned),
            "https://example.com/post?a=1&amp;b=2",
            "Title <safe>\nAuthor & Co",
        )
    }

    fn checked_deck_with_generic_card_body(
        include_math: bool,
        include_x_card: bool,
        include_static_emphasis: bool,
    ) -> Deck<Checked> {
        let layout = if include_static_emphasis {
            title_body_code_layout()
        } else {
            title_body_layout()
        };
        let title = SlotName::new("title").unwrap();
        let body = SlotName::new("body").unwrap();
        let mut fragments = Vec::new();
        if include_math {
            fragments.push(SourceFragment::math(
                2,
                r#"<span class="katex-display">math html</span>"#,
                r#"\frac{1}{2}"#,
            ));
        }
        if include_x_card {
            fragments.push(SourceFragment::embed_card(
                3,
                "<article>X card</article>",
                "X post",
            ));
        }
        fragments.push(SourceFragment::generic_embed_card(
            5,
            None::<RawImagePath>,
            "Title",
            Some("Title".to_owned()),
            Some("Author".to_owned()),
            Some("Provider".to_owned()),
            "https://example.com/post",
            "Title\nAuthor",
        ));
        let mut fragments_by_slot = BTreeMap::from([
            (
                title,
                vec![SourceFragment::heading(1, 1, "# Intro", "Intro")],
            ),
            (body, fragments),
        ]);
        if include_static_emphasis {
            let code = SlotName::new("code").unwrap();
            fragments_by_slot.insert(
                code,
                vec![
                    SourceFragment::code(7, Some("rust".to_owned()), "let x = 1;").with_emphasis(
                        crate::emphasis::parse_emphasis_spec("1", "let x = 1;", 7)
                            .unwrap()
                            .resolve(|_| None)
                            .unwrap(),
                    ),
                ],
            );
        }
        Deck::checked(
            DeckSettings::default(),
            vec![CheckedSlide::new(
                0,
                0,
                SlideKey::new("intro").unwrap(),
                layout,
                fragments_by_slot,
                false,
                0,
                false,
                None,
            )
            .unwrap()],
        )
    }

    fn render_checked_screenshot_with_css(theme_css: &str) -> Deck<Rendered> {
        let layout = parse_layout(
            "image",
            r#"<section><slot name="hero" accepts="image" arity="1"></slot></section>"#,
        )
        .unwrap();
        let hero = SlotName::new("hero").unwrap();
        let fragments_by_slot = BTreeMap::from([(
            hero,
            vec![SourceFragment::image(
                3,
                "X post by @a",
                RawImagePath::from_embeds_cache("pinned"),
            )],
        )]);
        let checked = Deck::checked(
            DeckSettings::default(),
            vec![CheckedSlide::new(
                0,
                0,
                SlideKey::new("tweet").unwrap(),
                layout,
                fragments_by_slot,
                false,
                0,
                false,
                None,
            )
            .unwrap()],
        );
        let (resolved, assets) = crate::phase::resolve_image_paths(checked, |_| {
            Ok(crate::domain::ResolvedImageAsset {
                source_abs: std::path::PathBuf::from(".peitho/embeds-cache/pinned.png"),
                dist_rel: ResolvedImagePath::from_string("assets/embed.png".to_owned()),
            })
        })
        .unwrap();
        assert_eq!(assets.len(), 1);
        render_deck(
            resolved,
            &crate::highlight::Highlighter::defaults(),
            ThemeCss::new(theme_css.to_owned()),
            EditAnnotations::Off,
            &LayoutAssets::default(),
        )
        .unwrap()
    }

    fn render_checked(checked: Deck<Checked>) -> Deck<Rendered> {
        render_checked_with_css(checked, "")
    }

    fn layout_with_video() -> Layout {
        parse_layout(
            "cover",
            r#"<section><video src="hero.mp4" poster="still.png" muted></video><h1><slot name="title" accepts="inline" arity="1"></slot></h1><slot name="body" accepts="blocks" arity="0..*"></slot></section>"#,
        )
        .unwrap()
    }

    fn resolved_layout_assets(pairs: &[(&str, &str, &str)]) -> LayoutAssets {
        let mut by_layout: BTreeMap<String, BTreeMap<String, ResolvedImagePath>> = BTreeMap::new();
        for (layout, raw, basename) in pairs {
            by_layout.entry((*layout).to_owned()).or_default().insert(
                (*raw).to_owned(),
                ResolvedImagePath::from_string(format!("assets/0123456789abcdef-{basename}")),
            );
        }
        LayoutAssets::new(by_layout)
    }

    fn render_with_layout_assets(
        markdown: &str,
        layout: Layout,
        layout_assets: LayoutAssets,
    ) -> Deck<Rendered> {
        let checked = check_deck(
            map_by_convention(
                parse_markdown(markdown, &crate::highlight::Highlighter::defaults()).unwrap(),
                &layout,
            )
            .unwrap(),
        )
        .unwrap();
        let (resolved, _) = crate::phase::resolve_image_paths(checked, |request| {
            panic!("no images: {:?}", request)
        })
        .unwrap();
        render_deck(
            resolved,
            &crate::highlight::Highlighter::defaults(),
            ThemeCss::new(String::new()),
            EditAnnotations::Off,
            &layout_assets,
        )
        .unwrap()
    }

    #[test]
    fn rewrites_a_layouts_asset_attributes_to_their_resolved_paths() {
        let rendered = render_with_layout_assets(
            "# Intro\n\nBody",
            layout_with_video(),
            resolved_layout_assets(&[
                ("cover", "hero.mp4", "hero.mp4"),
                ("cover", "still.png", "still.png"),
            ]),
        );

        let html = rendered.slides()[0].html();
        assert!(
            html.contains(r#"src="assets/0123456789abcdef-hero.mp4""#),
            "video src should be rewritten: {html}"
        );
        assert!(
            html.contains(r#"poster="assets/0123456789abcdef-still.png""#),
            "poster should be rewritten: {html}"
        );
        assert!(
            !html.contains(r#"src="hero.mp4""#),
            "raw path must not survive: {html}"
        );
        assert!(
            html.contains("muted"),
            "unrelated attributes are preserved: {html}"
        );
    }

    #[test]
    fn an_unresolved_layout_reference_is_emitted_unchanged() {
        let rendered = render_with_layout_assets(
            "# Intro\n\nBody",
            layout_with_video(),
            LayoutAssets::default(),
        );

        let html = rendered.slides()[0].html();
        assert!(html.contains(r#"src="hero.mp4""#), "{html}");
        assert!(html.contains(r#"poster="still.png""#), "{html}");
    }

    #[test]
    fn a_deck_whose_layout_references_nothing_is_byte_identical_with_and_without_assets() {
        let without = render_with_layout_assets(
            "# Intro\n\nBody",
            title_body_layout(),
            LayoutAssets::default(),
        );
        let with = render_with_layout_assets(
            "# Intro\n\nBody",
            title_body_layout(),
            resolved_layout_assets(&[("other-layout", "hero.mp4", "hero.mp4")]),
        );

        assert_eq!(without.slides()[0].html(), with.slides()[0].html());
    }

    fn render_checked_with_css(checked: Deck<Checked>, theme_css: &str) -> Deck<Rendered> {
        render_checked_with_theme(checked, ThemeCss::new(theme_css.to_owned()))
    }

    fn render_checked_with_theme(checked: Deck<Checked>, theme_css: ThemeCss) -> Deck<Rendered> {
        let (resolved, assets) = crate::phase::resolve_image_paths(checked, |request| {
            panic!(
                "unexpected image resolver call for {} on slide {}",
                request.raw.as_str(),
                request.slide_key.as_str()
            )
        })
        .unwrap();
        assert!(assets.is_empty());
        render_deck(
            resolved,
            &crate::highlight::Highlighter::defaults(),
            theme_css,
            EditAnnotations::Off,
            &LayoutAssets::default(),
        )
        .unwrap()
    }
}
