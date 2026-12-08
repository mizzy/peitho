//! Project checked text styles and sparse derivation overrides into Keynote presets.

use std::{cell::RefCell, collections::BTreeMap};

use crate::pptx::{
    capture::{CaptureDiagnostic, DiagnosticKind},
    design::{
        Bullet, BulletStart, FontSize, ListLevel, NumberingScheme, TextAlignment, TextStyle,
        TextStyles,
    },
    layout::{
        FragmentOverrides, PageOverrides, ParagraphOverrides, ParagraphStyleOverrides,
        RunStyleOverrides, SlotGroup, SlotOverrides, TextContent,
    },
    measure::MeasurementLocation,
};

use super::{
    model::{
        Alignment, CharacterDelta, CharacterFill, CharacterFormatting, CharacterProperties, Color,
        Constituent, Finite, InvalidValue, ListFormatting, ListLabel, ListLevelProperties,
        ListNumberLabel, ListStringLabel, ListStyle, NumberDecoration, NumberFormat, NumberKind,
        Paragraph, ParagraphFormatting, ParagraphLineSpacing, ParagraphStyle, Property, RgbColor,
        Text, TextLayout, TextLine, TextRun,
    },
    package::{ParagraphPreset, PresetRef, Registrations, TextboxPreset},
};

// Measurement 1, Keynote 16, probes 42/48/49: U+2028 breaks only the line;
// LF and vertical tab start paragraphs and reapply space-before.
const KEYNOTE_LINE_BREAK: &str = "\u{2028}";

// Only break_before may produce U+2028; FF and NEL remain unmeasured separators.
const UNSUPPORTED_RUN_SEPARATORS: [char; 7] = [
    '\n', '\r', '\u{000B}', '\u{000C}', '\u{0085}', '\u{2028}', '\u{2029}',
];

pub(super) fn points_from_emu(value: impl Into<i64>) -> f64 {
    value.into() as f64 / 12700.0
}

fn alignment(value: TextAlignment) -> Alignment {
    match value {
        TextAlignment::Left => Alignment::Left,
        TextAlignment::Center => Alignment::Center,
        TextAlignment::Right => Alignment::Right,
        TextAlignment::Justify => Alignment::Justified,
    }
}

fn fill(color: crate::pptx::design::RgbColor) -> CharacterFill {
    CharacterFill {
        color: Color::Rgba(RgbColor::from_checked(color)),
    }
}

fn tracking(style: &TextStyle) -> Finite {
    Finite::tracking(style.letter_spacing, style.font_size)
}

/// Measurement 1: zero padding and top alignment keep the first line fixed.
/// TextFramePt supplies the matching mandatory geometry: natural height and
/// fixed width, preserving derivation's position, size and wrapping column.
fn measured_text_layout() -> TextLayout {
    TextLayout::measured()
}

pub(super) fn paragraph_style(style: &TextStyle) -> ParagraphStyle {
    let (left_indent, first_line_indent) = paragraph_preset_indents(style)
        .map_or((Property::Omitted, Property::Omitted), |(left, first)| {
            (left.into(), first.into())
        });
    ParagraphStyle {
        alignment: alignment(style.alignment).into(),
        character_properties: Some(CharacterProperties {
            // Measurement 1 confirmed retained families plus these face flags.
            font_name: style.fonts.latin.as_str().to_owned().into(),
            font_size: Finite::hundredths(style.font_size.get()).into(),
            bold: style.bold.into(),
            italic: style.italic.into(),
            character_fill: fill(style.color).into(),
            tracking: tracking(style).into(),
            ..CharacterProperties::default()
        }),
        line_spacing: ParagraphLineSpacing::exact(style.line_spacing).into(),
        space_before: Finite::hundredths(style.space_before.get()).into(),
        left_indent,
        first_line_indent,
        ..ParagraphStyle::default()
    }
}

fn difference<T: PartialEq>(actual: T, inherited: T) -> Property<T> {
    if actual == inherited {
        Property::Omitted
    } else {
        actual.into()
    }
}

