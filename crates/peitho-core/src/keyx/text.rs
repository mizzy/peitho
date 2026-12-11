//! Project checked text styles and sparse derivation overrides into Keynote presets.

mod runs;

use runs::EffectiveFonts;
pub(super) use runs::RunContents;

use serde::Serialize;
use std::{cell::RefCell, collections::BTreeMap, fmt, num::NonZeroU32};

use crate::export::measured::{
    capture::{CaptureDiagnostic, DiagnosticKind},
    design::{Bullet, FontSize, ListLevel, NumberingScheme, TextAlignment, TextStyle, TextStyles},
    layout::{
        PageNumberContent, PageNumberOverrides, PageOverrides, ParagraphOverrides,
        ParagraphStyleOverrides, RunOverrides, RunStyleOverrides, SlotGroup, SlotOverrides,
    },
    measure::MeasurementLocation,
};

use super::{
    diagnostic::AutomaticNumberingLostReason,
    model::{
        Alignment, CharacterFill, CharacterProperties, Color, Finite, FramePt, InvalidValue,
        ListLabel, ListLevelProperties, ListNumberLabel, ListStringLabel, ListStyle, NoteParagraph,
        NumberDecoration, NumberFormat, NumberKind, Paragraph, ParagraphLineSpacing,
        ParagraphStyle, Property, RgbColor, SlideNumber, Text, TextLayout, TextLine,
    },
    package::{ListPreset, ParagraphPreset, PresetRef, Registrations, TextboxPreset},
};

// Measurement 1, Keynote 16, probes 42/48/49: U+2028 breaks only the line;
// LF and vertical tab start paragraphs and reapply space-before.
const KEYNOTE_LINE_BREAK: &str = "\u{2028}";

// peitho rejects these seven characters inside content runs and reserves U+2028
// for counted break_before. Only LF, VT and U+2028 have measured break behavior;
// unstyled notes split at all seven as peitho's own separator policy.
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

fn fill(color: crate::export::measured::design::RgbColor) -> CharacterFill {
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
    let (left_indent, first_line_indent) = ResolvedList::from_style(style).paragraph_indents();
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
        left_indent: left_indent.into(),
        first_line_indent: first_line_indent.into(),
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
    let (left, first) = ResolvedList::from_style(style).paragraph_indents();
    let (base_left, base_first) = ResolvedList::from_style(base).paragraph_indents();
    ParagraphStyle {
        alignment: difference(style.alignment, base.alignment).map(alignment),
        character_properties: character_difference(style, base),
        line_spacing: difference(style.line_spacing, base.line_spacing)
            .map(ParagraphLineSpacing::exact),
        space_before: difference(style.space_before, base.space_before)
            .map(|n| Finite::hundredths(n.get())),
        left_indent: difference(left, base_left),
        first_line_indent: difference(first, base_first),
        ..ParagraphStyle::default()
    }
}

pub(super) struct TextPresets<'package> {
    textbox: RefCell<Option<PresetRef<'package, TextboxPreset>>>,
    paragraph: PresetRef<'package, ParagraphPreset>,
    defaults: TextDefaults,
    // Register levels on first use: contiguous derivation defaults can include
    // an unused intermediate level, which must not become an orphan preset.
    levels: RefCell<BTreeMap<u8, PresetRef<'package, ParagraphPreset>>>,
}

/// Independent of every slot and root text style; registered only for notes.
pub(super) struct NotePresets<'package> {
    list: PresetRef<'package, ListPreset>,
}

impl<'package> NotePresets<'package> {
    pub(super) fn register(package: &mut Registrations<'package>) -> Self {
        Self {
            list: package.add_list_preset(ListStyle {
                levels: vec![ListLevelProperties {
                    label: ListLabel::None,
                    label_indent: Finite::hundredths(0),
                    text_indent: Finite::hundredths(0),
                }],
                font_color: None,
            }),
        }
    }

    pub(super) fn list(&self) -> PresetRef<'package, ListPreset> {
        self.list
    }
}

/// Constructible only by the notes emitter, after splitting audited separators.
#[derive(Serialize)]
pub(super) struct Note<'package> {
    paragraphs: Vec<NoteParagraph<'package>>,
}

#[cfg(feature = "keyx-test-support")]
impl Note<'_> {
    pub(super) fn without_paragraphs_for_probe(mut self) -> Self {
        self.paragraphs.clear();
        self
    }
}

pub(super) fn emit_note<'package>(
    package: &mut Registrations<'package>,
    presets: &mut Option<NotePresets<'package>>,
    note: &str,
) -> Note<'package> {
    let presets = presets.get_or_insert_with(|| NotePresets::register(package));
    let mut paragraphs = Vec::new();
    for line in crate::notes::paragraphs(note) {
        // Notes carry no paragraph style, so every separator can become a
        // paragraph boundary without losing formatting. str::split retains
        // leading, adjacent and trailing empty paragraphs.
        for text in line.split(UNSUPPORTED_RUN_SEPARATORS) {
            paragraphs.push(NoteParagraph::new(presets, RunContents::speaker_note(text)));
        }
    }
    Note { paragraphs }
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
    pub(super) is_level: bool,
}

impl<'package> LevelPresets<'_, 'package> {
    pub(super) fn paragraph(&self) -> PresetRef<'package, ParagraphPreset> {
        self.paragraph
    }

    pub(super) fn paragraph_indents(&self) -> (Finite, Finite) {
        ResolvedList::from_style(self.style).paragraph_indents()
    }
}

impl<'package> TextPresets<'package> {
    pub(super) fn prompt(
        &self,
        package: &mut Registrations<'package>,
        prompt: &str,
    ) -> Result<Text<'package>, InvalidValue> {
        audit_string(prompt).map_err(|_| {
            InvalidValue::new("paragraph breaks or literal line separators in prompt text")
        })?;
        let contents = RunContents::styled(
            package,
            prompt,
            EffectiveFonts::base(&self.defaults.first().fonts),
            CharacterProperties::default(),
            None,
        );
        Ok(Text::from_layout_prompt(self.textbox(package), contents))
    }

    pub(super) fn register(package: &mut Registrations<'package>, styles: &TextStyles) -> Self {
        Self::new(package, TextDefaults::Slot(styles.clone()))
    }

    fn new(package: &mut Registrations<'package>, defaults: TextDefaults) -> Self {
        let paragraph = package.add_paragraph_preset(paragraph_style(defaults.first()));
        let textbox = package.add_textbox_preset(paragraph, measured_text_layout());
        Self {
            textbox: RefCell::new(Some(textbox)),
            paragraph,
            defaults,
            levels: RefCell::default(),
        }
    }

    pub(super) fn root(package: &mut Registrations<'package>, style: &TextStyle) -> Self {
        Self::new(package, TextDefaults::Root(style.clone()))
    }

    pub(super) fn cells(package: &mut Registrations<'package>, style: &TextStyle) -> Self {
        Self {
            paragraph: package.add_paragraph_preset(paragraph_style(style)),
            textbox: RefCell::new(None),
            defaults: TextDefaults::Root(style.clone()),
            levels: RefCell::default(),
        }
    }

    pub(super) fn textbox(
        &self,
        package: &mut Registrations<'package>,
    ) -> PresetRef<'package, TextboxPreset> {
        *self.textbox.borrow_mut().get_or_insert_with(|| {
            package.add_textbox_preset(self.paragraph, measured_text_layout())
        })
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
            };
        };
        if level == ListLevel::One {
            return LevelPresets {
                style,
                paragraph: self.paragraph,
                is_level: false,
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
        }
    }

    fn list_style(
        &self,
        paragraph: &ParagraphOverrides,
        effective: ResolvedList,
        in_list: bool,
    ) -> ListStylePlan {
        // Root presets repeat the root default through the active paragraph's
        // level; placeholders retain their complete derived level set.
        let mut levels: Vec<_> = match &self.defaults {
            TextDefaults::Slot(styles) => styles
                .levels()
                .map(|(_, style)| ResolvedList::from_style(style))
                .collect(),
            TextDefaults::Root(style) => {
                vec![ResolvedList::from_style(style); usize::from(paragraph.level().number())]
            }
        };
        let font_color = effective
            .has_label()
            .then(|| list_label_color(paragraph, self.defaults.style(paragraph.level())));
        let forced_terminator = !effective.has_label()
            && (paragraph.list().is_some()
                || in_list
                || paragraph.style().bullet() == Some(Bullet::None));
        levels[usize::from(paragraph.level().number() - 1)] = effective;
        ListStylePlan {
            levels,
            level: paragraph.level(),
            font_color,
            forced_terminator,
        }
    }
}

