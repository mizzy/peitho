//! Typed JSON properties, preserving omitted, cleared and explicit values.

use serde::{Serialize, Serializer};
use std::{fmt, num::NonZeroU32};

use super::package::{
    CharacterPreset, DataRef, LayoutRef, ListPreset, ParagraphPreset, PresetRef, TextboxPreset,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InvalidValue(&'static str);

impl fmt::Display for InvalidValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for InvalidValue {}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub(super) struct Finite(f64);

impl Finite {
    // Every i64 is finite as f64; a nonzero integer divisor cannot create NaN/inf.
    fn ratio(value: i64, divisor: NonZeroU32) -> Self {
        Self(value as f64 / f64::from(divisor.get()))
    }

    pub(super) fn emu(value: impl Into<i64>) -> Self {
        Self::ratio(value.into(), NonZeroU32::new(12700).expect("EMU per point"))
    }

    pub(super) fn hundredths(value: impl Into<i64>) -> Self {
        Self::ratio(
            value.into(),
            NonZeroU32::new(100).expect("hundredths per point"),
        )
    }

    pub(super) fn tracking(
        spacing: crate::pptx::design::LetterSpacing,
        size: crate::pptx::design::FontSize,
    ) -> Self {
        Self::ratio(
            i64::from(spacing.get()),
            NonZeroU32::new(size.get()).expect("checked positive font size"),
        )
    }

    pub(super) fn baseline(
        shift: crate::pptx::design::Baseline,
        size: crate::pptx::design::FontSize,
    ) -> Self {
        Self::ratio(
            i64::from(shift.get()) * i64::from(size.get()),
            NonZeroU32::new(10_000_000).expect("baseline fraction times hundredths"),
        )
    }

    fn checked(
        value: f64,
        valid: impl FnOnce(f64) -> bool,
        reason: &'static str,
    ) -> Result<Self, InvalidValue> {
        if value.is_finite() && valid(value) {
            Ok(Self(value))
        } else {
            Err(InvalidValue(reason))
        }
    }

    fn positive(value: f64) -> Result<Self, InvalidValue> {
        Self::checked(value, |v| v > 0.0, "point size must be finite and positive")
    }

    pub(super) fn list_indent(value: f64) -> Result<Self, InvalidValue> {
        Self::checked(
            value,
            |v| v >= 0.0,
            "list indent must be finite and nonnegative",
        )
    }
}

/// Positive finite dimensions in Keynote points.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct SizePt {
    width: Finite,
    height: Finite,
}

impl SizePt {
    pub fn new(width: f64, height: f64) -> Result<Self, InvalidValue> {
        Ok(Self {
            width: Finite::positive(width)?,
            height: Finite::positive(height)?,
        })
    }
}

#[derive(Clone, Copy, Debug, Serialize)]
struct PositionPt {
    x: Finite,
    y: Finite,
}

/// Finite coordinates and positive dimensions, all in points.
/// Width/height validity is omitted unless explicitly selected by the caller.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct FramePt {
    position: PositionPt,
    size: SizePt,
    #[serde(skip_serializing_if = "Option::is_none")]
    width_valid: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    height_valid: Option<bool>,
}

impl FramePt {
    pub fn new(x: f64, y: f64, width: f64, height: f64) -> Result<Self, InvalidValue> {
        let coordinate = |v| Finite::checked(v, |_| true, "point coordinate must be finite");
        Ok(Self {
            position: PositionPt {
                x: coordinate(x)?,
                y: coordinate(y)?,
            },
            size: SizePt::new(width, height)?,
            width_valid: None,
            height_valid: None,
        })
    }

    #[cfg(feature = "keyx-test-support")]
    pub fn with_width_valid(mut self, valid: bool) -> Self {
        self.width_valid = Some(valid);
        self
    }

    #[cfg(feature = "keyx-test-support")]
    pub fn with_height_valid(mut self, valid: bool) -> Self {
        self.height_valid = Some(valid);
        self
    }
}

/// Mandatory text geometry: keep the measured column and let every line fit.
/// The private frame prevents callers from changing either validity flag.
#[derive(Clone, Copy, Serialize)]
#[serde(transparent)]
pub(super) struct TextFramePt(FramePt);

impl TextFramePt {
    pub(super) fn new(frame: FramePt) -> Self {
        Self(FramePt {
            width_valid: Some(true),
            height_valid: Some(false),
            ..frame
        })
    }
}