fn character_difference(style: &TextStyle, base: &TextStyle) -> Option<CharacterProperties> {
    let properties = CharacterProperties {
        font_name: difference(style.fonts.latin.as_str(), base.fonts.latin.as_str())
            .map(str::to_owned),
        font_size: difference(style.font_size, base.font_size).map(|n| Finite::hundredths(n.get())),
        bold: difference(style.bold, base.bold),
        italic: difference(style.italic, base.italic),
        character_fill: difference(style.color, base.color).map(fill),
        tracking: difference(tracking(style), tracking(base)),
        ..CharacterProperties::default()
    };
    (!properties.is_empty()).then_some(properties)
}

/// Keynote's first-line indent is absolute, whereas derivation retains an offset.
/// Add checked integers before converting, including when only the margin differs.
fn first_line(left: impl Into<i64>, offset: i32) -> Finite {
    Finite::emu(left.into() + i64::from(offset))
}

fn level_difference(style: &TextStyle, base: &TextStyle) -> ParagraphStyle {
    let (left_indent, first_line_indent) = paragraph_preset_indents(style).map_or(
        (Property::Omitted, Property::Omitted),
        |(left, first)| {
            let (base_left, base_first) =
                paragraph_preset_indents(base).unwrap_or((Finite::emu(0), Finite::emu(0)));
            (difference(left, base_left), difference(first, base_first))
        },
    );
    ParagraphStyle {
        alignment: difference(style.alignment, base.alignment).map(alignment),
        character_properties: character_difference(style, base),
        line_spacing: difference(style.line_spacing, base.line_spacing)
            .map(ParagraphLineSpacing::exact),
        space_before: difference(style.space_before, base.space_before)
            .map(|n| Finite::hundredths(n.get())),
        left_indent,
        first_line_indent,
        ..ParagraphStyle::default()
    }
}

pub(super) struct TextPresets<'package> {
    pub textbox: PresetRef<'package, TextboxPreset>,
    paragraph: PresetRef<'package, ParagraphPreset>,
    defaults: TextDefaults,
    // Register levels on first use: contiguous derivation defaults can include
    // an unused intermediate level, which must not become an orphan preset.
    levels: RefCell<BTreeMap<u8, PresetRef<'package, ParagraphPreset>>>,
}

enum TextDefaults {
    Slot(TextStyles),
    Root(TextStyle),
}

impl TextDefaults {
    fn first(&self) -> &TextStyle {
        match self {
            Self::Slot(styles) => styles.first(),
            Self::Root(style) => style,
        }
    }

    fn style(&self, level: ListLevel) -> &TextStyle {
        match self {
            Self::Root(style) => style,
            Self::Slot(styles) => styles
                .levels()
                .find(|(candidate, _)| *candidate == level)
                .map(|(_, style)| style)
                .expect("sealed derivation carries every used placeholder text level"),
        }
    }
}

/// Minted only by one text box's preset set, never from an arbitrary handle.
pub(super) struct LevelPresets<'style, 'package> {
    style: &'style TextStyle,
    paragraph: PresetRef<'package, ParagraphPreset>,
    is_level: bool,
    // Native-marker children omit indents and can inherit a plain parent's
    // nonzero values. Compare paragraph deltas against that emitted chain.
    indents: (Finite, Finite),
}

impl<'package> LevelPresets<'_, 'package> {
    pub(super) fn paragraph(&self) -> PresetRef<'package, ParagraphPreset> {
        self.paragraph
    }
}

impl<'package> TextPresets<'package> {
    pub(super) fn register(package: &mut Registrations<'package>, styles: &TextStyles) -> Self {
        Self::new(package, TextDefaults::Slot(styles.clone()))
    }

    fn new(package: &mut Registrations<'package>, defaults: TextDefaults) -> Self {
        let paragraph = package.add_paragraph_preset(paragraph_style(defaults.first()));
        let textbox = package.add_textbox_preset(paragraph, measured_text_layout());
        Self {
            textbox,
            paragraph,
            defaults,
            levels: RefCell::default(),
        }
    }

    pub(super) fn root(package: &mut Registrations<'package>, style: &TextStyle) -> Self {
        Self::new(package, TextDefaults::Root(style.clone()))
    }