#[derive(Clone)]
struct NativeListPlacement {
    label_start: i64,
    text_gap: i64,
    paragraph_font_size: FontSize,
}

impl NativeListPlacement {
    fn properties(&self, label: ListLabel) -> Result<ListLevelProperties, InvalidValue> {
        Ok(ListLevelProperties {
            label,
            label_indent: Finite::list_indent(points_from_emu(self.label_start))?,
            text_indent: Finite::list_indent(list_text_indent_ratio(
                points_from_emu(self.text_gap),
                f64::from(self.paragraph_font_size.get()) / 100.0,
            ))?,
        })
    }
}

fn list_text_indent_ratio(gap_pt: f64, paragraph_font_size_pt: f64) -> f64 {
    gap_pt / paragraph_font_size_pt
}

pub(super) fn list_number_format(scheme: NumberingScheme) -> NumberFormat {
    use NumberingScheme::*;
    let (kind, format, upper) = match scheme {
        DecimalPeriod => (NumberKind::Numeric, NumberDecoration::Decimal, false),
        // Exhaustive variant outside derivation's marker vocabulary; probe 83.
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

/// Task 7 probes 70–72 and 80–82 measured additive paragraph/list indents and
/// font-relative text gaps. Only no-label items carry paragraph indents.
/// Issue #898, measured in Keynote 16.0 on 2026-12-10: omit list_start only
/// when the same written level, preset and scheme count on to the computed
/// ordinal. Count-on across unlabelled paragraphs and deeper items was measured
/// at level 0 and at nested level 1. Unmeasured continuations keep an explicit
/// start; ordinal computation stays independent.
#[derive(Clone)]
enum ResolvedList {
    NoLabel {
        left: Finite,
        first_line: Finite,
    },
    Bullet {
        label: ListStringLabel,
        placement: NativeListPlacement,
    },
    Number {
        scheme: NumberingScheme,
        ordinal: NonZeroU32,
        placement: NativeListPlacement,
    },
}

impl ResolvedList {
    fn from_properties(bullet: Bullet, left: i64, offset: i32, size: FontSize) -> Self {
        let placement = NativeListPlacement {
            label_start: left + i64::from(offset),
            text_gap: -i64::from(offset),
            paragraph_font_size: size,
        };
        match bullet {
            Bullet::None => Self::NoLabel {
                left: Finite::emu(left),
                first_line: first_line(left, offset),
            },
            // Keep schema defaults for label scale, font and vertical offset.
            Bullet::Character(character) => Self::Bullet {
                // Derivation yields only •, ◦, ▪; native_bullets_are_not_east_asian pins their classification.
                label: ListStringLabel {
                    string: character.get().to_string(),
                },
                placement,
            },
            Bullet::AutoNumber { scheme, start_at } => Self::Number {
                scheme,
                ordinal: NonZeroU32::new(u32::from(start_at.get())).expect("positive list seed"),
                placement,
            },
        }
    }

    fn from_style(style: &TextStyle) -> Self {
        Self::from_properties(
            style.bullet,
            i64::from(style.indent.margin_left()),
            style.indent.first_line(),
            paragraph_style_font_size(style),
        )
    }

    fn new(
        paragraph: &ParagraphOverrides,
        base: &TextStyle,
        location: &MeasurementLocation,
        numbering: &mut Numbering,
    ) -> Result<Self, &'static str> {
        let style = paragraph.style();
        let mut resolved = Self::from_properties(
            style.bullet().unwrap_or(base.bullet),
            style
                .margin_left()
                .map_or(i64::from(base.indent.margin_left()), |n| i64::from(n.get())),
            style
                .first_line()
                .map_or(base.indent.first_line(), |n| n.get()),
            paragraph_style_font_size(base),
        );
        match &mut resolved {
            Self::Number {
                scheme, ordinal, ..
            } => *ordinal = numbering.ordinal(location, paragraph, *scheme, *ordinal)?,
            Self::NoLabel { .. } | Self::Bullet { .. } => numbering.interrupt(paragraph),
        }
        Ok(resolved)
    }

    fn has_label(&self) -> bool {
        !matches!(self, Self::NoLabel { .. })
    }

    fn paragraph_indents(&self) -> (Finite, Finite) {
        match self {
            Self::NoLabel { left, first_line } => (*left, *first_line),
            Self::Bullet { .. } | Self::Number { .. } => (Finite::emu(0), Finite::emu(0)),
        }
    }

    fn properties(&self) -> Result<ListLevelProperties, InvalidValue> {
        match self {
            Self::NoLabel { .. } => Ok(ListLevelProperties {
                label: ListLabel::None,
                label_indent: Finite::emu(0),
                text_indent: Finite::emu(0),
            }),
            Self::Bullet { label, placement } => {
                placement.properties(ListLabel::String(label.clone()))
            }
            Self::Number {
                scheme, placement, ..
            } => placement.properties(ListLabel::Number(ListNumberLabel {
                number_format: list_number_format(*scheme),
            })),
        }
    }

    /// Independent votes can produce an unrepresentable derived default. An
    /// unused level only affects later re-levelling in Keynote, so omit its
    /// label and indents rather than reject the paragraph's valid active level.
    fn unused_properties(&self) -> ListLevelProperties {
        self.properties().unwrap_or(ListLevelProperties {
            label: ListLabel::None,
            label_indent: Finite::emu(0),
            text_indent: Finite::emu(0),
        })
    }
}

/// Resolve the active level together with every level of the written preset
/// before Numbering decides whether Keynote can count on from its last item.
struct ListStylePlan {
    levels: Vec<ResolvedList>,
    level: ListLevel,
    font_color: Option<Color>,
    forced_terminator: bool,
}

impl ListStylePlan {
    fn current(&self) -> &ResolvedList {
        &self.levels[usize::from(self.level.number() - 1)]
    }

    pub(super) fn paragraph_indents(&self) -> (Finite, Finite) {
        self.current().paragraph_indents()
    }

    pub(super) fn level(&self) -> u8 {
        self.level.number() - 1
    }

    pub(super) fn selects_list(&self) -> bool {
        self.forced_terminator || self.current().has_label()
    }

    pub(super) fn properties(&self) -> Result<ListStyle, ListStyleError> {
        Ok(ListStyle {
            levels: self
                .levels
                .iter()
                .enumerate()
                .map(|(index, item)| {
                    if index == usize::from(self.level()) {
                        item.properties().map_err(|source| ListStyleError {
                            level: index + 1,
                            source,
                        })
                    } else {
                        Ok(item.unused_properties())
                    }
                })
                .collect::<Result<_, _>>()?,
            font_color: self.font_color.clone(),
        })
    }
}

/// Only Numbering::plan constructs this decision, retaining the computed
/// ordinal even when Keynote can count on without a written list_start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct ListStart {
    ordinal: NonZeroU32,
    counts_on: bool,
}

impl ListStart {
    pub(super) fn written(self) -> Option<NonZeroU32> {
        (!self.counts_on).then_some(self.ordinal())
    }

    pub(super) fn ordinal(self) -> NonZeroU32 {
        self.ordinal
    }
}

pub(super) struct PlannedList<'package> {
    preset: PresetRef<'package, ListPreset>,
    level: u8,
    start: Option<ListStart>,
}

impl<'package> PlannedList<'package> {
    pub(super) fn preset(&self) -> PresetRef<'package, ListPreset> {
        self.preset
    }

    pub(super) fn level(&self) -> u8 {
        self.level
    }

    pub(super) fn start(&self) -> Option<ListStart> {
        self.start
    }
}

/// Numbering seals the written preset, start decision and indents together.
pub(super) struct ListPlan<'package> {
    indents: (Finite, Finite),
    list: Option<PlannedList<'package>>,
}

