use std::{
    collections::BTreeMap,
    fmt,
    path::{Component, Path, PathBuf},
    str::FromStr,
};

use serde::{Deserialize, Deserializer, Serialize};

use crate::{
    emphasis::LineEmphasis,
    fence_info::CodeTitle,
    layout::Layout,
    phase::{CheckedSlide, CheckedSlot},
};

/// Slide canvas aspect ratio.
///
/// One of `16:9` (default) or `4:3`. Drives the logical width/height of
/// every slide and the presenter view's proportions. Wire form on
/// `manifest.json` is the label string; internal pixel dimensions are looked
/// up via [`AspectRatio::width`] / [`AspectRatio::height`].
#[cfg_attr(any(test, feature = "ts-bindings"), derive(ts_rs::TS))]
#[cfg_attr(
    any(test, feature = "ts-bindings"),
    ts(export, export_to = "../../bindings/")
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum AspectRatio {
    #[serde(rename = "16:9")]
    #[default]
    Ratio16To9,
    #[serde(rename = "4:3")]
    Ratio4To3,
}

impl AspectRatio {
    /// Logical canvas width in pixels for this ratio.
    pub fn width(self) -> u32 {
        match self {
            Self::Ratio16To9 => 1280,
            Self::Ratio4To3 => 960,
        }
    }

    /// Logical canvas height in pixels for this ratio.
    pub fn height(self) -> u32 {
        match self {
            Self::Ratio16To9 | Self::Ratio4To3 => 720,
        }
    }

    /// CSS `aspect-ratio` value string for this ratio (e.g. `"16 / 9"`).
    pub(crate) fn css_aspect_value(self) -> &'static str {
        match self {
            Self::Ratio16To9 => "16 / 9",
            Self::Ratio4To3 => "4 / 3",
        }
    }
}

impl FromStr for AspectRatio {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "16:9" => Ok(Self::Ratio16To9),
            "4:3" => Ok(Self::Ratio4To3),
            _ => Err(format!("unknown aspect_ratio '{value}'")),
        }
    }
}

impl fmt::Display for AspectRatio {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Ratio16To9 => "16:9",
            Self::Ratio4To3 => "4:3",
        })
    }
}

/// A physical PDF page size in CSS pixels (96 dpi).
///
/// Constructed only via validated constructors, so raw `(u32, u32)` pairs
/// cannot masquerade as a checked PDF resolution.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Resolution {
    width: u32,
    height: u32,
}

impl Resolution {
    /// Frontmatter parse: accepts only `WxH` pixel dimensions with non-zero
    /// `u32` width and height.
    pub fn from_frontmatter(raw: &str) -> Result<Self, String> {
        let (width_raw, height_raw) = raw
            .split_once('x')
            .filter(|(_, height)| !height.contains('x'))
            .ok_or_else(|| "resolution must use WxH pixel format".to_owned())?;
        if width_raw.is_empty() || height_raw.is_empty() {
            return Err("resolution must use WxH pixel format".to_owned());
        }
        let width = parse_resolution_dimension("width", width_raw)?;
        let height = parse_resolution_dimension("height", height_raw)?;

        Ok(Self { width, height })
    }

    pub fn from_aspect_ratio_default(ratio: AspectRatio) -> Self {
        match ratio {
            AspectRatio::Ratio16To9 => Self {
                width: 1920,
                height: 1080,
            },
            AspectRatio::Ratio4To3 => Self {
                width: 1440,
                height: 1080,
            },
        }
    }

    pub fn width(self) -> u32 {
        self.width
    }

    pub fn height(self) -> u32 {
        self.height
    }

    pub(crate) fn check_matches(self, ratio: AspectRatio) -> Result<(), String> {
        let resolution_width = u64::from(self.width);
        let resolution_height = u64::from(self.height);
        let ratio_width = u64::from(ratio.width());
        let ratio_height = u64::from(ratio.height());
        if resolution_width * ratio_height == resolution_height * ratio_width {
            return Ok(());
        }
        Err(format!(
            "resolution {}x{} does not match aspect_ratio {}",
            self.width, self.height, ratio
        ))
    }

    pub(crate) fn check_not_smaller_than_canvas(self, ratio: AspectRatio) -> Result<(), String> {
        if self.width >= ratio.width() && self.height >= ratio.height() {
            return Ok(());
        }
        Err(format!(
            "resolution {}x{} is smaller than the canvas logical size {}x{}; use at least the canvas dimensions",
            self.width,
            self.height,
            ratio.width(),
            ratio.height()
        ))
    }
}

impl TryFrom<String> for Resolution {
    type Error = String;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::from_frontmatter(&value)
    }
}

impl From<Resolution> for String {
    fn from(resolution: Resolution) -> Self {
        format!("{}x{}", resolution.width, resolution.height)
    }
}

impl Default for Resolution {
    fn default() -> Self {
        Self::from_aspect_ratio_default(AspectRatio::default())
    }
}