    fn level(
        &self,
        package: &mut Registrations<'package>,
        level: ListLevel,
    ) -> LevelPresets<'_, 'package> {
        let style = self.defaults.style(level);
        let TextDefaults::Slot(styles) = &self.defaults else {
            // Derivation compares every free paragraph against root_style,
            // regardless of its list level. There are no slot defaults here.
            return LevelPresets {
                style,
                paragraph: self.paragraph,
                is_level: false,
                indents: paragraph_preset_indents(style)
                    .unwrap_or((Finite::emu(0), Finite::emu(0))),
            };
        };
        if level == ListLevel::One {
            return LevelPresets {
                style,
                paragraph: self.paragraph,
                is_level: false,
                indents: paragraph_preset_indents(style)
                    .unwrap_or((Finite::emu(0), Finite::emu(0))),
            };
        }
        let mut levels = self.levels.borrow_mut();
        let preset = *levels.entry(level.number()).or_insert_with(|| {
            package.add_paragraph_preset_with_parent(
                self.paragraph,
                level_difference(style, styles.first()),
            )
        });
        LevelPresets {
            style,
            paragraph: preset,
            is_level: true,
            indents: paragraph_preset_indents(style)
                .or_else(|| paragraph_preset_indents(styles.first()))
                .unwrap_or((Finite::emu(0), Finite::emu(0))),
        }
    }

    fn list_style(
        &self,
        paragraph: &ParagraphOverrides,
        effective: &EffectiveList,
    ) -> Result<ListStyle, InvalidValue> {
        // Use only the derived defaults. Root-based free text has one default
        // at every level; a placeholder retains its complete derived level set.
        let mut levels = match &self.defaults {
            TextDefaults::Slot(styles) => styles
                .levels()
                .map(|(_, style)| {
                    list_level_properties(
                        style.bullet,
                        i64::from(style.indent.margin_left()),
                        style.indent.first_line(),
                        style.font_size,
                    )
                })
                .collect::<Result<Vec<_>, _>>()?,
            TextDefaults::Root(style) => vec![
                list_level_properties(
                    style.bullet,
                    i64::from(style.indent.margin_left()),
                    style.indent.first_line(),
                    style.font_size
                )?;
                usize::from(paragraph.level().number())
            ],
        };
        levels[usize::from(paragraph.level().number() - 1)] = list_level_properties(
            effective.bullet,
            effective.left,
            effective.first_line,
            effective.font_size,
        )?;
        Ok(ListStyle {
            levels,
            font_color: list_label_color(
                paragraph,
                self.defaults.style(paragraph.level()),
                effective.bullet,
            ),
        })
    }
}

struct ListIndentMapping {
    label_start: i64,
    text_gap: i64,
    paragraph: Option<(i64, i64)>,
}

/// The single unmeasured placement policy, all in retained EMU. Native labels
/// own horizontal placement; no-label styles keep ordinary paragraph indents.
/// None means the paragraph contributes no indent, including through a preset.
fn list_indent_mapping(bullet: Bullet, left: i64, first_line: i32) -> ListIndentMapping {
    if bullet == Bullet::None {
        ListIndentMapping {
            label_start: 0,
            text_gap: 0,
            paragraph: Some((left, left + i64::from(first_line))),
        }
    } else {
        ListIndentMapping {
            label_start: left + i64::from(first_line),
            text_gap: -i64::from(first_line),
            paragraph: None,
        }
    }
}

fn list_text_indent_ratio(gap_pt: f64, effective_font_size_pt: f64) -> f64 {
    gap_pt / effective_font_size_pt
}

fn paragraph_preset_indents(style: &TextStyle) -> Option<(Finite, Finite)> {
    let left = i64::from(style.indent.margin_left());
    let first_line = style.indent.first_line();
    // A marker-less default also serves ordinary, non-list paragraphs, whose
    // indent interpretation is already measured (Measurement 1).
    let indents = if style.bullet == Bullet::None {
        Some((left, left + i64::from(first_line)))
    } else {
        list_indent_mapping(style.bullet, left, first_line).paragraph
    };
    indents.map(|(left, first)| (Finite::emu(left), Finite::emu(first)))
}