impl<'package> ListPlan<'package> {
    pub(super) fn paragraph_indents(&self) -> (Finite, Finite) {
        self.indents
    }

    pub(super) fn list(&self) -> Option<&PlannedList<'package>> {
        self.list.as_ref()
    }
}

#[derive(Debug)]
pub(super) struct ListStyleError {
    level: usize,
    source: InvalidValue,
}

impl fmt::Display for ListStyleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "native lists with a negative label column or text gap at list-style level {} ({})",
            self.level, self.source
        )
    }
}

/// Resolve derivation's run-colour inheritance before writing the independent
/// label colour. Keynote labels did not follow a run's colour in the design
/// probe; omission would lose a first-run colour override. No label needs none.
fn list_label_color(paragraph: &ParagraphOverrides, base: &TextStyle) -> Color {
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
    Color::Rgba(RgbColor::from_checked(color))
}

/// Task 7 measurement: text_indent is a multiple of the paragraph style's font size.
/// Paragraph overrides carry no font size, so the paragraph's named level preset
/// supplies it. Run overrides affect glyph size, not the indent ratio.
fn paragraph_style_font_size(base: &TextStyle) -> FontSize {
    base.font_size
}

#[derive(Default)]
struct Numbering<'package> {
    lists: BTreeMap<usize, NumberingRun>,
    written: BTreeMap<u8, WrittenNumber<'package>>,
}

struct WrittenNumber<'package> {
    preset: PresetRef<'package, ListPreset>,
    scheme: NumberingScheme,
    ordinal: NonZeroU32,
}

struct NumberingRun {
    location: MeasurementLocation,
    scheme: NumberingScheme,
    seed: NonZeroU32,
    ordinal: NonZeroU32,
}

impl<'package> Numbering<'package> {
    fn plan(
        &mut self,
        package: &mut Registrations<'package>,
        style: ListStylePlan,
    ) -> Result<ListPlan<'package>, ListStyleError> {
        let level = style.level();
        let preset = style
            .selects_list()
            .then(|| {
                style
                    .properties()
                    .map(|style| package.add_list_preset(style))
            })
            .transpose()?;
        // Deeper counters after a shallower paragraph have not been measured.
        self.written
            .retain(|&written_level, _| written_level <= level);
        let start = match style.current() {
            ResolvedList::Number {
                scheme, ordinal, ..
            } => {
                let preset = preset.expect("numbered paragraphs select a list preset");
                let counts_on = self.written.get(&level).is_some_and(|previous| {
                    previous.preset == preset
                        && previous.scheme == *scheme
                        && previous.ordinal.checked_add(1) == Some(*ordinal)
                });
                self.written.insert(
                    level,
                    WrittenNumber {
                        preset,
                        scheme: *scheme,
                        ordinal: *ordinal,
                    },
                );
                Some(ListStart {
                    ordinal: *ordinal,
                    counts_on,
                })
            }
            ResolvedList::NoLabel { .. } => None,
            ResolvedList::Bullet { .. } => {
                self.written.remove(&level);
                None
            }
        };
        Ok(ListPlan {
            indents: style.paragraph_indents(),
            list: preset.map(|preset| PlannedList {
                preset,
                level,
                start,
            }),
        })
    }

    fn interrupt(&mut self, paragraph: &ParagraphOverrides) {
        if let Some(list) = paragraph.list() {
            self.lists.remove(&list.id());
        }
    }

    /// Decode the derived run seed, not the original Markdown or measured list.
    /// IR list ids are fragment-local scopes: nested lists cannot evict their
    /// parents, even when both depths clamp to level 9. An interruption inside
    /// a scope clears only that scope; a new list has a distinct id.
    fn ordinal(
        &mut self,
        location: &MeasurementLocation,
        paragraph: &ParagraphOverrides,
        scheme: NumberingScheme,
        seed: NonZeroU32,
    ) -> Result<NonZeroU32, &'static str> {
        // Internal invariant: derivation's measured_bullet and compare_paragraph
        // retain the list decision for every native numbered paragraph.
        let list = paragraph
            .list()
            .ok_or("native numbering without a derived list decision")?
            .id();
        let ordinal = match self
            .lists
            .remove(&list)
            .filter(|run| &run.location == location && run.scheme == scheme && run.seed == seed)
        {
            // Internal invariant: validate_measurement checks every native
            // ordinal against its marker range (at most 32767), and derivation
            // checks its counters before retaining the run seed.
            Some(run) => run
                .ordinal
                .checked_add(1)
                .ok_or("list ordinal exceeds Keynote's u32 range")?,
            None => seed,
        };
        self.lists.insert(
            list,
            NumberingRun {
                location: location.clone(),
                scheme,
                seed,
                ordinal,
            },
        );
        Ok(ordinal)
    }
}

fn paragraph_overrides(style: &ParagraphStyleOverrides) -> ParagraphStyle {
    ParagraphStyle {
        alignment: style.alignment().map(alignment).into(),
        line_spacing: style.line_spacing().map(ParagraphLineSpacing::exact).into(),
        // Measurement 1: Keynote ignores space-before on the first paragraph.
        // Preserve derivation's normalized spacing and all explicit zeros.
        space_before: style
            .space_before()
            .map(|n| Finite::hundredths(n.get()))
            .into(),
        right_indent: style.margin_right().map(|n| Finite::emu(n.get())).into(),
        ..ParagraphStyle::default()
    }
}

fn run_properties(style: &RunStyleOverrides, base: &TextStyle) -> CharacterProperties {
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
    properties
}

#[derive(Debug)]
pub(super) struct UnsupportedContent {
    pub location: crate::export::measured::measure::MeasurementLocation,
    pub content: String,
}

/// Only ensure_supported constructs this proof, binding runs to their checked base style.
struct AuditedRuns<'text> {
    runs: &'text [RunOverrides],
    base: &'text TextStyle,
}

/// Check the inherited style and every run before granting access to emission.
/// The sealed types have private fields: list every new text accessor here.
/// Page-wide fragment paint checks belong to audit_page; code uses this run audit.
fn ensure_supported<'text>(
    runs: &'text [RunOverrides],
    base: &'text TextStyle,
    location: &MeasurementLocation,
) -> Result<AuditedRuns<'text>, UnsupportedContent> {
    let reject = |content: &str| UnsupportedContent {
        location: location.clone(),
        content: content.to_owned(),
    };
    // Public layout defaults allow exhaustive destructuring, so a new
    // field here requires a deliberate decision at compile time.
    let TextStyle {
        font_size: _,
        letter_spacing: _,
        color: _,
        bold: _,
        italic: _,
        fonts: _,
        alignment: _,
        line_spacing: _,
        space_before: _,
        indent: _,
        bullet: _,
        bullet_color: _,
    } = base;
    for run in runs {
        // Accepted located failure: validation retains authored separator
        // characters in native runs; only counted break_before is representable.
        if let Some(character) = run
            .text()
            .chars()
            .find(|c| UNSUPPORTED_RUN_SEPARATORS.contains(c))
        {
            return Err(reject(&format!(
                "text contains U+{:04X}, which cannot be written inside Keynote text; remove it from the Markdown",
                u32::from(character),
            )));
        }
        // emit_runs consumes counted breaks, links and both script fonts;
        // run_properties consumes the other supported character properties.
    }
    Ok(AuditedRuns { runs, base })
}

/// A page whose every fragment passed the paint audit, including groups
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

/// Unstyled controls carry no script pair; production prompts use TextPresets.
#[cfg(any(test, feature = "keyx-test-support"))]
pub(super) fn layout_prompt<'package>(
    preset: super::package::PresetRef<'package, TextboxPreset>,
    prompt: String,
) -> Result<Text<'package>, InvalidValue> {
    let contents = plain_contents(prompt).map_err(|_| {
        InvalidValue::new("paragraph breaks or literal line separators in prompt text")
    })?;
    Ok(Text::from_layout_prompt(preset, contents))
}

/// A number placeholder has no authored prompt. Its kind supplies the number.
pub(super) fn number_prompt<'package>(
    preset: PresetRef<'package, TextboxPreset>,
) -> NumberSuffix<'package> {
    NumberSuffix(Text::from_layout_prompt(
        preset,
        RunContents::empty_number_prompt(),
    ))
}