/// Opaque sRGB components in the inclusive range 0 through 1.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct RgbColor {
    color_space: ColorSpace,
    red: Finite,
    green: Finite,
    blue: Finite,
    alpha: Finite,
}

impl RgbColor {
    pub(super) fn from_checked(color: crate::pptx::design::RgbColor) -> Self {
        let [red, green, blue] = color.channels().map(|channel| {
            Finite::ratio(
                i64::from(channel),
                NonZeroU32::new(255).expect("RGB channel range"),
            )
        });
        Self {
            color_space: ColorSpace::Srgb,
            red,
            green,
            blue,
            alpha: Finite::ratio(
                i64::from(color.alpha().get()),
                NonZeroU32::new(100000).expect("alpha units"),
            ),
        }
    }

    pub fn new(red: f64, green: f64, blue: f64) -> Result<Self, InvalidValue> {
        let component = |v| {
            Finite::checked(
                v,
                |v| (0.0..=1.0).contains(&v),
                "sRGB component must be finite and between 0 and 1",
            )
        };
        Ok(Self {
            color_space: ColorSpace::Srgb,
            red: component(red)?,
            green: component(green)?,
            blue: component(blue)?,
            alpha: Finite::hundredths(100),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum ColorSpace {
    Srgb,
}

#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Color {
    Rgba(RgbColor),
}

#[derive(Clone, PartialEq, Serialize)]
pub(super) struct CharacterFill {
    pub color: Color,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Alignment {
    Left,
    Center,
    Right,
    Justified,
}

/// Sparse properties: omitted values inherit from the adopted paragraph preset.
#[derive(Clone, Default, Serialize)]
pub struct ParagraphStyle {
    #[serde(skip_serializing_if = "Property::is_omitted")]
    pub(super) alignment: Property<Alignment>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) character_properties: Option<CharacterProperties>,
    #[serde(skip_serializing_if = "Property::is_omitted")]
    pub(super) line_spacing: Property<ParagraphLineSpacing>,
    #[serde(skip_serializing_if = "Property::is_omitted")]
    pub(super) space_before: Property<Finite>,
    #[serde(skip_serializing_if = "Property::is_omitted")]
    pub(super) left_indent: Property<Finite>,
    #[serde(skip_serializing_if = "Property::is_omitted")]
    pub(super) first_line_indent: Property<Finite>,
    #[serde(skip_serializing_if = "Property::is_omitted")]
    pub(super) right_indent: Property<Finite>,
}

#[derive(Clone, Default, PartialEq, Serialize)]
pub(super) struct CharacterProperties {
    #[serde(skip_serializing_if = "Property::is_omitted")]
    pub font_name: Property<String>,
    #[serde(skip_serializing_if = "Property::is_omitted")]
    pub font_size: Property<Finite>,
    #[serde(skip_serializing_if = "Property::is_omitted")]
    pub bold: Property<bool>,
    #[serde(skip_serializing_if = "Property::is_omitted")]
    pub character_fill: Property<CharacterFill>,
    #[serde(skip_serializing_if = "Property::is_omitted")]
    pub italic: Property<bool>,
    #[serde(skip_serializing_if = "Property::is_omitted")]
    pub tracking: Property<Finite>,
    #[serde(skip_serializing_if = "Property::is_omitted")]
    pub strikethrough: Property<TextLine>,
    #[serde(skip_serializing_if = "Property::is_omitted")]
    pub underline: Property<TextLine>,
    #[serde(skip_serializing_if = "Property::is_omitted")]
    pub baseline_shift: Property<Finite>,
    #[serde(skip_serializing_if = "Property::is_omitted")]
    pub background_color: Property<Color>,
}

#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum TextLine {
    Single,
}

impl CharacterProperties {
    pub fn is_empty(&self) -> bool {
        self.font_name.is_omitted()
            && self.font_size.is_omitted()
            && self.bold.is_omitted()
            && self.character_fill.is_omitted()
            && self.italic.is_omitted()
            && self.tracking.is_omitted()
            && self.strikethrough.is_omitted()
            && self.underline.is_omitted()
            && self.baseline_shift.is_omitted()
            && self.background_color.is_omitted()
    }
}

/// Only a nonempty delta can be registered; inheritance has no character style.
#[derive(PartialEq, Serialize)]
#[serde(transparent)]
pub(super) struct CharacterDelta(CharacterProperties);

impl CharacterDelta {
    pub(super) fn new(properties: CharacterProperties) -> Option<Self> {
        (!properties.is_empty()).then_some(Self(properties))
    }
}

#[derive(Clone, Serialize)]
pub(super) struct ParagraphLineSpacing {
    kind: LineSpacingKind,
    value: Finite,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "snake_case")]
enum LineSpacingKind {
    Exact,
    Relative,
}

impl ParagraphLineSpacing {
    pub(super) fn exact(spacing: crate::pptx::design::LineSpacing) -> Self {
        Self {
            kind: LineSpacingKind::Exact,
            value: Finite::hundredths(spacing.get()),
        }
    }