fn list_number_format(scheme: NumberingScheme) -> NumberFormat {
    use NumberingScheme::*;
    let (kind, format, upper) = match scheme {
        DecimalPeriod => (NumberKind::Numeric, NumberDecoration::Decimal, false),
        DecimalParenRight => (NumberKind::Numeric, NumberDecoration::Paren, false),
        LowerAlphaPeriod => (NumberKind::Alpha, NumberDecoration::Decimal, false),
        UpperAlphaPeriod => (NumberKind::Alpha, NumberDecoration::Decimal, true),
        LowerRomanPeriod => (NumberKind::Roman, NumberDecoration::Decimal, false),
        UpperRomanPeriod => (NumberKind::Roman, NumberDecoration::Decimal, true),
    };
    NumberFormat {
        kind,
        format,
        upper,
    }
}

fn list_level_properties(
    bullet: Bullet,
    left: i64,
    first_line: i32,
    font_size: FontSize,
) -> Result<ListLevelProperties, InvalidValue> {
    let label = match bullet {
        Bullet::None => ListLabel::None,
        // No guessed label scale, font or vertical offset: keep schema defaults.
        Bullet::Character(character) => ListLabel::String(ListStringLabel {
            string: character.get().to_string(),
        }),
        Bullet::AutoNumber { scheme, .. } => ListLabel::Number(ListNumberLabel {
            number_format: list_number_format(scheme),
        }),
    };
    let indents = list_indent_mapping(bullet, left, first_line);
    Ok(ListLevelProperties {
        label,
        label_indent: Finite::list_indent(points_from_emu(indents.label_start))?,
        text_indent: Finite::list_indent(list_text_indent_ratio(
            points_from_emu(indents.text_gap),
            f64::from(font_size.get()) / 100.0,
        ))?,
    })
}

struct EffectiveList {
    bullet: Bullet,
    left: i64,
    first_line: i32,
    font_size: FontSize,
}

impl EffectiveList {
    fn new(paragraph: &ParagraphOverrides, base: &TextStyle) -> Self {
        let style = paragraph.style();
        Self {
            bullet: style.bullet().unwrap_or(base.bullet),
            left: style
                .margin_left()
                .map_or(i64::from(base.indent.margin_left()), |n| i64::from(n.get())),
            first_line: style
                .first_line()
                .map_or(base.indent.first_line(), |n| n.get()),
            font_size: effective_list_font_size(paragraph, base),
        }
    }
}

/// Resolve derivation's run-colour inheritance before writing the independent
/// label colour. Keynote labels did not follow a run's colour in the design
/// probe; omission would lose a first-run colour override. No label needs none.
fn list_label_color(
    paragraph: &ParagraphOverrides,
    base: &TextStyle,
    bullet: Bullet,
) -> Option<Color> {
    if bullet == Bullet::None {
        return None;
    }
    let color = paragraph
        .style()
        .bullet_color()
        .unwrap_or(base.bullet_color)
        .unwrap_or_else(|| {
            paragraph
                .runs()
                .first()
                .and_then(|run| run.style().color())
                .unwrap_or(base.color)
        });
    Some(Color::Rgba(RgbColor::from_checked(color)))
}

/// The first run supplies the marker's effective size when it overrides the
/// level default. This is the single size policy for the unmeasured list ratio.
fn effective_list_font_size(paragraph: &ParagraphOverrides, base: &TextStyle) -> FontSize {
    paragraph
        .runs()
        .first()
        .and_then(|r| r.style().font_size())
        .unwrap_or(base.font_size)
}

#[derive(Default)]
struct Numbering<'fragment> {
    levels: BTreeMap<u8, NumberingRun<'fragment>>,
}

struct NumberingRun<'fragment> {
    location: &'fragment MeasurementLocation,
    list: usize,
    scheme: NumberingScheme,
    seed: BulletStart,
    ordinal: u32,
}