/// Only this emitter can construct suffix text for an automatic placeholder.
pub(super) struct NumberSuffix<'package>(Text<'package>);

impl<'package> NumberSuffix<'package> {
    pub(super) fn into_text(self) -> Text<'package> {
        self.0
    }
}

/// Full literal paragraphs cannot be passed to the automatic-number writer.
pub(super) struct LiteralNumber<'package>(Text<'package>);

impl<'package> LiteralNumber<'package> {
    pub(super) fn into_text(self) -> Text<'package> {
        self.0
    }
}

#[cfg(feature = "keyx-test-support")]
pub(super) fn literal_number_for_probe(text: Text<'_>) -> LiteralNumber<'_> {
    LiteralNumber(text)
}

pub(super) enum EmittedNumber<'package> {
    Automatic(SlideNumber<'package>),
    Literal {
        number: LiteralNumber<'package>,
        reason: Option<AutomaticNumberingLostReason>,
    },
}

/// A read-only projection of the sealed derivation, also permitting direct
/// policy tests for counters that upstream currently rejects before emission.
enum NumberInput<'number> {
    Field {
        prefix: &'number str,
        current: &'number str,
        suffix: &'number str,
    },
    Literal,
}

impl<'number> From<&'number PageNumberOverrides> for NumberInput<'number> {
    fn from(number: &'number PageNumberOverrides) -> Self {
        match number.content() {
            PageNumberContent::Field(parts) => Self::Field {
                prefix: parts.prefix(),
                current: parts.current(),
                suffix: parts.suffix(),
            },
            PageNumberContent::Literal(_) => Self::Literal,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum NumberEmission<'number> {
    Placeholder {
        suffix: &'number str,
    },
    Literal {
        reason: Option<AutomaticNumberingLostReason>,
    },
}

pub(super) fn has_nonphysical_fields<'number>(
    numbers: impl IntoIterator<Item = Option<&'number PageNumberOverrides>>,
) -> bool {
    has_nonphysical_number_inputs(
        numbers
            .into_iter()
            .map(|number| number.map(NumberInput::from)),
    )
}

fn has_nonphysical_number_inputs<'number>(
    numbers: impl IntoIterator<Item = Option<NumberInput<'number>>>,
) -> bool {
    numbers.into_iter().enumerate().any(|(index, number)| {
        matches!(number, Some(NumberInput::Field { current, .. }) if current != (index + 1).to_string())
    })
}

/// Measurement 5, Keynote 16: slide-local predefined placeholders prepend the
/// physical field to their authored text. Layout text is ignored; omission hides.
/// P1/P2 (slides 223/224) confirm that a slide-local textbox preset styles both
/// the field and its suffix, so style overrides preserve automatic numbering.
fn number_emission(
    number: NumberInput<'_>,
    nonphysical_fields: bool,
    physical_position: usize,
) -> NumberEmission<'_> {
    let reason = match number {
        NumberInput::Literal => None,
        NumberInput::Field { current, .. }
            if nonphysical_fields || current != physical_position.to_string() =>
        {
            Some(AutomaticNumberingLostReason::NotPhysicalNumber)
        }
        NumberInput::Field {
            prefix,
            current,
            suffix,
        } if [prefix, current, suffix]
            .into_iter()
            .any(contains_run_separator) =>
        {
            Some(AutomaticNumberingLostReason::LineBreakInNumberText)
        }
        NumberInput::Field { prefix, .. } if !prefix.is_empty() => {
            Some(AutomaticNumberingLostReason::Prefix)
        }
        NumberInput::Field { suffix, .. } => return NumberEmission::Placeholder { suffix },
    };
    NumberEmission::Literal { reason }
}

/// Decide and build together: placeholders carry only an audited suffix;
/// literals split the exact measured text at every audited separator, keeping
/// empty paragraphs and applying the same number style to each paragraph.
pub(super) fn emit_number<'package>(
    package: &mut Registrations<'package>,
    presets: &TextPresets<'package>,
    number: &PageNumberOverrides,
    frame: FramePt,
    nonphysical_fields: bool,
    physical_position: usize,
) -> EmittedNumber<'package> {
    let base = presets.defaults.first();
    let reason = match number_emission(
        NumberInput::from(number),
        nonphysical_fields,
        physical_position,
    ) {
        NumberEmission::Placeholder { suffix } => {
            // P1/P2 measured that the slide-local textbox preset styles both the
            // automatic field and its suffix.
            let style = TextStyle {
                font_size: number.run_style().font_size().unwrap_or(base.font_size),
                letter_spacing: number
                    .run_style()
                    .letter_spacing()
                    .unwrap_or(base.letter_spacing),
                color: number.run_style().color().unwrap_or(base.color),
                bold: number.run_style().bold().unwrap_or(base.bold),
                italic: number.run_style().italic().unwrap_or(base.italic),
                fonts: crate::export::measured::design::FontPair {
                    latin: number
                        .run_style()
                        .latin()
                        .unwrap_or(&base.fonts.latin)
                        .clone(),
                    east_asian: number
                        .run_style()
                        .east_asian()
                        .unwrap_or(&base.fonts.east_asian)
                        .clone(),
                },
                alignment: number.style().alignment().unwrap_or(base.alignment),
                line_spacing: number.style().line_spacing().unwrap_or(base.line_spacing),
                space_before: number.style().space_before().unwrap_or(base.space_before),
                ..base.clone()
            };
            let mut properties = paragraph_style(&style);
            let paragraph = number_paragraph_overrides(number, base);
            if !paragraph.left_indent.is_omitted() {
                properties.left_indent = paragraph.left_indent;
            }
            if !paragraph.first_line_indent.is_omitted() {
                properties.first_line_indent = paragraph.first_line_indent;
            }
            properties.right_indent = paragraph.right_indent;
            let decorations = run_properties(number.run_style(), base);
            let characters = properties
                .character_properties
                .as_mut()
                .expect("number character properties");
            characters.strikethrough = decorations.strikethrough;
            characters.underline = decorations.underline;
            characters.baseline_shift = decorations.baseline_shift;
            characters.background_color = decorations.background_color;
            let textbox = package.add_number_textbox_preset(properties);
            return EmittedNumber::Automatic(SlideNumber::new(
                frame,
                number.wrap(),
                NumberSuffix(Text::from_layout_prompt(
                    textbox,
                    RunContents::styled(
                        package,
                        suffix,
                        EffectiveFonts::base(&style.fonts),
                        CharacterProperties::default(),
                        None,
                    ),
                )),
            ));
        }
        NumberEmission::Literal { reason } => reason,
    };
    let parts = match number.content() {
        PageNumberContent::Field(parts) | PageNumberContent::Literal(parts) => parts,
    };
    let contents: Vec<_> = number_paragraphs(&parts.plain_text())
        .into_iter()
        .map(|string| {
            RunContents::styled(
                package,
                &string,
                EffectiveFonts::for_run(&base.fonts, number.run_style()),
                run_properties(number.run_style(), base),
                None,
            )
        })
        .collect();
    let properties = number_paragraph_overrides(number, base);
    let level = presets.level(package, ListLevel::One);
    let paragraphs = contents
        .into_iter()
        .map(|contents| Paragraph::number(&level, properties.clone(), contents))
        .collect();
    EmittedNumber::Literal {
        number: LiteralNumber(Text::new(presets.textbox(package), paragraphs)),
        reason,
    }
}

fn number_paragraphs(text: &str) -> Vec<String> {
    text.replace("\r\n", "\n")
        .split(UNSUPPORTED_RUN_SEPARATORS)
        .map(str::to_owned)
        .collect()
}

fn number_paragraph_overrides(number: &PageNumberOverrides, base: &TextStyle) -> ParagraphStyle {
    let mut properties = paragraph_overrides(number.style());
    properties.left_indent = number
        .style()
        .margin_left()
        .map(|n| Finite::emu(n.get()))
        .into();
    if number.style().margin_left().is_some() || number.style().first_line().is_some() {
        properties.first_line_indent = first_line(
            number
                .style()
                .margin_left()
                .map_or(base.indent.margin_left(), |n| n.get()),
            number
                .style()
                .first_line()
                .map_or(base.indent.first_line(), |n| n.get()),
        )
        .into();
    }
    properties
}