    #[cfg(feature = "keyx-test-support")]
    pub(super) fn relative(multiplier: f64) -> Result<Self, InvalidValue> {
        Ok(Self {
            kind: LineSpacingKind::Relative,
            value: Finite::checked(
                multiplier,
                |value| value > 0.0,
                "relative line spacing must be finite and positive",
            )?,
        })
    }
}

impl ParagraphStyle {
    pub fn new(
        font_name: impl Into<String>,
        font_size: f64,
        bold: bool,
        color: RgbColor,
    ) -> Result<Self, InvalidValue> {
        Ok(Self {
            alignment: Alignment::Left.into(),
            character_properties: Some(CharacterProperties {
                font_name: Property::Value(font_name.into()),
                font_size: Finite::positive(font_size)?.into(),
                bold: bold.into(),
                character_fill: CharacterFill {
                    color: Color::Rgba(color),
                }
                .into(),
                ..CharacterProperties::default()
            }),
            ..Self::default()
        })
    }

    pub(super) fn is_empty(&self) -> bool {
        self.alignment.is_omitted()
            && self.character_properties.is_none()
            && self.line_spacing.is_omitted()
            && self.space_before.is_omitted()
            && self.left_indent.is_omitted()
            && self.first_line_indent.is_omitted()
            && self.right_indent.is_omitted()
    }
}

#[derive(Serialize)]
struct InsetsPt {
    left: Finite,
    top: Finite,
    right: Finite,
    bottom: Finite,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum VerticalAlignment {
    Top,
}

/// Padding in points, vertical alignment and the text-fit choice.
#[derive(Serialize)]
pub struct TextLayout {
    padding: InsetsPt,
    vertical_alignment: VerticalAlignment,
    shrink_to_fit: bool,
}

impl TextLayout {
    /// Measurement 1's production policy; no caller-supplied layout values.
    pub fn measured() -> Self {
        let zero = Finite::hundredths(0);
        Self {
            padding: InsetsPt {
                left: zero,
                top: zero,
                right: zero,
                bottom: zero,
            },
            vertical_alignment: VerticalAlignment::Top,
            shrink_to_fit: false,
        }
    }

    #[cfg(feature = "keyx-test-support")]
    pub fn new(padding: f64, shrink_to_fit: bool) -> Result<Self, InvalidValue> {
        Self::from_edges([padding; 4], shrink_to_fit)
    }

    /// Left, top, right, bottom, in points. Used by the isolated Measurement 1 probe.
    #[cfg(feature = "keyx-test-support")]
    pub fn with_edges(edges: [f64; 4], shrink_to_fit: bool) -> Result<Self, InvalidValue> {
        Self::from_edges(edges, shrink_to_fit)
    }

    #[cfg(feature = "keyx-test-support")]
    fn from_edges(edges: [f64; 4], shrink_to_fit: bool) -> Result<Self, InvalidValue> {
        let [left, top, right, bottom] = edges.map(|padding| {
            Finite::checked(
                padding,
                |v| (0.0..=50_000_000.0).contains(&v),
                "padding must be finite and between 0 and 50000000 points",
            )
        });
        Ok(Self {
            padding: InsetsPt {
                left: left?,
                top: top?,
                right: right?,
                bottom: bottom?,
            },
            vertical_alignment: VerticalAlignment::Top,
            shrink_to_fit,
        })
    }
}

/// Absence inherits; null explicitly clears; a value overrides.
#[derive(Clone, Default, PartialEq)]
pub(super) enum Property<T> {
    #[default]
    Omitted,
    Null,
    Value(T),
}

impl<T> From<T> for Property<T> {
    fn from(value: T) -> Self {
        Self::Value(value)
    }
}

impl<T> From<Option<T>> for Property<T> {
    fn from(value: Option<T>) -> Self {
        value.map_or(Self::Omitted, Self::Value)
    }
}

impl<T> Property<T> {
    pub(super) fn is_omitted(&self) -> bool {
        matches!(self, Self::Omitted)
    }