impl<'fragment> Numbering<'fragment> {
    /// Decode the derived run seed, not the original Markdown or measured list.
    /// Any same-level interruption resets; a deeper paragraph leaves its parent.
    fn ordinal(
        &mut self,
        location: &'fragment MeasurementLocation,
        paragraph: &ParagraphOverrides,
        bullet: Bullet,
    ) -> Result<Option<u32>, &'static str> {
        let level = paragraph.level().number();
        self.levels.retain(|&depth, _| depth <= level);
        let previous = self.levels.remove(&level);
        let Bullet::AutoNumber {
            scheme,
            start_at: seed,
        } = bullet
        else {
            return Ok(None);
        };
        let list = paragraph
            .list()
            .ok_or("native numbering without a derived list decision")?
            .id();
        let ordinal = match previous.filter(|run| {
            run.location == location && run.list == list && run.scheme == scheme && run.seed == seed
        }) {
            Some(run) => run
                .ordinal
                .checked_add(1)
                .ok_or("list ordinal exceeds Keynote's u32 range")?,
            None => u32::from(seed.get()),
        };
        self.levels.insert(
            level,
            NumberingRun {
                location,
                list,
                scheme,
                seed,
                ordinal,
            },
        );
        Ok(Some(ordinal))
    }
}

fn paragraph_overrides(style: &ParagraphStyleOverrides, base: &TextStyle) -> ParagraphStyle {
    let mut properties = ParagraphStyle {
        alignment: style.alignment().map(alignment).into(),
        line_spacing: style.line_spacing().map(ParagraphLineSpacing::exact).into(),
        // Measurement 1: Keynote ignores space-before on the first paragraph.
        // Preserve derivation's normalized spacing and all explicit zeros.
        space_before: style
            .space_before()
            .map(|n| Finite::hundredths(n.get()))
            .into(),
        left_indent: style.margin_left().map(|n| Finite::emu(n.get())).into(),
        right_indent: style.margin_right().map(|n| Finite::emu(n.get())).into(),
        ..ParagraphStyle::default()
    };
    if style.margin_left().is_some() || style.first_line().is_some() {
        properties.first_line_indent = first_line(
            style
                .margin_left()
                .map_or(base.indent.margin_left(), |n| n.get()),
            style
                .first_line()
                .map_or(base.indent.first_line(), |n| n.get()),
        )
        .into();
    }
    properties
}

fn run_overrides(style: &RunStyleOverrides, base: &TextStyle) -> Option<CharacterDelta> {
    let mut properties = CharacterProperties {
        font_name: style.latin().map(|name| name.as_str().to_owned()).into(),
        font_size: style
            .font_size()
            .map(|n| Finite::hundredths(n.get()))
            .into(),
        bold: style.bold().into(),
        italic: style.italic().into(),
        character_fill: style.color().map(fill).into(),
        strikethrough: style.strike().then_some(TextLine::Single).into(),
        underline: style.underline().then_some(TextLine::Single).into(),
        baseline_shift: style
            .baseline_shift()
            .map(|shift| Finite::baseline(shift, style.font_size().unwrap_or(base.font_size)))
            .into(),
        background_color: style
            .highlight()
            .map(|color| Color::Rgba(RgbColor::from_checked(color)))
            .into(),
        ..CharacterProperties::default()
    };
    let letter_spacing = style.letter_spacing().unwrap_or(base.letter_spacing);
    let font_size = style.font_size().unwrap_or(base.font_size);
    // Checked absolute spacing can differ while the emitted em ratio stays
    // inherited, for example 1 pt / 24 pt and 1.5 pt / 36 pt.
    properties.tracking = difference(Finite::tracking(letter_spacing, font_size), tracking(base));
    CharacterDelta::new(properties)
}

#[derive(Debug)]
pub(super) struct UnsupportedContent {
    pub location: crate::pptx::measure::MeasurementLocation,
    pub content: &'static str,
}