/// Prompts use the same literal-text audit as content runs.
#[cfg(any(test, feature = "keyx-test-support"))]
fn plain_contents<'package>(text: String) -> Result<RunContents<'package>, InvalidValue> {
    audit_string(&text).map_err(InvalidValue::new)?;
    Ok(RunContents::for_probe(&text))
}

/// Slot runs, cell runs and prompts share the separators split by notes.
fn audit_string(text: &str) -> Result<(), &'static str> {
    if contains_run_separator(text) {
        Err("paragraph breaks or literal line separators in run text")
    } else {
        Ok(())
    }
}

pub(super) fn contains_run_separator(text: &str) -> bool {
    text.contains(UNSUPPORTED_RUN_SEPARATORS)
}

#[cfg(any(test, feature = "keyx-test-support"))]
pub(super) fn literal_contents<'package>(
    text: String,
) -> Result<RunContents<'package>, InvalidValue> {
    plain_contents(text)
}

/// Measurement controls intentionally exercise unmeasured text strings.
#[cfg(feature = "keyx-test-support")]
pub(super) fn probe_contents<'package>(text: String) -> RunContents<'package> {
    RunContents::for_probe(&text)
}

/// Emit audited text pieces and separate, unstyled counted breaks.
fn emit_runs<'package>(
    package: &mut Registrations<'package>,
    audited: AuditedRuns<'_>,
) -> RunContents<'package> {
    let mut contents = RunContents::empty();
    for run in audited.runs {
        contents.append(
            RunContents::styled(
                package,
                run.text(),
                EffectiveFonts::for_run(&audited.base.fonts, run.style()),
                run_properties(run.style(), audited.base),
                run.link(),
            )
            .with_breaks(run.break_before()),
        );
    }
    contents
}

pub(super) fn emit<'package, I>(
    package: &mut Registrations<'package>,
    presets: &TextPresets<'package>,
    group: &AuditedGroup<'_, I>,
    diagnostics: &mut Vec<CaptureDiagnostic>,
) -> Result<Text<'package>, UnsupportedContent> {
    let paragraphs = emit_paragraphs(
        package,
        presets,
        group
            .group
            .text_fragments()
            .iter()
            .flat_map(|f| f.content().paragraphs().iter().map(|p| (p, f.location()))),
        diagnostics,
    )?;
    Ok(Text::new(presets.textbox(package), paragraphs))
}

/// Cells use the very same audit, paragraph/list plan and run emitter as slots.
/// Root defaults apply independently in every cell; list counters cannot leak
/// between cells. Measurement 2 requires the first paragraph's style at cell
/// level for plain text and explicit inline styles on every rich paragraph.
pub(super) fn emit_cell<'package>(
    package: &mut Registrations<'package>,
    presets: &TextPresets<'package>,
    cell: &crate::export::measured::layout::CellOverrides,
    location: &MeasurementLocation,
    diagnostics: &mut Vec<CaptureDiagnostic>,
) -> Result<super::model::CellText<'package>, UnsupportedContent> {
    let paragraphs = emit_paragraphs(
        package,
        presets,
        cell.paragraphs().iter().map(|p| (p, location)),
        diagnostics,
    )?;
    let level = presets.level(package, ListLevel::One);
    let properties =
        super::model::ParagraphFormatting::with_level(&level, ParagraphStyle::default());
    Ok(super::model::CellText::from_paragraphs(
        paragraphs, properties,
    ))
}

fn emit_paragraphs<'text, 'package>(
    package: &mut Registrations<'package>,
    presets: &TextPresets<'package>,
    source: impl IntoIterator<Item = (&'text ParagraphOverrides, &'text MeasurementLocation)>,
    diagnostics: &mut Vec<CaptureDiagnostic>,
) -> Result<Vec<Paragraph<'package>>, UnsupportedContent> {
    let mut numbering = Numbering::default();
    let mut in_list = false;
    let mut paragraphs = Vec::new();
    for (paragraph, location) in source {
        let audited = ensure_supported(
            paragraph.runs(),
            presets.defaults.style(paragraph.level()),
            location,
        )?;
        let reject = |content: &str| UnsupportedContent {
            location: location.clone(),
            content: content.to_owned(),
        };
        if let Some(list) = paragraph.list().filter(|list| list.clamped()) {
            diagnostics.push(CaptureDiagnostic {
                location: location.clone(),
                kind: DiagnosticKind::ListLevelClamped { list: list.id() },
            });
        }
        let level = presets.level(package, paragraph.level());
        // Internal invariant: derivation retains native list decisions and
        // bounded ordinals, as required by Numbering::ordinal above.
        let effective =
            ResolvedList::new(paragraph, level.style, location, &mut numbering).map_err(reject)?;
        let is_list = paragraph.list().is_some() || effective.has_label();
        let plan = numbering
            .plan(package, presets.list_style(paragraph, effective, in_list))
            .map_err(|e| reject(&e.to_string()))?;
        in_list = is_list;
        let contents = emit_runs(package, audited);
        paragraphs.push(Paragraph::resolved(
            &level,
            &plan,
            paragraph_overrides(paragraph.style()),
            contents,
        ));
    }
    Ok(paragraphs)
}

#[cfg(test)]
mod tests {
    use super::super::package::Package;
    use super::*;
    use crate::export::measured::design::{
        BulletCharacter, FontPair, FontSize, LetterSpacing, LineSpacing, ParagraphIndent,
        TextSpacing, Typeface,
    };

    #[test]
    fn keyx_number_decision_checks_its_own_physical_position() {
        for (current, physical_position) in [("1", 2), ("9", 3), ("3", 4), ("03", 3)] {
            assert_eq!(
                number_emission(
                    NumberInput::Field {
                        prefix: "",
                        current,
                        suffix: " / 200",
                    },
                    false,
                    physical_position,
                ),
                NumberEmission::Literal {
                    reason: Some(AutomaticNumberingLostReason::NotPhysicalNumber),
                }
            );
        }
    }

    #[test]
    fn keyx_number_decision_requires_an_exact_physical_field_and_no_prefix() {
        for suffix in ["", " / 200", " (3)  "] {
            assert_eq!(
                number_emission(
                    NumberInput::Field {
                        prefix: "",
                        current: "3",
                        suffix
                    },
                    false,
                    3,
                ),
                NumberEmission::Placeholder { suffix }
            );
        }
        for prefix in ["Day 1 · ", " ", "3"] {
            assert_eq!(
                number_emission(
                    NumberInput::Field {
                        prefix,
                        current: "3",
                        suffix: " / 200"
                    },
                    false,
                    3,
                ),
                NumberEmission::Literal {
                    reason: Some(AutomaticNumberingLostReason::Prefix)
                }
            );
        }
        for current in ["I", "03", "3 ", "2", "4", "٣", "", "+3"] {
            let input = || NumberInput::Field {
                prefix: "",
                current,
                suffix: " / 200",
            };
            let guard = has_nonphysical_number_inputs([None, None, Some(input())]);
            assert!(guard);
            assert_eq!(
                number_emission(input(), guard, 3),
                NumberEmission::Literal {
                    reason: Some(AutomaticNumberingLostReason::NotPhysicalNumber),
                }
            );
        }
        assert_eq!(
            number_emission(NumberInput::Literal, false, 1),
            NumberEmission::Literal { reason: None }
        );
        assert_eq!(
            number_emission(NumberInput::Literal, true, 1),
            NumberEmission::Literal { reason: None }
        );
    }

    #[test]
    fn keyx_number_decision_audits_all_three_measured_parts() {
        for separator in [
            '\n', '\r', '\u{000B}', '\u{000C}', '\u{0085}', '\u{2028}', '\u{2029}',
        ] {
            let text = format!("before{separator}after");
            for part in 0..3 {
                let mut parts = ["", "1", " / 3"];
                parts[part] = &text;
                let [prefix, current, suffix] = parts;
                assert_eq!(
                    number_emission(
                        NumberInput::Field {
                            prefix,
                            current,
                            suffix
                        },
                        false,
                        1,
                    ),
                    NumberEmission::Literal {
                        reason: Some(if part == 1 {
                            AutomaticNumberingLostReason::NotPhysicalNumber
                        } else {
                            AutomaticNumberingLostReason::LineBreakInNumberText
                        })
                    }
                );
            }
        }
    }

