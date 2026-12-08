//! Project checked text styles and sparse derivation overrides into Keynote presets.

use std::{cell::RefCell, collections::BTreeMap};

use crate::pptx::{
    design::{Bullet, ListLevel, TextAlignment, TextStyle, TextStyles},
    layout::{
        FragmentOverrides, PageOverrides, ParagraphOverrides, ParagraphStyleOverrides,
        RunStyleOverrides, SlotGroup, SlotOverrides, TextContent,
    },
};

use super::{
    model::{
        Alignment, CharacterFill, CharacterProperties, Color, Constituent, Finite, Paragraph,
        ParagraphFormatting, ParagraphLineSpacing, ParagraphStyle, Property, RgbColor, Text,
        TextLayout, TextRun,
    },
    package::{Package, ParagraphPreset, PresetRef, TextboxPreset},
};

// Measurement 1, Keynote 16, probes 42/48/49: U+2028 breaks only the line;
// LF and vertical tab start paragraphs and reapply space-before.
const KEYNOTE_LINE_BREAK: &str = "\u{2028}";

// FF and NEL are unmeasured; reject them alongside paragraph separators.
const UNSUPPORTED_RUN_SEPARATORS: [char; 6] =
    ['\n', '\r', '\u{000B}', '\u{000C}', '\u{0085}', '\u{2029}'];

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
        }),
        line_spacing: ParagraphLineSpacing::exact(style.line_spacing).into(),
        space_before: Finite::hundredths(style.space_before.get()).into(),
        left_indent: Finite::emu(style.indent.margin_left()).into(),
        first_line_indent: if style.bullet == Bullet::None {
            first_line(style.indent.margin_left(), style.indent.first_line()).into()
        } else {
            Property::Omitted
        },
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
    };
    (!properties.is_empty()).then_some(properties)
}

/// Keynote's first-line indent is absolute, whereas derivation retains an offset.
/// Add checked integers before converting, including when only the margin differs.
fn first_line(left: u32, offset: i32) -> Finite {
    Finite::emu(i64::from(left) + i64::from(offset))
}

fn level_difference(style: &TextStyle, base: &TextStyle) -> ParagraphStyle {
    ParagraphStyle {
        alignment: difference(style.alignment, base.alignment).map(alignment),
        character_properties: character_difference(style, base),
        line_spacing: difference(style.line_spacing, base.line_spacing)
            .map(ParagraphLineSpacing::exact),
        space_before: difference(style.space_before, base.space_before)
            .map(|n| Finite::hundredths(n.get())),
        left_indent: difference(style.indent.margin_left(), base.indent.margin_left())
            .map(Finite::emu),
        first_line_indent: if style.bullet == Bullet::None {
            difference(
                first_line(style.indent.margin_left(), style.indent.first_line()),
                first_line(base.indent.margin_left(), base.indent.first_line()),
            )
        } else {
            Property::Omitted
        },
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
}

impl<'package> LevelPresets<'_, 'package> {
    pub(super) fn paragraph(&self) -> PresetRef<'package, ParagraphPreset> {
        self.paragraph
    }
}

impl<'package> TextPresets<'package> {
    pub(super) fn register(package: &mut Package<'package>, styles: &TextStyles) -> Self {
        Self::new(package, TextDefaults::Slot(styles.clone()))
    }

    fn new(package: &mut Package<'package>, defaults: TextDefaults) -> Self {
        let paragraph = package.add_paragraph_preset(paragraph_style(defaults.first()));
        let textbox = package.add_textbox_preset(paragraph, measured_text_layout());
        Self {
            textbox,
            paragraph,
            defaults,
            levels: RefCell::default(),
        }
    }

    pub(super) fn root(package: &mut Package<'package>, style: &TextStyle) -> Self {
        Self::new(package, TextDefaults::Root(style.clone()))
    }