/// Check paragraph and run properties for the text group being emitted.
/// The sealed types have private fields: list every new text accessor here.
/// Page-wide fragment paint and code checks belong to audit_page.
fn ensure_supported(
    presets: &TextPresets<'_>,
    fragments: &[FragmentOverrides<TextContent>],
) -> Result<(), UnsupportedContent> {
    use crate::pptx::design::FontPair;
    for fragment in fragments {
        let reject = |content| UnsupportedContent {
            location: fragment.location().clone(),
            content,
        };
        for paragraph in fragment.content().paragraphs() {
            let defaults = presets.defaults.style(paragraph.level());
            // Public layout defaults allow exhaustive destructuring, so a new
            // field here requires a deliberate decision at compile time.
            let TextStyle {
                font_size: _,
                letter_spacing: _,
                color: _,
                bold: _,
                italic: _,
                fonts,
                alignment: _,
                line_spacing: _,
                space_before: _,
                indent: _,
                bullet: _,
                bullet_color: _,
            } = defaults;
            let FontPair { latin, east_asian } = fonts;
            // Paragraph geometry accessors need no audit here: paragraph_overrides emits them.
            if latin != east_asian {
                return Err(reject(
                    "distinct Latin/East Asian font families (Issue #867)",
                ));
            }
            for run in paragraph.runs() {
                let style = run.style();
                // Text, break counts and supported style accessors need no audit: emit/run_overrides consume them.
                for (present, content) in [
                    (
                        run.text().contains(UNSUPPORTED_RUN_SEPARATORS),
                        "paragraph breaks or literal line separators in run text",
                    ),
                    (run.link().is_some(), "links (task 8)"),
                    (
                        style.east_asian().unwrap_or(east_asian) != style.latin().unwrap_or(latin),
                        "distinct Latin/East Asian font overrides (Issue #867)",
                    ),
                ] {
                    if present {
                        return Err(reject(content));
                    }
                }
            }
        }
    }
    Ok(())
}

/// A page whose every fragment passed the paint/code audit, including groups
/// that a content emitter can skip. Only audit_page can construct this wrapper.
pub(super) struct AuditedPage<'page, I> {
    page: &'page PageOverrides<I>,
    shapes: Vec<super::model::PaintShape>,
}

/// Minted only by an audited page's group iterator; callers cannot substitute
/// a fragment slice from a different, unaudited group at text emission.
pub(super) struct AuditedGroup<'page, I> {
    group: &'page SlotGroup<ParagraphOverrides, I>,
}

pub(super) fn audit_page<I>(
    page: &PageOverrides<I>,
) -> Result<AuditedPage<'_, I>, UnsupportedContent> {
    let mut shapes = Vec::new();
    for slot in page.slots() {
        for group in slot.groups() {
            for fragment in group.text_fragments() {
                super::slide::fragment_shapes(fragment, &mut shapes)?;
            }
            if let Some(fragment) = group.content_fragment() {
                super::slide::fragment_shapes(fragment, &mut shapes)?;
            }
        }
    }
    Ok(AuditedPage { page, shapes })
}

impl<'page, I> AuditedPage<'page, I> {
    /// Consuming this audit is the only route to its groups. Paint is already
    /// behind all content when the first group becomes available to the emitter.
    pub(super) fn into_groups(
        self,
        slide: &mut super::package::SlideWriter<'_, '_>,
    ) -> impl Iterator<Item = (&'page SlotOverrides<I>, AuditedGroup<'page, I>)> {
        slide.prepend_paint(self.shapes);
        self.page.slots().iter().flat_map(|slot| {
            slot.groups()
                .iter()
                .map(move |group| (slot, AuditedGroup { group }))
        })
    }
}

impl<I> AuditedGroup<'_, I> {
    pub(super) fn group(&self) -> &SlotGroup<ParagraphOverrides, I> {
        self.group
    }
}