    #[test]
    fn keyx_number_decision_never_mixes_nonphysical_fields_with_placeholders() {
        for changed_at in 0..3 {
            let mut fields = ["1", "2", "3"];
            fields[changed_at] = "9";
            let input = |current| NumberInput::Field {
                prefix: "",
                current,
                suffix: " / 3",
            };
            let guard = has_nonphysical_number_inputs(fields.map(|current| Some(input(current))));
            assert!(guard);
            for (index, current) in fields.into_iter().enumerate() {
                assert_eq!(
                    number_emission(input(current), guard, index + 1),
                    NumberEmission::Literal {
                        reason: Some(AutomaticNumberingLostReason::NotPhysicalNumber),
                    }
                );
            }
            // The deck-wide reason also applies to fields with affixes/breaks.
            assert_eq!(
                number_emission(
                    NumberInput::Field {
                        prefix: "Page\n ",
                        current: "1",
                        suffix: ""
                    },
                    guard,
                    1,
                ),
                NumberEmission::Literal {
                    reason: Some(AutomaticNumberingLostReason::NotPhysicalNumber)
                }
            );
        }
        // Omitted and already-literal pages occupy physical positions but
        // cannot trigger the guard. A later Field still uses that position.
        assert!(!has_nonphysical_number_inputs([
            Some(NumberInput::Field {
                prefix: "",
                current: "1",
                suffix: ""
            }),
            None,
            Some(NumberInput::Literal),
            Some(NumberInput::Field {
                prefix: "",
                current: "4",
                suffix: ""
            }),
        ]));
    }

    #[test]
    fn keyx_number_paragraphs_treat_crlf_as_one_break() {
        for (text, expected) in [
            ("", vec![""]),
            ("\r\n", vec!["", ""]),
            ("\r\n\r\n", vec!["", "", ""]),
            ("before\r\nafter", vec!["before", "after"]),
            ("before\r\r\nafter", vec!["before", "", "after"]),
            ("before\n\rafter", vec!["before", "", "after"]),
            (
                "\n\nPage\r\n1\u{000B}\u{000C}\u{0085}\u{2028}\u{2029}",
                vec!["", "", "Page", "1", "", "", "", "", ""],
            ),
        ] {
            assert_eq!(number_paragraphs(text), expected, "{text:?}");
        }
    }

    fn base_style() -> TextStyle {
        TextStyle {
            font_size: FontSize::new(2400).unwrap(),
            letter_spacing: LetterSpacing::new(0).unwrap(),
            color: crate::export::measured::design::RgbColor::new(17, 34, 51),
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
    fn keyx_list_starts_have_independent_cell_and_textbox_scopes() {
        use crate::export::measured::{
            capture::{
                BackgroundPng, CaptureOperation, ExportCaptureClip, FontProbeReport, FontUsage,
                PngImage,
            },
            measure::validate_measurement,
            test_support::{CapturePlanTestExt, CaptureResults},
        };
        use crate::export_measure_test_support as m;
        use serde_json::json;

        let source = "<!-- {\"key\":\"scopes\"} -->\n1. Item\n2. Item\n\n3) Item\n4) Item\n\n5. Item\n6. Item\n";
        let highlighter = crate::highlight::Highlighter::defaults();
        let parsed = crate::parser::parse_markdown(
            source,
            crate::parse_frontmatter(source).unwrap(),
            &highlighter,
        )
        .unwrap();
        let layout = crate::parse_layout(
            "scopes",
            r#"<section><slot name="body" accepts="blocks" arity="1..*"></slot></section>"#,
        )
        .unwrap();
        let checked =
            crate::check_deck(crate::map_by_convention(parsed, &layout).unwrap()).unwrap();
        let (resolved, _) = crate::resolve_image_paths(checked, |_| unreachable!()).unwrap();
        let deck = crate::render_deck(
            resolved,
            &highlighter,
            crate::ThemeCss::new(String::new()),
            crate::EditAnnotations::Off,
            &crate::LayoutAssets::default(),
        )
        .unwrap();
        let fragments = [1, 3, 5]
            .into_iter()
            .enumerate()
            .map(|(index, seed)| {
                let paragraphs: Vec<_> = [Some(seed), None]
                    .into_iter()
                    .map(|start| {
                        let mut p = m::item("Item", 0, true, start);
                        p["marginLeftPx"] = json!(32);
                        p["list"]["hangingPx"] = json!(32);
                        p
                    })
                    .collect();
                m::fragment(
                    &format!("body:{index}"),
                    json!({"kind":"text","paragraphs":paragraphs}),
                )
            })
            .collect();
        let measured = m::measurement(vec![
            json!({"key":"scopes","step":0,"rootStyle":m::root_style(),"pageNumber":null,
            "slots":[m::slot("body",fragments)]}),
        ]);
        let measured = serde_json::from_value(serde_json::to_value(measured).unwrap()).unwrap();
        let plan = crate::export::measured::test_support::capture_plan(
            validate_measurement(&deck, &measured).unwrap(),
            1.0,
        )
        .unwrap();
        let mut results = CaptureResults::default();
        for operation in plan.operations() {
            match operation {
                CaptureOperation::Probe(probe) => {
                    results.fonts.insert(
                        probe.id.clone(),
                        FontProbeReport {
                            fonts: vec![FontUsage {
                                font: crate::export::measured::font_names::ReportedFont::new(
                                    "Helvetica",
                                    false,
                                ),
                                glyph_count: 12,
                            }],
                        },
                    );
                }
                CaptureOperation::Background(background) => {
                    results.backgrounds.insert(
                        background.id.clone(),
                        BackgroundPng {
                            clip: ExportCaptureClip {
                                x: 0.0,
                                y: 0.0,
                                width: 1280.0,
                                height: 720.0,
                            },
                            png: PngImage::decode(
                                m::capture_png(1280, 720, false).bytes().to_vec(),
                            )
                            .unwrap(),
                            diagnostics: Vec::new(),
                        },
                    );
                }
                CaptureOperation::Raster(_) => panic!("list scope fixture must remain native"),
            }
        }
        let captured = plan.complete(results).unwrap();
        let derived = crate::export::measured::layout::derive(&captured).unwrap();
        let styles = derived.design().first_layout().placeholders()[0]
            .content
            .text_styles()
            .unwrap();
        let fragments: Vec<_> = derived.pages()[0].slots()[0]
            .groups()
            .iter()
            .flat_map(|group| group.text_fragments())
            .collect();

        // Public table input currently permits one plain paragraph per cell.
        // Keep this multi-paragraph assembly entirely inside the unit test.
        fn cell<'package>(
            package: &mut Registrations<'package>,
            presets: &TextPresets<'package>,
            source: &[ParagraphOverrides],
            location: &MeasurementLocation,
        ) -> super::super::model::CellText<'package> {
            let paragraphs = emit_paragraphs(
                package,
                presets,
                source.iter().map(|p| (p, location)),
                &mut Vec::new(),
            )
            .unwrap();
            let level = presets.level(package, ListLevel::One);
            super::super::model::CellText::from_paragraphs(
                paragraphs,
                super::super::model::ParagraphFormatting::with_level(
                    &level,
                    ParagraphStyle::default(),
                ),
            )
        }

        Package::build(
            super::super::model::SizePt::new(960.0, 540.0).unwrap(),
            |mut package| {
                let presets = TextPresets::cells(package.registrations(), styles.first());
                let mut first_styles = Vec::new();
                for (index, seed) in [1, 3, 5].into_iter().enumerate() {
                    let fragment = fragments[index];
                    let wire = if index < 2 {
                        serde_json::to_value(cell(
                            package.registrations(),
                            &presets,
                            fragment.content().paragraphs(),
                            fragment.location(),
                        ))
                        .unwrap()
                    } else {
                        let paragraphs = emit_paragraphs(
                            package.registrations(),
                            &presets,
                            fragment
                                .content()
                                .paragraphs()
                                .iter()
                                .map(|p| (p, fragment.location())),
                            &mut Vec::new(),
                        )
                        .unwrap();
                        serde_json::to_value(Text::new(
                            presets.textbox(package.registrations()),
                            paragraphs,
                        ))
                        .unwrap()
                    };
                    assert_eq!(wire["paragraphs"][0]["list_start"], seed);
                    assert!(wire["paragraphs"][1].get("list_start").is_none());
                    first_styles.push(wire["paragraphs"][0]["list_style"].clone());
                }
                assert_eq!(first_styles[0], first_styles[1]);
                assert_eq!(first_styles[1], first_styles[2]);
            },
        );
    }

