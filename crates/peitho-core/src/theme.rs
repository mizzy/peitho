use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
    iter::Peekable,
    ops::Range,
    str::CharIndices,
};

use crate::{
    domain::SlideKey,
    error::{BuildError, ErrorKind, Result},
};

macro_rules! theme_font {
    ($name:literal) => {
        ThemeFontAsset::new($name, include_bytes!(concat!("../assets/fonts/", $name)))
    };
}

const THEME_FONTS: &[ThemeFontAsset] = &[
    theme_font!("Inter-Regular.woff2"),
    theme_font!("Inter-SemiBold.woff2"),
    theme_font!("Inter-Bold.woff2"),
    theme_font!("JetBrainsMono-Regular.woff2"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThemeFontAsset {
    file_name: &'static str,
    bytes: &'static [u8],
}

impl ThemeFontAsset {
    const fn new(file_name: &'static str, bytes: &'static [u8]) -> Self {
        Self { file_name, bytes }
    }

    pub fn file_name(&self) -> &'static str {
        self.file_name
    }

    pub fn bytes(&self) -> &'static [u8] {
        self.bytes
    }
}

pub fn theme_fonts() -> &'static [ThemeFontAsset] {
    THEME_FONTS
}

/// One CSS source file; `name` appears in validation errors.
#[derive(Debug, Clone)]
pub struct CssFile {
    pub name: String,
    pub content: String,
}

/// Slide-key information used to validate keyed CSS override selectors.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OverrideKeys {
    slide_slots: BTreeMap<String, BTreeSet<String>>,
    explicit_keys: BTreeSet<SlideKey>,
    drafted_keys: BTreeSet<SlideKey>,
    /// Keys of `present_only` slides. In a public build these slides are gone, so
    /// their keyed rules are accepted here and validated by the live build.
    present_only_keys: BTreeSet<SlideKey>,
}

impl OverrideKeys {
    /// Creates override-key information without a parsed deck.
    ///
    /// This carries no draft or explicit-key hints, so callers should use it
    /// only when validating CSS without deck metadata.
    pub fn without_deck(slide_slots: BTreeMap<String, BTreeSet<String>>) -> Self {
        Self {
            slide_slots,
            explicit_keys: BTreeSet::new(),
            drafted_keys: BTreeSet::new(),
            present_only_keys: BTreeSet::new(),
        }
    }

    pub(crate) fn from_deck(
        slide_slots: BTreeMap<String, BTreeSet<String>>,
        explicit_keys: BTreeSet<SlideKey>,
        drafted_keys: BTreeSet<SlideKey>,
        present_only_keys: BTreeSet<SlideKey>,
    ) -> Self {
        Self {
            slide_slots,
            explicit_keys,
            drafted_keys,
            present_only_keys,
        }
    }
}

/// Theme CSS together with its leading statement prelude.
///
/// The split is computed when the value is constructed, so renderers cannot
/// accidentally place ordinary rules before a leading `@charset`, `@import`,
/// or statement-form `@layer` rule.
#[derive(Debug)]
pub struct ThemeCss {
    css: String,
    prelude_statements: Vec<ThemePreludeStatement>,
    stylesheet_imports: Vec<StylesheetImport>,
}

#[derive(Debug, Clone)]
pub(crate) struct StylesheetImport {
    pub(crate) file_name: Option<String>,
    pub(crate) url: String,
    /// URL content only, excluding quotes, `url(...)` syntax, and conditions.
    pub(crate) url_range: Range<usize>,
}

impl ThemeCss {
    pub fn new(css: String) -> Self {
        let prelude_statements = theme_prelude_statements(&css);
        let stylesheet_imports = prelude_statements
            .iter()
            .filter(|statement| statement.keyword == ThemePreludeKeyword::Import)
            .filter_map(|statement| {
                let url_range = stylesheet_import_url(&css, statement)?;
                Some(StylesheetImport {
                    file_name: None,
                    url: css[url_range.clone()].to_owned(),
                    url_range,
                })
            })
            .collect();
        Self {
            css,
            prelude_statements,
            stylesheet_imports,
        }
    }

    pub(crate) fn into_stylesheet_imports(self) -> Vec<StylesheetImport> {
        self.stylesheet_imports
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.css
    }

    /// Split immediately after the last complete statement in the prelude.
    pub(crate) fn split_at_prelude(&self) -> (&str, &str) {
        let prelude_end = self
            .prelude_statements
            .last()
            .map_or(0, |statement| statement.range.end);
        self.css.split_at(prelude_end)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ThemePreludeKeyword {
    Charset,
    Import,
    Layer,
}

#[derive(Debug)]
struct ThemePreludeStatement {
    keyword: ThemePreludeKeyword,
    range: Range<usize>,
}

struct StrippedCssFile<'a> {
    name: &'a str,
    content: String,
}

fn strip_bom(css: &str) -> &str {
    css.strip_prefix('\u{feff}').unwrap_or(css)
}

const PEITHO_SLIDE_CLASS: &str = "peitho-slide";

/// Concatenate the theme CSS files (already in load order) after validating
/// each with one uniform rule set:
///
/// - a selector containing `[data-slide-key=...]` must reference an existing
///   slide key, and any `.slot-*` class in it must exist in that slide's own
///   layout (`override_keys`, see `Deck::<Checked>::override_keys`)
/// - a bare `.slot-*` class must exist in some provided layout
///   (`layout_slots`), which catches typos without breaking themes shared
///   across decks that use only a subset of the layouts
/// - a slot name in `[data-empty-slots~=...]` follows the same scope as a
///   `.slot-*` class: the addressed slide's layout when keyed, otherwise the
///   union of provided layouts
/// - bare root layout classes must not set `width` or `height` differently
///   from `.peitho-slide`, which owns the slide root's canvas sizing
/// - one leading UTF-8 BOM is stripped from each file before validation and
///   concatenation, yielding a [`ThemeCss`] whose leading statement prelude is
///   located for the renderer
/// - everything else is unrestricted theme CSS
pub fn build_theme_css(
    files: &[CssFile],
    override_keys: &OverrideKeys,
    layout_slots: &BTreeSet<String>,
    root_classes: &BTreeSet<String>,
) -> Result<ThemeCss> {
    let stripped_files = files
        .iter()
        .map(|file| StrippedCssFile {
            name: file.name.as_str(),
            content: strip_css_comments(strip_bom(&file.content)),
        })
        .collect::<Vec<_>>();
    let root_classes = root_classes
        .iter()
        .filter(|class| class.as_str() != PEITHO_SLIDE_CLASS)
        .cloned()
        .collect::<BTreeSet<_>>();
    let slide_root_size_references = if root_classes.is_empty() {
        BTreeMap::new()
    } else {
        collect_peitho_slide_size_references(&stripped_files)
    };

    for file in &stripped_files {
        validate_override_selectors(&file.content, file.name, override_keys, layout_slots)
            .map_err(|mut err| {
                err.message = format!("{}: {}", file.name, err.message);
                err
            })?;
        if !root_classes.is_empty() {
            validate_root_class_size_declarations(
                &file.content,
                &root_classes,
                &slide_root_size_references,
            )
            .map_err(|mut err| {
                err.message = format!("{}: {}", file.name, err.message);
                err
            })?;
        }
    }
    let mut css = String::new();
    let mut file_ranges = Vec::new();
    for file in files {
        let content = strip_bom(&file.content).trim();
        if content.is_empty() {
            continue;
        }
        if !css.is_empty() {
            css.push_str("\n\n");
        }
        let start = css.len();
        css.push_str(content);
        file_ranges.push((start..css.len(), &file.name));
    }
    let mut theme = ThemeCss::new(css);
    for import in &mut theme.stylesheet_imports {
        import.file_name = file_ranges
            .iter()
            .find(|(range, _)| range.contains(&import.url_range.start))
            .map(|(_, name)| (*name).clone());
    }
    Ok(theme)
}

/// Locate the URL value in an already-scanned prelude statement. CSS escapes and
/// unfamiliar forms stay unjudged rather than risking a false missing-file warning.
fn stylesheet_import_url(css: &str, statement: &ThemePreludeStatement) -> Option<Range<usize>> {
    let body_start = at_rule_keyword_end(css, statement.range.start, "import")?;
    let start = skip_theme_prelude_trivia(css, body_start)?;
    let body = &css[start..statement.range.end];
    if body.starts_with(['\'', '"']) {
        return import_string(body).map(|(url, _)| start + 1..start + 1 + url.len());
    }
    if !body.get(..4)?.eq_ignore_ascii_case("url(") {
        return None;
    }
    let value_start = start + 4;
    let value = css[value_start..statement.range.end].trim_start_matches(is_css_whitespace);
    let value_start = statement.range.end - value.len();
    if value.starts_with(['\'', '"']) {
        let (url, rest) = import_string(value)?;
        let end = skip_theme_prelude_trivia(rest, 0)?;
        return rest[end..]
            .starts_with(')')
            .then_some(value_start + 1..value_start + 1 + url.len());
    }
    let UnquotedUrlScan::End(end) = scan_unquoted_url_token(css, start) else {
        return None;
    };
    let url = css[value_start..end - 1].trim_end_matches(is_css_whitespace);
    (!url.contains(['\'', '"', '\\', '('])
        && !url
            .chars()
            .any(|ch| ch.is_control() || is_css_whitespace(ch)))
    .then_some(value_start..value_start + url.len())
}

fn import_string(value: &str) -> Option<(&str, &str)> {
    let quote = value.chars().next()?;
    let (url, rest) = value[1..].split_once(quote)?;
    if url.contains('\\') || url.chars().any(char::is_control) {
        return None;
    }
    Some((url, rest))
}

fn theme_prelude_statements(css: &str) -> Vec<ThemePreludeStatement> {
    let mut offset = 0;
    let mut statements = Vec::new();

    loop {
        let Some(statement_start) = skip_theme_prelude_trivia(css, offset) else {
            return statements;
        };
        let Some((keyword, statement_body_start)) = prelude_statement_keyword(css, statement_start)
        else {
            return statements;
        };
        let Some(statement_end) = prelude_statement_end(css, statement_body_start) else {
            return statements;
        };
        statements.push(ThemePreludeStatement {
            keyword,
            range: statement_start..statement_end,
        });
        offset = statement_end;
    }
}

fn skip_theme_prelude_trivia(css: &str, mut offset: usize) -> Option<usize> {
    while offset < css.len() {
        let rest = &css[offset..];
        if let Some(comment) = rest.strip_prefix("/*") {
            let comment_end = comment.find("*/")?;
            offset += 2 + comment_end + 2;
            continue;
        }

        let ch = rest.chars().next().expect("offset is before string end");
        if is_css_whitespace(ch) {
            offset += ch.len_utf8();
            continue;
        }
        break;
    }
    Some(offset)
}

fn prelude_statement_keyword(css: &str, offset: usize) -> Option<(ThemePreludeKeyword, usize)> {
    for (keyword, text) in [
        (ThemePreludeKeyword::Charset, "charset"),
        (ThemePreludeKeyword::Import, "import"),
        (ThemePreludeKeyword::Layer, "layer"),
    ] {
        if let Some(end) = at_rule_keyword_end(css, offset, text) {
            return Some((keyword, end));
        }
    }
    None
}

fn at_rule_keyword_end(css: &str, offset: usize, keyword: &str) -> Option<usize> {
    let rest = css.get(offset..)?.strip_prefix('@')?;
    let candidate = rest.get(..keyword.len())?;
    if !candidate.eq_ignore_ascii_case(keyword) {
        return None;
    }
    let following = &rest[keyword.len()..];
    if following
        .chars()
        .next()
        .is_some_and(|ch| is_css_ident_char(ch) || ch == '\\')
    {
        return None;
    }
    Some(offset + 1 + keyword.len())
}

fn prelude_statement_end(css: &str, offset: usize) -> Option<usize> {
    let mut paren_depth = 0usize;

    for code_char in css_code_chars(css, offset) {
        let (index, ch) = code_char.ok()?;
        match ch {
            '{' => return None,
            '(' => paren_depth += 1,
            ')' => paren_depth = paren_depth.saturating_sub(1),
            ';' if paren_depth == 0 => return Some(index + ch.len_utf8()),
            _ => {}
        }
    }

    None
}

enum UnquotedUrlScan {
    NotToken,
    Unterminated,
    End(usize),
}

fn scan_unquoted_url_token(css: &str, start: usize) -> UnquotedUrlScan {
    if css[..start]
        .chars()
        .next_back()
        .is_some_and(|ch| is_css_ident_char(ch) || ch == '\\')
    {
        return UnquotedUrlScan::NotToken;
    }

    let rest = &css[start..];
    let Some(function) = rest.get(..4) else {
        return UnquotedUrlScan::NotToken;
    };
    if !function.eq_ignore_ascii_case("url(") {
        return UnquotedUrlScan::NotToken;
    }

    let body = &rest[4..];
    if body
        .chars()
        .find(|ch| !is_css_whitespace(*ch))
        .is_some_and(|ch| matches!(ch, '\'' | '"'))
    {
        return UnquotedUrlScan::NotToken;
    }

    let mut escaped = false;
    for (index, ch) in body.char_indices() {
        if escaped {
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else if ch == ')' {
            return UnquotedUrlScan::End(start + 4 + index + ch.len_utf8());
        }
    }

    UnquotedUrlScan::Unterminated
}

struct UnterminatedCssUrl;

struct CssCodeChars<'a> {
    css: &'a str,
    chars: Peekable<CharIndices<'a>>,
    base: usize,
    string: CssStringState,
    in_comment: bool,
    last_non_trivia: Option<char>,
    finished: bool,
}

fn css_code_chars(css: &str, start: usize) -> CssCodeChars<'_> {
    CssCodeChars {
        css,
        chars: css[start..].char_indices().peekable(),
        base: start,
        string: CssStringState::default(),
        in_comment: false,
        last_non_trivia: None,
        finished: false,
    }
}