pub(super) fn emit<'package, I>(
    package: &mut Registrations<'package>,
    presets: &TextPresets<'package>,
    group: &AuditedGroup<'_, I>,
    diagnostics: &mut Vec<CaptureDiagnostic>,
) -> Result<Text<'package>, UnsupportedContent> {
    let fragments = group.group.text_fragments();
    ensure_supported(presets, fragments)?;
    let mut numbering = Numbering::default();
    let mut in_list = false;
    let mut paragraphs = Vec::new();
    for fragment in fragments {
        for paragraph in fragment.content().paragraphs() {
            let reject = |content| UnsupportedContent {
                location: fragment.location().clone(),
                content,
            };
            if let Some(list) = paragraph.list().filter(|list| list.clamped()) {
                diagnostics.push(CaptureDiagnostic {
                    location: fragment.location().clone(),
                    kind: DiagnosticKind::ListLevelClamped { list: list.id() },
                });
            }
            // AdjacentOrderedLists describes PowerPoint's merging of equal
            // seeds. Explicit Keynote ordinals do not justify that warning.
            let level = presets.level(package, paragraph.level());
            let effective = EffectiveList::new(paragraph, level.style);
            let ordinal = numbering
                .ordinal(fragment.location(), paragraph, effective.bullet)
                .map_err(reject)?;
            let is_list = paragraph.list().is_some() || effective.bullet != Bullet::None;
            let list = if is_list || in_list || paragraph.style().bullet() == Some(Bullet::None) {
                let list_style = presets
                    .list_style(paragraph, &effective)
                    .map_err(|_| reject("list indent outside Keynote's nonnegative range"))?;
                Some(ListFormatting::new(
                    package.add_list_preset(list_style),
                    paragraph.level(),
                    ordinal,
                ))
            } else {
                None
            };
            in_list = is_list;
            let mut properties = paragraph_overrides(paragraph.style(), level.style);
            if list.is_some() || level.style.bullet != Bullet::None {
                let (left, first) =
                    list_indent_mapping(effective.bullet, effective.left, effective.first_line)
                        .paragraph
                        .unwrap_or((0, 0));
                let (base_left, base_first) = level.indents;
                // Compare with emitted preset indents, rather than raw marker
                // columns. Explicit zeros clear an inherited plain indent.
                properties.left_indent = difference(Finite::emu(left), base_left);
                properties.first_line_indent = difference(Finite::emu(first), base_first);
            }
            let style = (list.is_some() || level.is_level || !properties.is_empty())
                .then(|| ParagraphFormatting::with_level(&level, properties));
            let contents = paragraph
                .runs()
                .iter()
                .flat_map(|run| {
                    let breaks = (run.break_before() > 0).then(|| {
                        Constituent::Run(TextRun {
                            string: KEYNOTE_LINE_BREAK.repeat(run.break_before()),
                            style: None,
                        })
                    });
                    let text = Constituent::Run(TextRun {
                        string: run.text().to_owned(),
                        style: run_overrides(run.style(), level.style).map(|delta| {
                            CharacterFormatting::new(package.add_character_preset(delta))
                        }),
                    });
                    breaks.into_iter().chain(std::iter::once(text))
                })
                .collect();
            paragraphs.push(Paragraph {
                contents,
                style,
                list,
            });
        }
    }
    Ok(Text::new(presets.textbox, paragraphs))
}

#[cfg(test)]
mod tests {
    use super::super::package::Package;
    use super::*;
    use crate::pptx::design::{
        BulletCharacter, FontPair, FontSize, LetterSpacing, LineSpacing, ParagraphIndent,
        TextSpacing, Typeface,
    };

    fn base_style() -> TextStyle {
        TextStyle {
            font_size: FontSize::new(2400).unwrap(),
            letter_spacing: LetterSpacing::new(0).unwrap(),
            color: crate::pptx::design::RgbColor::new(17, 34, 51),
            bold: false,
            italic: false,
            fonts: FontPair {
                latin: Typeface::new("Helvetica").unwrap(),
                east_asian: Typeface::new("Helvetica").unwrap(),
            },
            alignment: TextAlignment::Left,
            line_spacing: LineSpacing::new(3000).unwrap(),
            space_before: TextSpacing::new(0).unwrap(),
            indent: ParagraphIndent::default(),
            bullet: Bullet::None,
            bullet_color: None,
        }
    }

    #[test]
    fn keyx_text_cannot_fill_another_presets_placeholder() {
        use super::super::model::{FramePt, SizePt};
        Package::build(SizePt::new(960.0, 540.0).unwrap(), |mut package| {
            let first = TextPresets::root(package.registrations(), &base_style());
            let second = TextPresets::root(package.registrations(), &base_style());
            let layout = package.add_layout("binding").unwrap();
            let placeholder = package
                .add_title_placeholder(
                    layout,
                    second.textbox,
                    FramePt::new(54.0, 48.0, 852.0, 44.0).unwrap(),
                )
                .unwrap();
            let wrong = Text::new(first.textbox, Vec::new());
            let right = Text::new(second.textbox, Vec::new());
            let mut slide = package.add_slide(layout).unwrap();
            let error = slide
                .fill_text_at(placeholder, None, wrong)
                .expect_err("accepted text built with another slot's presets");
            assert!(matches!(
                error,
                super::super::package::PackageError::MismatchedTextPreset
            ));
            assert!(error.to_string().contains("preset"), "{error}");
            slide.fill_text_at(placeholder, None, right).unwrap();
        });
    }