    #[test]
    fn keyx_layout_sample_text_passes_through_script_splitting() {
        use super::super::model::{
            PlaceholderDefinition, PlaceholderInfo, SizePt, SlideBackground,
        };
        use serde_json::{json, Value};
        use std::io::Cursor;
        use zip::ZipArchive;

        let (wire, bytes) = Package::build(SizePt::new(960.0, 540.0).unwrap(), |mut package| {
            let mut base = base_style();
            base.fonts.east_asian = Typeface::new("Hiragino Mincho ProN").unwrap();
            let presets = TextPresets::root(package.registrations(), &base);
            let prompt = presets
                .prompt(package.registrations(), "Latin 日本語 text")
                .unwrap();
            let wire = serde_json::to_value(&prompt).unwrap();
            let layout = package
                .add_layout(
                    "script-prompt",
                    SlideBackground::solid(RgbColor::new(1.0, 1.0, 1.0).unwrap()),
                )
                .unwrap();
            package
                .add_text_placeholder_text(
                    layout,
                    FramePt::new(54.0, 96.0, 852.0, 240.0).unwrap(),
                    PlaceholderInfo::Defined(PlaceholderDefinition::title()),
                    prompt,
                )
                .unwrap();
            package.add_slide(layout).unwrap();
            (wire, package.finish().unwrap())
        });
        let runs = wire["paragraphs"][0]["contents"].as_array().unwrap();
        assert_eq!(
            runs.iter()
                .map(|r| r["run"]["string"].as_str().unwrap())
                .collect::<Vec<_>>(),
            ["Latin ", "日本語", " text"]
        );
        assert!(runs[0]["run"].get("style").is_none());
        assert!(runs[2]["run"].get("style").is_none());
        let id = &runs[1]["run"]["style"]["preset_identifier"];
        let mut archive = ZipArchive::new(Cursor::new(bytes)).unwrap();
        let presets: Value =
            serde_json::from_reader(archive.by_name("presets.json").unwrap()).unwrap();
        let properties = &presets
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["identifier"] == *id)
            .unwrap()["properties"];
        assert_eq!(properties, &json!({"font_name":"Hiragino Mincho ProN"}));
    }

    #[test]
    fn keyx_text_cannot_fill_another_presets_placeholder() {
        use super::super::model::{FramePt, SizePt, SlideBackground};
        Package::build(SizePt::new(960.0, 540.0).unwrap(), |mut package| {
            let first = TextPresets::root(package.registrations(), &base_style());
            let second = TextPresets::root(package.registrations(), &base_style());
            let first_box = first.textbox(package.registrations());
            let second_box = second.textbox(package.registrations());
            let layout = package
                .add_layout(
                    "binding",
                    SlideBackground::solid(RgbColor::new(1.0, 1.0, 1.0).unwrap()),
                )
                .unwrap();
            let placeholder = package
                .add_title_placeholder(
                    layout,
                    second_box,
                    FramePt::new(54.0, 48.0, 852.0, 44.0).unwrap(),
                )
                .unwrap();
            let wrong = Text::new(first_box, Vec::new());
            let right = Text::new(second_box, Vec::new());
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
        assert_eq!(preset["left_indent"], 0.0);
        assert_eq!(preset["first_line_indent"], 0.0);

        let mut indented_base = base;
        indented_base.indent = ParagraphIndent::new(18 * 12700, -12 * 12700).unwrap();
        let delta = serde_json::to_value(level_difference(&deeper, &indented_base)).unwrap();
        assert_eq!(delta["left_indent"], 0.0);
        assert_eq!(delta["first_line_indent"], 0.0);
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
    fn keyx_list_plan_owns_paragraph_indents_and_numbered_ordinals() {
        use super::super::model::SizePt;
        use crate::export::measured::design::BulletStart;
        Package::build(SizePt::new(960.0, 540.0).unwrap(), |mut package| {
            let mut base = base_style();
            base.indent = ParagraphIndent::new(18 * 12700, -12 * 12700).unwrap();
            let presets = TextPresets::root(package.registrations(), &base);
            let level = presets.level(package.registrations(), ListLevel::One);
            let mut numbering = Numbering::default();
            for (bullet, forced_terminator, selects_list, ordinal, indents) in [
                (Bullet::None, false, false, None, (42.0, 18.0)),
                (Bullet::None, true, true, None, (42.0, 18.0)),
                (
                    Bullet::Character(BulletCharacter::new('•').unwrap()),
                    false,
                    true,
                    None,
                    (0.0, 0.0),
                ),
                (
                    Bullet::AutoNumber {
                        scheme: NumberingScheme::DecimalPeriod,
                        start_at: BulletStart::new(7).unwrap(),
                    },
                    false,
                    true,
                    Some(7),
                    (0.0, 0.0),
                ),
            ] {
                let style = ListStylePlan {
                    levels: vec![ResolvedList::from_properties(
                        bullet,
                        42 * 12700,
                        -24 * 12700,
                        base.font_size,
                    )],
                    level: ListLevel::One,
                    font_color: None,
                    forced_terminator,
                };
                let plan = numbering.plan(package.registrations(), style).unwrap();
                assert_eq!(
                    plan.list()
                        .and_then(|list| list.start())
                        .map(|start| start.ordinal().get())
                        .map(u64::from),
                    ordinal
                );
                // Even an unrelated caller-supplied indent cannot leak into a
                // native-label paragraph: construction replaces the whole pair.
                let properties = ParagraphStyle {
                    left_indent: Finite::emu(99 * 12700).into(),
                    first_line_indent: Finite::emu(99 * 12700).into(),
                    ..ParagraphStyle::default()
                };
                let paragraph =
                    Paragraph::resolved(&level, &plan, properties, RunContents::empty());
                let wire = serde_json::to_value(paragraph).unwrap();
                assert_eq!(wire.get("list_style").is_some(), selects_list);
                assert_eq!(wire["list_level"].as_u64(), selects_list.then_some(0));
                assert_eq!(wire["list_start"].as_u64(), ordinal);
                assert_eq!(wire["style"]["left_indent"], indents.0);
                assert_eq!(wire["style"]["first_line_indent"], indents.1);
            }
        });
    }

    #[test]
    fn keyx_list_plan_keeps_ordinals_when_keynote_counts_on() {
        use super::super::model::SizePt;
        use crate::export::measured::design::BulletStart;
        Package::build(SizePt::new(960.0, 540.0).unwrap(), |mut package| {
            let base = base_style();
            let presets = TextPresets::root(package.registrations(), &base);
            let level = presets.level(package.registrations(), ListLevel::One);
            let mut numbering = Numbering::default();
            for (ordinal, start) in [
                (1, Some(1)),
                (2, None),
                (3, None),
                (7, Some(7)),
                (8, None),
                (1, Some(1)),
                (2, None),
            ] {
                let style = ListStylePlan {
                    levels: vec![ResolvedList::from_properties(
                        Bullet::AutoNumber {
                            scheme: NumberingScheme::DecimalPeriod,
                            start_at: BulletStart::new(ordinal).unwrap(),
                        },
                        24 * 12700,
                        -24 * 12700,
                        base.font_size,
                    )],
                    level: ListLevel::One,
                    font_color: None,
                    forced_terminator: false,
                };
                let plan = numbering.plan(package.registrations(), style).unwrap();
                assert_eq!(
                    plan.list()
                        .and_then(|list| list.start())
                        .map(|start| start.ordinal().get()),
                    Some(u32::from(ordinal))
                );
                let paragraph = Paragraph::resolved(
                    &level,
                    &plan,
                    ParagraphStyle::default(),
                    RunContents::empty(),
                );
                let wire = serde_json::to_value(paragraph).unwrap();
                assert_eq!(wire["list_start"].as_u64(), start);
            }
        });
    }

    #[test]
    fn keyx_list_plan_requires_the_same_complete_written_preset() {
        use super::super::model::SizePt;
        use crate::export::measured::design::BulletStart;
        use NumberingScheme::{DecimalPeriod, LowerAlphaPeriod};
        Package::build(SizePt::new(960.0, 540.0).unwrap(), |mut package| {
            let mut numbering = Numbering::default();
            for (ordinal, scheme, red, extra_level, explicit) in [
                (1, DecimalPeriod, false, false, true),
                (2, DecimalPeriod, false, false, false),
                (3, DecimalPeriod, false, true, true),
                (4, DecimalPeriod, false, true, false),
                (5, DecimalPeriod, true, true, true),
                (6, DecimalPeriod, true, true, false),
                (7, LowerAlphaPeriod, true, true, true),
                (8, LowerAlphaPeriod, true, true, false),
            ] {
                let mut levels = vec![ResolvedList::from_properties(
                    Bullet::AutoNumber {
                        scheme,
                        start_at: BulletStart::new(ordinal).unwrap(),
                    },
                    24 * 12700,
                    -24 * 12700,
                    base_style().font_size,
                )];
                if extra_level {
                    levels.push(ResolvedList::from_style(&base_style()));
                }
                let style = ListStylePlan {
                    levels,
                    level: ListLevel::One,
                    font_color: red.then(|| Color::Rgba(RgbColor::new(1.0, 0.0, 0.0).unwrap())),
                    forced_terminator: false,
                };
                let plan = numbering.plan(package.registrations(), style).unwrap();
                assert_eq!(
                    plan.list()
                        .and_then(|list| list.start())
                        .map(|start| start.ordinal().get()),
                    Some(u32::from(ordinal))
                );
                assert_eq!(
                    plan.list()
                        .and_then(|list| list.start())
                        .and_then(|start| start.written())
                        .is_some(),
                    explicit,
                    "ordinal {ordinal}",
                );
            }
        });
    }

    #[test]
    fn keyx_list_plan_clears_only_unmeasured_written_counters() {
        use super::super::model::SizePt;
        use crate::export::measured::design::BulletStart;
        Package::build(SizePt::new(960.0, 540.0).unwrap(), |mut package| {
            let number = |ordinal| {
                ResolvedList::from_properties(
                    Bullet::AutoNumber {
                        scheme: NumberingScheme::DecimalPeriod,
                        start_at: BulletStart::new(ordinal).unwrap(),
                    },
                    24 * 12700,
                    -24 * 12700,
                    base_style().font_size,
                )
            };
            let none = || ResolvedList::from_style(&base_style());
            let bullet = || {
                ResolvedList::from_properties(
                    Bullet::Character(BulletCharacter::new('•').unwrap()),
                    24 * 12700,
                    -24 * 12700,
                    base_style().font_size,
                )
            };
            let mut numbering = Numbering::default();
            for (level, current, ordinal, explicit) in [
                (ListLevel::One, number(1), Some(1), true),
                (ListLevel::Two, number(1), Some(1), true),
                (ListLevel::Two, number(2), Some(2), false),
                // Returning to the parent invalidates the child's next count.
                (ListLevel::One, number(2), Some(2), false),
                (ListLevel::Two, number(3), Some(3), true),
                // No-label paragraphs preserve their own level and parents.
                (ListLevel::Two, none(), None, false),
                (ListLevel::Two, number(4), Some(4), false),
                // A shallower no-label paragraph invalidates deeper counters.
                (ListLevel::One, none(), None, false),
                (ListLevel::Two, number(5), Some(5), true),
                // A bullet at this level invalidates its numbered counter.
                (ListLevel::Two, bullet(), None, false),
                (ListLevel::Two, number(6), Some(6), true),
                // Measured 2026-12-10: deeper bullets preserve the parent's count.
                (ListLevel::Two, bullet(), None, false),
                (ListLevel::One, number(3), Some(3), false),
            ] {
                // All numbered paragraphs have identical complete presets.
                let mut levels = vec![number(1); 2];
                levels[usize::from(level.number() - 1)] = current;
                let plan = numbering
                    .plan(
                        package.registrations(),
                        ListStylePlan {
                            levels,
                            level,
                            font_color: None,
                            forced_terminator: true,
                        },
                    )
                    .unwrap();
                assert_eq!(
                    plan.list()
                        .and_then(|list| list.start())
                        .map(|start| start.ordinal().get()),
                    ordinal
                );
                assert_eq!(
                    plan.list()
                        .and_then(|list| list.start())
                        .and_then(|start| start.written())
                        .is_some(),
                    explicit
                );
            }
        });
    }

    #[test]
    fn keyx_list_placement_errors_identify_the_active_level() {
        for offset in [-12700, 12700] {
            let plan = ListStylePlan {
                levels: vec![
                    ResolvedList::from_style(&base_style()),
                    ResolvedList::from_properties(
                        Bullet::Character(BulletCharacter::new('•').unwrap()),
                        0,
                        offset,
                        FontSize::new(2400).unwrap(),
                    ),
                ],
                level: ListLevel::Two,
                font_color: None,
                forced_terminator: false,
            };
            let error = plan
                .properties()
                .err()
                .expect("negative active label column or text gap accepted")
                .to_string();
            assert!(
                error.contains("native lists with a negative label column or text gap"),
                "{error}"
            );
            assert!(error.contains("list-style level 2"), "{error}");
        }
    }

    #[test]
    fn keyx_unused_list_levels_fall_back_only_for_unrepresentable_placement() {
        use serde_json::json;
        for (left, offset, expected) in [
            (
                0,
                -12700,
                json!({"label":"none","label_indent":0.0,"text_indent":0.0}),
            ),
            (
                0,
                12700,
                json!({"label":"none","label_indent":0.0,"text_indent":0.0}),
            ),
            (
                25400,
                -12700,
                json!({"label":{"string":{"string":"•"}},"label_indent":1.0,"text_indent":1.0 / 24.0}),
            ),
        ] {
            let plan = ListStylePlan {
                levels: vec![
                    ResolvedList::from_style(&base_style()),
                    ResolvedList::from_properties(
                        Bullet::Character(BulletCharacter::new('•').unwrap()),
                        left,
                        offset,
                        FontSize::new(2400).unwrap(),
                    ),
                ],
                level: ListLevel::One,
                font_color: None,
                forced_terminator: false,
            };
            let wire = serde_json::to_value(plan.properties().unwrap()).unwrap();
            assert_eq!(wire["levels"][1], expected);
        }
    }

    #[test]
    fn keyx_list_indents_use_points_and_paragraph_font_ratios() {
        assert_eq!(list_text_indent_ratio(25.5, 22.0), 25.5 / 22.0);
        let bullet = Bullet::Character(BulletCharacter::new('•').unwrap());
        for (font_size, ratio) in [(2400, 1.0), (4800, 0.5), (1200, 2.0)] {
            let mut paragraph = base_style();
            paragraph.font_size = FontSize::new(font_size).unwrap();
            let level = ResolvedList::from_properties(
                bullet,
                42 * 12700,
                -24 * 12700,
                paragraph_style_font_size(&paragraph),
            )
            .properties()
            .unwrap();
            assert_eq!(
                serde_json::to_value(level).unwrap(),
                serde_json::json!({
                    "label":{"string":{"string":"•"}},"label_indent":18.0,"text_indent":ratio
                })
            );
        }
        assert!(
            ResolvedList::from_properties(bullet, 0, -12700, FontSize::new(2400).unwrap())
                .properties()
                .is_err()
        );
        assert!(
            ResolvedList::from_properties(bullet, 0, 12700, FontSize::new(2400).unwrap())
                .properties()
                .is_err()
        );
        assert_eq!(
            serde_json::to_value(
                ResolvedList::from_properties(
                    Bullet::None,
                    42 * 12700,
                    0,
                    FontSize::new(2400).unwrap()
                )
                .properties()
                .unwrap()
            )
            .unwrap(),
            serde_json::json!({
                "label":"none","label_indent":0.0,"text_indent":0.0
            })
        );
    }

    #[test]
    fn keyx_number_formats_cover_all_numbering_scheme_variants() {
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