    pub(super) fn map<U>(self, map: impl FnOnce(T) -> U) -> Property<U> {
        match self {
            Self::Omitted => Property::Omitted,
            Self::Null => Property::Null,
            Self::Value(value) => Property::Value(map(value)),
        }
    }
}

impl<T: Serialize> Serialize for Property<T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Omitted => Err(serde::ser::Error::custom(
                "omitted properties must be skipped",
            )),
            Self::Null => serializer.serialize_none(),
            Self::Value(value) => value.serialize(serializer),
        }
    }
}

#[derive(Serialize)]
pub(super) struct Presentation<'package> {
    pub type_identifier: &'static str,
    pub theme: Theme<'package>,
    pub slide_size: SizePt,
    pub slides: Vec<Slide<'package>>,
}

#[derive(Serialize)]
pub(super) struct Theme<'package> {
    pub locale: &'static str,
    pub slide_layouts: Vec<SlideLayout<'package>>,
}

#[derive(Serialize)]
pub(super) struct SlideLayout<'package> {
    #[serde(serialize_with = "super::package::serialize_layout_ref")]
    pub identifier: LayoutRef<'package>,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<SlideBackground<'package>>,
    pub contents: Vec<SlideObject<'package>>,
}

#[derive(Serialize)]
pub(super) struct Slide<'package> {
    pub identifier: String,
    #[serde(serialize_with = "super::package::serialize_layout_ref")]
    pub layout: LayoutRef<'package>,
    pub contents: Vec<SlideObject<'package>>,
}

#[derive(Clone, Serialize)]
pub(super) struct SlideObject<'package> {
    pub source_kind: SourceKind,
    pub object: CanvasObject<'package>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub placeholder_info: Option<PlaceholderInfo>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum SourceKind {
    Placeholder,
    User,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum CanvasObject<'package> {
    Textbox(Textbox<'package>),
    Image(Image<'package>),
    Shape(PaintShape),
}

/// Decoration is a separate, fixed-size native shape behind all page content.
/// Keynote 16, probes 65–67: absent fill is unfilled, has no shadow, and matches alpha-0 fill.
#[derive(Clone, Serialize)]
pub(super) struct PaintShape {
    pub geometry: FramePt,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill: Option<CharacterFill>,
    pub stroke: Stroke,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<ShapePath>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Stroke {
    Empty,
    Line(LineStroke),
}

#[derive(Clone, Serialize)]
pub(super) struct LineStroke {
    color: Color,
    width: Finite,
    pattern: StrokePattern,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "snake_case")]
enum StrokePattern {
    Solid,
}

impl Stroke {
    pub(super) fn from_border(
        border: Option<&crate::pptx::layout::BorderInput>,
    ) -> Result<Self, InvalidValue> {
        border.map_or(Ok(Self::Empty), |border| {
            let points = f64::from(border.width().get()) / 12700.0;
            Ok(Self::Line(LineStroke {
                color: Color::Rgba(RgbColor::from_checked(border.color())),
                width: Finite::checked(
                    points,
                    |n| (0.25..=100.0).contains(&n),
                    "stroke width is outside Keynote's 0.25..=100 point range",
                )?,
                pattern: StrokePattern::Solid,
            }))
        })
    }
}

#[derive(Clone, Serialize)]
pub(super) struct ShapePath {
    bezier: BezierPath,
}

#[derive(Clone, Serialize)]
struct BezierPath {
    path: String,
}

impl ShapePath {
    pub(super) fn rounded(
        frame: crate::pptx::design::Rect,
        corner: crate::pptx::design::CornerAdjustment,
    ) -> Option<Self> {
        if corner.get() == 0 {
            return None;
        }
        let width = f64::from(frame.width) / 12700.0;
        let height = f64::from(frame.height) / 12700.0;
        // The retained adjustment already accounts for the half-stroke inset
        // and CSS's used radius. Do not calculate either again from BoxInput.
        let radius = f64::from(frame.width.min(frame.height)) * f64::from(corner.get())
            / (12700.0 * 100000.0);
        let right = width - radius;
        let bottom = height - radius;
        // Apple's Path accepts all SVG commands, including exact circular arcs.
        // Tight path bounds equal geometry, so no rescaling space is necessary.
        Some(Self { bezier: BezierPath { path: format!("M {radius} 0 L {right} 0 A {radius} {radius} 0 0 1 {width} {radius} L {width} {bottom} A {radius} {radius} 0 0 1 {right} {height} L {radius} {height} A {radius} {radius} 0 0 1 0 {bottom} L 0 {radius} A {radius} {radius} 0 0 1 {radius} 0 Z") } })
    }
}

/// Attachment probe only; crop, opacity and painting belong to Task 10.
#[derive(Clone, Serialize)]
pub(super) struct Image<'package> {
    pub geometry: FramePt,
    pub resource: Resource<'package>,
    pub is_placeholder: bool,
}

