use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

use crate::{
    code_images::{check_image_svg, SvgImageProblem},
    domain::{
        AspectRatio, CodeImagesConfig, EditableSpan, FragmentKind, RawImagePath, RenderedSlide,
        Resolution, ResolvedImageAsset, ResolvedImagePath, SlideKey, SlotContract, SlotMap,
        SlotName, SourceFragment, SourceSpan,
    },
    error::{BuildError, ErrorKind, Result},
    layout::Layout,
    math::MathAssets,
    theme::{OverrideKeys, StylesheetImport},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlannedTime(u64);

#[cfg_attr(any(test, feature = "ts-bindings"), derive(ts_rs::TS))]
#[cfg_attr(
    any(test, feature = "ts-bindings"),
    ts(export, export_to = "../../bindings/")
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PageNumberFormat {
    Current,
    CurrentOfTotal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PublicReveal {
    #[default]
    Final,
    Steps,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PointerColor(String);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeckLang(String);

impl PlannedTime {
    pub(crate) const GREATER_THAN_ZERO_MESSAGE: &'static str = "time must be greater than zero";
    pub(crate) const MAX_SAFE_JAVASCRIPT_INTEGER_MILLIS: u64 = 9_007_199_254_740_991;
    pub(crate) const TOO_LARGE_MESSAGE: &'static str = "time is too large";

    pub(crate) fn from_millis(millis: u64) -> std::result::Result<Self, String> {
        if millis == 0 {
            Err(Self::GREATER_THAN_ZERO_MESSAGE.to_owned())
        } else if millis > Self::MAX_SAFE_JAVASCRIPT_INTEGER_MILLIS {
            Err(Self::TOO_LARGE_MESSAGE.to_owned())
        } else {
            Ok(Self(millis))
        }
    }

    pub fn as_millis(self) -> u64 {
        self.0
    }
}

impl PointerColor {
    pub(crate) const HELP: &'static str = "set pointer_color to a CSS color like #38bdf8 or cyan";

    pub fn parse(raw: &str) -> std::result::Result<Self, String> {
        let value = raw.trim();
        if value.is_empty() {
            return Err("pointer_color has no value".to_owned());
        }
        if is_pointer_hex_color(value) || is_css_named_color(value) {
            return Ok(Self(value.to_owned()));
        }
        Err(format!(
            "invalid pointer_color '{value}'; use #RGB, #RRGGBB, #RGBA, #RRGGBBAA, or a CSS named color"
        ))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl DeckLang {
    pub(crate) const HELP: &'static str =
        "set lang to a BCP 47 language tag like en, ja, or zh-Hans";
    const MAX_LEN: usize = 35;

    pub fn parse(raw: &str) -> std::result::Result<Self, String> {
        let value = raw.trim();
        if value.is_empty() {
            return Err("lang has no value".to_owned());
        }
        let subtags_valid = value.split('-').all(|subtag| {
            !subtag.is_empty()
                && subtag.len() <= 8
                && subtag.bytes().all(|byte| byte.is_ascii_alphanumeric())
        });
        if subtags_valid
            && value.len() <= Self::MAX_LEN
            && value.as_bytes()[0].is_ascii_alphabetic()
        {
            return Ok(Self(value.to_owned()));
        }
        Err(format!(
            "invalid lang '{value}'; use a BCP 47 language tag like en or ja"
        ))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Default for DeckLang {
    fn default() -> Self {
        Self("en".to_owned())
    }
}

fn is_pointer_hex_color(value: &str) -> bool {
    let Some(hex) = value.strip_prefix('#') else {
        return false;
    };
    matches!(hex.len(), 3 | 4 | 6 | 8) && hex.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn is_css_named_color(value: &str) -> bool {
    let normalized = value.to_ascii_lowercase();
    CSS_NAMED_COLORS.contains(&normalized.as_str())
}

const CSS_NAMED_COLORS: &[&str] = &[
    "aliceblue",
    "antiquewhite",
    "aqua",
    "aquamarine",
    "azure",
    "beige",
    "bisque",
    "black",
    "blanchedalmond",
    "blue",
    "blueviolet",
    "brown",
    "burlywood",
    "cadetblue",
    "chartreuse",
    "chocolate",
    "coral",
    "cornflowerblue",
    "cornsilk",
    "crimson",
    "cyan",
    "darkblue",
    "darkcyan",
    "darkgoldenrod",
    "darkgray",
    "darkgreen",
    "darkgrey",
    "darkkhaki",
    "darkmagenta",
    "darkolivegreen",
    "darkorange",
    "darkorchid",
    "darkred",
    "darksalmon",
    "darkseagreen",
    "darkslateblue",
    "darkslategray",
    "darkslategrey",
    "darkturquoise",
    "darkviolet",
    "deeppink",
    "deepskyblue",
    "dimgray",
    "dimgrey",
    "dodgerblue",
    "firebrick",
    "floralwhite",
    "forestgreen",
    "fuchsia",
    "gainsboro",
    "ghostwhite",
    "gold",
    "goldenrod",
    "gray",
    "green",
    "greenyellow",
    "grey",
    "honeydew",
    "hotpink",
    "indianred",
    "indigo",
    "ivory",
    "khaki",
    "lavender",
    "lavenderblush",
    "lawngreen",
    "lemonchiffon",
    "lightblue",
    "lightcoral",
    "lightcyan",
    "lightgoldenrodyellow",
    "lightgray",
    "lightgreen",
    "lightgrey",
    "lightpink",
    "lightsalmon",
    "lightseagreen",
    "lightskyblue",
    "lightslategray",
    "lightslategrey",
    "lightsteelblue",
    "lightyellow",
    "lime",
    "limegreen",
    "linen",
    "magenta",
    "maroon",
    "mediumaquamarine",
    "mediumblue",
    "mediumorchid",
    "mediumpurple",
    "mediumseagreen",
    "mediumslateblue",
    "mediumspringgreen",
    "mediumturquoise",
    "mediumvioletred",
    "midnightblue",
    "mintcream",
    "mistyrose",
    "moccasin",
    "navajowhite",
    "navy",
    "oldlace",
    "olive",
    "olivedrab",
    "orange",
    "orangered",
    "orchid",
    "palegoldenrod",
    "palegreen",
    "paleturquoise",
    "palevioletred",
    "papayawhip",
    "peachpuff",
    "peru",
    "pink",
    "plum",
    "powderblue",
    "purple",
    "rebeccapurple",
    "red",
    "rosybrown",
    "royalblue",
    "saddlebrown",
    "salmon",
    "sandybrown",
    "seagreen",
    "seashell",
    "sienna",
    "silver",
    "skyblue",
    "slateblue",
    "slategray",
    "slategrey",
    "snow",
    "springgreen",
    "steelblue",
    "tan",
    "teal",
    "thistle",
    "tomato",
    "turquoise",
    "violet",
    "wheat",
    "white",
    "whitesmoke",
    "yellow",
    "yellowgreen",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssetPath(PathBuf);

impl AssetPath {
    pub(crate) fn new(path: PathBuf) -> Self {
        Self(path)
    }

    pub fn as_path(&self) -> &Path {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeckSection {
    name: String,
    planned: PlannedTime,
    start: usize,
    end: usize,
}

impl DeckSection {
    pub(crate) fn new(name: String, planned: PlannedTime, start: usize, end: usize) -> Self {
        Self {
            name,
            planned,
            start,
            end,
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn planned(&self) -> PlannedTime {
        self.planned
    }

    pub fn start(&self) -> usize {
        self.start
    }

    pub fn end(&self) -> usize {
        self.end
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DeckSettings {
    planned_time: Option<PlannedTime>,
    aspect_ratio: AspectRatio,
    resolution: Resolution,
    breaks: bool,
    page_numbers: Option<PageNumberFormat>,
    public_reveal: PublicReveal,
    pointer_color: Option<PointerColor>,
    lang: DeckLang,
    sections: Vec<DeckSection>,
    layouts: Option<AssetPath>,
    css: Option<AssetPath>,
    syntaxes: Option<AssetPath>,
    fonts: Option<AssetPath>,
    code_images: CodeImagesConfig,
    explicit_keys: BTreeSet<SlideKey>,
    drafted_keys: BTreeSet<SlideKey>,
    present_only_keys: BTreeSet<SlideKey>,
}

impl DeckSettings {
    /// Creates deck settings without enforcing parser-end invariants.
    ///
    /// When `sections` is non-empty, the `planned_time == sum(sections.time)`
    /// invariant is enforced only by `finalize_section_settings` at the end of
    /// parsing. Direct callers of this constructor must uphold that invariant
    /// themselves.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        planned_time: Option<PlannedTime>,
        aspect_ratio: AspectRatio,
        resolution: Option<Resolution>,
        breaks: bool,
        page_numbers: Option<PageNumberFormat>,
        public_reveal: PublicReveal,
        pointer_color: Option<PointerColor>,
        lang: DeckLang,
        sections: Vec<DeckSection>,
        layouts: Option<AssetPath>,
        css: Option<AssetPath>,
        syntaxes: Option<AssetPath>,
        fonts: Option<AssetPath>,
        code_images: CodeImagesConfig,
    ) -> std::result::Result<Self, String> {
        let resolution =
            resolution.unwrap_or_else(|| Resolution::from_aspect_ratio_default(aspect_ratio));
        resolution.check_matches(aspect_ratio)?;
        resolution.check_not_smaller_than_canvas(aspect_ratio)?;
        Ok(Self {
            planned_time,
            aspect_ratio,
            resolution,
            breaks,
            page_numbers,
            public_reveal,
            pointer_color,
            lang,
            sections,
            layouts,
            css,
            syntaxes,
            fonts,
            code_images,
            explicit_keys: BTreeSet::new(),
            drafted_keys: BTreeSet::new(),
            present_only_keys: BTreeSet::new(),
        })
    }

    pub fn planned_time(&self) -> Option<PlannedTime> {
        self.planned_time
    }

    pub fn aspect_ratio(&self) -> AspectRatio {
        self.aspect_ratio
    }

    pub fn resolution(&self) -> Resolution {
        self.resolution
    }

    pub fn breaks(&self) -> bool {
        self.breaks
    }

    pub fn page_numbers(&self) -> Option<PageNumberFormat> {
        self.page_numbers
    }

    pub fn public_reveal(&self) -> PublicReveal {
        self.public_reveal
    }

    pub fn pointer_color(&self) -> Option<&PointerColor> {
        self.pointer_color.as_ref()
    }

    pub fn lang(&self) -> &DeckLang {
        &self.lang
    }

    pub fn sections(&self) -> &[DeckSection] {
        &self.sections
    }

    pub fn layouts(&self) -> Option<&AssetPath> {
        self.layouts.as_ref()
    }

    pub fn css(&self) -> Option<&AssetPath> {
        self.css.as_ref()
    }

    pub fn syntaxes(&self) -> Option<&AssetPath> {
        self.syntaxes.as_ref()
    }

    pub fn fonts(&self) -> Option<&AssetPath> {
        self.fonts.as_ref()
    }

    pub fn code_images(&self) -> &CodeImagesConfig {
        &self.code_images
    }

    pub(crate) fn drafted_keys(&self) -> &BTreeSet<SlideKey> {
        &self.drafted_keys
    }

    pub(crate) fn present_only_keys(&self) -> &BTreeSet<SlideKey> {
        &self.present_only_keys
    }

    pub(crate) fn explicit_keys(&self) -> &BTreeSet<SlideKey> {
        &self.explicit_keys
    }

    pub(crate) fn with_sections(mut self, sections: Vec<DeckSection>) -> Self {
        self.sections = sections;
        self
    }

    pub(crate) fn with_planned_time(mut self, planned_time: Option<PlannedTime>) -> Self {
        self.planned_time = planned_time;
        self
    }

    pub(crate) fn with_override_key_hints(
        mut self,
        explicit_keys: BTreeSet<SlideKey>,
        drafted_keys: BTreeSet<SlideKey>,
        present_only_keys: BTreeSet<SlideKey>,
    ) -> Self {
        self.explicit_keys = explicit_keys;
        self.drafted_keys = drafted_keys;
        self.present_only_keys = present_only_keys;
        self
    }
}

#[derive(Debug, Clone)]
pub struct Deck<P> {
    settings: DeckSettings,
    phase: P,
}

#[derive(Debug, Clone)]
pub struct Parsed {
    slides: Vec<ParsedSlide>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeySource {
    Explicit { line: usize },
    Derived { line: Option<usize> },
}

impl KeySource {
    pub(crate) fn same_kind_as(&self, other: &Self) -> bool {
        matches!(
            (self, other),
            (Self::Explicit { .. }, Self::Explicit { .. })
                | (Self::Derived { .. }, Self::Derived { .. })
        )
    }

    pub(crate) fn is_derived(&self) -> bool {
        matches!(self, Self::Derived { .. })
    }
}

/// An explicit `{"layout":"name"}` request from the slide's page settings
/// comment. The name is resolved against the provided layouts at dispatch;
/// the line makes an unknown name a位置付きビルドエラー.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayoutRequest {
    pub name: String,
    pub line: usize,
}

#[derive(Debug, Clone)]
pub struct ParsedSlide {
    pub index: usize,
    pub source_index: usize,
    pub source_span: SourceSpan,
    pub key: SlideKey,
    pub key_source: KeySource,
    pub layout_request: Option<LayoutRequest>,
    pub fragments: Vec<SourceFragment>,
    pub skip: bool,
    pub step_count: usize,
    pub page_number_hidden: bool,
    pub notes: Option<String>,
    pub settings_span: Option<SourceSpan>,
    pub note_spans: Vec<SourceSpan>,
}

impl ParsedSlide {
    pub(crate) fn layout_request_name(&self) -> Option<&str> {
        self.layout_request
            .as_ref()
            .map(|request| request.name.as_str())
    }

    /// Return every parser-authorized editable span in fragment order, recursing
    /// into `SlotGroup` children and footnote entries.
    pub fn editable_spans(&self) -> Vec<EditableSpan> {
        fn collect(fragments: &[SourceFragment], spans: &mut Vec<EditableSpan>) {
            for fragment in fragments {
                spans.extend_from_slice(fragment.editable_spans());
                match fragment.kind() {
                    FragmentKind::SlotGroup { children, .. } => collect(children, spans),
                    FragmentKind::Footnotes { entries } => {
                        for entry in entries {
                            spans.extend_from_slice(entry.editable_spans());
                        }
                    }
                    FragmentKind::Heading { .. }
                    | FragmentKind::Paragraph
                    | FragmentKind::Text
                    | FragmentKind::Code
                    | FragmentKind::Math { .. }
                    | FragmentKind::EmbedCard { .. }
                    | FragmentKind::GenericEmbedCard { .. }
                    | FragmentKind::Image { .. }
                    | FragmentKind::List
                    | FragmentKind::Blockquote
                    | FragmentKind::Table => {}
                }
            }
        }

        let mut spans = Vec::new();
        collect(&self.fragments, &mut spans);
        spans
    }
}

#[derive(Debug, Clone)]
pub struct Mapped {
    slides: Vec<MappedSlide>,
}

/// A mapped slide carries the layout it was dispatched to, so the later
/// phases never look a layout up again (and thus have no failure path for
/// a missing layout).
#[derive(Debug, Clone)]
pub struct MappedSlide {
    pub(crate) index: usize,
    pub(crate) source_index: usize,
    pub(crate) key: SlideKey,
    pub(crate) layout: Layout,
    pub(crate) slots: BTreeMap<SlotName, MappedSlot>,
    pub(crate) unassigned: Vec<UnassignedFragment>,
    pub(crate) skip: bool,
    pub(crate) step_count: usize,
    pub(crate) page_number_hidden: bool,
    pub(crate) notes: Option<String>,
}

#[derive(Debug, Clone)]
pub struct MappedSlot {
    fragments: Vec<SourceFragment>,
}

impl MappedSlot {
    pub(crate) fn new() -> Self {
        Self {
            fragments: Vec::new(),
        }
    }

    pub(crate) fn push(&mut self, fragment: SourceFragment) {
        self.fragments.push(fragment);
    }

    pub fn fragments(&self) -> &[SourceFragment] {
        &self.fragments
    }
}

#[derive(Debug, Clone)]
pub struct UnassignedFragment {
    expected_slot: SlotName,
    fragment: SourceFragment,
}

impl UnassignedFragment {
    pub(crate) fn new(expected_slot: SlotName, fragment: SourceFragment) -> Self {
        Self {
            expected_slot,
            fragment,
        }
    }

    pub fn expected_slot(&self) -> &SlotName {
        &self.expected_slot
    }

    pub fn fragment(&self) -> &SourceFragment {
        &self.fragment
    }
}

#[derive(Debug, Clone)]
pub struct Checked<S = RawImagePath> {
    slides: Vec<CheckedSlide<S>>,
}

/// Slots are derived from the layout, including empty slots, in declaration order.
#[derive(Debug, Clone)]
pub struct CheckedSlide<S = RawImagePath> {
    index: usize,
    source_index: usize,
    key: SlideKey,
    layout: Layout,
    slots: SlotMap<CheckedSlot<S>>,
    skip: bool,
    step_count: usize,
    page_number_hidden: bool,
    notes: Option<String>,
}

#[derive(Debug, Clone)]
pub struct CheckedSlot<S = RawImagePath> {
    contract: SlotContract,
    fragments: Vec<SourceFragment<S>>,
}

#[derive(Debug, Clone, Copy)]
/// Context passed to a caller-provided image resolver.
///
/// The resolver receives the validated raw Markdown path plus slide/line
/// context so it can report asset I/O errors without losing source location.
pub struct ImageRequest<'a> {
    /// Validated deck-relative path from Markdown.
    pub raw: &'a RawImagePath,
    /// Source line of the image fragment.
    pub line: usize,
    /// Zero-based slide index containing the image.
    pub slide_index: usize,
    /// Stable slide key containing the image.
    pub slide_key: &'a SlideKey,
}

#[derive(Debug, Clone)]
pub struct Rendered {
    slides: Vec<RenderedSlide>,
    css: String,
    font_scope_css: String,
    stylesheet_imports: Vec<StylesheetImport>,
    math_assets: Option<MathAssets>,
    render_resources: crate::render::RenderResources,
}

/// Why a checked relative stylesheet import is not part of the output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StylesheetImportReason {
    /// The in-root URL names a directory or an absent target.
    Missing,
    /// The path escapes the output root; it may still load when served.
    OutsideOutput,
}

/// Relative stylesheet imports missing from or pointing outside one deck's output.
/// Only core can construct this result; its borrow binds measurement to that deck.
#[derive(Debug)]
pub struct UnavailableStylesheetImports<'deck> {
    deck: &'deck Deck<Rendered>,
    imports: Vec<(&'deck StylesheetImport, StylesheetImportReason)>,
}

impl UnavailableStylesheetImports<'_> {
    pub fn iter(&self) -> impl Iterator<Item = (Option<&str>, &str, StylesheetImportReason)> {
        self.imports
            .iter()
            .map(|(import, reason)| (import.file_name.as_deref(), import.url.as_str(), *reason))
    }

    pub(crate) fn deck(&self) -> &Deck<Rendered> {
        self.deck
    }

    /// Use empty stylesheets for either reason, preserving layers and conditions.
    pub(crate) fn measurement_css(&self) -> Cow<'_, str> {
        let css = self.deck.css();
        if self.imports.is_empty() {
            return Cow::Borrowed(css);
        }
        let mut measurement = String::with_capacity(css.len());
        let mut offset = 0;
        for (import, _) in &self.imports {
            measurement.push_str(&css[offset..import.url_range.start]);
            measurement.push_str("data:text/css,");
            offset = import.url_range.end;
        }
        measurement.push_str(&css[offset..]);
        Cow::Owned(measurement)
    }
}

impl<P> Deck<P> {
    pub fn settings(&self) -> &DeckSettings {
        &self.settings
    }
}

impl Deck<Parsed> {
    pub(crate) fn parsed(settings: DeckSettings, slides: Vec<ParsedSlide>) -> Self {
        Self {
            settings,
            phase: Parsed { slides },
        }
    }

    pub fn parsed_slides(&self) -> &[ParsedSlide] {
        &self.phase.slides
    }

    pub(crate) fn into_parsed_parts(self) -> (DeckSettings, Vec<ParsedSlide>) {
        (self.settings, self.phase.slides)
    }
}

impl Deck<Mapped> {
    pub(crate) fn mapped(settings: DeckSettings, slides: Vec<MappedSlide>) -> Self {
        Self {
            settings,
            phase: Mapped { slides },
        }
    }

    pub fn mapped_slides(&self) -> &[MappedSlide] {
        &self.phase.slides
    }

    pub(crate) fn into_mapped_parts(self) -> (DeckSettings, Vec<MappedSlide>) {
        (self.settings, self.phase.slides)
    }
}

impl<S> CheckedSlide<S> {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        index: usize,
        source_index: usize,
        key: SlideKey,
        layout: Layout,
        mut fragments_by_slot: BTreeMap<SlotName, Vec<SourceFragment<S>>>,
        skip: bool,
        step_count: usize,
        page_number_hidden: bool,
        notes: Option<String>,
    ) -> Result<Self> {
        let slots = layout.slots().map(|name, contract| {
            CheckedSlot::new(
                contract.clone(),
                fragments_by_slot.remove(name).unwrap_or_default(),
            )
        });
        if !fragments_by_slot.is_empty() {
            let names = fragments_by_slot
                .keys()
                .map(SlotName::as_str)
                .collect::<Vec<_>>()
                .join(", ");
            return Err(BuildError::new(
                ErrorKind::Layout,
                None,
                format!(
                    "mapped slide for layout '{}' contains slot(s) not declared by layout: {names}",
                    layout.name()
                ),
                "keep mapping output synchronized with the layout slot contracts",
            ));
        }
        Ok(Self {
            index,
            source_index,
            key,
            layout,
            slots,
            skip,
            step_count,
            page_number_hidden,
            notes,
        })
    }

    pub(crate) fn layout(&self) -> &Layout {
        &self.layout
    }

    pub(crate) fn index(&self) -> usize {
        self.index
    }

    pub(crate) fn key(&self) -> &SlideKey {
        &self.key
    }

    pub(crate) fn slots(&self) -> &SlotMap<CheckedSlot<S>> {
        &self.slots
    }

    pub(crate) fn notes(&self) -> Option<&str> {
        self.notes.as_deref()
    }

    pub(crate) fn skip(&self) -> bool {
        self.skip
    }

    pub(crate) fn step_count(&self) -> usize {
        self.step_count
    }

    pub(crate) fn page_number_hidden(&self) -> bool {
        self.page_number_hidden
    }

    pub(crate) fn title_text(&self) -> Option<String> {
        let title = SlotName::new("title").ok()?;
        self.slots
            .get(&title)?
            .fragments()
            .iter()
            .find_map(SourceFragment::heading_text)
    }
}

impl<S> CheckedSlot<S> {
    fn new(contract: SlotContract, fragments: Vec<SourceFragment<S>>) -> Self {
        Self {
            contract,
            fragments,
        }
    }

    pub fn contract(&self) -> &SlotContract {
        &self.contract
    }

    pub fn fragments(&self) -> &[SourceFragment<S>] {
        &self.fragments
    }
}

impl<S> Deck<Checked<S>> {
    pub(crate) fn checked(settings: DeckSettings, slides: Vec<CheckedSlide<S>>) -> Self {
        Self {
            settings,
            phase: Checked { slides },
        }
    }

    pub fn slide_count(&self) -> usize {
        self.phase.slides.len()
    }

    pub fn slide_keys(&self) -> impl Iterator<Item = &SlideKey> {
        self.phase.slides.iter().map(|slide| &slide.key)
    }

    /// Returns the slide-key metadata used to validate CSS override selectors.
    pub fn override_keys(&self) -> OverrideKeys {
        let slide_slots = self
            .phase
            .slides
            .iter()
            .map(|slide| {
                (
                    slide.key.as_str().to_owned(),
                    slide
                        .layout
                        .slots()
                        .keys()
                        .map(SlotName::class_name)
                        .collect(),
                )
            })
            .collect();
        OverrideKeys::from_deck(
            slide_slots,
            self.settings.explicit_keys().clone(),
            self.settings.drafted_keys().clone(),
            self.settings.present_only_keys().clone(),
        )
    }

    pub(crate) fn checked_slides(&self) -> &[CheckedSlide<S>] {
        &self.phase.slides
    }

    pub(crate) fn into_checked_parts(self) -> (DeckSettings, Vec<CheckedSlide<S>>) {
        (self.settings, self.phase.slides)
    }
}

/// Convert a checked deck from raw Markdown image paths to renderable assets.
///
/// This is the only transition from `Deck<Checked<RawImagePath>>` to
/// `Deck<Checked<ResolvedImagePath>>`. Callers must provide a resolver that
/// turns each raw deck-relative path into a typed distribution-relative asset;
/// `render_deck` only accepts the resolved form.
pub fn resolve_image_paths<R>(
    deck: Deck<Checked<RawImagePath>>,
    mut resolver: R,
) -> Result<(Deck<Checked<ResolvedImagePath>>, Vec<ResolvedImageAsset>)>
where
    R: FnMut(ImageRequest<'_>) -> Result<ResolvedImageAsset>,
{
    let (settings, checked_slides) = deck.into_checked_parts();
    let mut slides = Vec::with_capacity(checked_slides.len());
    let mut assets = Vec::new();
    let mut asset_paths = BTreeSet::new();

    for slide in checked_slides {
        let CheckedSlide {
            index,
            source_index,
            key,
            layout,
            slots,
            skip,
            step_count,
            page_number_hidden,
            notes,
        } = slide;
        let slide_number = source_index + 1;
        let slide_key_for_error = key.as_str().to_owned();
        let resolved_slots = slots.try_map(|_, checked_slot| -> Result<_> {
            let CheckedSlot {
                contract,
                fragments,
            } = checked_slot;
            let mut resolved_fragments = Vec::with_capacity(fragments.len());
            for fragment in fragments {
                let line = fragment.line();
                let resolved = fragment.try_map_image_src(|raw| -> Result<ResolvedImagePath> {
                    let request = ImageRequest {
                        raw: &raw,
                        line,
                        slide_index: index,
                        slide_key: &key,
                    };
                    let asset = resolver(request).map_err(|err| {
                        attach_image_resolve_context(
                            err,
                            line,
                            slide_number,
                            Some(&slide_key_for_error),
                        )
                    })?;
                    validate_svg_image(&raw, &asset).map_err(|err| {
                        attach_image_resolve_context(
                            err,
                            line,
                            slide_number,
                            Some(&slide_key_for_error),
                        )
                    })?;
                    let dist_rel = asset.dist_rel.clone();
                    if asset_paths.insert(dist_rel.as_str().to_owned()) {
                        assets.push(asset);
                    }
                    Ok(dist_rel)
                })?;
                resolved_fragments.push(resolved);
            }
            Ok(CheckedSlot::new(contract, resolved_fragments))
        })?;

        slides.push(CheckedSlide {
            index,
            source_index,
            key,
            layout,
            slots: resolved_slots,
            skip,
            step_count,
            page_number_hidden,
            notes,
        });
    }

    Ok((Deck::checked(settings, slides), assets))
}

fn validate_svg_image(raw: &RawImagePath, asset: &ResolvedImageAsset) -> Result<()> {
    let is_svg = Path::new(raw.as_str())
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("svg"));
    if !is_svg {
        return Ok(());
    }

    let bytes = fs::read(&asset.source_abs).map_err(|err| {
        BuildError::new(
            ErrorKind::Asset,
            None,
            format!("failed to read image '{}': {err}", raw.as_str()),
            "make sure the image exists and is readable",
        )
    })?;

    check_image_svg(&bytes).map_err(|problem| match problem {
        SvgImageProblem::NotSvg => BuildError::new(
            ErrorKind::Asset,
            None,
            format!("image '{}' is not an SVG document", raw.as_str()),
            "save the file as SVG or use a matching image extension",
        ),
        SvgImageProblem::RootNotFound => BuildError::new(
            ErrorKind::Asset,
            None,
            format!(
                "could not locate the root <svg> element in image '{}'",
                raw.as_str()
            ),
            "make the file a standalone SVG document with <svg> as its root element",
        ),
        SvgImageProblem::MissingSvgNamespace => BuildError::new(
            ErrorKind::Asset,
            None,
            format!(
                "SVG image '{}' does not declare the SVG namespace on its root <svg>",
                raw.as_str()
            ),
            "add xmlns=\"http://www.w3.org/2000/svg\" to the root <svg>; without it browsers show a broken image",
        ),
        SvgImageProblem::NoIntrinsicSize => BuildError::new(
            ErrorKind::Asset,
            None,
            format!(
                "SVG image '{}' has no usable intrinsic size (the root <svg> needs absolute width and height)",
                raw.as_str()
            ),
            "add width and height attributes to the root <svg>; the viewBox's width and height are the right values",
        ),
    })
}

fn attach_image_resolve_context(
    mut err: BuildError,
    line: usize,
    slide_number: usize,
    slide_key: Option<&str>,
) -> BuildError {
    if err.line.is_none() {
        err.line = Some(line);
    }
    if err.slide.is_none() {
        err = err.with_slide(slide_number, slide_key);
    }
    err
}

impl Deck<Rendered> {
    pub(crate) fn rendered(
        settings: DeckSettings,
        slides: Vec<RenderedSlide>,
        css: String,
        font_scope_css: String,
        stylesheet_imports: Vec<StylesheetImport>,
        math_assets: Option<MathAssets>,
        render_resources: crate::render::RenderResources,
    ) -> Self {
        Self {
            settings,
            phase: Rendered {
                slides,
                css,
                font_scope_css,
                stylesheet_imports,
                math_assets,
                render_resources,
            },
        }
    }

    pub fn slide_count(&self) -> usize {
        self.phase.slides.len()
    }

    pub fn slides(&self) -> &[RenderedSlide] {
        &self.phase.slides
    }

    pub fn css(&self) -> &str {
        &self.phase.css
    }

    /// Check leading theme imports against the output root after assets are written.
    /// Only relative path URLs are judged, using `output_root.join(path).is_file()`.
    /// Trim ASCII C0 controls and space from the whole URL, preserving path whitespace.
    /// Path parts are percent-decoded after excluding query and fragment suffixes.
    /// Malformed escapes, encoded separators, and non-UTF-8 paths stay unjudged.
    /// Relative paths are normalized; root escapes are `OutsideOutput` without I/O.
    /// Directory URLs are `Missing` without I/O unless they escape the root.
    ///
    /// External callers cannot substitute an arbitrary existence predicate.
    ///
    /// ```compile_fail
    /// use peitho_core::{Deck, Rendered};
    /// fn unchecked_imports(deck: &Deck<Rendered>) {
    ///     deck.check_stylesheet_imports(|_| true);
    /// }
    /// ```
    ///
    /// ```compile_fail
    /// use peitho_core::{Deck, Rendered};
    /// fn unchecked_imports(deck: &Deck<Rendered>) {
    ///     deck.check_stylesheet_imports_with(|_| true);
    /// }
    /// ```
    pub fn check_stylesheet_imports(&self, output_root: &Path) -> UnavailableStylesheetImports<'_> {
        self.check_stylesheet_imports_with(|path| output_root.join(path).is_file())
    }

    pub(crate) fn check_stylesheet_imports_with(
        &self,
        exists: impl Fn(&str) -> bool,
    ) -> UnavailableStylesheetImports<'_> {
        let imports = self
            .phase
            .stylesheet_imports
            .iter()
            .filter_map(|import| {
                let url = import.url.trim_matches(|ch| ch <= '\u{20}');
                let path = url.split(['?', '#']).next().unwrap_or("");
                if !crate::layout::is_deck_relative_reference(path) || !has_only_plain_escapes(path)
                {
                    return None;
                }
                let names_directory = matches!(path.rsplit('/').next(), Some("" | "." | ".."));
                let Ok(path) = percent_encoding::percent_decode_str(path).decode_utf8() else {
                    return None;
                };
                let mut components = Vec::new();
                for component in path.split('/') {
                    match component {
                        "" | "." => {}
                        ".." => {
                            if components.pop().is_none() {
                                return Some((import, StylesheetImportReason::OutsideOutput));
                            }
                        }
                        _ => components.push(component),
                    }
                }
                (names_directory || !exists(&components.join("/")))
                    .then_some((import, StylesheetImportReason::Missing))
            })
            .collect();
        UnavailableStylesheetImports {
            deck: self,
            imports,
        }
    }

    /// CSS that present and preview promote from shadow roots to document scope.
    pub fn font_scope_css(&self) -> &str {
        &self.phase.font_scope_css
    }

    pub fn math_assets(&self) -> Option<MathAssets> {
        self.phase.math_assets
    }

    pub(crate) fn render_resources(&self) -> &crate::render::RenderResources {
        &self.phase.render_resources
    }
}

/// Require valid percent escapes that do not encode path separators.
fn has_only_plain_escapes(path: &str) -> bool {
    path.as_bytes()
        .split(|byte| *byte == b'%')
        .skip(1)
        .all(|part| {
            part.get(..2).is_some_and(|hex| {
                hex.iter().all(u8::is_ascii_hexdigit)
                    && !hex.eq_ignore_ascii_case(b"2f")
                    && !hex.eq_ignore_ascii_case(b"5c")
            })
        })
}

/// ```compile_fail
/// use peitho_core::{require_checked_for_render, Deck, Mapped};
///
/// fn cannot_render_mapped(deck: &Deck<Mapped>) {
///     require_checked_for_render(deck);
/// }
/// ```
pub fn require_checked_for_render(_: &Deck<Checked<ResolvedImagePath>>) {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        check::check_deck,
        domain::{
            FragmentKind, RawImagePath, ResolvedImageAsset, ResolvedImagePath, SlideKey,
            SourceFragment,
        },
        error::ErrorKind,
        highlight::Highlighter,
        layout::parse_layout,
        mapping::map_by_convention,
        parser::{parse_frontmatter, parse_markdown},
    };
    use std::{
        fs,
        path::{Path, PathBuf},
    };

    #[test]
    fn planned_time_accepts_javascript_safe_integer_boundary() {
        let planned = PlannedTime::from_millis(PlannedTime::MAX_SAFE_JAVASCRIPT_INTEGER_MILLIS)
            .expect("boundary is accepted");

        assert_eq!(
            planned.as_millis(),
            PlannedTime::MAX_SAFE_JAVASCRIPT_INTEGER_MILLIS
        );
    }

    #[test]
    fn planned_time_rejects_values_above_javascript_safe_integer_boundary() {
        let err = PlannedTime::from_millis(PlannedTime::MAX_SAFE_JAVASCRIPT_INTEGER_MILLIS + 1)
            .unwrap_err();

        assert_eq!(err, PlannedTime::TOO_LARGE_MESSAGE);
    }

    #[test]
    fn exports_page_number_format_binding_with_frontmatter_values() {
        use ts_rs::{Config, TS};

        let cfg = Config::from_env();
        PageNumberFormat::export_all(&cfg).unwrap();

        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../bindings/PageNumberFormat.ts");
        let ts = fs::read_to_string(path).unwrap();

        assert!(ts.contains(r#""current""#));
        assert!(ts.contains(r#""current_of_total""#));
    }

    #[test]
    fn pointer_color_accepts_supported_css_color_strings() {
        for value in ["#ff2a2a", "#f00", "#ff2a2aff", "red", "cyan"] {
            let color = PointerColor::parse(value).unwrap();

            assert_eq!(color.as_str(), value);
        }
    }

    #[test]
    fn pointer_color_rejects_unsupported_css_color_strings() {
        for value in ["not-a-color", "rgb(255,0,0)", ""] {
            let err = PointerColor::parse(value).unwrap_err();

            assert!(err.contains("pointer_color"), "case: {value}");
        }
    }

    #[test]
    fn deck_lang_accepts_bcp47_style_tags() {
        for value in ["en", "ja", "zh-Hans", "en-US", "x-custom", " ja "] {
            let lang = DeckLang::parse(value).unwrap();

            assert_eq!(lang.as_str(), value.trim());
        }
    }

    #[test]
    fn deck_lang_rejects_invalid_tags() {
        for value in [
            "",
            "  ",
            "not a tag",
            "1ja",
            "ja_JP",
            "ja-",
            "-ja",
            "ja--JP",
            "verylongsubtag1",
            "日本語",
            "en\"><script>",
        ] {
            let err = DeckLang::parse(value).unwrap_err();

            assert!(err.contains("lang"), "case: {value}: {err}");
        }
    }

    #[test]
    fn deck_lang_defaults_to_english() {
        assert_eq!(DeckLang::default().as_str(), "en");
    }

    #[test]
    fn deck_settings_carry_owned_sections() {
        let setup = DeckSection::new(
            "Setup".to_owned(),
            PlannedTime::from_millis(60_000).unwrap(),
            0,
            1,
        );
        let settings = DeckSettings::new(
            Some(setup.planned()),
            AspectRatio::default(),
            Some(Resolution::from_aspect_ratio_default(AspectRatio::default())),
            false,
            None,
            Default::default(),
            None,
            DeckLang::default(),
            vec![setup.clone()],
            None,
            None,
            None,
            None,
            Default::default(),
        )
        .unwrap();

        assert_eq!(settings.planned_time().unwrap().as_millis(), 60_000);
        assert_eq!(settings.sections(), &[setup]);
        assert_eq!(settings.sections()[0].name(), "Setup");
        assert_eq!(settings.sections()[0].start(), 0);
        assert_eq!(settings.sections()[0].end(), 1);
    }

    #[test]
    fn deck_settings_with_planned_time_preserves_sections() {
        let setup = DeckSection::new(
            "Setup".to_owned(),
            PlannedTime::from_millis(60_000).unwrap(),
            0,
            1,
        );
        let settings = DeckSettings::new(
            None,
            AspectRatio::default(),
            Some(Resolution::from_aspect_ratio_default(AspectRatio::default())),
            false,
            None,
            Default::default(),
            None,
            DeckLang::default(),
            vec![setup.clone()],
            None,
            None,
            None,
            None,
            Default::default(),
        )
        .unwrap()
        .with_planned_time(Some(PlannedTime::from_millis(120_000).unwrap()));

        assert_eq!(settings.planned_time().unwrap().as_millis(), 120_000);
        assert_eq!(settings.sections(), &[setup]);
    }

    #[test]
    fn deck_settings_new_derives_resolution_when_absent() {
        let settings = DeckSettings::new(
            None,
            AspectRatio::Ratio4To3,
            None,
            false,
            None,
            Default::default(),
            None,
            DeckLang::default(),
            Vec::new(),
            None,
            None,
            None,
            None,
            Default::default(),
        )
        .unwrap();

        assert_eq!(settings.resolution().width(), 1440);
        assert_eq!(settings.resolution().height(), 1080);
    }

    #[test]
    fn deck_settings_new_rejects_resolution_that_mismatches_aspect_ratio() {
        let err = DeckSettings::new(
            None,
            AspectRatio::Ratio16To9,
            Some(Resolution::from_frontmatter("1024x768").unwrap()),
            false,
            None,
            Default::default(),
            None,
            DeckLang::default(),
            Vec::new(),
            None,
            None,
            None,
            None,
            Default::default(),
        )
        .unwrap_err();

        assert_eq!(err, "resolution 1024x768 does not match aspect_ratio 16:9");
    }

    #[test]
    fn deck_settings_new_rejects_resolution_smaller_than_canvas() {
        let err = DeckSettings::new(
            None,
            AspectRatio::Ratio16To9,
            Some(Resolution::from_frontmatter("16x9").unwrap()),
            false,
            None,
            Default::default(),
            None,
            DeckLang::default(),
            Vec::new(),
            None,
            None,
            None,
            None,
            Default::default(),
        )
        .unwrap_err();

        assert_eq!(
            err,
            "resolution 16x9 is smaller than the canvas logical size 1280x720; use at least the canvas dimensions"
        );
    }

    #[test]
    fn parsed_deck_owns_source_fragments() {
        let deck = Deck::parsed(
            DeckSettings::default(),
            vec![ParsedSlide {
                key: SlideKey::new("arch-1").unwrap(),
                index: 0,
                source_index: 0,
                source_span: crate::domain::SourceSpan { start: 0, end: 0 },
                key_source: KeySource::Explicit { line: 1 },
                layout_request: None,
                fragments: vec![SourceFragment::paragraph(3, "body")],
                skip: false,
                step_count: 0,
                page_number_hidden: false,
                notes: None,
                settings_span: None,
                note_spans: Vec::new(),
            }],
        );

        assert_eq!(deck.parsed_slides()[0].fragments[0].line(), 3);
    }

    #[test]
    fn checked_slide_derives_all_slots_from_layout_in_declaration_order() {
        let layout = parse_layout(
            "ordered",
            r#"<section>
               <slot name="zeta" accepts="blocks" arity="0..*"></slot>
               <slot name="empty" accepts="blocks" arity="0..*"></slot>
               <slot name="alpha" accepts="blocks" arity="0..*"></slot>
               </section>"#,
        )
        .unwrap();
        let fragments_by_slot = BTreeMap::from([
            (
                SlotName::new("alpha").unwrap(),
                vec![SourceFragment::paragraph(5, "Last")],
            ),
            (
                SlotName::new("zeta").unwrap(),
                vec![SourceFragment::paragraph(1, "First")],
            ),
        ]);
        let slide = CheckedSlide::<RawImagePath>::new(
            0,
            0,
            SlideKey::new("ordered").unwrap(),
            layout,
            fragments_by_slot,
            false,
            0,
            false,
            None,
        )
        .unwrap();

        assert_eq!(
            slide
                .slots()
                .keys()
                .map(SlotName::as_str)
                .collect::<Vec<_>>(),
            ["zeta", "empty", "alpha"]
        );
        assert_eq!(slide.slots().len(), slide.layout().slots().len());
        for ((name, slot), (layout_name, contract)) in
            slide.slots().iter().zip(slide.layout().slots().iter())
        {
            assert_eq!(name, layout_name);
            assert_eq!(slot.contract(), contract);
        }
        assert!(slide
            .slots()
            .get_by_str("empty")
            .unwrap()
            .fragments()
            .is_empty());
        assert_eq!(
            slide.slots().get_by_str("zeta").unwrap().fragments()[0].markdown(),
            "First"
        );
        assert_eq!(
            slide.slots().get_by_str("alpha").unwrap().fragments()[0].markdown(),
            "Last"
        );
    }

    #[test]
    fn checked_slide_rejects_unknown_slots_even_with_no_fragments() {
        let layout = parse_layout(
            "body-only",
            r#"<section><slot name="body" accepts="blocks" arity="0..*"></slot></section>"#,
        )
        .unwrap();
        let fragments_by_slot = BTreeMap::from([
            (
                SlotName::new("zeta").unwrap(),
                vec![SourceFragment::paragraph(1, "Should not disappear")],
            ),
            (SlotName::new("alpha").unwrap(), Vec::new()),
        ]);

        let err = CheckedSlide::<RawImagePath>::new(
            0,
            0,
            SlideKey::new("unknown").unwrap(),
            layout,
            fragments_by_slot,
            false,
            0,
            false,
            None,
        )
        .unwrap_err();

        assert_eq!(
            err,
            BuildError::new(
                ErrorKind::Layout,
                None,
                "mapped slide for layout 'body-only' contains slot(s) not declared by layout: alpha, zeta",
                "keep mapping output synchronized with the layout slot contracts",
            )
        );
    }

    #[test]
    fn resolve_image_paths_preserves_all_slots_in_declaration_order() {
        let layout = parse_layout(
            "images",
            r#"<section>
               <slot name="photo" accepts="image" arity="1"></slot>
               <slot name="caption" accepts="blocks" arity="0..*"></slot>
               <slot name="logo" accepts="image" arity="1"></slot>
               </section>"#,
        )
        .unwrap();
        let markdown = "::: {slot=logo}\n\n![Logo](logo.png)\n\n:::\n\n::: {slot=photo}\n\n![Photo](photo.png)\n\n:::\n";
        let parsed = parse_markdown(
            markdown,
            parse_frontmatter(markdown).unwrap(),
            &Highlighter::defaults(),
        )
        .unwrap();
        let checked = check_deck(map_by_convention(parsed, &layout).unwrap()).unwrap();
        let mut resolved_paths = Vec::new();

        let (resolved, _) = resolve_image_paths(checked, |request| {
            resolved_paths.push(request.raw.as_str().to_owned());
            Ok(ResolvedImageAsset {
                source_abs: PathBuf::from("/tmp").join(request.raw.as_str()),
                dist_rel: ResolvedImagePath::from_string(format!(
                    "assets/{}",
                    request.raw.as_str()
                )),
            })
        })
        .unwrap();

        assert_eq!(resolved_paths, ["photo.png", "logo.png"]);
        let slide = &resolved.checked_slides()[0];
        assert_eq!(
            slide
                .slots()
                .keys()
                .map(SlotName::as_str)
                .collect::<Vec<_>>(),
            ["photo", "caption", "logo"]
        );
        assert!(slide
            .slots()
            .get_by_str("caption")
            .unwrap()
            .fragments()
            .is_empty());
    }

    #[test]
    fn resolve_image_paths_deduplicates_assets_by_dist_path() {
        let layout = parse_layout(
            "images",
            r#"<section><slot name="hero" accepts="image" arity="1..*"></slot></section>"#,
        )
        .unwrap();
        let hero = SlotName::new("hero").unwrap();
        let fragments_by_slot = BTreeMap::from([(
            hero,
            vec![
                SourceFragment::image(3, "A", RawImagePath::new_unchecked("a.png".into())),
                SourceFragment::image(5, "B", RawImagePath::new_unchecked("b.png".into())),
            ],
        )]);
        let deck = Deck::checked(
            DeckSettings::default(),
            vec![CheckedSlide::new(
                0,
                0,
                SlideKey::new("gallery").unwrap(),
                layout,
                fragments_by_slot,
                false,
                0,
                false,
                None,
            )
            .unwrap()],
        );
        let dist_rel = ResolvedImagePath::from_string("assets/same-a.png".to_owned());
        let mut calls = 0;

        let (_resolved, assets) = resolve_image_paths(deck, |_request| {
            calls += 1;
            Ok(ResolvedImageAsset {
                source_abs: PathBuf::from("/tmp/a.png"),
                dist_rel: dist_rel.clone(),
            })
        })
        .unwrap();

        assert_eq!(calls, 2);
        assert_eq!(assets.len(), 1);
        assert_eq!(assets[0].dist_rel.as_str(), "assets/same-a.png");
    }

    #[test]
    fn resolve_image_paths_accepts_svg_with_absolute_width_and_height() {
        resolve_test_image(
            "img/diagram.svg",
            11,
            br#"<svg xmlns="http://www.w3.org/2000/svg" width="400" height="300"></svg>"#,
        )
        .unwrap();
    }

    #[test]
    fn resolve_image_paths_accepts_svg_with_single_quoted_namespace() {
        resolve_test_image(
            "img/single-quoted-namespace.svg",
            12,
            br#"<svg xmlns='http://www.w3.org/2000/svg' width="400" height="300"></svg>"#,
        )
        .unwrap();
    }

    #[test]
    fn resolve_image_paths_rejects_svg_without_namespace_with_context() {
        let err = resolve_test_image(
            "img/no-namespace.svg",
            13,
            br#"<svg width="400" height="300"></svg>"#,
        )
        .unwrap_err();

        assert_eq!(err.kind, ErrorKind::Asset);
        assert_eq!(err.line, Some(13));
        assert_eq!(
            err.message,
            "SVG image 'img/no-namespace.svg' does not declare the SVG namespace on its root <svg>"
        );
        assert_eq!(
            err.help,
            "add xmlns=\"http://www.w3.org/2000/svg\" to the root <svg>; without it browsers show a broken image"
        );
        assert!(
            err.to_string().contains("slide 2 ('gallery'), line 13"),
            "{err}"
        );
    }

    #[test]
    fn resolve_image_paths_accepts_svg_after_long_xml_comment() {
        let svg = format!(
            "<!--{}--><svg xmlns=\"http://www.w3.org/2000/svg\" width=\"400\" height=\"300\"></svg>",
            "x".repeat(1_101)
        );

        resolve_test_image("img/commented.svg", 12, svg.as_bytes()).unwrap();
    }

    #[test]
    fn resolve_image_paths_rejects_view_box_only_svg_with_context() {
        let err = resolve_test_image(
            "img/viewbox.svg",
            13,
            br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 400 300"></svg>"#,
        )
        .unwrap_err();

        assert_svg_no_intrinsic_size_error(&err, "img/viewbox.svg", 13);
    }

    #[test]
    fn resolve_image_paths_rejects_percentage_width_even_with_view_box() {
        let err = resolve_test_image(
            "img/percentage.svg",
            17,
            br#"<svg xmlns="http://www.w3.org/2000/svg" width="100%" height="300" viewBox="0 0 400 300"></svg>"#,
        )
        .unwrap_err();

        assert_svg_no_intrinsic_size_error(&err, "img/percentage.svg", 17);
    }

    #[test]
    fn resolve_image_paths_rejects_non_svg_bytes_named_svg() {
        let err = resolve_test_image("img/not-really.svg", 19, b"not an SVG document").unwrap_err();

        assert_eq!(err.kind, ErrorKind::Asset);
        assert_eq!(err.line, Some(19));
        assert_eq!(
            err.message,
            "image 'img/not-really.svg' is not an SVG document"
        );
        assert_eq!(
            err.help,
            "save the file as SVG or use a matching image extension"
        );
        assert!(
            err.to_string().contains("slide 2 ('gallery'), line 19"),
            "{err}"
        );
    }

    #[test]
    fn resolve_image_paths_rejects_uppercase_svg_without_size() {
        let err = resolve_test_image(
            "img/diagram.SVG",
            23,
            br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 400 300"></svg>"#,
        )
        .unwrap_err();

        assert_svg_no_intrinsic_size_error(&err, "img/diagram.SVG", 23);
    }

    #[test]
    fn resolve_image_paths_reports_missing_root_svg_element() {
        let err = resolve_test_image(
            "img/nested.svg",
            29,
            br#"<wrapper><svg width="400" height="300"></svg></wrapper>"#,
        )
        .unwrap_err();

        assert_eq!(err.kind, ErrorKind::Asset);
        assert_eq!(err.line, Some(29));
        assert_eq!(
            err.message,
            "could not locate the root <svg> element in image 'img/nested.svg'"
        );
        assert_eq!(
            err.help,
            "make the file a standalone SVG document with <svg> as its root element"
        );
        assert!(
            err.to_string().contains("slide 2 ('gallery'), line 29"),
            "{err}"
        );
    }

    #[test]
    fn generic_thumbnail_resolves_to_hashed_asset_and_manifest_image() {
        let layout = parse_layout(
            "generic-card",
            r#"<section><slot name="body" accepts="blocks" arity="1"></slot></section>"#,
        )
        .unwrap();
        let body = SlotName::new("body").unwrap();
        let raw_path = ".peitho/embeds-cache/abc123.jpg";
        let fragments_by_slot = BTreeMap::from([(
            body.clone(),
            vec![SourceFragment::generic_embed_card(
                9,
                Some(RawImagePath::new_unchecked(raw_path.to_owned())),
                "Title",
                Some("Title".to_owned()),
                Some("Author".to_owned()),
                Some("Provider".to_owned()),
                "https://example.com/post",
                "Title\nAuthor",
            )],
        )]);
        let deck = Deck::checked(
            DeckSettings::default(),
            vec![CheckedSlide::new(
                0,
                0,
                SlideKey::new("generic").unwrap(),
                layout,
                fragments_by_slot,
                false,
                0,
                false,
                None,
            )
            .unwrap()],
        );
        let mut calls = 0;

        let (resolved, assets) = resolve_image_paths(deck, |request| {
            calls += 1;
            assert_eq!(request.raw.as_str(), raw_path);
            Ok(ResolvedImageAsset {
                source_abs: PathBuf::from("/deck/.peitho/embeds-cache/abc123.jpg"),
                dist_rel: ResolvedImagePath::from_string(
                    "assets/0123456789abcdef-abc123.jpg".to_owned(),
                ),
            })
        })
        .unwrap();

        assert_eq!(calls, 1);
        match resolved.checked_slides()[0]
            .slots()
            .get(&body)
            .unwrap()
            .fragments()[0]
            .kind()
        {
            FragmentKind::GenericEmbedCard { image, .. } => assert_eq!(
                image.as_ref().unwrap().as_str(),
                "assets/0123456789abcdef-abc123.jpg"
            ),
            other => panic!("expected generic embed card, got {other:?}"),
        }
        let manifest = crate::manifest::build_manifest(&resolved, &assets);
        assert_eq!(manifest.images().len(), 1);
        assert_eq!(
            manifest.images()[0].src(),
            "assets/0123456789abcdef-abc123.jpg"
        );
    }

    #[test]
    fn resolve_image_paths_preserves_skip_flag() {
        let layout = parse_layout(
            "images",
            r#"<section><slot name="hero" accepts="image" arity="1"></slot></section>"#,
        )
        .unwrap();
        let hero = SlotName::new("hero").unwrap();
        let fragments_by_slot = BTreeMap::from([(
            hero,
            vec![SourceFragment::image(
                3,
                "A",
                RawImagePath::new_unchecked("a.png".into()),
            )],
        )]);
        let deck = Deck::checked(
            DeckSettings::default(),
            vec![CheckedSlide::new(
                0,
                0,
                SlideKey::new("gallery").unwrap(),
                layout,
                fragments_by_slot,
                true,
                0,
                false,
                None,
            )
            .unwrap()],
        );

        let (resolved, _assets) = resolve_image_paths(deck, |_request| {
            Ok(ResolvedImageAsset {
                source_abs: PathBuf::from("/tmp/a.png"),
                dist_rel: ResolvedImagePath::from_string("assets/a.png".to_owned()),
            })
        })
        .unwrap();

        assert!(resolved.checked_slides()[0].skip());
    }

    #[test]
    fn resolve_image_paths_preserves_step_count() {
        let layout = parse_layout(
            "images",
            r#"<section><slot name="hero" accepts="image" arity="1"></slot></section>"#,
        )
        .unwrap();
        let hero = SlotName::new("hero").unwrap();
        let fragments_by_slot = BTreeMap::from([(
            hero,
            vec![SourceFragment::image(
                3,
                "A",
                RawImagePath::new_unchecked("a.png".into()),
            )],
        )]);
        let deck = Deck::checked(
            DeckSettings::default(),
            vec![CheckedSlide::new(
                0,
                0,
                SlideKey::new("gallery").unwrap(),
                layout,
                fragments_by_slot,
                false,
                2,
                false,
                None,
            )
            .unwrap()],
        );

        let (resolved, _assets) = resolve_image_paths(deck, |_request| {
            Ok(ResolvedImageAsset {
                source_abs: PathBuf::from("/tmp/a.png"),
                dist_rel: ResolvedImagePath::from_string("assets/a.png".to_owned()),
            })
        })
        .unwrap();

        assert_eq!(resolved.checked_slides()[0].step_count(), 2);
    }

    fn resolve_test_image(raw_path: &str, line: usize, bytes: &[u8]) -> Result<()> {
        let temp = tempfile::tempdir().unwrap();
        let source_abs = temp.path().join("source.svg");
        fs::write(&source_abs, bytes).unwrap();
        let deck = checked_deck_with_image(raw_path, line);

        resolve_image_paths(deck, |_request| {
            Ok(ResolvedImageAsset {
                source_abs: source_abs.clone(),
                dist_rel: ResolvedImagePath::from_string("assets/source.svg".to_owned()),
            })
        })
        .map(|_| ())
    }

    fn checked_deck_with_image(raw_path: &str, line: usize) -> Deck<Checked<RawImagePath>> {
        let layout = parse_layout(
            "images",
            r#"<section><slot name="hero" accepts="image" arity="1"></slot></section>"#,
        )
        .unwrap();
        let hero = SlotName::new("hero").unwrap();
        let fragments_by_slot = BTreeMap::from([(
            hero,
            vec![SourceFragment::image(
                line,
                "Diagram",
                RawImagePath::new_unchecked(raw_path.to_owned()),
            )],
        )]);

        Deck::checked(
            DeckSettings::default(),
            vec![CheckedSlide::new(
                0,
                1,
                SlideKey::new("gallery").unwrap(),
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

    fn assert_svg_no_intrinsic_size_error(err: &BuildError, raw_path: &str, line: usize) {
        assert_eq!(err.kind, ErrorKind::Asset);
        assert_eq!(err.line, Some(line));
        assert_eq!(
            err.message,
            format!(
                "SVG image '{raw_path}' has no usable intrinsic size (the root <svg> needs absolute width and height)"
            )
        );
        assert_eq!(
            err.help,
            "add width and height attributes to the root <svg>; the viewBox's width and height are the right values"
        );
        assert!(
            err.to_string()
                .contains(&format!("slide 2 ('gallery'), line {line}")),
            "{err}"
        );
    }
}