fn parse_resolution_dimension(label: &str, raw: &str) -> Result<u32, String> {
    let value = raw
        .parse::<u32>()
        .map_err(|_| format!("resolution {label} `{raw}` is not a valid u32"))?;
    if value == 0 {
        return Err(format!("resolution {label} must be greater than zero"));
    }
    Ok(value)
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CodeImagesConfig {
    pub entries: BTreeMap<String, CodeImageCommand>,
    pub key_line: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CodeImageRenderer<'a> {
    External(&'a CodeImageCommand),
    ExternalEmbed(&'a CodeImageCommand),
    BuiltinMermaid,
    BuiltinQrCode,
    BuiltinMath,
    BuiltinEmbed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum EmbedMode {
    Screenshot,
    Card,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct EmbedOptions {
    pub(crate) mode: Option<EmbedMode>,
}

impl CodeImagesConfig {
    pub fn renderer_for(&self, tag: &str) -> Option<CodeImageRenderer<'_>> {
        if let Some(command) = self.entries.get(tag) {
            return Some(if tag == "embed" {
                CodeImageRenderer::ExternalEmbed(command)
            } else {
                CodeImageRenderer::External(command)
            });
        }
        match tag {
            "mermaid" => Some(CodeImageRenderer::BuiltinMermaid),
            "qrcode" => Some(CodeImageRenderer::BuiltinQrCode),
            "math" => Some(CodeImageRenderer::BuiltinMath),
            "embed" => Some(CodeImageRenderer::BuiltinEmbed),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeImageCommand {
    pub argv: Vec<String>,
}

#[cfg_attr(any(test, feature = "ts-bindings"), derive(ts_rs::TS))]
#[cfg_attr(any(test, feature = "ts-bindings"), ts(type = "string"))]
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
pub struct SlideKey(String);

impl SlideKey {
    pub fn new(value: impl Into<String>) -> Result<Self, String> {
        let value = value.into();
        let valid = value
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
        if value.is_empty() || !valid {
            return Err("slide key must use lowercase ascii, digits, or '-'".to_owned());
        }
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl<'de> Deserialize<'de> for SlideKey {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Self::new(value).map_err(serde::de::Error::custom)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SlotName(String);

impl SlotName {
    pub fn new(value: impl Into<String>) -> Result<Self, String> {
        let value = value.into();
        let valid = value
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
        if value.is_empty() || !valid {
            return Err("slot name must use lowercase ascii, digits, or '-'".to_owned());
        }
        Ok(Self(value))
    }

    pub fn class_name(&self) -> String {
        format!("slot-{}", self.0)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Unique slots in layout declaration order. Every iterator preserves that order.
#[derive(Debug, Clone)]
pub struct SlotMap<T> {
    entries: Vec<(SlotName, T)>,
}

impl<T> SlotMap<T> {
    /// Layout parsing creates slot sets; later phases preserve them with `map`/`try_map`.
    pub(crate) fn new() -> Self {
        Self {
            entries: Vec::new(),
        }
    }

    /// Append a slot, returning its name if it is already present.
    /// A duplicate leaves the original value and order unchanged.
    pub(crate) fn insert(&mut self, name: SlotName, value: T) -> Result<(), SlotName> {
        if self.get(&name).is_some() {
            return Err(name);
        }
        self.entries.push((name, value));
        Ok(())
    }

    pub fn get(&self, name: &SlotName) -> Option<&T> {
        self.get_by_str(name.as_str())
    }

    pub fn get_by_str(&self, name: &str) -> Option<&T> {
        self.entries
            .iter()
            .find(|(key, _)| key.as_str() == name)
            .map(|(_, value)| value)
    }

    pub fn iter(&self) -> impl Iterator<Item = (&SlotName, &T)> {
        self.entries.iter().map(|(name, value)| (name, value))
    }

    pub fn keys(&self) -> impl Iterator<Item = &SlotName> {
        self.entries.iter().map(|(name, _)| name)
    }

    pub fn values(&self) -> impl Iterator<Item = &T> {
        self.entries.iter().map(|(_, value)| value)
    }

    /// Transform values, preserving the existing slot names and declaration order.
    pub(crate) fn map<U>(&self, mut f: impl FnMut(&SlotName, &T) -> U) -> SlotMap<U> {
        SlotMap {
            entries: self
                .entries
                .iter()
                .map(|(name, value)| (name.clone(), f(name, value)))
                .collect(),
        }
    }

    /// Transform owned values in declaration order, stopping at the first error.
    /// Slot names and their uniqueness are preserved.
    pub(crate) fn try_map<U, E>(
        self,
        mut f: impl FnMut(&SlotName, T) -> Result<U, E>,
    ) -> Result<SlotMap<U>, E> {
        let entries = self
            .entries
            .into_iter()
            .map(|(name, value)| f(&name, value).map(|value| (name, value)))
            .collect::<Result<Vec<_>, E>>()?;
        Ok(SlotMap { entries })
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Accepts {
    Inline,
    Blocks,
    Text,
    Code,
    Image,
    List,
}

impl FromStr for Accepts {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "inline" => Ok(Self::Inline),
            "blocks" => Ok(Self::Blocks),
            "text" => Ok(Self::Text),
            "code" => Ok(Self::Code),
            "image" => Ok(Self::Image),
            "list" => Ok(Self::List),
            other => Err(format!("unknown accepts value '{other}'")),
        }
    }
}

impl fmt::Display for Accepts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Inline => "inline",
            Self::Blocks => "blocks",
            Self::Text => "text",
            Self::Code => "code",
            Self::Image => "image",
            Self::List => "list",
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arity {
    ExactlyOne,
    ZeroOrOne,
    OneOrMore,
    ZeroOrMore,
}

impl Arity {
    pub fn allows(self, count: usize) -> bool {
        match self {
            Self::ExactlyOne => count == 1,
            Self::ZeroOrOne => count <= 1,
            Self::OneOrMore => count >= 1,
            Self::ZeroOrMore => true,
        }
    }
}

impl FromStr for Arity {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "1" => Ok(Self::ExactlyOne),
            "0..1" => Ok(Self::ZeroOrOne),
            "1..*" => Ok(Self::OneOrMore),
            "0..*" => Ok(Self::ZeroOrMore),
            other => Err(format!("unknown arity value '{other}'")),
        }
    }
}

impl fmt::Display for Arity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::ExactlyOne => "1",
            Self::ZeroOrOne => "0..1",
            Self::OneOrMore => "1..*",
            Self::ZeroOrMore => "0..*",
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlotContract {
    pub name: SlotName,
    pub accepts: Accepts,
    pub arity: Arity,
}

/// A deck-relative image path exactly as accepted from Markdown.
///
/// `RawImagePath` is intentionally distinct from [`ResolvedImagePath`]:
/// raw paths may only be mapped and resolved, never rendered into HTML.
/// Construction validates that the path is local to the deck text and uses
/// one of Peitho's supported image extensions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawImagePath(String);

/// A distribution-relative image path that is safe to render as `<img src>`.
///
/// Values are produced by the image resolver after it has copied or otherwise
/// reserved the asset under `assets/<hash>-<basename>`. Rendering APIs accept
/// this type, not [`RawImagePath`], so callers cannot accidentally emit a raw
/// author-written path into generated HTML.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedImagePath {
    path: String,
    orientation: crate::image_orientation::ExifOrientation,
}

impl ResolvedImagePath {
    // Test-only escape hatch. Do not make this public; it bypasses hashed
    // asset validation and the resolver boundary.
    #[cfg(test)]
    pub(crate) fn from_string(value: String) -> Self {
        Self {
            path: value,
            orientation: crate::image_orientation::ExifOrientation::Absent,
        }
    }

    /// Build an `assets/<hash>-<basename>` path from the resolved image bytes.
    ///
    /// Both the 16-hex SHA-256 prefix and orientation are derived from the same
    /// buffer. The basename cannot contain path or URL delimiters.
    pub fn from_hashed_asset(basename: &str, bytes: &[u8]) -> Result<Self, String> {
        let valid_basename = !basename.is_empty()
            && !basename.contains('/')
            && !basename.contains('\\')
            && !basename.contains('?')
            && !basename.contains('#')
            && Path::new(basename)
                .file_name()
                .and_then(|name| name.to_str())
                == Some(basename);
        if !valid_basename {
            return Err(
                "asset basename must not contain path separators, queries, or fragments".to_owned(),
            );
        }
        Ok(Self {
            path: format!("assets/{}-{basename}", crate::short_sha256_hex(bytes, 16)),
            orientation: crate::image_orientation::image_orientation(bytes),
        })
    }

    /// Return the distribution-relative path to use in generated HTML.
    pub fn as_str(&self) -> &str {
        &self.path
    }

    /// The SHA-256 prefix already present in the path, for content deduplication.
    pub fn content_hash(&self) -> &str {
        self.path["assets/".len()..]
            .split_once('-')
            .expect("resolved asset paths contain a hash and basename")
            .0
    }

    pub(crate) fn orientation(&self) -> crate::image_orientation::ExifOrientation {
        self.orientation
    }
}

/// A resolved image asset that the CLI must materialize into the distribution.
///
/// Core records the source file chosen by the resolver and the typed
/// distribution-relative path used by rendered slides and `manifest.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedImageAsset {
    /// Canonical source path used by the CLI copy phase.
    pub source_abs: PathBuf,
    /// Typed `assets/...` path used in rendered HTML and the manifest.
    pub dist_rel: ResolvedImagePath,
}

const SUPPORTED_IMAGE_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "svg"];
const SUPPORTED_IMAGE_EXTENSIONS_TEXT: &str = "png, jpg, jpeg, gif, webp, svg";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum EmbedImageFormat {
    Jpeg,
    Png,
    WebP,
    Gif,
}

impl EmbedImageFormat {
    pub(crate) const ALL: [Self; 4] = [Self::Jpeg, Self::Png, Self::WebP, Self::Gif];

    pub(crate) const fn extension(self) -> &'static str {
        match self {
            Self::Jpeg => "jpg",
            Self::Png => "png",
            Self::WebP => "webp",
            Self::Gif => "gif",
        }
    }
}

impl RawImagePath {
    /// Image extensions accepted by Markdown parsing.
    pub const SUPPORTED_EXTENSIONS: &'static [&'static str] = SUPPORTED_IMAGE_EXTENSIONS;

    /// Validate a Markdown image path and keep it in raw deck-relative form.
    ///
    /// Remote URLs, absolute paths, parent-directory escapes, empty paths, and
    /// unsupported extensions are rejected with a line-numbered parse error.
    pub fn new(raw: impl Into<String>, line: usize) -> crate::error::Result<Self> {
        let value = raw.into();
        if value.is_empty() {
            return Err(image_path_error(
                line,
                "empty image path",
                "write a local deck-relative image path",
            ));
        }
        if is_remote_image_url(&value) {
            return Err(image_path_error(
                line,
                "remote image URLs are not supported",
                "store the image next to the deck and reference it with a relative path",
            ));
        }
        if is_absolute_image_path(&value) {
            return Err(image_path_error(
                line,
                "absolute image paths are not supported",
                "reference the image with a path relative to the deck file",
            ));
        }
        if value.contains('\\') {
            return Err(image_path_error(
                line,
                "image paths must use forward slashes",
                "write deck-relative paths like img/diagram.png",
            ));
        }
        if value.contains('?') {
            return Err(image_path_error(
                line,
                "image path query strings are not supported",
                "reference the local image file without URL query parameters",
            ));
        }
        if value.contains('#') {
            return Err(image_path_error(
                line,
                "image path fragments are not supported",
                "reference the local image file without URL fragments",
            ));
        }
        let path = Path::new(&value);
        if path
            .components()
            .any(|component| matches!(component, Component::ParentDir))
        {
            return Err(image_path_error(
                line,
                "image path escapes deck directory",
                "keep image paths inside the deck directory",
            ));
        }
        let extension = path
            .extension()
            .and_then(|extension| extension.to_str())
            .unwrap_or_default();
        let extension_lower = extension.to_ascii_lowercase();
        if !Self::SUPPORTED_EXTENSIONS.contains(&extension_lower.as_str()) {
            return Err(image_path_error(
                line,
                format!(
                    "unsupported image extension '{extension}'; supported: {SUPPORTED_IMAGE_EXTENSIONS_TEXT}"
                ),
                "use a supported local image file",
            ));
        }
        Ok(Self(value))
    }

    // Test-only escape hatch. Do not make this public; parser entry points
    // must use `new()` so raw Markdown paths are validated before they enter
    // the pipeline.
    #[cfg(test)]
    pub(crate) fn new_unchecked(value: String) -> Self {
        Self(value)
    }

    pub(crate) fn from_code_images_cache(key: &str) -> Self {
        Self(format!("{}/{key}.svg", crate::CODE_IMAGES_CACHE_DIR))
    }

    pub(crate) fn from_embeds_cache(key: &str) -> Self {
        Self(format!("{}/{key}.png", crate::EMBEDS_CACHE_DIR))
    }

    pub(crate) fn from_embeds_cache_image(key: &str, format: EmbedImageFormat) -> Self {
        Self(format!(
            "{}/{key}.{}",
            crate::EMBEDS_CACHE_DIR,
            format.extension()
        ))
    }

    /// Return the original deck-relative path.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

fn image_path_error(
    line: usize,
    message: impl Into<String>,
    help: impl Into<String>,
) -> crate::error::BuildError {
    crate::error::BuildError::new(crate::error::ErrorKind::Parse, Some(line), message, help)
}

fn is_remote_image_url(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    lower.starts_with("//")
        || lower.starts_with("http:")
        || lower.starts_with("https:")
        || lower.starts_with("file:")
        || lower.starts_with("data:")
        || lower.starts_with("javascript:")
}

fn is_absolute_image_path(value: &str) -> bool {
    value.starts_with('/') || value.starts_with('~') || has_windows_drive_prefix(value)
}

fn has_windows_drive_prefix(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'\\' | b'/')
}

/// A slot name that was produced by the explicit `::: {slot=name}` syntax.
///
/// The type is public so it can appear in `FragmentKind::SlotGroup`, but the
/// constructor is deliberately `pub(crate)`: outside callers cannot fabricate
/// one, so any future consumer that needs to route by explicit intent must go
/// through the parser. This preserves the invariant that convention-derived
/// and author-declared slot names cannot be silently interchanged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExplicitSlot(SlotName);

impl ExplicitSlot {
    pub(crate) fn new(name: SlotName) -> Self {
        Self(name)
    }

    pub fn as_slot_name(&self) -> &SlotName {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FootnoteEntry {
    number: usize,
    label: String,
    markdown: String,
    line: usize,
    reveal_step: Option<usize>,
    source_span: Option<SourceSpan>,
    editable_spans: Vec<EditableSpan>,
}

/// Parse-validated highlighting metadata for one code block nested inside a
/// container fragment.
///
/// Entries are stored in source order on [`SourceFragment`] and consumed in
/// the same order while that fragment's Markdown is rendered. Keeping plain
/// blocks in the sequence makes the parse-to-render contract positional,
/// without requiring render to inspect fence info strings again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ContainerCodeLanguage {
    Plain,
    Highlighted(String),
}

impl FootnoteEntry {
    pub(crate) fn new(
        number: usize,
        label: impl Into<String>,
        markdown: impl Into<String>,
        line: usize,
        reveal_step: Option<usize>,
    ) -> Self {
        Self {
            number,
            label: label.into(),
            markdown: markdown.into(),
            line,
            reveal_step,
            source_span: None,
            editable_spans: Vec::new(),
        }
    }

    /// Attach the body's source span and parser-authorized editable spans.
    /// `pub(crate)` so only the parser decides what is editable.
    pub(crate) fn with_source_provenance(
        mut self,
        source_span: SourceSpan,
        editable_spans: Vec<EditableSpan>,
    ) -> Self {
        self.source_span = Some(source_span);
        self.editable_spans = editable_spans;
        self
    }

    pub fn source_span(&self) -> Option<SourceSpan> {
        self.source_span
    }

    pub fn editable_spans(&self) -> &[EditableSpan] {
        &self.editable_spans
    }

    pub fn number(&self) -> usize {
        self.number
    }

    pub fn label(&self) -> &str {
        &self.label
    }

    pub fn markdown(&self) -> &str {
        &self.markdown
    }

    pub fn line(&self) -> usize {
        self.line
    }

    pub fn reveal_step(&self) -> Option<usize> {
        self.reveal_step
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FragmentKind<S = RawImagePath> {
    Heading {
        level: u8,
    },
    Paragraph,
    Text,
    Code,
    Math {
        html: String,
    },
    EmbedCard {
        html: String,
    },
    GenericEmbedCard {
        image: Option<S>,
        image_alt_attr: String,
        title_html: Option<String>,
        author_html: Option<String>,
        provider_html: Option<String>,
        permalink_attr: String,
    },
    Footnotes {
        entries: Vec<FootnoteEntry>,
    },
    Image {
        alt: String,
        src: S,
    },
    List,
    Blockquote,
    Table,
    /// A `::: {slot=name}` fenced block. Mapping expands the children into
    /// the named slot; SlotGroup itself never leaves the Mapped phase.
    SlotGroup {
        name: ExplicitSlot,
        children: Vec<SourceFragment<S>>,
    },
}

/// A half-open byte range (`start..end`) into the source string handed to the
/// parser, after include expansion and BOM stripping, with frontmatter bytes included.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SourceSpan {
    pub start: usize,
    pub end: usize,
}

/// The parser-authorized block kind for an editable span.
///
/// `pub(crate)` so only the parser can classify a span: editability is parser
/// evidence, and consumers must not infer it from rendered fragments.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum EditableBlockKind {
    Paragraph,
    Heading,
    TightListItem,
    TableCell,
}

/// A parser-authorized inline Markdown range in the combined deck source.
///
/// The fields are private and the crate-visible constructor is reserved for
/// the parser, so consumers can inspect these ranges but cannot fabricate them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EditableSpan {
    source: SourceSpan,
    kind: EditableBlockKind,
    atx_heading: Option<AtxHeading>,
}

impl EditableSpan {
    pub(crate) fn new(source: SourceSpan, kind: EditableBlockKind) -> Self {
        Self {
            source,
            kind,
            atx_heading: None,
        }
    }

    /// An ATX heading span; the only way to attach `AtxHeading`, so the
    /// evidence can never ride a non-heading span.
    pub(crate) fn atx_heading(source: SourceSpan, heading: AtxHeading) -> Self {
        Self {
            source,
            kind: EditableBlockKind::Heading,
            atx_heading: Some(heading),
        }
    }

    pub fn source_span(self) -> SourceSpan {
        self.source
    }

    pub(crate) fn kind(self) -> EditableBlockKind {
        self.kind
    }

    /// Present only for a heading the parser saw written in ATX form.
    pub(crate) fn atx(self) -> Option<AtxHeading> {
        self.atx_heading
    }
}

/// Parser evidence that an editable heading is written in ATX form (`# ...`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct AtxHeading {
    level: u8,
    line: SourceSpan,
}

impl AtxHeading {
    pub(crate) fn new(level: u8, line: SourceSpan) -> Self {
        Self { level, line }
    }

    pub(crate) fn level(self) -> u8 {
        self.level
    }

    /// The heading's own source line, from its first marker character through
    /// any closing `#` sequence, line ending excluded.
    pub(crate) fn line(self) -> SourceSpan {
        self.line
    }
}

/// Reveal step coverage for one source fragment.
///
/// `start` is the 1-based reveal step where this fragment begins. `len` is
/// the number of steps it occupies: non-list fragments use `1`, and lists use
/// one step per top-level list item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RevealSpan {
    pub start: usize,
    pub len: usize,
}

impl RevealSpan {
    /// The shared parser/renderer list walker supplies the top-level item index.
    pub(crate) fn list_item_step(self, top_level_index: usize) -> usize {
        self.start + top_level_index
    }
}

impl<S> FragmentKind<S> {
    pub fn default_accepts(&self) -> Accepts {
        match self {
            Self::Heading { .. } => Accepts::Inline,
            Self::Paragraph => Accepts::Blocks,
            Self::Text => Accepts::Text,
            Self::Code => Accepts::Code,
            Self::Math { .. } => Accepts::Blocks,
            Self::EmbedCard { .. } => Accepts::Blocks,
            Self::GenericEmbedCard { .. } => Accepts::Blocks,
            Self::Footnotes { .. } => Accepts::Blocks,
            Self::Image { .. } => Accepts::Image,
            Self::List => Accepts::List,
            Self::Blockquote => Accepts::Blocks,
            Self::Table => Accepts::Blocks,
            // SlotGroup is expanded in mapping, so its own accepts value never
            // reaches contract checks. Report a conservative blocks default so
            // any accidental reader gets a stable answer instead of unreachable!.
            Self::SlotGroup { .. } => Accepts::Blocks,
        }
    }

    pub fn removal_noun(&self) -> &'static str {
        match self {
            Self::Heading { .. } => "heading",
            Self::Paragraph => "paragraph",
            Self::Text => "text block",
            Self::Code => "code block",
            Self::Math { .. } => "math block",
            Self::EmbedCard { .. } => "embed card",
            Self::GenericEmbedCard { .. } => "generic embed card",
            Self::Footnotes { .. } => "footnote block",
            Self::Image { .. } => "image",
            Self::List => "list",
            Self::Blockquote => "blockquote",
            Self::Table => "table",
            Self::SlotGroup { .. } => "slot group",
        }
    }
}

impl<S> fmt::Display for FragmentKind<S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Heading { .. } => "heading",
            Self::Paragraph => "paragraph",
            Self::Text => "text",
            Self::Code => "code",
            Self::Math { .. } => "math",
            Self::EmbedCard { .. } => "embed card",
            Self::GenericEmbedCard { .. } => "generic embed card",
            Self::Footnotes { .. } => "footnotes",
            Self::Image { .. } => "image",
            Self::List => "list",
            Self::Blockquote => "blockquote",
            Self::Table => "table",
            Self::SlotGroup { .. } => "slot group",
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceFragment<S = RawImagePath> {
    line: usize,
    kind: FragmentKind<S>,
    source_span: Option<SourceSpan>,
    editable_spans: Vec<EditableSpan>,
    reveal_span: Option<RevealSpan>,
    emphasis: Option<LineEmphasis>,
    code_title: Option<CodeTitle>,
    container_code_languages: Vec<ContainerCodeLanguage>,
    embed_options: Option<EmbedOptions>,
    markdown: String,
    text: String,
    code: String,
    language: Option<String>,
}

impl SourceFragment<RawImagePath> {
    #[cfg(test)]
    pub(crate) fn text_for_test(line: usize, markdown: impl Into<String>) -> Self {
        // Text is retained IR vocabulary but has no current parser constructor.
        let mut fragment = Self::paragraph(line, markdown);
        fragment.kind = FragmentKind::Text;
        fragment
    }

    pub fn heading(
        line: usize,
        level: u8,
        markdown: impl Into<String>,
        text: impl Into<String>,
    ) -> Self {
        Self {
            line,
            kind: FragmentKind::Heading { level },
            source_span: None,
            editable_spans: Vec::new(),
            reveal_span: None,
            emphasis: None,
            code_title: None,
            container_code_languages: Vec::new(),
            embed_options: None,
            markdown: markdown.into(),
            text: text.into(),
            code: String::new(),
            language: None,
        }
    }

    pub fn paragraph(line: usize, markdown: impl Into<String>) -> Self {
        Self {
            line,
            kind: FragmentKind::Paragraph,
            source_span: None,
            editable_spans: Vec::new(),
            reveal_span: None,
            emphasis: None,
            code_title: None,
            container_code_languages: Vec::new(),
            embed_options: None,
            markdown: markdown.into(),
            text: String::new(),
            code: String::new(),
            language: None,
        }
    }

    pub fn list(line: usize, markdown: impl Into<String>) -> Self {
        Self {
            line,
            kind: FragmentKind::List,
            source_span: None,
            editable_spans: Vec::new(),
            reveal_span: None,
            emphasis: None,
            code_title: None,
            container_code_languages: Vec::new(),
            embed_options: None,
            markdown: markdown.into(),
            text: String::new(),
            code: String::new(),
            language: None,
        }
    }

    pub fn blockquote(line: usize, markdown: impl Into<String>) -> Self {
        Self {
            line,
            kind: FragmentKind::Blockquote,
            source_span: None,
            editable_spans: Vec::new(),
            reveal_span: None,
            emphasis: None,
            code_title: None,
            container_code_languages: Vec::new(),
            embed_options: None,
            markdown: markdown.into(),
            text: String::new(),
            code: String::new(),
            language: None,
        }
    }

    pub fn table(line: usize, markdown: impl Into<String>) -> Self {
        Self {
            line,
            kind: FragmentKind::Table,
            source_span: None,
            editable_spans: Vec::new(),
            reveal_span: None,
            emphasis: None,
            code_title: None,
            container_code_languages: Vec::new(),
            embed_options: None,
            markdown: markdown.into(),
            text: String::new(),
            code: String::new(),
            language: None,
        }
    }

    pub fn code(line: usize, language: Option<String>, code: impl Into<String>) -> Self {
        let code = code.into();
        Self {
            line,
            kind: FragmentKind::Code,
            source_span: None,
            editable_spans: Vec::new(),
            reveal_span: None,
            emphasis: None,
            code_title: None,
            container_code_languages: Vec::new(),
            embed_options: None,
            markdown: code.clone(),
            text: String::new(),
            code,
            language,
        }
    }

    pub(crate) fn titled_code(
        line: usize,
        language: Option<String>,
        code: impl Into<String>,
        title: CodeTitle,
    ) -> Self {
        let mut fragment = Self::code(line, language, code);
        fragment.code_title = Some(title);
        fragment
    }

    pub(crate) fn math(
        line: usize,
        html: impl Into<String>,
        latex_source: impl Into<String>,
    ) -> Self {
        let latex_source = latex_source.into();
        Self {
            line,
            kind: FragmentKind::Math { html: html.into() },
            source_span: None,
            editable_spans: Vec::new(),
            reveal_span: None,
            emphasis: None,
            code_title: None,
            container_code_languages: Vec::new(),
            embed_options: None,
            markdown: latex_source.clone(),
            text: String::new(),
            code: latex_source,
            language: None,
        }
    }

    pub(crate) fn embed_card(
        line: usize,
        html: impl Into<String>,
        plain_text: impl Into<String>,
    ) -> Self {
        Self {
            line,
            kind: FragmentKind::EmbedCard { html: html.into() },
            source_span: None,
            editable_spans: Vec::new(),
            reveal_span: None,
            emphasis: None,
            code_title: None,
            container_code_languages: Vec::new(),
            embed_options: None,
            markdown: String::new(),
            text: plain_text.into(),
            code: String::new(),
            language: None,
        }
    }

    pub(crate) fn footnotes(line: usize, entries: Vec<FootnoteEntry>) -> Self {
        Self {
            line,
            kind: FragmentKind::Footnotes { entries },
            source_span: None,
            editable_spans: Vec::new(),
            reveal_span: None,
            emphasis: None,
            code_title: None,
            container_code_languages: Vec::new(),
            embed_options: None,
            markdown: String::new(),
            text: String::new(),
            code: String::new(),
            language: None,
        }
    }

    pub(crate) fn slot_group(
        line: usize,
        name: ExplicitSlot,
        children: Vec<SourceFragment<RawImagePath>>,
    ) -> Self {
        Self {
            line,
            kind: FragmentKind::SlotGroup { name, children },
            source_span: None,
            editable_spans: Vec::new(),
            reveal_span: None,
            emphasis: None,
            code_title: None,
            container_code_languages: Vec::new(),
            embed_options: None,
            markdown: String::new(),
            text: String::new(),
            code: String::new(),
            language: None,
        }
    }

    pub(crate) fn with_reveal_span(mut self, span: RevealSpan) -> Self {
        self.reveal_span = Some(span);
        self
    }

    /// Attach parser-authorized source provenance to a fragment.
    ///
    /// `pub(crate)` so only the parser can produce it: source and editable
    /// spans are valid only after verification against the combined Markdown.
    pub(crate) fn with_source_provenance(
        mut self,
        source_span: SourceSpan,
        editable_spans: Vec<EditableSpan>,
    ) -> Self {
        self.source_span = Some(source_span);
        self.editable_spans = editable_spans;
        self
    }

    /// Attach a parsed line-emphasis spec to a code fragment.
    ///
    /// `pub(crate)` so only the parser can produce one: emphasis is authored
    /// notation, and a consumer fabricating it would break the invariant that
    /// what is emphasized comes from the deck source.
    pub(crate) fn with_emphasis(mut self, emphasis: LineEmphasis) -> Self {
        self.emphasis = Some(emphasis);
        self
    }

    pub(crate) fn with_container_code_languages(
        mut self,
        languages: Vec<ContainerCodeLanguage>,
    ) -> Self {
        self.container_code_languages = languages;
        self
    }

    /// Test-only shim for constructing a fragment with an explicit embed mode.
    #[cfg(test)]
    pub(crate) fn with_embed_mode(mut self, mode: EmbedMode) -> Self {
        self.embed_options = Some(EmbedOptions { mode: Some(mode) });
        self
    }

    /// Attach parser-resolved built-in embed options, retaining absent values.
    pub(crate) fn with_embed_options(mut self, options: EmbedOptions) -> Self {
        self.embed_options = Some(options);
        self
    }
}

impl<S> SourceFragment<S> {
    pub fn image(line: usize, alt: impl Into<String>, src: S) -> Self {
        Self {
            line,
            kind: FragmentKind::Image {
                alt: alt.into(),
                src,
            },
            source_span: None,
            editable_spans: Vec::new(),
            reveal_span: None,
            emphasis: None,
            code_title: None,
            container_code_languages: Vec::new(),
            embed_options: None,
            markdown: String::new(),
            text: String::new(),
            code: String::new(),
            language: None,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn generic_embed_card(
        line: usize,
        image: Option<S>,
        image_alt_attr: impl Into<String>,
        title_html: Option<String>,
        author_html: Option<String>,
        provider_html: Option<String>,
        permalink_attr: impl Into<String>,
        plain_text: impl Into<String>,
    ) -> Self {
        Self {
            line,
            kind: FragmentKind::GenericEmbedCard {
                image,
                image_alt_attr: image_alt_attr.into(),
                title_html,
                author_html,
                provider_html,
                permalink_attr: permalink_attr.into(),
            },
            source_span: None,
            editable_spans: Vec::new(),
            reveal_span: None,
            emphasis: None,
            code_title: None,
            container_code_languages: Vec::new(),
            embed_options: None,
            markdown: String::new(),
            text: plain_text.into(),
            code: String::new(),
            language: None,
        }
    }

    pub(crate) fn try_map_image_src<T, E, F>(
        self,
        mut f: F,
    ) -> std::result::Result<SourceFragment<T>, E>
    where
        F: FnMut(S) -> std::result::Result<T, E>,
    {
        self.try_map_image_src_inner(&mut f)
    }

    fn try_map_image_src_inner<T, E>(
        self,
        f: &mut dyn FnMut(S) -> std::result::Result<T, E>,
    ) -> std::result::Result<SourceFragment<T>, E> {
        let SourceFragment {
            line,
            kind,
            source_span,
            editable_spans,
            reveal_span,
            emphasis,
            code_title,
            container_code_languages,
            embed_options,
            markdown,
            text,
            code,
            language,
        } = self;
        let kind = match kind {
            FragmentKind::Heading { level } => FragmentKind::Heading { level },
            FragmentKind::Paragraph => FragmentKind::Paragraph,
            FragmentKind::Text => FragmentKind::Text,
            FragmentKind::Code => FragmentKind::Code,
            FragmentKind::Math { html } => FragmentKind::Math { html },
            FragmentKind::EmbedCard { html } => FragmentKind::EmbedCard { html },
            FragmentKind::GenericEmbedCard {
                image,
                image_alt_attr,
                title_html,
                author_html,
                provider_html,
                permalink_attr,
            } => FragmentKind::GenericEmbedCard {
                image: match image {
                    Some(src) => Some(f(src)?),
                    None => None,
                },
                image_alt_attr,
                title_html,
                author_html,
                provider_html,
                permalink_attr,
            },
            FragmentKind::Footnotes { entries } => FragmentKind::Footnotes { entries },
            FragmentKind::Image { alt, src } => FragmentKind::Image { alt, src: f(src)? },
            FragmentKind::List => FragmentKind::List,
            FragmentKind::Blockquote => FragmentKind::Blockquote,
            FragmentKind::Table => FragmentKind::Table,
            FragmentKind::SlotGroup { name, children } => {
                let mut mapped_children = Vec::with_capacity(children.len());
                for child in children {
                    mapped_children.push(child.try_map_image_src_inner(f)?);
                }
                FragmentKind::SlotGroup {
                    name,
                    children: mapped_children,
                }
            }
        };
        Ok(SourceFragment {
            line,
            kind,
            source_span,
            editable_spans,
            reveal_span,
            emphasis,
            code_title,
            container_code_languages,
            embed_options,
            markdown,
            text,
            code,
            language,
        })
    }

    pub fn line(&self) -> usize {
        self.line
    }

    pub fn kind(&self) -> &FragmentKind<S> {
        &self.kind
    }

    pub fn source_span(&self) -> Option<SourceSpan> {
        self.source_span
    }

    pub fn editable_spans(&self) -> &[EditableSpan] {
        &self.editable_spans
    }

    pub fn reveal_span(&self) -> Option<RevealSpan> {
        self.reveal_span
    }

    pub(crate) fn emphasis(&self) -> Option<&LineEmphasis> {
        self.emphasis.as_ref()
    }

    pub(crate) fn code_title(&self) -> Option<&CodeTitle> {
        self.code_title.as_ref()
    }

    pub(crate) fn container_code_languages(&self) -> &[ContainerCodeLanguage] {
        &self.container_code_languages
    }

    #[cfg(test)]
    pub(crate) fn embed_mode(&self) -> Option<EmbedMode> {
        self.embed_options.and_then(|options| options.mode)
    }

    pub(crate) fn embed_options(&self) -> Option<EmbedOptions> {
        self.embed_options
    }

    pub fn markdown(&self) -> &str {
        &self.markdown
    }

    pub fn plain_text(&self) -> &str {
        &self.text
    }

    pub fn code_text(&self) -> &str {
        &self.code
    }

    pub fn language(&self) -> Option<&str> {
        self.language.as_deref()
    }

    pub fn heading_text(&self) -> Option<String> {
        matches!(&self.kind, FragmentKind::Heading { .. }).then(|| self.text.clone())
    }
}

#[derive(Debug, Clone)]
pub struct RenderedSlide {
    checked: CheckedSlide<ResolvedImagePath>,
    html: String,
}

impl RenderedSlide {
    pub(crate) fn checked(&self) -> &CheckedSlide<ResolvedImagePath> {
        &self.checked
    }

    pub(crate) fn new(checked: CheckedSlide<ResolvedImagePath>, html: String) -> Self {
        Self { checked, html }
    }

    pub fn index(&self) -> usize {
        self.checked.index()
    }

    pub fn key(&self) -> &SlideKey {
        self.checked.key()
    }

    pub fn reveal_steps(&self) -> usize {
        self.checked.step_count()
    }

    pub fn layout(&self) -> &Layout {
        self.checked.layout()
    }

    pub fn slots(&self) -> &SlotMap<CheckedSlot<ResolvedImagePath>> {
        self.checked.slots()
    }

    pub fn page_number_hidden(&self) -> bool {
        self.checked.page_number_hidden()
    }

    pub fn html(&self) -> &str {
        &self.html
    }

    pub fn notes(&self) -> Option<&str> {
        self.checked.notes()
    }

    pub fn src(&self) -> String {
        crate::manifest::fragment_src(self.index(), self.key())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slot_map_rejects_duplicates_without_changing_values_or_order() {
        let mut slots = SlotMap::new();
        assert!(slots.is_empty());
        let zeta = SlotName::new("zeta").unwrap();
        let alpha = SlotName::new("alpha").unwrap();
        slots.insert(zeta.clone(), "first").unwrap();
        slots.insert(alpha.clone(), "second").unwrap();

        assert_eq!(slots.insert(zeta.clone(), "replacement"), Err(zeta.clone()));
        assert_eq!(slots.len(), 2);
        assert_eq!(slots.get(&zeta), Some(&"first"));
        assert_eq!(slots.get_by_str("alpha"), Some(&"second"));
        assert_eq!(slots.get(&SlotName::new("missing").unwrap()), None);
        assert_eq!(*slots.get(&alpha).unwrap(), "second");
        assert_eq!(
            slots.keys().map(SlotName::as_str).collect::<Vec<_>>(),
            ["zeta", "alpha"]
        );
        assert_eq!(
            slots.values().copied().collect::<Vec<_>>(),
            ["first", "second"]
        );
        assert_eq!(
            slots.iter().map(|(name, _)| name).collect::<Vec<_>>(),
            [&zeta, &alpha]
        );
    }

    #[test]
    fn code_images_renderer_for_resolves_explicit_builtin_and_absent_tags() {
        let mermaid_command = CodeImageCommand {
            argv: vec!["mmdc".to_owned(), "-i".to_owned(), "-".to_owned()],
        };
        let qrcode_command = CodeImageCommand {
            argv: vec!["qrencode".to_owned(), "-t".to_owned(), "SVG".to_owned()],
        };
        let math_command = CodeImageCommand {
            argv: vec!["math-to-svg".to_owned()],
        };
        let dot_command = CodeImageCommand {
            argv: vec!["dot".to_owned(), "-Tsvg".to_owned()],
        };
        let config = CodeImagesConfig {
            entries: BTreeMap::from([
                ("mermaid".to_owned(), mermaid_command.clone()),
                ("qrcode".to_owned(), qrcode_command.clone()),
                ("math".to_owned(), math_command.clone()),
                ("dot".to_owned(), dot_command.clone()),
            ]),
            key_line: Some(2),
        };
        let empty = CodeImagesConfig::default();

        assert_eq!(
            config.renderer_for("mermaid"),
            Some(CodeImageRenderer::External(&mermaid_command))
        );
        assert_eq!(
            config.renderer_for("dot"),
            Some(CodeImageRenderer::External(&dot_command))
        );
        assert_eq!(
            config.renderer_for("math"),
            Some(CodeImageRenderer::External(&math_command))
        );
        assert_eq!(
            config.renderer_for("qrcode"),
            Some(CodeImageRenderer::External(&qrcode_command))
        );
        assert_eq!(
            empty.renderer_for("mermaid"),
            Some(CodeImageRenderer::BuiltinMermaid)
        );
        assert_eq!(
            empty.renderer_for("qrcode"),
            Some(CodeImageRenderer::BuiltinQrCode)
        );
        assert_eq!(
            empty.renderer_for("math"),
            Some(CodeImageRenderer::BuiltinMath)
        );
        assert_eq!(empty.renderer_for("plantuml"), None);
    }

    #[test]
    fn resolver_selects_builtin_embed_but_explicit_override_wins() {
        let empty = CodeImagesConfig::default();
        assert_eq!(
            empty.renderer_for("embed"),
            Some(CodeImageRenderer::BuiltinEmbed)
        );

        let command = CodeImageCommand {
            argv: vec!["embed-to-svg".to_owned()],
        };
        let configured = CodeImagesConfig {
            entries: BTreeMap::from([("embed".to_owned(), command.clone())]),
            key_line: Some(2),
        };
        assert_eq!(
            configured.renderer_for("embed"),
            Some(CodeImageRenderer::ExternalEmbed(&command))
        );
    }

    #[test]
    fn source_fragment_math_preserves_html_and_latex_source() {
        let fragment = SourceFragment::math(
            12,
            r#"<span class="katex-display">math html</span>"#.to_owned(),
            r#"\frac{1}{2}"#.to_owned(),
        );

        assert_eq!(fragment.line(), 12);
        assert_eq!(fragment.markdown(), r#"\frac{1}{2}"#);
        assert_eq!(fragment.plain_text(), "");
        assert_eq!(fragment.code_text(), r#"\frac{1}{2}"#);
        assert_eq!(fragment.language(), None);
        match fragment.kind() {
            FragmentKind::Math { html } => {
                assert_eq!(html, r#"<span class="katex-display">math html</span>"#);
            }
            other => panic!("expected math fragment, got {other:?}"),
        }
        assert_eq!(fragment.kind().default_accepts(), Accepts::Blocks);
        assert_eq!(fragment.kind().removal_noun(), "math block");
        assert_eq!(fragment.kind().to_string(), "math");
    }

    #[test]
    fn source_fragment_embed_card_preserves_html_and_plain_text() {
        let fragment = SourceFragment::embed_card(
            14,
            r#"<article class="peitho-embed-card__content">card</article>"#,
            "selectable tweet text",
        );

        assert_eq!(fragment.line(), 14);
        assert_eq!(fragment.markdown(), "");
        assert_eq!(fragment.plain_text(), "selectable tweet text");
        assert_eq!(fragment.code_text(), "");
        assert_eq!(fragment.language(), None);
        match fragment.kind() {
            FragmentKind::EmbedCard { html } => assert!(html.contains("card")),
            other => panic!("expected embed card fragment, got {other:?}"),
        }
        assert_eq!(fragment.kind().default_accepts(), Accepts::Blocks);
        assert_eq!(fragment.kind().removal_noun(), "embed card");
        assert_eq!(fragment.kind().to_string(), "embed card");
    }

    #[test]
    fn source_fragment_generic_card_preserves_escaped_parts_and_plain_text() {
        let fragment = SourceFragment::generic_embed_card(
            21,
            Some(RawImagePath::new_unchecked(
                ".peitho/embeds-cache/key.jpg".into(),
            )),
            "Title &amp; alt",
            Some("Title &lt;safe&gt;".to_owned()),
            Some("Author &amp; Co".to_owned()),
            Some("Provider".to_owned()),
            "https://example.com/post?a=1&amp;b=2",
            "Title <safe>\nAuthor & Co",
        );

        assert_eq!(fragment.line(), 21);
        assert_eq!(fragment.markdown(), "");
        assert_eq!(fragment.plain_text(), "Title <safe>\nAuthor & Co");
        assert_eq!(fragment.code_text(), "");
        assert_eq!(fragment.language(), None);
        match fragment.kind() {
            FragmentKind::GenericEmbedCard {
                image,
                image_alt_attr,
                title_html,
                author_html,
                provider_html,
                permalink_attr,
            } => {
                assert_eq!(
                    image.as_ref().unwrap().as_str(),
                    ".peitho/embeds-cache/key.jpg"
                );
                assert_eq!(image_alt_attr, "Title &amp; alt");
                assert_eq!(title_html.as_deref(), Some("Title &lt;safe&gt;"));
                assert_eq!(author_html.as_deref(), Some("Author &amp; Co"));
                assert_eq!(provider_html.as_deref(), Some("Provider"));
                assert_eq!(permalink_attr, "https://example.com/post?a=1&amp;b=2");
            }
            other => panic!("expected generic embed card, got {other:?}"),
        }
        assert_eq!(fragment.kind().default_accepts(), Accepts::Blocks);
        assert_eq!(fragment.kind().removal_noun(), "generic embed card");
        assert_eq!(fragment.kind().to_string(), "generic embed card");
    }

    #[test]
    fn generic_card_maps_optional_image_src_exactly_once() {
        let fragment = SourceFragment::generic_embed_card(
            21,
            Some(RawImagePath::new_unchecked("thumb.jpg".into())),
            "alt",
            Some("Title".to_owned()),
            Some("Author".to_owned()),
            Some("Provider".to_owned()),
            "https://example.com/post",
            "Title\nAuthor",
        );
        let mut calls = 0;

        let mapped = fragment
            .try_map_image_src(|raw| {
                calls += 1;
                assert_eq!(raw.as_str(), "thumb.jpg");
                Ok::<_, String>(ResolvedImagePath::from_string(
                    "assets/thumb.jpg".to_owned(),
                ))
            })
            .unwrap();

        assert_eq!(calls, 1);
        match mapped.kind() {
            FragmentKind::GenericEmbedCard { image, .. } => {
                assert_eq!(image.as_ref().unwrap().as_str(), "assets/thumb.jpg");
            }
            other => panic!("expected generic embed card, got {other:?}"),
        }
    }

    #[test]
    fn generic_text_card_does_not_call_image_mapper() {
        let fragment = SourceFragment::generic_embed_card(
            21,
            None::<RawImagePath>,
            "Author",
            None,
            Some("Author".to_owned()),
            Some("Provider".to_owned()),
            "https://example.com/post",
            "Author",
        );

        let mapped = fragment
            .try_map_image_src(|_| -> Result<ResolvedImagePath, String> {
                panic!("text card must not call the image mapper")
            })
            .unwrap();

        match mapped.kind() {
            FragmentKind::GenericEmbedCard { image, .. } => assert_eq!(image, &None),
            other => panic!("expected generic embed card, got {other:?}"),
        }
    }

    #[test]
    fn source_fragment_footnotes_preserves_entries() {
        let entries = vec![
            FootnoteEntry::new(1, "alpha", "Alpha **note**.", 12, None),
            FootnoteEntry::new(2, "beta", "Beta note.", 15, None),
        ];
        let fragment = SourceFragment::footnotes(12, entries.clone());

        assert_eq!(fragment.line(), 12);
        assert_eq!(fragment.markdown(), "");
        assert_eq!(fragment.plain_text(), "");
        assert_eq!(fragment.code_text(), "");
        assert_eq!(fragment.language(), None);
        match fragment.kind() {
            FragmentKind::Footnotes { entries: actual } => {
                assert_eq!(actual, &entries);
                assert_eq!(actual[0].number(), 1);
                assert_eq!(actual[0].label(), "alpha");
                assert_eq!(actual[0].markdown(), "Alpha **note**.");
                assert_eq!(actual[0].line(), 12);
            }
            other => panic!("expected footnotes fragment, got {other:?}"),
        }
        assert_eq!(fragment.kind().default_accepts(), Accepts::Blocks);
        assert_eq!(fragment.kind().removal_noun(), "footnote block");
        assert_eq!(fragment.kind().to_string(), "footnotes");
    }

    #[test]
    fn image_src_mapping_preserves_reveal_span() {
        let span = RevealSpan { start: 3, len: 1 };
        let fragment = SourceFragment::image(7, "A", RawImagePath::new_unchecked("a.png".into()))
            .with_reveal_span(span);
        let mapped = fragment
            .try_map_image_src(|_| {
                Ok::<_, String>(ResolvedImagePath::from_string(
                    "assets/0123456789abcdef-a.png".to_owned(),
                ))
            })
            .unwrap();

        assert_eq!(mapped.reveal_span(), Some(span));
    }

    #[test]
    fn aspect_ratio_constants_define_canvas_dimensions() {
        assert_eq!(AspectRatio::Ratio16To9.width(), 1280);
        assert_eq!(AspectRatio::Ratio16To9.height(), 720);
        assert_eq!(AspectRatio::Ratio4To3.width(), 960);
        assert_eq!(AspectRatio::Ratio4To3.height(), 720);
        assert_eq!(AspectRatio::default(), AspectRatio::Ratio16To9);
    }

    #[test]
    fn aspect_ratio_serializes_as_semantic_string() {
        assert_eq!(
            serde_json::to_string(&AspectRatio::Ratio16To9).unwrap(),
            r#""16:9""#
        );
        assert_eq!(
            serde_json::to_string(&AspectRatio::Ratio4To3).unwrap(),
            r#""4:3""#
        );
    }

    #[test]
    fn aspect_ratio_deserializes_semantic_string() {
        assert_eq!(
            serde_json::from_str::<AspectRatio>(r#""16:9""#).unwrap(),
            AspectRatio::Ratio16To9
        );
        assert_eq!(
            serde_json::from_str::<AspectRatio>(r#""4:3""#).unwrap(),
            AspectRatio::Ratio4To3
        );
    }

    #[test]
    fn aspect_ratio_parses_labels_from_str() {
        assert_eq!(
            "16:9".parse::<AspectRatio>().unwrap(),
            AspectRatio::Ratio16To9
        );
        assert_eq!(
            "4:3".parse::<AspectRatio>().unwrap(),
            AspectRatio::Ratio4To3
        );
        assert!("16:10".parse::<AspectRatio>().is_err());
    }

    #[test]
    fn aspect_ratio_rejects_unknown_wire_string() {
        let err = serde_json::from_str::<AspectRatio>(r#""16:10""#).unwrap_err();

        assert!(err.to_string().contains("unknown variant"));
    }

    #[test]
    fn aspect_ratio_rejects_pixel_dimension_object() {
        assert!(serde_json::from_str::<AspectRatio>(r#"{"width":1280,"height":720}"#).is_err());
    }

    #[test]
    fn aspect_ratio_display_matches_frontmatter_label() {
        assert_eq!(AspectRatio::Ratio16To9.to_string(), "16:9");
        assert_eq!(AspectRatio::Ratio4To3.to_string(), "4:3");
    }

    #[test]
    fn resolution_from_frontmatter_accepts_wxh_pixels() {
        let resolution = Resolution::from_frontmatter("1920x1080").unwrap();

        assert_eq!(resolution.width(), 1920);
        assert_eq!(resolution.height(), 1080);
    }

    #[test]
    fn resolution_from_frontmatter_rejects_invalid_shape() {
        for raw in ["", "1920", "1920x1080x2"] {
            let err = Resolution::from_frontmatter(raw).unwrap_err();

            assert_eq!(err, "resolution must use WxH pixel format");
        }
    }

    #[test]
    fn resolution_from_frontmatter_rejects_non_numeric_dimensions() {
        let err = Resolution::from_frontmatter("abcx1080").unwrap_err();
        assert_eq!(err, "resolution width `abc` is not a valid u32");

        let err = Resolution::from_frontmatter("1920xdef").unwrap_err();
        assert_eq!(err, "resolution height `def` is not a valid u32");
    }

    #[test]
    fn resolution_from_frontmatter_rejects_u32_overflow() {
        let err = Resolution::from_frontmatter("9999999999x1080").unwrap_err();
        assert_eq!(err, "resolution width `9999999999` is not a valid u32");

        let err = Resolution::from_frontmatter("1080x9999999999").unwrap_err();
        assert_eq!(err, "resolution height `9999999999` is not a valid u32");
    }

    #[test]
    fn resolution_from_frontmatter_rejects_zero_dimensions() {
        let err = Resolution::from_frontmatter("0x1080").unwrap_err();
        assert_eq!(err, "resolution width must be greater than zero");

        let err = Resolution::from_frontmatter("1920x0").unwrap_err();
        assert_eq!(err, "resolution height must be greater than zero");
    }

    #[test]
    fn resolution_defaults_to_high_dpi_canvas_for_aspect_ratio() {
        let widescreen = Resolution::from_aspect_ratio_default(AspectRatio::Ratio16To9);
        assert_eq!(widescreen.width(), 1920);
        assert_eq!(widescreen.height(), 1080);

        let classic = Resolution::from_aspect_ratio_default(AspectRatio::Ratio4To3);
        assert_eq!(classic.width(), 1440);
        assert_eq!(classic.height(), 1080);
    }

    #[test]
    fn resolution_default_uses_default_aspect_ratio() {
        let resolution = Resolution::default();

        assert_eq!(resolution.width(), 1920);
        assert_eq!(resolution.height(), 1080);
    }

    #[test]
    fn resolution_check_matches_accepts_same_aspect_ratio() {
        Resolution::from_frontmatter("1920x1080")
            .unwrap()
            .check_matches(AspectRatio::Ratio16To9)
            .unwrap();
        Resolution::from_frontmatter("1440x1080")
            .unwrap()
            .check_matches(AspectRatio::Ratio4To3)
            .unwrap();
    }

    #[test]
    fn resolution_check_matches_rejects_mismatched_aspect_ratio() {
        let err = Resolution::from_frontmatter("1024x768")
            .unwrap()
            .check_matches(AspectRatio::Ratio16To9)
            .unwrap_err();

        assert_eq!(err, "resolution 1024x768 does not match aspect_ratio 16:9");
    }

    #[test]
    fn resolution_serializes_as_wxh_string() {
        let resolution = Resolution::from_frontmatter("1920x1080").unwrap();

        assert_eq!(
            serde_json::to_string(&resolution).unwrap(),
            r#""1920x1080""#
        );
    }

    #[test]
    fn resolution_deserializes_through_validated_wxh_string() {
        let resolution = serde_json::from_str::<Resolution>(r#""1440x1080""#).unwrap();

        assert_eq!(resolution.width(), 1440);
        assert_eq!(resolution.height(), 1080);
    }

    #[test]
    fn resolution_deserialization_rejects_invalid_wxh_string() {
        let err = serde_json::from_str::<Resolution>(r#""9999999999x1080""#).unwrap_err();

        assert!(err
            .to_string()
            .contains("resolution width `9999999999` is not a valid u32"));
    }

    #[test]
    fn parses_all_slot_accepts_values() {
        assert_eq!("inline".parse::<Accepts>().unwrap(), Accepts::Inline);
        assert_eq!("blocks".parse::<Accepts>().unwrap(), Accepts::Blocks);
        assert_eq!("text".parse::<Accepts>().unwrap(), Accepts::Text);
        assert_eq!("code".parse::<Accepts>().unwrap(), Accepts::Code);
        assert_eq!("image".parse::<Accepts>().unwrap(), Accepts::Image);
        assert_eq!("list".parse::<Accepts>().unwrap(), Accepts::List);
    }

    #[test]
    fn arity_bounds_match_spec_values() {
        assert!(Arity::ExactlyOne.allows(1));
        assert!(!Arity::ExactlyOne.allows(0));
        assert!(Arity::ZeroOrOne.allows(0));
        assert!(!Arity::ZeroOrOne.allows(2));
        assert!(Arity::OneOrMore.allows(3));
        assert!(Arity::ZeroOrMore.allows(0));
    }

    #[test]
    fn rejects_invalid_slide_key_characters() {
        assert!(SlideKey::new("arch-1").is_ok());
        let err = SlideKey::new("Arch 1]").unwrap_err();
        assert_eq!(err, "slide key must use lowercase ascii, digits, or '-'");
    }

    #[test]
    fn resolved_image_path_accepts_empty_assets_without_orientation() {
        let path = ResolvedImagePath::from_hashed_asset("empty.png", &[]).unwrap();
        assert_eq!(path.as_str(), "assets/e3b0c44298fc1c14-empty.png");
        assert_eq!(path.content_hash(), "e3b0c44298fc1c14");
        assert_eq!(
            path.orientation(),
            crate::image_orientation::ExifOrientation::Absent
        );
    }

    #[test]
    fn resolved_image_path_binds_hash_and_orientation_to_the_same_bytes() {
        let rotated = include_bytes!("../tests/fixtures/exif-jpeg/rot.jpg");
        let upright = include_bytes!("../tests/fixtures/exif-jpeg/up.jpg");
        let rotated = ResolvedImagePath::from_hashed_asset("image.jpg", rotated).unwrap();
        let upright = ResolvedImagePath::from_hashed_asset("image.jpg", upright).unwrap();
        assert_eq!(
            rotated.orientation(),
            crate::image_orientation::ExifOrientation::Transformed
        );
        assert_eq!(
            upright.orientation(),
            crate::image_orientation::ExifOrientation::Absent
        );
        assert_eq!(rotated.as_str(), "assets/dcb7c55c3f98f830-image.jpg");
        assert_eq!(upright.as_str(), "assets/b5ed7cf4dda39ed0-image.jpg");
        assert_eq!(rotated.content_hash(), "dcb7c55c3f98f830");
        assert_eq!(upright.content_hash(), "b5ed7cf4dda39ed0");
    }

    #[test]
    fn resolved_image_path_rejects_url_delimiters_in_basename() {
        let bytes = include_bytes!("../tests/fixtures/exif-jpeg/up.png");
        let err = ResolvedImagePath::from_hashed_asset("arch.png#frag", bytes).unwrap_err();
        assert_eq!(
            err,
            "asset basename must not contain path separators, queries, or fragments"
        );

        let err = ResolvedImagePath::from_hashed_asset("arch.png?v=1", bytes).unwrap_err();
        assert_eq!(
            err,
            "asset basename must not contain path separators, queries, or fragments"
        );
    }
}