#[derive(Clone, Serialize)]
pub(super) struct Textbox<'package> {
    pub geometry: TextFramePt,
    #[serde(serialize_with = "super::package::serialize_preset_ref")]
    pub preset_identifier: PresetRef<'package, TextboxPreset>,
    pub text: Text<'package>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum PlaceholderInfo {
    Defined(PlaceholderDefinition),
    Tagged(String),
}

#[derive(Clone, Serialize)]
pub(super) struct PlaceholderDefinition {
    pub kind: PlaceholderKind,
}

#[derive(Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum PlaceholderKind {
    Title,
    Body,
}

#[derive(Clone, Serialize)]
pub(super) struct Text<'package> {
    #[serde(skip)]
    preset: PresetRef<'package, TextboxPreset>,
    pub paragraphs: Vec<Paragraph<'package>>,
}

impl<'package> Text<'package> {
    pub(super) fn new(
        preset: PresetRef<'package, TextboxPreset>,
        paragraphs: Vec<Paragraph<'package>>,
    ) -> Self {
        Self { preset, paragraphs }
    }

    pub(super) fn preset(&self) -> PresetRef<'package, TextboxPreset> {
        self.preset
    }

    #[cfg(feature = "keyx-test-support")]
    pub(super) fn paragraphs(
        preset: PresetRef<'package, TextboxPreset>,
        paragraphs: impl IntoIterator<Item = String>,
    ) -> Self {
        Self {
            preset,
            paragraphs: paragraphs
                .into_iter()
                .map(|string| Paragraph {
                    contents: vec![Constituent::Run(TextRun {
                        string,
                        style: None,
                    })],
                    style: None,
                    list: None,
                })
                .collect(),
        }
    }

    pub(super) fn single(
        preset: PresetRef<'package, TextboxPreset>,
        text: impl Into<String>,
    ) -> Self {
        Self {
            preset,
            paragraphs: vec![Paragraph {
                contents: vec![Constituent::Run(TextRun {
                    string: text.into(),
                    style: None,
                })],
                style: None,
                list: None,
            }],
        }
    }
}

#[derive(Clone, Serialize)]
pub(super) struct Paragraph<'package> {
    contents: Vec<Constituent<'package>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    style: Option<ParagraphFormatting<'package>>,
    #[serde(flatten)]
    list: Option<ListFormatting<'package>>,
}

impl<'package> Paragraph<'package> {
    /// Project the same sealed list plan into the selected preset, explicit
    /// ordinal and paragraph indents. Callers cannot supply those separately.
    pub(super) fn resolved(
        package: &mut super::package::Registrations<'package>,
        level: &super::text::LevelPresets<'_, 'package>,
        plan: &super::text::ListPlan,
        mut properties: ParagraphStyle,
        contents: Vec<Constituent<'package>>,
    ) -> Result<Self, super::text::ListStyleError> {
        let (left, first) = plan.paragraph_indents();
        let (base_left, base_first) = level.paragraph_indents();
        for (property, value, inherited) in [
            (&mut properties.left_indent, left, base_left),
            (&mut properties.first_line_indent, first, base_first),
        ] {
            *property = if value == inherited {
                Property::Omitted
            } else {
                value.into()
            };
        }
        let list = plan
            .selects_list()
            .then(|| {
                Ok(ListFormatting {
                    list_style: ListAdoption {
                        preset_identifier: package.add_list_preset(plan.properties()?),
                    },
                    list_level: plan.level(),
                    list_start: plan.ordinal(),
                })
            })
            .transpose()?;
        let style = (list.is_some() || level.is_level || !properties.is_empty())
            .then(|| ParagraphFormatting::with_level(level, properties));
        Ok(Self {
            contents,
            style,
            list,
        })
    }
}