impl Iterator for CssCodeChars<'_> {
    type Item = std::result::Result<(usize, char), UnterminatedCssUrl>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.finished {
            return None;
        }

        while let Some((relative, ch)) = self.chars.next() {
            let index = self.base + relative;
            if self.in_comment {
                if ch == '*' && self.chars.peek().is_some_and(|(_, next)| *next == '/') {
                    self.chars.next();
                    self.in_comment = false;
                }
                continue;
            }
            if self.string.consume(ch) {
                self.last_non_trivia = Some(ch);
                continue;
            }
            if matches!(ch, 'u' | 'U') {
                match scan_unquoted_url_token(self.css, index) {
                    UnquotedUrlScan::NotToken => {}
                    UnquotedUrlScan::Unterminated => {
                        self.last_non_trivia = Some(ch);
                        self.finished = true;
                        return Some(Err(UnterminatedCssUrl));
                    }
                    UnquotedUrlScan::End(url_end) => {
                        while self
                            .chars
                            .peek()
                            .is_some_and(|(next, _)| self.base + *next < url_end)
                        {
                            self.chars.next();
                        }
                        self.last_non_trivia = Some(')');
                        continue;
                    }
                }
            }
            if ch == '/' && self.chars.peek().is_some_and(|(_, next)| *next == '*') {
                self.chars.next();
                self.in_comment = true;
                continue;
            }

            if !is_css_whitespace(ch) {
                self.last_non_trivia = Some(ch);
            }

            return Some(Ok((index, ch)));
        }

        self.finished = true;
        None
    }
}

/// Build the CSS promoted to document scope by present and preview.
///
/// Imports come only from the theme's shared leading-prelude scan. Font faces
/// come from the complete rendered stylesheet so embedded renderer CSS is
/// included too.
pub(crate) fn build_font_scope_css(theme_css: &ThemeCss, rendered_css: &str) -> String {
    let mut parts = theme_css
        .prelude_statements
        .iter()
        .filter(|statement| statement.keyword == ThemePreludeKeyword::Import)
        .map(|statement| Cow::Borrowed(&theme_css.css[statement.range.clone()]))
        .collect::<Vec<Cow<'_, str>>>();
    parts.extend(
        top_level_font_face_blocks(rendered_css)
            .iter()
            .map(|block| Cow::Owned(force_font_display_block(rendered_css, block))),
    );
    parts.join("\n")
}

struct CssBlockRange {
    range: Range<usize>,
    opening_brace: usize,
    closing_brace: usize,
}

enum AtRuleBlockScan {
    Found(CssBlockRange),
    ResumeAt(usize),
    Stop,
}

fn top_level_font_face_blocks(css: &str) -> Vec<CssBlockRange> {
    let mut blocks = Vec::new();
    let mut chars = css_code_chars(css, 0);
    let mut depth = 0usize;

    while let Some(code_char) = chars.next() {
        let Ok((index, ch)) = code_char else {
            break;
        };

        if depth == 0 && ch == '@' {
            if let Some(keyword_end) = at_rule_keyword_end(css, index, "font-face") {
                match at_rule_block(css, index, keyword_end) {
                    AtRuleBlockScan::Found(block) => {
                        chars = css_code_chars(css, block.range.end);
                        blocks.push(block);
                        continue;
                    }
                    AtRuleBlockScan::ResumeAt(offset) => {
                        chars = css_code_chars(css, offset);
                        continue;
                    }
                    AtRuleBlockScan::Stop => break,
                }
            }
        }

        match ch {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }

    blocks
}

fn at_rule_block(css: &str, start: usize, offset: usize) -> AtRuleBlockScan {
    let mut chars = css_code_chars(css, offset);
    let opening_brace = loop {
        let Some(code_char) = chars.next() else {
            return AtRuleBlockScan::Stop;
        };
        let Ok((index, ch)) = code_char else {
            return AtRuleBlockScan::Stop;
        };
        match ch {
            '{' => break index,
            ';' => return AtRuleBlockScan::ResumeAt(index + ch.len_utf8()),
            _ => {}
        }
    };

    let mut depth = 1usize;
    for code_char in chars {
        let Ok((index, ch)) = code_char else {
            return AtRuleBlockScan::Stop;
        };
        match ch {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return AtRuleBlockScan::Found(CssBlockRange {
                        range: start..index + ch.len_utf8(),
                        opening_brace,
                        closing_brace: index,
                    });
                }
            }
            _ => {}
        }
    }

    AtRuleBlockScan::Stop
}

/// Force `font-display: block` on every hoisted face.
///
/// Present and preview mount slides only after waiting for fonts, so `block`
/// does not delay first paint. It prevents a cached watch reload from first
/// painting the fallback face and then visibly reflowing under an authored
/// `swap`. Only the document-scope copy is rewritten; `dist/` keeps the
/// author's original value.
fn force_font_display_block(css: &str, block: &CssBlockRange) -> String {
    let text = &css[block.range.clone()];
    let opening_brace = block.opening_brace - block.range.start;
    let closing_brace = block.closing_brace - block.range.start;
    let removals = font_display_declaration_ranges(text, opening_brace, closing_brace);
    let mut forced = String::with_capacity(text.len() + "font-display:block;".len());
    let mut cursor = 0;
    for removal in removals {
        forced.push_str(&text[cursor..removal.start]);
        cursor = removal.end;
    }
    forced.push_str(&text[cursor..closing_brace]);
    if font_face_body_needs_separator(&forced, opening_brace + 1) {
        forced.push(';');
    }
    forced.push_str("font-display:block;");
    forced.push_str(&text[closing_brace..]);
    forced
}

fn font_face_body_needs_separator(css: &str, body_start: usize) -> bool {
    let mut chars = css_code_chars(css, body_start);
    while chars.next().is_some() {}
    !matches!(chars.last_non_trivia.unwrap_or('{'), ';' | '{')
}

fn font_display_declaration_ranges(
    block: &str,
    opening_brace: usize,
    closing_brace: usize,
) -> Vec<Range<usize>> {
    let mut removals = Vec::new();
    let body_start = opening_brace + 1;
    let mut brace_depth = 1usize;
    let mut paren_depth = 0usize;
    let mut declaration_start = body_start;
    let mut font_display_start = None;
    let mut saw_colon = false;

    for code_char in css_code_chars(&block[..closing_brace], body_start) {
        let Ok((index, ch)) = code_char else {
            break;
        };
        match ch {
            '{' => brace_depth += 1,
            '}' => brace_depth = brace_depth.saturating_sub(1),
            '(' if brace_depth == 1 => paren_depth += 1,
            ')' if brace_depth == 1 => paren_depth = paren_depth.saturating_sub(1),
            ':' if brace_depth == 1 && paren_depth == 0 && !saw_colon => {
                let declaration = &block[declaration_start..index];
                if let Some(property_start) = font_display_property_start(declaration) {
                    font_display_start = Some(declaration_start + property_start);
                }
                saw_colon = true;
            }
            ';' if brace_depth == 1 && paren_depth == 0 => {
                if let Some(start) = font_display_start.take() {
                    removals.push(start..index + ch.len_utf8());
                }
                declaration_start = index + ch.len_utf8();
                saw_colon = false;
            }
            _ => {}
        }
    }

    if let Some(start) = font_display_start {
        removals.push(start..closing_brace);
    }
    removals
}

fn font_display_property_start(declaration: &str) -> Option<usize> {
    let start = skip_theme_prelude_trivia(declaration, 0)?;
    let name = declaration.get(start..start + "font-display".len())?;
    if !name.eq_ignore_ascii_case("font-display") {
        return None;
    }
    let end = start + name.len();
    (skip_theme_prelude_trivia(declaration, end)? == declaration.len()).then_some(start)
}

fn is_css_whitespace(ch: char) -> bool {
    matches!(ch, ' ' | '\t' | '\n' | '\r' | '\x0c')
}