    fn level(
        &self,
        package: &mut Package<'package>,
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

fn run_overrides(style: &RunStyleOverrides, base: &TextStyle) -> Option<CharacterProperties> {
    // CharacterProperties explicitly inherits omitted run properties from the
    // paragraph style in effect. Inline character deltas need no preset adoption.
    let mut properties = CharacterProperties {
        font_name: style.latin().map(|name| name.as_str().to_owned()).into(),
        font_size: style
            .font_size()
            .map(|n| Finite::hundredths(n.get()))
            .into(),
        bold: style.bold().into(),
        italic: style.italic().into(),
        character_fill: style.color().map(fill).into(),
        ..CharacterProperties::default()
    };
    let letter_spacing = style.letter_spacing().unwrap_or(base.letter_spacing);
    let font_size = style.font_size().unwrap_or(base.font_size);
    if style.letter_spacing().is_some()
        || (style.font_size().is_some() && letter_spacing.get() != 0)
    {
        properties.tracking = Finite::tracking(letter_spacing, font_size).into();
    }
    (!properties.is_empty()).then_some(properties)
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
                bullet,
                bullet_color,
            } = defaults;
            let FontPair { latin, east_asian } = fonts;
            let style = paragraph.style();
            let _mapped = (
                style.alignment(),
                style.line_spacing(),
                style.space_before(),
                style.margin_left(),
                style.margin_right(),
                style.first_line(),
            );
            for (present, content) in [
                (
                    style.bullet_color().is_some() || bullet_color.is_some(),
                    "bullet colors (task 7)",
                ),
                (
                    paragraph.list().is_some()
                        || style.bullet().is_some()
                        || *bullet != Bullet::None,
                    "lists and native bullets (task 7)",
                ),
                (
                    latin != east_asian,
                    "distinct Latin/East Asian font families (Issue #867)",
                ),
            ] {
                if present {
                    return Err(reject(content));
                }
            }
            for run in paragraph.runs() {
                let style = run.style();
                // text is retained and break_before counts line breaks. These
                // style accessors map to task-5 properties. East Asian fonts must
                // agree with the single retained family instead of being silently discarded.
                let _mapped = (
                    run.text(),
                    run.break_before(),
                    style.font_size(),
                    style.color(),
                    style.bold(),
                    style.italic(),
                    style.letter_spacing(),
                );
                for (present, content) in [
                    (
                        run.text().contains(UNSUPPORTED_RUN_SEPARATORS),
                        "paragraph breaks or unmeasured separators in run text",
                    ),
                    (run.link().is_some(), "links (task 8)"),
                    (style.underline(), "underline (task 6)"),
                    (style.strike(), "strikethrough (task 6)"),
                    (style.baseline_shift().is_some(), "baseline shift (task 6)"),
                    (style.highlight().is_some(), "highlight (task 6)"),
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

/// Audit paint and code even when a group emits no text or carries a picture.
/// The private derivation fields require this complete accessor list: identity
/// and frame locate the fragment; radius/corner adjustment matter only with
/// Shape-owned fill or border, matching pptx::slide::fragment_decoration.
fn ensure_fragment_supported<C>(fragment: &FragmentOverrides<C>) -> Result<(), UnsupportedContent> {
    use crate::pptx::measure::DecorationOwnership;
    let box_style = fragment.box_style();
    let _retained = (
        fragment.id(),
        box_style.radius(),
        box_style.corner_adjustment(),
    );
    for (present, content) in [
        (fragment.is_code(), "code boxes (task 6)"),
        (!fragment.decorations().is_empty(), "decorations (task 6)"),
        (
            box_style.frame().is_some()
                && box_style.ownership() == DecorationOwnership::Shape
                && (box_style.fill().is_some() || box_style.border().is_some()),
            "box style (task 6)",
        ),
    ] {
        if present {
            return Err(UnsupportedContent {
                location: fragment.location().clone(),
                content,
            });
        }
    }
    Ok(())
}

/// A page whose every fragment passed the paint/code audit, including groups
/// that a content emitter can skip. Only audit_page can construct this wrapper.
pub(super) struct AuditedPage<'page, I> {
    page: &'page PageOverrides<I>,
}

/// Minted only by an audited page's group iterator; callers cannot substitute
/// a fragment slice from a different, unaudited group at text emission.
pub(super) struct AuditedGroup<'page, I> {
    group: &'page SlotGroup<ParagraphOverrides, I>,
}

pub(super) fn audit_page<I>(
    page: &PageOverrides<I>,
) -> Result<AuditedPage<'_, I>, UnsupportedContent> {
    for slot in page.slots() {
        for group in slot.groups() {
            for fragment in group.text_fragments() {
                ensure_fragment_supported(fragment)?;
            }
            if let Some(fragment) = group.content_fragment() {
                ensure_fragment_supported(fragment)?;
            }
        }
    }
    Ok(AuditedPage { page })
}

impl<'page, I> AuditedPage<'page, I> {
    pub(super) fn groups(
        &self,
    ) -> impl Iterator<Item = (&'page SlotOverrides<I>, AuditedGroup<'page, I>)> {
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
    package: &mut Package<'package>,
    presets: &TextPresets<'package>,
    group: &AuditedGroup<'_, I>,
) -> Result<Text<'package>, UnsupportedContent> {
    let fragments = group.group.text_fragments();
    ensure_supported(presets, fragments)?;
    Ok(Text::new(
        presets.textbox,
        fragments
            .iter()
            .flat_map(|f| f.content().paragraphs())
            .map(|paragraph| {
                let level = presets.level(package, paragraph.level());
                let properties = paragraph_overrides(paragraph.style(), level.style);
                let style = (level.is_level || !properties.is_empty())
                    .then(|| ParagraphFormatting::with_level(&level, properties));
                let contents = paragraph
                    .runs()
                    .iter()
                    .map(|run| {
                        let mut string = KEYNOTE_LINE_BREAK.repeat(run.break_before());
                        string.push_str(run.text());
                        Constituent::Run(TextRun {
                            string,
                            style: run_overrides(run.style(), level.style),
                        })
                    })
                    .collect();
                Paragraph { contents, style }
            })
            .collect(),
    ))
}

#[cfg(test)]
mod tests {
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
            let first = TextPresets::root(&mut package, &base_style());
            let second = TextPresets::root(&mut package, &base_style());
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
            let mut slide = package.add_slide(layout);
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
    fn keyx_native_marker_levels_leave_first_line_indent_to_task_7() {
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
            serde_json::json!({"character_properties":{"font_size":18.0},"left_indent":18.0})
        );
        let preset = serde_json::to_value(paragraph_style(&deeper)).unwrap();
        assert_eq!(preset["left_indent"], 18.0);
        assert!(preset.get("first_line_indent").is_none());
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