#[derive(Clone, PartialEq, Serialize)]
pub(super) struct ListStyle {
    pub levels: Vec<ListLevelProperties>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_color: Option<Color>,
}

#[derive(Clone, PartialEq, Serialize)]
pub(super) struct ListLevelProperties {
    pub label: ListLabel,
    pub label_indent: Finite,
    pub text_indent: Finite,
}

#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum ListLabel {
    None,
    String(ListStringLabel),
    Number(ListNumberLabel),
}

#[derive(Clone, PartialEq, Serialize)]
pub(super) struct ListStringLabel {
    pub string: String,
}

#[derive(Clone, PartialEq, Serialize)]
pub(super) struct ListNumberLabel {
    pub number_format: NumberFormat,
}

#[derive(Clone, PartialEq, Serialize)]
pub(super) struct NumberFormat {
    pub kind: NumberKind,
    pub format: NumberDecoration,
    pub upper: bool,
}

#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum NumberKind {
    Numeric,
    Alpha,
    Roman,
}

#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum NumberDecoration {
    Decimal,
    Paren,
}

#[derive(Clone, Serialize)]
struct ListAdoption<'package> {
    #[serde(serialize_with = "super::package::serialize_preset_ref")]
    preset_identifier: PresetRef<'package, ListPreset>,
}

/// List properties belong to the paragraph, independently of its text style.
#[derive(Clone, Serialize)]
struct ListFormatting<'package> {
    list_style: ListAdoption<'package>,
    list_level: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    list_start: Option<u32>,
}

#[derive(Clone, Serialize)]
pub(super) struct ParagraphFormatting<'package> {
    #[serde(serialize_with = "super::package::serialize_preset_ref")]
    preset_identifier: PresetRef<'package, ParagraphPreset>,
    #[serde(flatten)]
    properties: ParagraphStyle,
}

impl<'package> ParagraphFormatting<'package> {
    /// A paragraph override replaces the inherited paragraph style in Keynote.
    /// Require the adopted preset together with its sparse override properties.
    pub(super) fn with_level(
        level: &super::text::LevelPresets<'_, 'package>,
        properties: ParagraphStyle,
    ) -> Self {
        Self {
            preset_identifier: level.paragraph(),
            properties,
        }
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Constituent<'package> {
    Run(TextRun<'package>),
    Hyperlink(HyperlinkField<'package>),
}

/// Apple's field contains exactly one run. Its destination can only come from
/// the shared link decision and checked relationship-target encoding; its run
/// can only be a styled text piece, never a counted break constituent.
#[derive(Clone, Serialize)]
pub(super) struct HyperlinkField<'package> {
    target: HyperlinkTarget,
    run: super::text::TextPiece<'package>,
}

impl<'package> HyperlinkField<'package> {
    pub(super) fn new(
        url: &crate::pptx::links::ExternalUrl,
        run: super::text::TextPiece<'package>,
    ) -> Self {
        Self {
            target: HyperlinkTarget {
                url: url.relationship_target(),
            },
            run,
        }
    }
}

#[derive(Clone, Serialize)]
struct HyperlinkTarget {
    #[serde(serialize_with = "serialize_relationship_target")]
    url: crate::pptx::links::RelationshipTarget,
}

fn serialize_relationship_target<S: serde::Serializer>(
    target: &crate::pptx::links::RelationshipTarget,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(target.as_str())
}

#[derive(Clone, Serialize)]
pub(super) struct TextRun<'package> {
    pub string: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style: Option<CharacterFormatting<'package>>,
}

/// A run can adopt a registered delta but cannot carry inline properties.
#[derive(Clone, Serialize)]
pub(super) struct CharacterFormatting<'package> {
    #[serde(serialize_with = "super::package::serialize_preset_ref")]
    preset_identifier: PresetRef<'package, CharacterPreset>,
}