    #[test]
    fn keyx_native_marker_levels_leave_indents_to_the_list_style() {
        let base = base_style();
        let mut deeper = base.clone();
        deeper.font_size = FontSize::new(1800).unwrap();
        deeper.indent = ParagraphIndent::new(18 * 12700, -12 * 12700).unwrap();
        let plain = serde_json::to_value(level_difference(&deeper, &base)).unwrap();
        assert_eq!(plain["first_line_indent"], 6.0);

        deeper.bullet = Bullet::Character(BulletCharacter::new('•').unwrap());
        let delta = serde_json::to_value(level_difference(&deeper, &base)).unwrap();
        assert_eq!(
            delta,
            serde_json::json!({"character_properties":{"font_size":18.0}})
        );
        let preset = serde_json::to_value(paragraph_style(&deeper)).unwrap();
        assert!(preset.get("left_indent").is_none());
        assert!(preset.get("first_line_indent").is_none());
    }

    #[test]
    fn keyx_markerless_level_compares_against_the_emitted_parent_indents() {
        let mut native = base_style();
        native.bullet = Bullet::Character(BulletCharacter::new('•').unwrap());
        native.indent = ParagraphIndent::new(18 * 12700, -12 * 12700).unwrap();
        let mut plain = native.clone();
        plain.bullet = Bullet::None;
        plain.indent = ParagraphIndent::new(18 * 12700, 0).unwrap();
        let delta = serde_json::to_value(level_difference(&plain, &native)).unwrap();
        assert_eq!(delta["left_indent"], 18.0);
        assert_eq!(delta["first_line_indent"], 18.0);
    }

    #[test]
    fn keyx_list_indents_use_points_and_font_ratios() {
        assert_eq!(list_text_indent_ratio(25.5, 22.0), 25.5 / 22.0);
        let bullet = Bullet::Character(BulletCharacter::new('•').unwrap());
        let level = list_level_properties(
            bullet,
            42 * 12700,
            -24 * 12700,
            FontSize::new(2400).unwrap(),
        )
        .unwrap();
        assert_eq!(
            serde_json::to_value(level).unwrap(),
            serde_json::json!({
                "label":{"string":{"string":"•"}},"label_indent":18.0,"text_indent":1.0
            })
        );
        assert!(list_level_properties(bullet, 0, -12700, FontSize::new(2400).unwrap()).is_err());
        assert!(list_level_properties(bullet, 0, 12700, FontSize::new(2400).unwrap()).is_err());
        assert_eq!(
            serde_json::to_value(
                list_level_properties(Bullet::None, 42 * 12700, 0, FontSize::new(2400).unwrap())
                    .unwrap()
            )
            .unwrap(),
            serde_json::json!({
                "label":"none","label_indent":0.0,"text_indent":0.0
            })
        );
    }

    #[test]
    fn keyx_number_formats_exhaust_the_derived_schemes() {
        use NumberingScheme::*;
        for (scheme, kind, format, upper) in [
            (DecimalPeriod, "numeric", "decimal", false),
            (DecimalParenRight, "numeric", "paren", false),
            (LowerAlphaPeriod, "alpha", "decimal", false),
            (UpperAlphaPeriod, "alpha", "decimal", true),
            (LowerRomanPeriod, "roman", "decimal", false),
            (UpperRomanPeriod, "roman", "decimal", true),
        ] {
            assert_eq!(
                serde_json::to_value(list_number_format(scheme)).unwrap(),
                serde_json::json!({"kind":kind,"format":format,"upper":upper})
            );
        }
    }

    #[test]
    fn keyx_text_units_use_checked_integers() {
        assert_eq!(points_from_emu(12700), 1.0);
        assert_eq!(
            serde_json::to_value(Finite::hundredths(4200)).unwrap(),
            serde_json::json!(42.0)
        );
        assert_eq!(points_from_emu(-12700), -1.0);
        assert_eq!(
            serde_json::to_value(first_line(25400, -12700)).unwrap(),
            serde_json::json!(1.0)
        );
    }
}