fn is_css_newline(ch: char) -> bool {
    matches!(ch, '\n' | '\r' | '\x0c')
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum SizeProperty {
    Width,
    Height,
}

impl SizeProperty {
    fn as_str(self) -> &'static str {
        match self {
            Self::Width => "width",
            Self::Height => "height",
        }
    }

    fn canvas_value(self) -> &'static str {
        match self {
            Self::Width => "var(--peitho-canvas-width, 1280px)",
            Self::Height => "var(--peitho-canvas-height, 720px)",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct CssSizeValue {
    normalized: String,
    display: String,
}

impl CssSizeValue {
    fn new(value: &str) -> Self {
        Self {
            normalized: normalize_css_value(value),
            display: value.split_whitespace().collect::<Vec<_>>().join(" "),
        }
    }
}

/// Blank out `/* ... */` comments while keeping newlines, so selector
/// validation neither trips over example selectors inside comments nor
/// shifts the line numbers it reports.
fn strip_css_comments(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    let mut chars = css.chars().peekable();
    let mut in_comment = false;
    let mut string = CssStringState::default();
    while let Some(c) = chars.next() {
        if in_comment {
            if c == '*' && chars.peek() == Some(&'/') {
                chars.next();
                out.push_str("  ");
                in_comment = false;
            } else {
                out.push(if c == '\n' { '\n' } else { ' ' });
            }
        } else if string.consume(c) {
            out.push(c);
        } else if c == '/' && chars.peek() == Some(&'*') {
            chars.next();
            out.push_str("  ");
            in_comment = true;
        } else {
            out.push(c);
        }
    }
    out
}

fn collect_peitho_slide_size_references(
    files: &[StrippedCssFile<'_>],
) -> BTreeMap<SizeProperty, CssSizeValue> {
    let mut references = BTreeMap::new();
    for file in files {
        scan_css_size_declarations(
            &file.content,
            |selector| peitho_slide_reference_selector(selector).then_some(()),
            |(), property, value, _line_no| {
                references.insert(property, CssSizeValue::new(&value));
            },
        );
    }
    references
}

fn validate_root_class_size_declarations(
    css: &str,
    root_classes: &BTreeSet<String>,
    references: &BTreeMap<SizeProperty, CssSizeValue>,
) -> Result<()> {
    if root_classes.is_empty() {
        return Ok(());
    }

    let mut error = None;
    scan_css_size_declarations(
        css,
        |selector| bare_root_class_selector_member(selector, root_classes),
        |class, property, value, line_no| {
            let reference = references.get(&property);
            let normalized = normalize_css_value(&value);
            if error.is_none()
                && reference.map(|reference| reference.normalized.as_str())
                    != Some(normalized.as_str())
            {
                error = Some(root_class_size_error(
                    class,
                    property,
                    reference.map(|reference| reference.display.as_str()),
                    line_no,
                ));
            }
        },
    );

    match error {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

enum CssScanMode<T> {
    Top,
    Style {
        target: Option<T>,
        declaration: String,
        declaration_line: Option<usize>,
        string: CssStringState,
        paren_depth: usize,
    },
    Nested {
        target: Option<T>,
        depth: usize,
        string: CssStringState,
    },
    Ignored {
        depth: usize,
        string: CssStringState,
    },
}

#[derive(Debug, Clone, Copy, Default)]
struct CssStringState {
    quote: Option<char>,
    escaped: bool,
    hex_escape_digits: u8,
    continued_cr: bool,
}

impl CssStringState {
    fn consume(&mut self, ch: char) -> bool {
        if self.continued_cr {
            self.continued_cr = false;
            if ch == '\n' {
                return self.quote.is_some();
            }
        }

        if let Some(quote) = self.quote {
            if self.hex_escape_digits > 0 {
                if self.hex_escape_digits < 6 && ch.is_ascii_hexdigit() {
                    self.hex_escape_digits += 1;
                    return true;
                }
                self.hex_escape_digits = 0;
                if is_css_whitespace(ch) {
                    self.continued_cr = ch == '\r';
                    return true;
                }
            }

            if self.escaped {
                self.escaped = false;
                if ch.is_ascii_hexdigit() {
                    self.hex_escape_digits = 1;
                } else {
                    self.continued_cr = ch == '\r';
                }
            } else if is_css_newline(ch) {
                self.quote = None;
                return false;
            } else if ch == '\\' {
                self.escaped = true;
            } else if ch == quote {
                self.quote = None;
            }
            true
        } else if matches!(ch, '"' | '\'') {
            self.quote = Some(ch);
            true
        } else {
            false
        }
    }
}

fn scan_css_size_declarations<T, S, D>(css: &str, mut select_rule: S, mut on_declaration: D)
where
    S: FnMut(&str) -> Option<T>,
    D: FnMut(&T, SizeProperty, String, usize),
{
    let mut selector = String::new();
    let mut selector_string = CssStringState::default();
    let mut mode = CssScanMode::Top;
    let mut line_no = 1;

    for ch in css.chars() {
        let current_line = line_no;
        mode = match std::mem::replace(&mut mode, CssScanMode::Top) {
            CssScanMode::Top => {
                if selector_string.consume(ch) {
                    selector.push(ch);
                    CssScanMode::Top
                } else {
                    match ch {
                        '{' => {
                            let selector_text = selector.trim();
                            let mode = if selector_text.starts_with('@') {
                                CssScanMode::Ignored {
                                    depth: 1,
                                    string: CssStringState::default(),
                                }
                            } else {
                                CssScanMode::Style {
                                    target: select_rule(selector_text),
                                    declaration: String::new(),
                                    declaration_line: None,
                                    string: CssStringState::default(),
                                    paren_depth: 0,
                                }
                            };
                            selector.clear();
                            selector_string = CssStringState::default();
                            mode
                        }
                        ';' | '}' => {
                            selector.clear();
                            selector_string = CssStringState::default();
                            CssScanMode::Top
                        }
                        _ => {
                            selector.push(ch);
                            CssScanMode::Top
                        }
                    }
                }
            }
            CssScanMode::Style {
                target,
                mut declaration,
                mut declaration_line,
                mut string,
                mut paren_depth,
            } => {
                if string.consume(ch) {
                    push_declaration_char(
                        &mut declaration,
                        &mut declaration_line,
                        ch,
                        current_line,
                    );
                    CssScanMode::Style {
                        target,
                        declaration,
                        declaration_line,
                        string,
                        paren_depth,
                    }
                } else if paren_depth > 0 {
                    match ch {
                        '(' => paren_depth += 1,
                        ')' => paren_depth -= 1,
                        _ => {}
                    }
                    push_declaration_char(
                        &mut declaration,
                        &mut declaration_line,
                        ch,
                        current_line,
                    );
                    CssScanMode::Style {
                        target,
                        declaration,
                        declaration_line,
                        string,
                        paren_depth,
                    }
                } else {
                    match ch {
                        '(' => {
                            push_declaration_char(
                                &mut declaration,
                                &mut declaration_line,
                                ch,
                                current_line,
                            );
                            CssScanMode::Style {
                                target,
                                declaration,
                                declaration_line,
                                string,
                                paren_depth: 1,
                            }
                        }
                        '{' => CssScanMode::Nested {
                            target,
                            depth: 1,
                            string: CssStringState::default(),
                        },
                        ';' => {
                            emit_declaration(
                                &target,
                                &declaration,
                                declaration_line,
                                &mut on_declaration,
                            );
                            CssScanMode::Style {
                                target,
                                declaration: String::new(),
                                declaration_line: None,
                                string: CssStringState::default(),
                                paren_depth: 0,
                            }
                        }
                        '}' => {
                            emit_declaration(
                                &target,
                                &declaration,
                                declaration_line,
                                &mut on_declaration,
                            );
                            CssScanMode::Top
                        }
                        _ => {
                            push_declaration_char(
                                &mut declaration,
                                &mut declaration_line,
                                ch,
                                current_line,
                            );
                            CssScanMode::Style {
                                target,
                                declaration,
                                declaration_line,
                                string,
                                paren_depth,
                            }
                        }
                    }
                }
            }
            CssScanMode::Nested {
                target,
                mut depth,
                mut string,
            } => {
                if string.consume(ch) {
                    CssScanMode::Nested {
                        target,
                        depth,
                        string,
                    }
                } else {
                    match ch {
                        '{' => {
                            depth += 1;
                            CssScanMode::Nested {
                                target,
                                depth,
                                string,
                            }
                        }
                        '}' => {
                            depth -= 1;
                            if depth == 0 {
                                CssScanMode::Style {
                                    target,
                                    declaration: String::new(),
                                    declaration_line: None,
                                    string: CssStringState::default(),
                                    paren_depth: 0,
                                }
                            } else {
                                CssScanMode::Nested {
                                    target,
                                    depth,
                                    string,
                                }
                            }
                        }
                        _ => CssScanMode::Nested {
                            target,
                            depth,
                            string,
                        },
                    }
                }
            }
            CssScanMode::Ignored {
                mut depth,
                mut string,
            } => {
                if string.consume(ch) {
                    CssScanMode::Ignored { depth, string }
                } else {
                    match ch {
                        '{' => {
                            depth += 1;
                            CssScanMode::Ignored { depth, string }
                        }
                        '}' => {
                            depth -= 1;
                            if depth == 0 {
                                selector.clear();
                                selector_string = CssStringState::default();
                                CssScanMode::Top
                            } else {
                                CssScanMode::Ignored { depth, string }
                            }
                        }
                        _ => CssScanMode::Ignored { depth, string },
                    }
                }
            }
        };

        if ch == '\n' {
            line_no += 1;
        }
    }

    if let CssScanMode::Style {
        target,
        declaration,
        declaration_line,
        ..
    } = mode
    {
        emit_declaration(&target, &declaration, declaration_line, &mut on_declaration);
    }
}

fn push_declaration_char(
    declaration: &mut String,
    declaration_line: &mut Option<usize>,
    ch: char,
    line_no: usize,
) {
    if declaration_line.is_none() && !ch.is_whitespace() {
        *declaration_line = Some(line_no);
    }
    declaration.push(ch);
}

fn emit_declaration<T, D>(
    target: &Option<T>,
    declaration: &str,
    declaration_line: Option<usize>,
    on_declaration: &mut D,
) where
    D: FnMut(&T, SizeProperty, String, usize),
{
    let Some(target) = target else {
        return;
    };
    let Some(line_no) = declaration_line else {
        return;
    };
    let Some((property, value)) = declaration.trim().split_once(':') else {
        return;
    };
    let Some(property) = parse_size_property(property.trim()) else {
        return;
    };
    let value = value.trim().to_owned();
    if !value.is_empty() {
        on_declaration(target, property, value, line_no);
    }
}

fn parse_size_property(property: &str) -> Option<SizeProperty> {
    if property.eq_ignore_ascii_case("width") {
        Some(SizeProperty::Width)
    } else if property.eq_ignore_ascii_case("height") {
        Some(SizeProperty::Height)
    } else {
        None
    }
}

fn normalize_css_value(value: &str) -> String {
    value.chars().filter(|ch| !ch.is_whitespace()).collect()
}

fn bare_root_class_selector_member(
    selector: &str,
    root_classes: &BTreeSet<String>,
) -> Option<String> {
    selector_class_members(selector)
        .find_map(|class| root_classes.contains(class).then(|| class.to_owned()))
}

fn peitho_slide_reference_selector(selector: &str) -> bool {
    selector_members(selector).into_iter().any(|member| {
        let member = member.trim();
        !member.is_empty()
            && !has_reference_selector_combinator_or_pseudo(member)
            && selector_member_classes(member).contains(&PEITHO_SLIDE_CLASS)
    })
}

fn has_reference_selector_combinator_or_pseudo(member: &str) -> bool {
    let mut string = CssStringState::default();
    member.chars().any(|ch| {
        if string.consume(ch) {
            false
        } else {
            ch.is_whitespace() || matches!(ch, '>' | '+' | '~' | ':')
        }
    })
}

fn selector_class_members(selector: &str) -> impl Iterator<Item = &str> {
    selector_members(selector)
        .into_iter()
        .filter_map(bare_selector_member_class)
}

fn selector_members(selector: &str) -> Vec<&str> {
    let mut members = Vec::new();
    let mut start = 0;
    let mut string = CssStringState::default();
    for (index, ch) in selector.char_indices() {
        if string.consume(ch) {
            continue;
        }
        if ch == ',' {
            members.push(&selector[start..index]);
            start = index + 1;
        }
    }
    members.push(&selector[start..]);
    members
}

fn bare_selector_member_class(member: &str) -> Option<&str> {
    let member = member.trim();
    let class = selector_member_classes(member).into_iter().next()?;
    (member.strip_prefix('.') == Some(class)).then_some(class)
}

fn selector_member_classes(member: &str) -> Vec<&str> {
    let mut classes = Vec::new();
    let mut string = CssStringState::default();
    for (index, ch) in member.char_indices() {
        if string.consume(ch) {
            continue;
        }
        if ch != '.' {
            continue;
        }
        let class_start = index + 1;
        let class = &member[class_start..];
        let class_len = css_class_ident_len(class);
        if class_len > 0 {
            classes.push(&class[..class_len]);
        }
    }
    classes
}

fn css_class_ident_len(value: &str) -> usize {
    value
        .char_indices()
        .take_while(|(_, ch)| is_css_ident_char(*ch))
        .map(|(index, ch)| index + ch.len_utf8())
        .last()
        .unwrap_or(0)
}

fn is_css_ident_char(ch: char) -> bool {
    ch.is_alphanumeric() || matches!(ch, '-' | '_') || !ch.is_ascii()
}

fn root_class_size_error(
    class: &str,
    property: SizeProperty,
    reference: Option<&str>,
    line_no: usize,
) -> BuildError {
    let property_name = property.as_str();
    let help = match reference {
        Some(reference) => format!(
            "remove {property_name} (.peitho-slide sizes the slide root) or match .peitho-slide's {property_name} ({reference})"
        ),
        None => format!(
            "size the slide root on .peitho-slide instead ({property_name}: {}) and remove {property_name} from '.{class}'",
            property.canvas_value()
        ),
    };

    BuildError::new(
        ErrorKind::Theme,
        Some(line_no),
        format!(
            "root class '.{class}' sets {} on the slide root <section>",
            property_name
        ),
        help,
    )
}

fn validate_override_selectors(
    css: &str,
    file_name: &str,
    override_keys: &OverrideKeys,
    layout_slots: &BTreeSet<String>,
) -> Result<()> {
    for (line_index, line) in css.lines().enumerate() {
        let line_no = line_index + 1;
        let selector = line.split('{').next().unwrap_or(line);
        let mut keys = extract_slide_key_values(selector, line_no)?;
        let had_keys = !keys.is_empty();
        keys.retain(|key| {
            override_keys.slide_slots.contains_key(key)
                || !SlideKey::new(key.clone())
                    .is_ok_and(|key| override_keys.present_only_keys.contains(&key))
        });
        if had_keys && keys.is_empty() {
            // Every key names a present_only slide absent from this public build.
            continue;
        }
        for key in &keys {
            if !override_keys.slide_slots.contains_key(key) {
                return Err(BuildError::new(
                    ErrorKind::Theme,
                    Some(line_no),
                    format!("unknown slide key '{key}' in override selector"),
                    unknown_slide_key_help(key, file_name, override_keys),
                ));
            }
        }
        let scope = if keys.is_empty() {
            layout_slots.clone()
        } else {
            keys.iter()
                .filter_map(|key| override_keys.slide_slots.get(key))
                .flatten()
                .cloned()
                .collect()
        };
        for class in extract_slot_classes(selector) {
            if !scope.contains(&class) {
                let context = if keys.is_empty() {
                    "in override selector".to_owned()
                } else {
                    format!("for slide '{}'", keys.join("', '"))
                };
                return Err(BuildError::new(
                    ErrorKind::Theme,
                    Some(line_no),
                    format!("unknown slot class '.{class}' {context}"),
                    format!(
                        "use one of: {}",
                        scope
                            .iter()
                            .map(|slot| format!(".{slot}"))
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                ));
            }
        }
        for slot_selector in extract_empty_slot_values(selector, line_no)? {
            let slot_name = &slot_selector.name;
            let known = scope
                .iter()
                .filter_map(|slot| slot.strip_prefix("slot-"))
                .any(|known_name| {
                    if slot_selector.ascii_case_insensitive {
                        known_name.eq_ignore_ascii_case(slot_name)
                    } else {
                        known_name == slot_name
                    }
                });
            if !known {
                let context = if keys.is_empty() {
                    String::new()
                } else {
                    format!(" for slide '{}'", keys.join("', '"))
                };
                return Err(BuildError::new(
                    ErrorKind::Theme,
                    Some(line_no),
                    format!(
                        "unknown slot name '{slot_name}' in data-empty-slots selector{context}"
                    ),
                    format!(
                        "use one of: {}",
                        scope
                            .iter()
                            .filter_map(|slot| slot.strip_prefix("slot-"))
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                ));
            }
        }
    }

    Ok(())
}

fn unknown_slide_key_help(key: &str, file_name: &str, override_keys: &OverrideKeys) -> String {
    let key = match SlideKey::new(key) {
        Ok(key) => key,
        Err(reason) => {
            return format!(
                "'{key}' is not a valid slide key ({reason}), so no slide can match it; fix the selector or delete this rule from {file_name}"
            );
        }
    };

    if override_keys.drafted_keys.contains(&key) {
        let key = key.as_str();
        return format!(
            "slide '{key}' is marked {{\"draft\":true}}; remove the draft flag, or delete this rule from {file_name}"
        );
    }

    let key = key.as_str();
    let explicit_keys = if override_keys.explicit_keys.is_empty() {
        String::new()
    } else {
        format!(
            "; explicit keys in this deck: {}",
            override_keys
                .explicit_keys
                .iter()
                .map(SlideKey::as_str)
                .collect::<Vec<_>>()
                .join(", ")
        )
    };
    format!(
        "add \"key\":\"{key}\" to the page settings comment of the slide it styles (<!-- {{\"key\":\"{key}\"}} --> if it has none), or delete this rule from {file_name}{explicit_keys}"
    )
}

fn extract_slot_classes(selector: &str) -> Vec<String> {
    selector
        .split('.')
        .skip(1)
        .filter_map(|tail| {
            tail.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
                .next()
        })
        .filter(|class| class.starts_with("slot-"))
        .map(str::to_owned)
        .collect()
}

fn extract_slide_key_values(selector: &str, line_no: usize) -> Result<Vec<String>> {
    extract_attribute_values(
        selector,
        "[data-slide-key",
        line_no,
        malformed_slide_key_selector,
    )
}

#[derive(Debug, PartialEq, Eq)]
struct EmptySlotSelectorValue {
    name: String,
    ascii_case_insensitive: bool,
}

fn extract_empty_slot_values(
    selector: &str,
    line_no: usize,
) -> Result<Vec<EmptySlotSelectorValue>> {
    const ATTRIBUTE: &str = "[data-empty-slots";

    let mut values = Vec::new();
    let mut offset = 0;

    while let Some(relative_start) = selector[offset..].find(ATTRIBUTE) {
        let attr_start = offset + relative_start;
        let after_name_start = attr_start + ATTRIBUTE.len();
        let after_name = &selector[after_name_start..];
        let Some(close_relative) = after_name.find(']') else {
            return Err(malformed_empty_slots_selector(line_no));
        };
        let close_index = after_name_start + close_relative;
        let body = selector[after_name_start..close_index].trim_start();

        if body.starts_with('-')
            || body
                .chars()
                .next()
                .is_some_and(|ch| ch.is_ascii_alphanumeric())
        {
            offset = after_name_start;
            continue;
        }

        if body.trim().is_empty() {
            offset = close_index + 1;
            continue;
        }

        let Some(value_part) = body.strip_prefix("~=") else {
            return Err(malformed_empty_slots_selector(line_no));
        };
        values.push(parse_empty_slot_value(value_part, line_no)?);
        offset = close_index + 1;
    }

    Ok(values)
}

fn parse_empty_slot_value(value_part: &str, line_no: usize) -> Result<EmptySlotSelectorValue> {
    let value_part = value_part.trim_start();
    if value_part.is_empty() {
        return Err(malformed_empty_slots_selector(line_no));
    }

    let (name, trailing) = match value_part.chars().next() {
        Some(quote @ ('"' | '\'')) => {
            let rest = &value_part[quote.len_utf8()..];
            let Some(end) = find_unescaped_quote(rest, quote) else {
                return Err(malformed_empty_slots_selector(line_no));
            };
            (rest[..end].to_owned(), &rest[end + quote.len_utf8()..])
        }
        Some(_) => {
            let end = value_part
                .find(char::is_whitespace)
                .unwrap_or(value_part.len());
            let name = &value_part[..end];
            if !is_unquoted_css_ident(name) {
                return Err(malformed_empty_slots_selector(line_no));
            }
            (name.to_owned(), &value_part[end..])
        }
        None => return Err(malformed_empty_slots_selector(line_no)),
    };

    let trimmed_trailing = trailing.trim();
    let ascii_case_insensitive = if trimmed_trailing.is_empty() {
        false
    } else {
        if !trailing.chars().next().is_some_and(char::is_whitespace) {
            return Err(malformed_empty_slots_selector(line_no));
        }
        match trimmed_trailing {
            "i" | "I" => true,
            _ => return Err(malformed_empty_slots_selector(line_no)),
        }
    };

    Ok(EmptySlotSelectorValue {
        name,
        ascii_case_insensitive,
    })
}

fn find_unescaped_quote(value: &str, quote: char) -> Option<usize> {
    let mut escaped = false;
    for (index, ch) in value.char_indices() {
        if escaped {
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else if ch == quote {
            return Some(index);
        }
    }
    None
}

fn is_unquoted_css_ident(value: &str) -> bool {
    let mut chars = value.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    let valid_start = first.is_ascii_alphabetic()
        || first == '_'
        || (first == '-'
            && chars
                .clone()
                .next()
                .is_some_and(|ch| ch.is_ascii_alphabetic() || ch == '_' || ch == '-'));

    valid_start && chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-')
}

fn extract_attribute_values(
    selector: &str,
    attribute: &str,
    line_no: usize,
    malformed_selector: fn(usize) -> BuildError,
) -> Result<Vec<String>> {
    let mut values = Vec::new();
    let mut offset = 0;

    while let Some(relative_start) = selector[offset..].find(attribute) {
        let attr_start = offset + relative_start;
        let after_name_start = attr_start + attribute.len();
        let after_name = &selector[after_name_start..];
        let Some(close_relative) = after_name.find(']') else {
            return Err(malformed_selector(line_no));
        };
        let close_index = after_name_start + close_relative;
        let body = &selector[after_name_start..close_index];
        let body = body.trim_start();

        if body.starts_with('-')
            || body
                .chars()
                .next()
                .is_some_and(|ch| ch.is_ascii_alphanumeric())
        {
            offset = after_name_start;
            continue;
        }

        let Some(value_part) = strip_attr_operator(body) else {
            if body.trim().is_empty() {
                offset = close_index + 1;
                continue;
            }
            return Err(malformed_selector(line_no));
        };

        let value = parse_attr_value(value_part, line_no, malformed_selector)?;
        values.push(value);
        offset = close_index + 1;
    }

    Ok(values)
}

fn strip_attr_operator(body: &str) -> Option<&str> {
    let body = body.trim_start();
    for operator in ["~=", "|=", "^=", "$=", "*=", "="] {
        if let Some(rest) = body.strip_prefix(operator) {
            return Some(rest);
        }
    }
    None
}

fn parse_attr_value(
    value_part: &str,
    line_no: usize,
    malformed_selector: fn(usize) -> BuildError,
) -> Result<String> {
    let value_part = value_part.trim_start();
    if value_part.is_empty() {
        return Err(malformed_selector(line_no));
    }

    let mut chars = value_part.chars();
    if let Some(quote @ ('"' | '\'')) = chars.next() {
        let rest = chars.as_str();
        if let Some(end) = rest.find(quote) {
            return Ok(rest[..end].to_owned());
        }
        return Err(malformed_selector(line_no));
    }

    let value = value_part
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .trim();
    if value.is_empty() {
        Err(malformed_selector(line_no))
    } else {
        Ok(value.to_owned())
    }
}

fn malformed_slide_key_selector(line_no: usize) -> BuildError {
    BuildError::new(
        ErrorKind::Theme,
        Some(line_no),
        "malformed selector for data-slide-key",
        r#"write selectors like [data-slide-key="arch-1"] .slot-code"#,
    )
}

fn malformed_empty_slots_selector(line_no: usize) -> BuildError {
    BuildError::new(
        ErrorKind::Theme,
        Some(line_no),
        "malformed selector for data-empty-slots",
        r#"use '~=' (token match) because data-empty-slots holds a space-separated list; write selectors like [data-empty-slots~="quote"] .quote"#,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorKind;

    fn assert_prelude(css: &str, expected_prelude: &str, expected_rest: &str) {
        let theme = ThemeCss::new(css.to_owned());

        assert_eq!(theme.as_str(), css);
        assert_eq!(theme.split_at_prelude(), (expected_prelude, expected_rest));
    }

    #[test]
    fn theme_stylesheet_imports_keep_file_attribution_url_forms_and_value_byte_ranges() {
        let imports = [
            (
                "00-fonts.css",
                r#"@import url("fonts/one.css");"#,
                "fonts/one.css",
            ),
            (
                "01-fonts.css",
                "@IMPORT url('fonts/two.css') layer(base);",
                "fonts/two.css",
            ),
            (
                "01-fonts.css",
                "@import url(fonts/three.css) supports(display: grid);",
                "fonts/three.css",
            ),
            (
                "01-fonts.css",
                "@import \"fonts/four.css\" screen;",
                "fonts/four.css",
            ),
            (
                "01-fonts.css",
                "@import 'fonts/five.css';",
                "fonts/five.css",
            ),
        ];
        let files = [
            CssFile {
                name: "empty.css".into(),
                content: "\u{feff}\n  ".into(),
            },
            CssFile {
                name: "00-fonts.css".into(),
                content: format!(
                    "\u{feff} /* Unicode: α */ @charset \"UTF-8\"; {}\n",
                    imports[0].1
                ),
            },
            CssFile {
                name: "01-fonts.css".into(),
                content: format!(
                    " @layer base;\n{}\n ",
                    imports[1..]
                        .iter()
                        .map(|(_, statement, _)| *statement)
                        .collect::<Vec<_>>()
                        .join("\n")
                ),
            },
            CssFile {
                name: "base.css".into(),
                content: "h1 { color: red; }\n@import 'ignored.css';".into(),
            },
            CssFile {
                name: "late.css".into(),
                content: "@import 'also-ignored.css';".into(),
            },
        ];
        let theme = build_theme_css(
            &files,
            &OverrideKeys::without_deck(BTreeMap::new()),
            &BTreeSet::new(),
            &BTreeSet::new(),
        )
        .unwrap();
        assert_eq!(theme.stylesheet_imports.len(), imports.len());
        for (import, (file_name, _, url)) in theme.stylesheet_imports.iter().zip(imports) {
            assert_eq!(import.file_name.as_deref(), Some(file_name));
            assert_eq!(import.url, url);
            assert_eq!(&theme.as_str()[import.url_range.clone()], url);
        }
    }

    #[test]
    fn anonymous_theme_stylesheet_imports_skip_unparsed_urls() {
        let theme = ThemeCss::new(
            concat!(
                "@import var(--stylesheet);\n",
                "@import url(\"escaped\\20 name.css\");\n",
                "@import url(\"broken.css\" trailing);\n",
                "@import url(bad path.css);\n",
                "@import/**/URL( 'fonts/known.css' ) print;\n",
                "@import url(fonts/semicolon;name.css);\n",
                "h1 { color: red; }\n",
                "@import 'late.css';",
            )
            .into(),
        );
        assert_eq!(
            theme
                .stylesheet_imports
                .iter()
                .map(|import| (import.file_name.as_deref(), import.url.as_str()))
                .collect::<Vec<_>>(),
            [
                (None, "fonts/known.css"),
                (None, "fonts/semicolon;name.css")
            ],
        );
    }

    #[test]
    fn theme_css_empty_theme_has_no_prelude() {
        assert_prelude("", "", "");
    }

    #[test]
    fn theme_css_rule_without_statement_prelude_has_no_prelude() {
        assert_prelude(
            "\n/* theme */\n.peitho-slide { color: red; }",
            "",
            "\n/* theme */\n.peitho-slide { color: red; }",
        );
    }

    #[test]
    fn theme_css_scans_quoted_google_fonts_url_semicolon() {
        let prelude =
            r#"@import url("https://fonts.googleapis.com/css2?family=Inter:wght@400;700");"#;
        let css = format!("{prelude}\n.peitho-slide {{ color: red; }}");

        assert_prelude(&css, prelude, "\n.peitho-slide { color: red; }");
    }

    #[test]
    fn theme_css_does_not_end_statement_at_semicolon_inside_parentheses() {
        let prelude = "@import url(https://fonts.googleapis.com/css2?family=Inter:wght@400;700);";
        let css = format!("{prelude}\n.peitho-slide {{ color: red; }}");

        assert_prelude(&css, prelude, "\n.peitho-slide { color: red; }");
    }

    #[test]
    fn theme_css_scans_comment_openers_inside_unquoted_url_tokens() {
        for prelude in [
            "@import url(https://cdn.example/a/*/b.css);",
            "@import URL(https://cdn.example/a/*/b.css);",
            r"@import url(https://cdn.example/a\)/*/b.css);",
        ] {
            let css = format!("{prelude}\n.theme{{}}");

            assert_prelude(&css, prelude, "\n.theme{}");
        }
    }

    #[test]
    fn theme_css_prelude_trivia_uses_only_css_whitespace() {
        let css = "\u{a0}@import url(x);\n.theme{}";
        assert_prelude(css, "", css);

        let css = "\u{b}@import url(x);\n.theme{}";
        assert_prelude(css, "", css);

        let prelude = " \t\n\r\x0c@import url(x);";
        let css = format!("{prelude}\n.theme{{}}");
        assert_prelude(&css, prelude, "\n.theme{}");
    }

    #[test]
    fn theme_css_scans_charset_import_layer_and_comments() {
        let prelude = " \n/* before */\n@charset \"UTF-8\";\n/* between */\n@import url(theme.css);\n@layer reset, components;";
        let css = format!("{prelude}\n.theme {{ color: red; }}");

        assert_prelude(&css, prelude, "\n.theme { color: red; }");
    }

    #[test]
    fn theme_css_scans_comment_between_imports_and_escaped_quote() {
        let prelude = r#"@import url(first.css);
/* between imports */
@import /* a ; and { inside a statement comment */ url("second\";theme.css");"#;
        let css = format!("{prelude}\n.theme {{ color: red; }}");

        assert_prelude(&css, prelude, "\n.theme { color: red; }");
    }

    #[test]
    fn theme_css_matches_at_keywords_ascii_case_insensitively() {
        let prelude = "@IMPORT url(theme.css);";
        let css = format!("{prelude}\n.theme {{ color: red; }}");

        assert_prelude(&css, prelude, "\n.theme { color: red; }");
    }

    #[test]
    fn theme_css_stops_before_layer_block() {
        let prelude = "@layer reset;";
        let rest = "\n@layer components {\n  .theme { color: red; }\n}";
        let css = format!("{prelude}{rest}");

        assert_prelude(&css, prelude, rest);
    }

    #[test]
    fn theme_css_prelude_only_theme_ends_after_last_semicolon() {
        let css = "@charset \"UTF-8\";\n@import url(theme.css);\n@layer reset;";

        assert_prelude(css, css, "");
    }

    #[test]
    fn theme_css_finds_prelude_across_concatenated_files() {
        let prelude = "@import url(fonts.css);";
        let rest = "\n\n.peitho-slide { font-family: Inter, sans-serif; }";
        let theme = build_theme_css(
            &[
                CssFile {
                    name: "00-fonts.css".to_owned(),
                    content: prelude.to_owned(),
                },
                CssFile {
                    name: "base.css".to_owned(),
                    content: rest.trim().to_owned(),
                },
            ],
            &OverrideKeys::without_deck(BTreeMap::new()),
            &BTreeSet::new(),
            &BTreeSet::new(),
        )
        .unwrap();

        assert_eq!(theme.as_str(), format!("{prelude}{rest}"));
        assert_eq!(theme.split_at_prelude(), (prelude, rest));
    }

    #[test]
    fn theme_css_strips_bom_before_scanning_first_files_import() {
        let import = "@import url(fonts.css);";
        let rest = "\n\n.peitho-slide { font-family: Inter, sans-serif; }";
        let theme = build_theme_css(
            &[
                CssFile {
                    name: "00-fonts.css".to_owned(),
                    content: format!("\u{feff}{import}"),
                },
                CssFile {
                    name: "base.css".to_owned(),
                    content: rest.trim().to_owned(),
                },
            ],
            &OverrideKeys::without_deck(BTreeMap::new()),
            &BTreeSet::new(),
            &BTreeSet::new(),
        )
        .unwrap();

        assert_eq!(theme.as_str(), format!("{import}{rest}"));
        assert_eq!(theme.split_at_prelude(), (import, rest));
    }

    #[test]
    fn theme_css_strips_bom_from_second_file_output() {
        let theme = build_theme_css(
            &[
                CssFile {
                    name: "base.css".to_owned(),
                    content: ".first { color: red; }".to_owned(),
                },
                CssFile {
                    name: "overrides.css".to_owned(),
                    content: "\u{feff}.second { color: blue; }".to_owned(),
                },
            ],
            &OverrideKeys::without_deck(BTreeMap::new()),
            &BTreeSet::new(),
            &BTreeSet::new(),
        )
        .unwrap();

        assert_eq!(
            theme.as_str(),
            ".first { color: red; }\n\n.second { color: blue; }"
        );
    }

    #[test]
    fn theme_css_stops_before_unknown_or_extended_at_keyword() {
        for css in [
            "@font-face { font-family: Inter; }",
            "@important url(theme.css);",
            "@import-theme url(theme.css);",
            r"@import\foo url(theme.css);",
        ] {
            assert_prelude(css, "", css);
        }
    }

    #[test]
    fn theme_css_does_not_consume_unterminated_statement() {
        let first = "@import url(first.css);";
        let rest = "\n@import url(second.css)";
        let css = format!("{first}{rest}");

        assert_prelude(&css, first, rest);
    }

    #[test]
    fn css_string_state_continues_only_across_escaped_css_newlines() {
        for newline in ["\n", "\r", "\x0c", "\r\n"] {
            let mut string = CssStringState::default();
            assert!(string.consume('"'));
            assert!(string.consume('x'));
            assert!(string.consume('\\'));
            for ch in newline.chars() {
                assert!(string.consume(ch), "escaped newline {newline:?}");
            }
            assert!(string.consume('{'), "escaped newline {newline:?}");
            assert!(string.consume('"'));
            assert!(!string.consume(';'));
        }

        for newline in ['\n', '\r', '\x0c'] {
            let mut string = CssStringState::default();
            assert!(string.consume('"'));
            assert!(!string.consume(newline), "unescaped newline {newline:?}");
            assert!(!string.consume('{'), "unescaped newline {newline:?}");
        }
    }

    #[test]
    fn css_string_state_consumes_hex_escape_digits_and_one_trailing_whitespace() {
        for escape in ["\\41\n", "\\000041\n", "\\41\r", "\\41\x0c", "\\41\r\n"] {
            let mut string = CssStringState::default();
            assert!(string.consume('"'));
            for ch in escape.chars() {
                assert!(string.consume(ch), "hex escape {escape:?}");
            }
            assert!(string.consume('{'), "hex escape {escape:?}");
            assert!(string.consume('"'));
            assert!(!string.consume(';'));
        }

        for escape in ["\\41 ", "\\000041A"] {
            let mut string = CssStringState::default();
            assert!(string.consume('"'));
            for ch in escape.chars() {
                assert!(string.consume(ch), "hex escape {escape:?}");
            }
            assert!(!string.consume('\n'), "hex escape {escape:?}");
            assert!(!string.consume('{'), "hex escape {escape:?}");
        }
    }

    fn assert_font_scope(theme_css: &str, rendered_css: &str, expected: &str) {
        let theme = ThemeCss::new(theme_css.to_owned());

        assert_eq!(build_font_scope_css(&theme, rendered_css), expected);
    }

    #[test]
    fn font_scope_hoists_only_imports_from_the_leading_theme_prelude() {
        let css = r#"
/* deck fonts */
@charset "UTF-8";

@import url("fonts/noto-sans-jp/index.css");
@import url("fonts/inter/index.css") screen;
.peitho-slide { color: red; }
@import url("fonts/late.css");
"#;

        assert_font_scope(
            css,
            css,
            concat!(
                "@import url(\"fonts/noto-sans-jp/index.css\");\n",
                "@import url(\"fonts/inter/index.css\") screen;"
            ),
        );
    }

    #[test]
    fn font_scope_hoists_complete_unquoted_url_import_with_semicolon() {
        let import = "@import url(https://fonts.googleapis.com/css2?family=Inter:wght@400;700);";
        let css = format!("{import}\n.peitho-slide {{ color: red; }}");

        assert_font_scope(&css, &css, import);
    }

    #[test]
    fn font_scope_layer_statement_does_not_stop_later_import() {
        let css = "@layer base;\n@import url(\"fonts.css\");\n.theme {}";

        assert_font_scope(css, css, "@import url(\"fonts.css\");");
    }

    #[test]
    fn font_scope_skips_charset_and_preserves_comment_marker_in_unquoted_url() {
        let import = "@import url(https://cdn.example/a/*/font.css);";
        let css = format!("@charset \"UTF-8\";\n{import}\n.theme {{}}");

        assert_font_scope(&css, &css, import);
    }

    #[test]
    fn font_scope_hoists_top_level_font_faces_from_full_rendered_css() {
        let theme = ".slot-title { color: red; }";
        let rendered = r#"
.slot-title { color: red; }
@font-face { font-family: "Heading"; src: url("fonts/heading.woff2"); }
.slot-body { color: blue; }
@font-face {
  font-family: "Body";
  src: url("fonts/body.woff2");
}
"#;

        assert_font_scope(
            theme,
            rendered,
            concat!(
                "@font-face { font-family: \"Heading\"; src: url(\"fonts/heading.woff2\"); font-display:block;}\n",
                "@font-face {\n",
                "  font-family: \"Body\";\n",
                "  src: url(\"fonts/body.woff2\");\n",
                "font-display:block;}"
            ),
        );
    }

    #[test]
    fn font_scope_ignores_braces_after_escaped_newlines_inside_strings() {
        let css = concat!(
            ".a { content: \"x\\\n",
            "{\"; }\n",
            "@font-face { font-family: P; src: url(p.woff2); }"
        );

        assert_font_scope(
            css,
            css,
            "@font-face { font-family: P; src: url(p.woff2); font-display:block;}",
        );
    }

    #[test]
    fn font_scope_ignores_braces_after_hex_escape_whitespace_inside_strings() {
        let css = concat!(
            ".a{content:\"\\41\n",
            "{\"}\n",
            "@font-face{font-family:A;src:url(a.woff2)}"
        );

        assert_font_scope(
            css,
            css,
            "@font-face{font-family:A;src:url(a.woff2);font-display:block;}",
        );
    }

    #[test]
    fn font_scope_skips_semicolon_font_face_and_keeps_brace_in_prelude() {
        let face = "@font-face { font-family: A; src: url(a.woff2); }";
        let expected = "@font-face { font-family: A; src: url(a.woff2); font-display:block;}";

        let semicolon = format!("@font-face;\n{face}");
        assert_font_scope(&semicolon, &semicolon, expected);

        let closing_brace = format!("@font-face}}\n{face}\n.x{{color:red}}");
        let blocks = top_level_font_face_blocks(&closing_brace);
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].range.start, 0);
        assert!(
            closing_brace[blocks[0].range.clone()].contains("@font-face}\n@font-face"),
            "{}",
            &closing_brace[blocks[0].range.clone()]
        );

        let scoped = build_font_scope_css(&ThemeCss::new(closing_brace.clone()), &closing_brace);
        assert!(scoped.starts_with("@font-face}\n@font-face"), "{scoped}");
        assert_eq!(scoped.matches("font-display:block;").count(), 1);
        assert!(!scoped.contains(".x{color:red}"), "{scoped}");
    }

    #[test]
    fn font_scope_ignores_font_face_text_in_comments_strings_and_nested_rules() {
        let css = r#"
.fake::before { content: "@font-face { nope }"; }
/* @font-face { font-family: "Comment"; } */
@media screen {
  @font-face { font-family: "Nested"; src: url("fonts/nested.woff2"); }
}
@font-face {
  font-family: "Brace } Face";
  src: url(fonts/a/*/brace}.woff2);
  unicode-range: U+0-5FF; /* } */
}
"#;

        assert_font_scope(
            css,
            css,
            concat!(
                "@font-face {\n",
                "  font-family: \"Brace } Face\";\n",
                "  src: url(fonts/a/*/brace}.woff2);\n",
                "  unicode-range: U+0-5FF; /* } */\n",
                "font-display:block;}"
            ),
        );
    }

    #[test]
    fn font_scope_replaces_each_authored_font_display_declaration() {
        let css = concat!(
            "@font-face { font-family: \"A\"; src: url(a.woff2); font-display: swap; }\n",
            "@font-face { font-family: \"B\"; src: url(b.woff2); FONT-DISPLAY: optional }"
        );

        let scoped = build_font_scope_css(&ThemeCss::new(css.to_owned()), css);

        assert_eq!(scoped.matches("font-display:block;").count(), 2);
        assert_eq!(
            scoped.to_ascii_lowercase().matches("font-display").count(),
            2
        );
        assert!(!scoped.contains("swap"));
        assert!(!scoped.contains("optional"));
    }

    #[test]
    fn font_scope_terminates_the_last_declaration_before_forced_font_display() {
        let css = "@font-face { font-family: A; src: url(a.woff2) /* trailing */ }";

        assert_font_scope(
            css,
            css,
            "@font-face { font-family: A; src: url(a.woff2) /* trailing */ ;font-display:block;}",
        );
    }

    #[test]
    fn font_scope_replaces_commented_font_display_without_touching_values() {
        let css = r#"@font-face {
  font-family: "font-display: optional;";
  src: url(data:font/woff2;base64,a;b/*not-a-comment*/);
  /* descriptor */ FONT-DISPLAY /* before colon */ : swap;
}"#;

        let scoped = build_font_scope_css(&ThemeCss::new(css.to_owned()), css);

        assert!(scoped.contains("font-display: optional;"), "{scoped}");
        assert!(
            scoped.contains("url(data:font/woff2;base64,a;b/*not-a-comment*/);"),
            "{scoped}"
        );
        assert!(!scoped.contains(": swap"), "{scoped}");
        assert!(scoped.contains("font-display:block;"), "{scoped}");
    }

    #[test]
    fn font_scope_is_empty_without_imports_or_top_level_font_faces() {
        let css = "@media screen { @font-face { font-family: Nested; } }\n.theme {}";

        assert_font_scope(css, css, "");
    }

    fn slots(entries: &[(&str, &[&str])]) -> BTreeMap<String, BTreeSet<String>> {
        entries
            .iter()
            .map(|(key, classes)| {
                (
                    (*key).to_owned(),
                    classes.iter().map(|class| (*class).to_owned()).collect(),
                )
            })
            .collect()
    }

    fn checked_override_keys(markdown: &str) -> OverrideKeys {
        let frontmatter = crate::parser::parse_frontmatter(markdown).unwrap();
        let parsed = crate::parser::parse_markdown(
            markdown,
            frontmatter,
            &crate::highlight::Highlighter::defaults(),
        )
        .unwrap();
        let layout = crate::layout::parse_layout(
            "title-only",
            r#"<section><slot name="title" accepts="inline" arity="1"></slot></section>"#,
        )
        .unwrap();
        let mapped = crate::mapping::map_by_convention(parsed, &layout).unwrap();
        let checked = crate::check::check_deck(mapped).unwrap();

        checked.override_keys()
    }

    /// A base.css + overrides.css setup where the provided layout slots are
    /// the union of the slide layout slots.
    fn build(
        base: &str,
        overrides: &str,
        slide_slots: &BTreeMap<String, BTreeSet<String>>,
    ) -> crate::error::Result<ThemeCss> {
        build_with_root_classes(base, overrides, slide_slots, &[])
    }

    fn build_with_root_classes(
        base: &str,
        overrides: &str,
        slide_slots: &BTreeMap<String, BTreeSet<String>>,
        root_classes: &[&str],
    ) -> crate::error::Result<ThemeCss> {
        let layout_slots: BTreeSet<String> = slide_slots.values().flatten().cloned().collect();
        let root_classes: BTreeSet<String> = root_classes
            .iter()
            .map(|class| (*class).to_owned())
            .collect();
        build_theme_css(
            &[
                CssFile {
                    name: "base.css".to_owned(),
                    content: base.to_owned(),
                },
                CssFile {
                    name: "overrides.css".to_owned(),
                    content: overrides.to_owned(),
                },
            ],
            &OverrideKeys::without_deck(slide_slots.clone()),
            &layout_slots,
            &root_classes,
        )
    }

    #[test]
    fn appends_valid_override_after_base_css() {
        let css = build(
            ".slot-code { color: black; }",
            r#"[data-slide-key="arch-1"] .slot-code { outline: 3px solid #f40; }"#,
            &slots(&[("arch-1", &["slot-title", "slot-code"])]),
        )
        .unwrap();

        assert!(css.as_str().contains(".slot-code { color: black; }"));
        assert!(css
            .as_str()
            .ends_with(r#"[data-slide-key="arch-1"] .slot-code { outline: 3px solid #f40; }"#));
    }

    #[test]
    fn ignores_selectors_inside_css_comments() {
        let css = build(
            "",
            "/* example: [data-slide-key=\"...\"] .slot-nope { } */\n/* spans\n[data-slide-key=\"also-ignored\"] .slot-ghost { }\nlines */\n[data-slide-key=\"arch-1\"] .slot-title { color: red; }",
            &slots(&[("arch-1", &["slot-title"])]),
        )
        .unwrap();

        assert!(css
            .as_str()
            .contains(r#"[data-slide-key="arch-1"] .slot-title { color: red; }"#));
    }

    #[test]
    fn reports_correct_line_number_after_multiline_comment() {
        let err = build(
            "",
            "/* comment\nstill comment */\n[data-slide-key=\"missing\"] .slot-title { color: red; }",
            &slots(&[("arch-1", &["slot-title"])]),
        )
        .unwrap_err();

        assert_eq!(err.line, Some(3));
    }

    #[test]
    fn rejects_unknown_slide_key_in_override_selector() {
        let err = build(
            "",
            r#"[data-slide-key="missing"] .slot-title { color: red; }"#,
            &slots(&[("arch-1", &["slot-title"])]),
        )
        .unwrap_err();

        assert_eq!(err.kind, ErrorKind::Theme);
        assert_eq!(err.line, Some(1));
        assert!(err.to_string().contains("unknown slide key 'missing'"));
        assert_eq!(
            err.help,
            r#"add "key":"missing" to the page settings comment of the slide it styles (<!-- {"key":"missing"} --> if it has none), or delete this rule from overrides.css"#
        );
    }

    #[test]
    fn unknown_slide_key_help_mentions_drafted_slides() {
        let markdown = "# Live\n\n---\n\
                        <!-- {\"key\":\"drafted\",\"draft\":true} -->\n# Drafted";
        let override_keys = checked_override_keys(markdown);
        let layout_slots = BTreeSet::from(["slot-title".to_owned()]);

        let err = build_theme_css(
            &[CssFile {
                name: "overrides.css".to_owned(),
                content: r#"[data-slide-key="drafted"] .slot-title { color: red; }"#.to_owned(),
            }],
            &override_keys,
            &layout_slots,
            &BTreeSet::new(),
        )
        .unwrap_err();

        assert_eq!(err.kind, ErrorKind::Theme);
        assert!(err.to_string().contains("unknown slide key 'drafted'"));
        assert_eq!(
            err.help,
            r#"slide 'drafted' is marked {"draft":true}; remove the draft flag, or delete this rule from overrides.css"#
        );
    }

    #[test]
    fn unknown_slide_key_help_omits_draft_for_non_drafted_key() {
        let markdown = "# Live\n\n---\n\
                        <!-- {\"key\":\"drafted\",\"draft\":true} -->\n# Drafted";
        let override_keys = checked_override_keys(markdown);

        let err = build_theme_css(
            &[CssFile {
                name: "overrides.css".to_owned(),
                content: r#"[data-slide-key="missing"] .slot-title { color: red; }"#.to_owned(),
            }],
            &override_keys,
            &BTreeSet::from(["slot-title".to_owned()]),
            &BTreeSet::new(),
        )
        .unwrap_err();

        assert_eq!(
            err.help,
            r#"add "key":"missing" to the page settings comment of the slide it styles (<!-- {"key":"missing"} --> if it has none), or delete this rule from overrides.css"#
        );
        assert!(!err.help.contains("draft"));
    }

    #[test]
    fn unknown_slide_key_help_lists_only_sorted_explicit_keys() {
        let override_keys = checked_override_keys(
            "# Derived\n\n---\n\
             <!-- {\"key\":\"zebra\"} -->\n# Explicit Z\n\n---\n\
             <!-- {\"key\":\"alpha\"} -->\n# Explicit A",
        );

        let err = build_theme_css(
            &[CssFile {
                name: "overrides.css".to_owned(),
                content: r#"[data-slide-key="missing"] .slot-title { color: red; }"#.to_owned(),
            }],
            &override_keys,
            &BTreeSet::from(["slot-title".to_owned()]),
            &BTreeSet::new(),
        )
        .unwrap_err();

        assert_eq!(
            err.help,
            r#"add "key":"missing" to the page settings comment of the slide it styles (<!-- {"key":"missing"} --> if it has none), or delete this rule from overrides.css; explicit keys in this deck: alpha, zebra"#
        );
        assert!(!err.help.contains("derived"));
    }

    #[test]
    fn unknown_slide_key_help_explains_invalid_keys_cannot_match() {
        let err = build(
            "",
            r#"[data-slide-key="Bad_Key"] .slot-title { color: red; }"#,
            &slots(&[("live", &["slot-title"])]),
        )
        .unwrap_err();

        assert_eq!(
            err.message,
            "overrides.css: unknown slide key 'Bad_Key' in override selector"
        );
        assert_eq!(
            err.help,
            "'Bad_Key' is not a valid slide key (slide key must use lowercase ascii, digits, or '-'), so no slide can match it; fix the selector or delete this rule from overrides.css"
        );
    }

    #[test]
    fn unknown_slide_key_help_names_the_originating_stylesheet() {
        let slide_slots = slots(&[("live", &["slot-title"])]);
        let base_err = build(
            r#"[data-slide-key="missing"] .slot-title { color: red; }"#,
            "",
            &slide_slots,
        )
        .unwrap_err();
        let overrides_err = build(
            "",
            r#"[data-slide-key="missing"] .slot-title { color: red; }"#,
            &slide_slots,
        )
        .unwrap_err();

        assert_eq!(
            base_err.help,
            r#"add "key":"missing" to the page settings comment of the slide it styles (<!-- {"key":"missing"} --> if it has none), or delete this rule from base.css"#
        );
        assert_eq!(
            overrides_err.help,
            r#"add "key":"missing" to the page settings comment of the slide it styles (<!-- {"key":"missing"} --> if it has none), or delete this rule from overrides.css"#
        );
        assert!(base_err
            .to_string()
            .contains("base.css: unknown slide key 'missing'"));
        assert!(overrides_err
            .to_string()
            .contains("overrides.css: unknown slide key 'missing'"));
    }

    #[test]
    fn rejects_unknown_single_quoted_slide_key_in_override_selector() {
        let err = build(
            "",
            r#"[data-slide-key='missing'] .slot-title { color: red; }"#,
            &slots(&[("arch-1", &["slot-title"])]),
        )
        .unwrap_err();

        assert_eq!(err.kind, ErrorKind::Theme);
        assert_eq!(err.line, Some(1));
        assert!(err.to_string().contains("unknown slide key 'missing'"));
        assert_eq!(
            err.help,
            r#"add "key":"missing" to the page settings comment of the slide it styles (<!-- {"key":"missing"} --> if it has none), or delete this rule from overrides.css"#
        );
    }

    #[test]
    fn rejects_unknown_unquoted_slide_key_in_override_selector() {
        let err = build(
            "",
            r#"[data-slide-key=missing] .slot-title { color: red; }"#,
            &slots(&[("arch-1", &["slot-title"])]),
        )
        .unwrap_err();

        assert_eq!(err.kind, ErrorKind::Theme);
        assert_eq!(err.line, Some(1));
        assert!(err.to_string().contains("unknown slide key 'missing'"));
        assert_eq!(
            err.help,
            r#"add "key":"missing" to the page settings comment of the slide it styles (<!-- {"key":"missing"} --> if it has none), or delete this rule from overrides.css"#
        );
    }

    #[test]
    fn accepts_known_single_quoted_slide_key_in_override_selector() {
        let css = build(
            ".slot-title { color: black; }",
            r#"[data-slide-key='arch-1'] .slot-title { color: red; }"#,
            &slots(&[("arch-1", &["slot-title"])]),
        )
        .unwrap();

        assert!(css
            .as_str()
            .contains(r#"[data-slide-key='arch-1'] .slot-title"#));
    }

    #[test]
    fn rejects_malformed_slide_key_selector() {
        let err = build(
            "",
            r#"[data-slide-key='arch-1' .slot-title { color: red; }"#,
            &slots(&[("arch-1", &["slot-title"])]),
        )
        .unwrap_err();

        assert_eq!(err.kind, ErrorKind::Theme);
        assert_eq!(err.line, Some(1));
        assert!(err.to_string().contains("malformed selector"));
    }

    #[test]
    fn rejects_unknown_slot_class_in_override_selector() {
        let err = build(
            "",
            r#"[data-slide-key="arch-1"] .slot-code { color: red; }"#,
            &slots(&[("arch-1", &["slot-title"])]),
        )
        .unwrap_err();

        assert_eq!(err.kind, ErrorKind::Theme);
        assert_eq!(err.line, Some(1));
        assert!(err.to_string().contains("unknown slot class '.slot-code'"));
        assert_eq!(err.help, "use one of: .slot-title");
    }

    #[test]
    fn rejects_unknown_slot_name_in_data_empty_slots_selector() {
        let err = build(
            "",
            ".quote { display: block; }\n[data-empty-slots~=\"qoute\"] .quote { display: none; }",
            &slots(&[("arch-1", &["slot-title", "slot-quote"])]),
        )
        .unwrap_err();

        assert_eq!(err.kind, ErrorKind::Theme);
        assert_eq!(err.line, Some(2));
        assert!(err
            .to_string()
            .contains("unknown slot name 'qoute' in data-empty-slots selector"));
        assert_eq!(err.help, "use one of: quote, title");
    }

    #[test]
    fn accepts_known_slot_name_in_data_empty_slots_selector() {
        let slide_slots = slots(&[("cover", &["slot-title"])]);
        let layout_slots = ["slot-title", "slot-quote"]
            .iter()
            .map(|class| (*class).to_owned())
            .collect();
        let css = build_theme_css(
            &[CssFile {
                name: "base.css".to_owned(),
                content: r#"[data-empty-slots~="quote"] .quote { display: none; }"#.to_owned(),
            }],
            &OverrideKeys::without_deck(slide_slots),
            &layout_slots,
            &BTreeSet::new(),
        )
        .unwrap();

        assert!(css
            .as_str()
            .contains(r#"[data-empty-slots~="quote"] .quote"#));
    }

    fn assert_rejects_data_empty_slots_operator(operator: &str, value: &str) {
        let err = build(
            "",
            &format!("\n[data-empty-slots{operator}=\"{value}\"] .quote {{ display: none; }}"),
            &slots(&[("arch-1", &["slot-title", "slot-quote"])]),
        )
        .unwrap_err();

        assert_eq!(err.kind, ErrorKind::Theme);
        assert_eq!(err.line, Some(2));
        assert!(
            err.to_string()
                .contains("malformed selector for data-empty-slots"),
            "{err}"
        );
        assert!(err.help.contains("use '~=' (token match)"), "{err}");
        assert!(err.help.contains("space-separated list"), "{err}");
    }

    #[test]
    fn rejects_equals_operator_for_data_empty_slots_selector() {
        assert_rejects_data_empty_slots_operator("", "quote");
    }

    #[test]
    fn rejects_dash_match_operator_for_data_empty_slots_selector() {
        assert_rejects_data_empty_slots_operator("|", "quote");
    }

    #[test]
    fn rejects_prefix_operator_for_data_empty_slots_selector() {
        assert_rejects_data_empty_slots_operator("^", "quote");
    }

    #[test]
    fn rejects_suffix_operator_for_data_empty_slots_selector() {
        assert_rejects_data_empty_slots_operator("$", "quote");
    }

    #[test]
    fn rejects_substring_operator_for_data_empty_slots_selector() {
        assert_rejects_data_empty_slots_operator("*", "quo");
    }

    #[test]
    fn accepts_ascii_case_insensitive_data_empty_slots_selector() {
        let css = build(
            "",
            r#"[data-empty-slots~="Quote" i] .quote { display: none; }
[data-empty-slots~='TITLE' I] .title { display: none; }"#,
            &slots(&[("arch-1", &["slot-title", "slot-quote"])]),
        )
        .unwrap();

        assert!(css
            .as_str()
            .contains(r#"[data-empty-slots~="Quote" i] .quote"#));
        assert!(css
            .as_str()
            .contains(r#"[data-empty-slots~='TITLE' I] .title"#));
    }

    #[test]
    fn accepts_unquoted_ident_in_data_empty_slots_selector() {
        let css = build(
            "",
            "[data-empty-slots ~= quote ] .quote { display: none; }",
            &slots(&[("arch-1", &["slot-quote"])]),
        )
        .unwrap();

        assert!(css.as_str().contains("[data-empty-slots ~= quote ] .quote"));
    }

    #[test]
    fn accepts_bare_data_empty_slots_presence_selector() {
        let css = build(
            "",
            "[data-empty-slots] .quote { display: none; }",
            &slots(&[("arch-1", &["slot-quote"])]),
        )
        .unwrap();

        assert!(css.as_str().contains("[data-empty-slots] .quote"));
    }

    #[test]
    fn keyed_data_empty_slots_selector_uses_that_slides_layout() {
        let deck_slots = slots(&[
            ("walkthrough", &["slot-title", "slot-quote"]),
            ("cover", &["slot-title"]),
        ]);

        let err = build(
            "",
            r#"[data-slide-key="cover"][data-empty-slots~="quote"] .quote { display: none; }"#,
            &deck_slots,
        )
        .unwrap_err();

        assert!(err
            .to_string()
            .contains("unknown slot name 'quote' in data-empty-slots selector for slide 'cover'"));
        assert_eq!(err.help, "use one of: title");
    }

    #[test]
    fn keyed_selectors_are_validated_in_every_css_file() {
        let err = build(
            r#"[data-slide-key="missing"] .slot-title { color: red; }"#,
            "",
            &slots(&[("arch-1", &["slot-title"])]),
        )
        .unwrap_err();

        assert!(err.to_string().contains("base.css:"));
        assert!(err.to_string().contains("unknown slide key 'missing'"));
    }

    #[test]
    fn bare_slot_class_from_unused_provided_layout_is_allowed() {
        let slide_slots = slots(&[("cover", &["slot-title"])]);
        let layout_slots: BTreeSet<String> = ["slot-title", "slot-code"]
            .iter()
            .map(|class| (*class).to_owned())
            .collect();

        let css = build_theme_css(
            &[CssFile {
                name: "base.css".to_owned(),
                content: ".slot-code { color: red; }".to_owned(),
            }],
            &OverrideKeys::without_deck(slide_slots),
            &layout_slots,
            &BTreeSet::new(),
        )
        .unwrap();

        assert!(css.as_str().contains(".slot-code { color: red; }"));
    }

    #[test]
    fn keyed_selector_validates_against_that_slides_layout_only() {
        let deck_slots = slots(&[
            ("walkthrough", &["slot-title", "slot-code"]),
            ("cover", &["slot-title"]),
        ]);

        let err = build(
            "",
            r#"[data-slide-key="cover"] .slot-code { color: red; }"#,
            &deck_slots,
        )
        .unwrap_err();

        assert!(err
            .to_string()
            .contains("unknown slot class '.slot-code' for slide 'cover'"));

        let css = build("", ".slot-code { color: red; }", &deck_slots).unwrap();
        assert!(css.as_str().contains(".slot-code { color: red; }"));
    }

    #[test]
    fn rejects_root_class_width_after_peitho_slide_reference() {
        let err = build_with_root_classes(
            ".peitho-slide { width: var(--peitho-canvas-width, 1280px); }",
            ".code-images { width: 100%; }",
            &slots(&[("arch-1", &["slot-title"])]),
            &["code-images"],
        )
        .unwrap_err();

        assert_eq!(err.kind, ErrorKind::Theme);
        assert_eq!(err.line, Some(1));
        assert!(err.to_string().contains("overrides.css:"));
        assert!(err
            .to_string()
            .contains("root class '.code-images' sets width on the slide root <section>"));
        assert_eq!(
            err.help,
            "remove width (.peitho-slide sizes the slide root) or match .peitho-slide's width (var(--peitho-canvas-width, 1280px))"
        );
    }

    #[test]
    fn rejects_root_class_height_before_peitho_slide_reference() {
        let err = build_with_root_classes(
            ".code-images {\n  height: 100%;\n}\n.peitho-slide { height: var(--peitho-canvas-height, 720px); }",
            "",
            &slots(&[("arch-1", &["slot-title"])]),
            &["code-images"],
        )
        .unwrap_err();

        assert_eq!(err.kind, ErrorKind::Theme);
        assert_eq!(err.line, Some(2));
        assert!(err.to_string().contains("base.css:"));
        assert!(err
            .to_string()
            .contains("root class '.code-images' sets height"));
        assert_eq!(
            err.help,
            "remove height (.peitho-slide sizes the slide root) or match .peitho-slide's height (var(--peitho-canvas-height, 720px))"
        );
    }

    #[test]
    fn allows_root_class_size_matching_peitho_slide_reference() {
        let css = build_with_root_classes(
            ".peitho-slide { width: var(--peitho-canvas-width, 1280px); }",
            ".code-images { width: var(--peitho-canvas-width, 1280px); }",
            &slots(&[("arch-1", &["slot-title"])]),
            &["code-images"],
        )
        .unwrap();

        assert!(css
            .as_str()
            .contains(".code-images { width: var(--peitho-canvas-width, 1280px); }"));
    }

    #[test]
    fn allows_root_class_canvas_var_pattern_when_it_matches_reference() {
        let css = build_with_root_classes(
            ".peitho-slide {\n  height: var(--peitho-canvas-height, 720px);\n}",
            ".code-images {\n  height: var(--peitho-canvas-height, 720px);\n}",
            &slots(&[("arch-1", &["slot-title"])]),
            &["code-images"],
        )
        .unwrap();

        assert!(css
            .as_str()
            .contains("height: var(--peitho-canvas-height, 720px);"));
    }

    #[test]
    fn allows_size_on_non_root_class() {
        let css = build_with_root_classes(
            ".peitho-slide { width: var(--peitho-canvas-width, 1280px); }",
            ".not-root { width: 100%; }",
            &slots(&[("arch-1", &["slot-title"])]),
            &["code-images"],
        )
        .unwrap();

        assert!(css.as_str().contains(".not-root { width: 100%; }"));
    }

    #[test]
    fn never_flags_peitho_slide_as_root_class_violation() {
        let css = build_with_root_classes(
            "",
            ".peitho-slide { width: 100%; height: 100%; }",
            &slots(&[("arch-1", &["slot-title"])]),
            &["peitho-slide"],
        )
        .unwrap();

        assert!(css
            .as_str()
            .contains(".peitho-slide { width: 100%; height: 100%; }"));
    }

    #[test]
    fn non_ascii_non_root_selector_does_not_panic() {
        let css = build_with_root_classes(
            "",
            ".タイトル { color: red; }",
            &slots(&[("arch-1", &["slot-title"])]),
            &["code-images"],
        )
        .unwrap();

        assert!(css.as_str().contains(".タイトル { color: red; }"));
    }

    #[test]
    fn rejects_non_ascii_root_class_size() {
        let err = build_with_root_classes(
            ".peitho-slide { width: 1280px; }",
            ".タイトル { width: 100%; }",
            &slots(&[("arch-1", &["slot-title"])]),
            &["タイトル"],
        )
        .unwrap_err();

        assert_eq!(err.line, Some(1));
        assert!(err
            .to_string()
            .contains("root class '.タイトル' sets width"));
    }

    #[test]
    fn rejects_root_class_size_when_reference_is_in_another_file() {
        let err = build_with_root_classes(
            ".code-images { width: 100%; }",
            ".peitho-slide { width: var(--peitho-canvas-width, 1280px); }",
            &slots(&[("arch-1", &["slot-title"])]),
            &["code-images"],
        )
        .unwrap_err();

        assert_eq!(err.line, Some(1));
        assert!(err.to_string().contains("base.css:"));
        assert!(err
            .to_string()
            .contains("root class '.code-images' sets width"));
    }

    #[test]
    fn uses_last_peitho_slide_reference_value() {
        let css = build_with_root_classes(
            ".peitho-slide { width: 100%; }\n.peitho-slide { width: var(--peitho-canvas-width, 1280px); }",
            ".code-images { width: var(--peitho-canvas-width, 1280px); }",
            &slots(&[("arch-1", &["slot-title"])]),
            &["code-images"],
        )
        .unwrap();

        assert!(css
            .as_str()
            .contains(".code-images { width: var(--peitho-canvas-width, 1280px); }"));
    }

    #[test]
    fn peitho_slide_pseudo_element_does_not_override_root_size_reference() {
        let err = build_with_root_classes(
            ".peitho-slide { width: var(--peitho-canvas-width, 1280px); }\n.peitho-slide::after { content: \"\"; width: 100%; }",
            ".code-images { width: 100%; }",
            &slots(&[("arch-1", &["slot-title"])]),
            &["code-images"],
        )
        .unwrap_err();

        assert_eq!(err.line, Some(1));
        assert!(err
            .to_string()
            .contains("root class '.code-images' sets width"));
        assert_eq!(
            err.help,
            "remove width (.peitho-slide sizes the slide root) or match .peitho-slide's width (var(--peitho-canvas-width, 1280px))"
        );
    }

    #[test]
    fn peitho_slide_pseudo_class_is_not_root_size_reference() {
        let err = build_with_root_classes(
            ".peitho-slide:fullscreen { width: 100%; }",
            ".code-images { width: 100%; }",
            &slots(&[("arch-1", &["slot-title"])]),
            &["code-images"],
        )
        .unwrap_err();

        assert_eq!(err.line, Some(1));
        assert_eq!(
            err.help,
            "size the slide root on .peitho-slide instead (width: var(--peitho-canvas-width, 1280px)) and remove width from '.code-images'"
        );
    }

    #[test]
    fn rejects_root_class_size_without_peitho_slide_reference_with_help() {
        let err = build_with_root_classes(
            "",
            ".code-images { width: var(--peitho-canvas-width, 1280px); }",
            &slots(&[("arch-1", &["slot-title"])]),
            &["code-images"],
        )
        .unwrap_err();

        assert_eq!(err.line, Some(1));
        assert!(err
            .to_string()
            .contains("root class '.code-images' sets width"));
        assert_eq!(
            err.help,
            "size the slide root on .peitho-slide instead (width: var(--peitho-canvas-width, 1280px)) and remove width from '.code-images'"
        );
    }

    #[test]
    fn root_class_size_help_quotes_peitho_slide_reference_value() {
        let err = build_with_root_classes(
            ".peitho-slide { width: 1280px; }",
            ".code-images { width: 100%; }",
            &slots(&[("arch-1", &["slot-title"])]),
            &["code-images"],
        )
        .unwrap_err();

        assert_eq!(
            err.help,
            "remove width (.peitho-slide sizes the slide root) or match .peitho-slide's width (1280px)"
        );
    }

    #[test]
    fn rejects_root_class_size_in_selector_list_member() {
        let err = build_with_root_classes(
            ".peitho-slide { width: var(--peitho-canvas-width, 1280px); }",
            ".not-root,\n.code-images { width: 100%; }",
            &slots(&[("arch-1", &["slot-title"])]),
            &["code-images"],
        )
        .unwrap_err();

        assert_eq!(err.line, Some(2));
        assert!(err
            .to_string()
            .contains("root class '.code-images' sets width"));
    }

    #[test]
    fn rejects_root_class_size_after_import_statement_with_correct_line() {
        let err = build_with_root_classes(
            ".peitho-slide { width: var(--peitho-canvas-width, 1280px); }",
            "@import \"reset.css\";\n.code-images { width: 100%; }",
            &slots(&[("arch-1", &["slot-title"])]),
            &["code-images"],
        )
        .unwrap_err();

        assert_eq!(err.line, Some(2));
        assert!(err
            .to_string()
            .contains("root class '.code-images' sets width"));
    }

    #[test]
    fn peitho_slide_reference_after_import_allows_matching_root_class_size() {
        let css = build_with_root_classes(
            "@import \"reset.css\";\n.peitho-slide { width: 1280px; }",
            ".code-images { width: 1280px; }",
            &slots(&[("arch-1", &["slot-title"])]),
            &["code-images"],
        )
        .unwrap();

        assert!(css.as_str().contains(".code-images { width: 1280px; }"));
    }

    #[test]
    fn rejects_root_class_size_after_charset_statement_with_correct_line() {
        let err = build_with_root_classes(
            ".peitho-slide { height: var(--peitho-canvas-height, 720px); }",
            "@charset \"utf-8\";\n.code-images { height: 100%; }",
            &slots(&[("arch-1", &["slot-title"])]),
            &["code-images"],
        )
        .unwrap_err();

        assert_eq!(err.line, Some(2));
        assert!(err
            .to_string()
            .contains("root class '.code-images' sets height"));
    }

    #[test]
    fn stray_apostrophe_before_root_size_violation_resets_at_newline() {
        let err = build_with_root_classes(
            ".peitho-slide { width: var(--peitho-canvas-width, 1280px); }",
            ".typo { font-family: Baz's Font;\n}\n.code-images { width: 100%; }",
            &slots(&[("arch-1", &["slot-title"])]),
            &["code-images"],
        )
        .unwrap_err();

        assert_eq!(err.line, Some(3));
        assert!(err
            .to_string()
            .contains("root class '.code-images' sets width"));
    }

    #[test]
    fn stray_apostrophe_before_peitho_slide_reference_does_not_drop_reference() {
        let css = build_with_root_classes(
            ".typo { font-family: Baz's Font;\n}\n.peitho-slide { width: 1280px; }",
            ".code-images { width: 1280px; }",
            &slots(&[("arch-1", &["slot-title"])]),
            &["code-images"],
        )
        .unwrap();

        assert!(css.as_str().contains(".code-images { width: 1280px; }"));
    }

    #[test]
    fn rejects_outer_root_size_after_nested_css_block() {
        let err = build_with_root_classes(
            ".peitho-slide { width: var(--peitho-canvas-width, 1280px); }",
            ".code-images {\n  &:hover { color: red; }\n  width: 100%;\n}",
            &slots(&[("arch-1", &["slot-title"])]),
            &["code-images"],
        )
        .unwrap_err();

        assert_eq!(err.line, Some(3));
        assert!(err
            .to_string()
            .contains("root class '.code-images' sets width"));
    }

    #[test]
    fn allows_width_inside_nested_block_on_root_class() {
        let css = build_with_root_classes(
            ".peitho-slide { width: var(--peitho-canvas-width, 1280px); }",
            ".code-images { &:hover { width: 100%; } }",
            &slots(&[("arch-1", &["slot-title"])]),
            &["code-images"],
        )
        .unwrap();

        assert!(css.as_str().contains("&:hover { width: 100%; }"));
    }

    #[test]
    fn allows_multiline_root_size_value_matching_reference() {
        let css = build_with_root_classes(
            ".peitho-slide { width: var(--peitho-canvas-width, 1280px); }",
            ".code-images {\n  width:\n    var(--peitho-canvas-width, 1280px);\n}",
            &slots(&[("arch-1", &["slot-title"])]),
            &["code-images"],
        )
        .unwrap();

        assert!(css
            .as_str()
            .contains("width:\n    var(--peitho-canvas-width, 1280px);"));
    }

    #[test]
    fn records_multiline_peitho_slide_reference_value() {
        let css = build_with_root_classes(
            ".peitho-slide {\n  width:\n    var(--peitho-canvas-width, 1280px);\n}",
            ".code-images { width: var(--peitho-canvas-width, 1280px); }",
            &slots(&[("arch-1", &["slot-title"])]),
            &["code-images"],
        )
        .unwrap();

        assert!(css
            .as_str()
            .contains(".code-images { width: var(--peitho-canvas-width, 1280px); }"));
    }

    #[test]
    fn selector_commas_inside_strings_do_not_create_root_class_members() {
        let css = build_with_root_classes(
            ".peitho-slide { width: var(--peitho-canvas-width, 1280px); }",
            "[data-note=\",.code-images,\"] { width: 100%; }",
            &slots(&[("arch-1", &["slot-title"])]),
            &["code-images"],
        )
        .unwrap();

        assert!(css
            .as_str()
            .contains("[data-note=\",.code-images,\"] { width: 100%; }"));
    }

    #[test]
    fn selector_commas_inside_strings_do_not_create_peitho_slide_reference() {
        let err = build_with_root_classes(
            "[data-x=\",.peitho-slide,\"] { width: 999px; }",
            ".code-images { width: 999px; }",
            &slots(&[("arch-1", &["slot-title"])]),
            &["code-images"],
        )
        .unwrap_err();

        assert_eq!(
            err.help,
            "size the slide root on .peitho-slide instead (width: var(--peitho-canvas-width, 1280px)) and remove width from '.code-images'"
        );
    }

    #[test]
    fn ignores_media_block_with_quoted_closing_brace() {
        let css = build_with_root_classes(
            ".peitho-slide { height: var(--peitho-canvas-height, 720px); }",
            "@media print { .x::before { content: \"}\"; } .code-images { height: 100%; } }",
            &slots(&[("arch-1", &["slot-title"])]),
            &["code-images"],
        )
        .unwrap();

        assert!(css.as_str().contains("@media print"));
    }

    #[test]
    fn rejects_root_size_after_quoted_brace_in_declaration_value() {
        let err = build_with_root_classes(
            ".peitho-slide { width: var(--peitho-canvas-width, 1280px); }",
            ".code-images { background: url(\"a}b.png\"); width: 100%; }",
            &slots(&[("arch-1", &["slot-title"])]),
            &["code-images"],
        )
        .unwrap_err();

        assert_eq!(err.line, Some(1));
        assert!(err
            .to_string()
            .contains("root class '.code-images' sets width"));
    }

    #[test]
    fn url_function_open_brace_does_not_hide_later_root_size_violation() {
        let err = build_with_root_classes(
            ".peitho-slide { width: var(--peitho-canvas-width, 1280px); }",
            ".x { background: url(a{b.png); }\n.code-images { width: 100%; }",
            &slots(&[("arch-1", &["slot-title"])]),
            &["code-images"],
        )
        .unwrap_err();

        assert_eq!(err.line, Some(2));
        assert!(err
            .to_string()
            .contains("root class '.code-images' sets width"));
    }

    #[test]
    fn url_function_close_brace_does_not_hide_later_root_size_violation() {
        let err = build_with_root_classes(
            ".peitho-slide { width: var(--peitho-canvas-width, 1280px); }",
            ".x { background: url(a}b.png); }\n.code-images { width: 100%; }",
            &slots(&[("arch-1", &["slot-title"])]),
            &["code-images"],
        )
        .unwrap_err();

        assert_eq!(err.line, Some(2));
        assert!(err
            .to_string()
            .contains("root class '.code-images' sets width"));
    }

    #[test]
    fn paren_value_compares_after_nested_parentheses() {
        let css = build_with_root_classes(
            ".peitho-slide { width: calc((100% - 10px)); }",
            ".code-images { width: calc((100% - 10px)); }",
            &slots(&[("arch-1", &["slot-title"])]),
            &["code-images"],
        )
        .unwrap();

        assert!(css
            .as_str()
            .contains(".code-images { width: calc((100% - 10px)); }"));
    }

    #[test]
    fn compound_peitho_slide_reference_without_combinator_is_collected() {
        let css = build_with_root_classes(
            "section.peitho-slide { width: var(--peitho-canvas-width, 1280px); }",
            ".cover { width: var(--peitho-canvas-width, 1280px); }",
            &slots(&[("arch-1", &["slot-title"])]),
            &["cover"],
        )
        .unwrap();

        assert!(css
            .as_str()
            .contains(".cover { width: var(--peitho-canvas-width, 1280px); }"));
    }

    #[test]
    fn peitho_slide_reference_selector_ignores_whitespace_inside_attribute_string() {
        let css = build_with_root_classes(
            ".peitho-slide[data-x=\"a b\"] { width: var(--peitho-canvas-width, 1280px); }",
            ".cover { width: var(--peitho-canvas-width, 1280px); }",
            &slots(&[("arch-1", &["slot-title"])]),
            &["cover"],
        )
        .unwrap();

        assert!(css
            .as_str()
            .contains(".cover { width: var(--peitho-canvas-width, 1280px); }"));
    }

    #[test]
    fn peitho_slide_reference_with_combinator_is_not_collected() {
        let err = build_with_root_classes(
            ".wrap .peitho-slide { width: var(--peitho-canvas-width, 1280px); }",
            ".cover { width: var(--peitho-canvas-width, 1280px); }",
            &slots(&[("arch-1", &["slot-title"])]),
            &["cover"],
        )
        .unwrap_err();

        assert_eq!(
            err.help,
            "size the slide root on .peitho-slide instead (width: var(--peitho-canvas-width, 1280px)) and remove width from '.cover'"
        );
    }

    #[test]
    fn root_size_value_comparison_removes_all_whitespace() {
        let css = build_with_root_classes(
            ".peitho-slide { width: var(--peitho-canvas-width, 1280px); }",
            ".code-images { width: var(--peitho-canvas-width,1280px); }",
            &slots(&[("arch-1", &["slot-title"])]),
            &["code-images"],
        )
        .unwrap();

        assert!(css
            .as_str()
            .contains(".code-images { width: var(--peitho-canvas-width,1280px); }"));
    }

    #[test]
    fn ignores_custom_property_and_width_suffixed_property_on_root_class() {
        let css = build_with_root_classes(
            ".peitho-slide { width: var(--peitho-canvas-width, 1280px); }",
            ".code-images { --width: 100%; border-width: 4px; }",
            &slots(&[("arch-1", &["slot-title"])]),
            &["code-images"],
        )
        .unwrap();

        assert!(css.as_str().contains("--width: 100%"));
        assert!(css.as_str().contains("border-width: 4px"));
    }

    #[test]
    fn cross_file_last_peitho_slide_reference_value_allows_last_value() {
        let css = build_with_root_classes(
            ".peitho-slide { width: 111px; }",
            ".peitho-slide { width: 222px; }\n.code-images { width: 222px; }",
            &slots(&[("arch-1", &["slot-title"])]),
            &["code-images"],
        )
        .unwrap();

        assert!(css.as_str().contains(".code-images { width: 222px; }"));
    }

    #[test]
    fn cross_file_last_peitho_slide_reference_value_rejects_earlier_value() {
        let err = build_with_root_classes(
            ".peitho-slide { width: 111px; }",
            ".peitho-slide { width: 222px; }\n.code-images { width: 111px; }",
            &slots(&[("arch-1", &["slot-title"])]),
            &["code-images"],
        )
        .unwrap_err();

        assert_eq!(err.line, Some(2));
        assert_eq!(
            err.help,
            "remove width (.peitho-slide sizes the slide root) or match .peitho-slide's width (222px)"
        );
    }

    #[test]
    fn rejects_important_root_size_even_when_value_matches_reference() {
        let err = build_with_root_classes(
            ".peitho-slide { width: var(--peitho-canvas-width, 1280px); }",
            ".code-images { width: var(--peitho-canvas-width, 1280px) !important; }",
            &slots(&[("arch-1", &["slot-title"])]),
            &["code-images"],
        )
        .unwrap_err();

        assert_eq!(err.line, Some(1));
        assert_eq!(
            err.help,
            "remove width (.peitho-slide sizes the slide root) or match .peitho-slide's width (var(--peitho-canvas-width, 1280px))"
        );
    }

    #[test]
    fn rejects_unclosed_root_class_size_at_eof() {
        let err = build_with_root_classes(
            ".peitho-slide { width: 1280px; }",
            ".code-images { width: 100%",
            &slots(&[("arch-1", &["slot-title"])]),
            &["code-images"],
        )
        .unwrap_err();

        assert_eq!(err.line, Some(1));
        assert!(err
            .to_string()
            .contains("root class '.code-images' sets width"));
    }

    #[test]
    fn root_class_comment_stripping_keeps_declaration_line_number() {
        let err = build_with_root_classes(
            ".peitho-slide { width: var(--peitho-canvas-width, 1280px); }",
            "/* .code-images { width: 100%; }\n   still comment */\n.code-images {\n  width: 100%;\n}",
            &slots(&[("arch-1", &["slot-title"])]),
            &["code-images"],
        )
        .unwrap_err();

        assert_eq!(err.kind, ErrorKind::Theme);
        assert_eq!(err.line, Some(4));
        assert!(err.to_string().contains("overrides.css:"));
        assert_eq!(
            err.help,
            "remove width (.peitho-slide sizes the slide root) or match .peitho-slide's width (var(--peitho-canvas-width, 1280px))"
        );
    }

    #[test]
    fn comment_opener_inside_string_does_not_disable_root_size_lint() {
        let err = build_with_root_classes(
            ".peitho-slide { width: var(--peitho-canvas-width, 1280px); }",
            ".x::before { content: \"/*\"; }\n.code-images { width: 100%; }",
            &slots(&[("arch-1", &["slot-title"])]),
            &["code-images"],
        )
        .unwrap_err();

        assert_eq!(err.line, Some(2));
        assert!(err
            .to_string()
            .contains("root class '.code-images' sets width"));
    }

    #[test]
    fn comment_after_closed_string_still_strips_root_size_example() {
        let css = build_with_root_classes(
            ".peitho-slide { width: var(--peitho-canvas-width, 1280px); }",
            ".x::before { content: \"ok\"; }\n/* .code-images { width: 100%; } */\n.code-images { width: var(--peitho-canvas-width, 1280px); }",
            &slots(&[("arch-1", &["slot-title"])]),
            &["code-images"],
        )
        .unwrap();

        assert!(css
            .as_str()
            .contains(".code-images { width: var(--peitho-canvas-width, 1280px); }"));
    }

    #[test]
    fn compound_keyed_and_media_root_selectors_are_out_of_scope() {
        let css = build_with_root_classes(
            ".peitho-slide { width: var(--peitho-canvas-width, 1280px); height: var(--peitho-canvas-height, 720px); }",
            "section.code-images { width: 100%; }\n.code-images.active { width: 100%; }\n[data-slide-key=\"arch-1\"] .code-images { width: 100%; }\n@media print {\n  .code-images { height: 100%; }\n}\n.code-images { min-width: 100%; max-height: 100%; }",
            &slots(&[("arch-1", &["slot-title"])]),
            &["code-images"],
        )
        .unwrap();

        assert!(css.as_str().contains("@media print"));
        assert!(css.as_str().contains("min-width: 100%"));
    }
}