impl<'package> CharacterFormatting<'package> {
    pub(super) fn new(preset: PresetRef<'package, CharacterPreset>) -> Self {
        Self {
            preset_identifier: preset,
        }
    }
}

#[derive(Serialize)]
pub(super) struct SlideBackground<'package> {
    pub standard: Fill<'package>,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Fill<'package> {
    Image(ImageFill<'package>),
}

#[derive(Serialize)]
pub(super) struct ImageFill<'package> {
    pub resource: Resource<'package>,
    pub technique: ImageTechnique,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum ImageTechnique {
    Stretch,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Resource<'package> {
    Indirect(IndirectResource<'package>),
}

#[derive(Clone, Serialize)]
pub(super) struct IndirectResource<'package> {
    #[serde(serialize_with = "super::package::serialize_data_ref")]
    pub filename: DataRef<'package>,
}

#[derive(Serialize)]
pub(super) struct Manifest {
    pub package_version: &'static str,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyx_measured_text_layout_is_infallible_and_fixed() {
        assert_eq!(
            serde_json::to_value(TextLayout::measured()).unwrap(),
            serde_json::json!({
                "padding":{"left":0.0,"top":0.0,"right":0.0,"bottom":0.0},
                "vertical_alignment":"top","shrink_to_fit":false
            })
        );
    }

    #[test]
    fn keyx_text_geometry_always_keeps_width_and_natural_height() {
        let frame = FramePt {
            width_valid: Some(false),
            height_valid: Some(true),
            ..FramePt::new(54.0, 48.0, 852.0, 44.0).unwrap()
        };
        assert_eq!(
            serde_json::to_value(TextFramePt::new(frame)).unwrap(),
            serde_json::json!({
                "position":{"x":54.0,"y":48.0},"size":{"width":852.0,"height":44.0},
                "width_valid":true,"height_valid":false
            })
        );
        let generic = serde_json::to_value(frame).unwrap();
        assert_eq!(generic["width_valid"], false);
        assert_eq!(generic["height_valid"], true);
        assert!(
            serde_json::to_value(FramePt::new(54.0, 48.0, 852.0, 44.0).unwrap())
                .unwrap()
                .get("height_valid")
                .is_none()
        );
    }

    #[test]
    fn keyx_sizes_and_font_sizes_require_positive_finite_points() {
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 0.0, -1.0] {
            assert!(SizePt::new(bad, 540.0).is_err());
            assert!(SizePt::new(960.0, bad).is_err());
            assert!(ParagraphStyle::new(
                "Helvetica-Bold",
                bad,
                true,
                RgbColor::new(0.09, 0.09, 0.09).unwrap()
            )
            .is_err());
        }
        assert!(SizePt::new(960.0, 540.0).is_ok());
    }

    #[test]
    fn keyx_positions_are_finite_and_padding_is_nonnegative() {
        assert!(FramePt::new(-54.0, -48.0, 852.0, 44.0).is_ok());
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert!(FramePt::new(bad, 48.0, 852.0, 44.0).is_err());
            assert!(FramePt::new(54.0, bad, 852.0, 44.0).is_err());
        }
        for bad in [f64::NAN, f64::INFINITY, -0.01, 1.01] {
            assert!(RgbColor::new(bad, 0.0, 0.0).is_err());
            assert!(RgbColor::new(0.0, bad, 0.0).is_err());
            assert!(RgbColor::new(0.0, 0.0, bad).is_err());
        }
    }

    #[cfg(feature = "keyx-test-support")]
    #[test]
    fn keyx_probe_padding_is_finite_and_nonnegative() {
        for bad in [
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
            -1.0,
            50_000_001.0,
        ] {
            assert!(TextLayout::new(bad, false).is_err());
        }
        assert!(TextLayout::new(0.0, false).is_ok());
    }

    #[test]
    fn keyx_omitted_null_and_value_are_distinct() {
        #[derive(serde::Serialize)]
        struct Example {
            #[serde(skip_serializing_if = "Property::is_omitted")]
            property: Property<bool>,
        }
        for (property, expected) in [
            (Property::default(), serde_json::json!({})),
            (Property::Null, serde_json::json!({"property": null})),
            (
                Property::from(false),
                serde_json::json!({"property": false}),
            ),
        ] {
            assert_eq!(
                serde_json::to_value(Example { property }).unwrap(),
                expected
            );
        }
    }
}
