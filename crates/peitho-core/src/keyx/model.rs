//! The JSON subset used by the first probe; no untyped JSON enters the writer.

use serde::{Serialize, Serializer};
use std::fmt;

use super::package::{DataRef, LayoutRef, PresetRef, TextboxPreset};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InvalidValue(&'static str);

impl fmt::Display for InvalidValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for InvalidValue {}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(transparent)]
struct Finite(f64);

impl Finite {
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
#[derive(Clone, Copy, Debug, Serialize)]
pub struct FramePt {
    position: PositionPt,
    size: SizePt,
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
        })
    }
}

/// Opaque sRGB components in the inclusive range 0 through 1.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct RgbColor {
    color_space: ColorSpace,
    red: Finite,
    green: Finite,
    blue: Finite,
    alpha: Finite,
}

impl RgbColor {
    pub(super) fn from_checked(color: crate::pptx::design::RgbColor) -> Self {
        let [red, green, blue] = color
            .channels()
            .map(|channel| Finite(f64::from(channel) / 255.0));
        Self {
            color_space: ColorSpace::Srgb,
            red,
            green,
            blue,
            alpha: Finite(f64::from(color.alpha().get()) / 100000.0),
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
            alpha: Finite(1.0),
        })
    }
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
enum ColorSpace {
    Srgb,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum Color {
    Rgba(RgbColor),
}

#[derive(Serialize)]
struct CharacterFill {
    color: Color,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum Alignment {
    Left,
}

/// Probe paragraph properties, matching the measured hand2 title preset.
#[derive(Serialize)]
pub struct ParagraphStyle {
    alignment: Alignment,
    character_properties: CharacterProperties,
}

#[derive(Serialize)]
struct CharacterProperties {
    font_name: String,
    font_size: Finite,
    bold: bool,
    character_fill: CharacterFill,
}

impl ParagraphStyle {
    pub fn new(
        font_name: impl Into<String>,
        font_size: f64,
        bold: bool,
        color: RgbColor,
    ) -> Result<Self, InvalidValue> {
        Ok(Self {
            alignment: Alignment::Left,
            character_properties: CharacterProperties {
                font_name: font_name.into(),
                font_size: Finite::positive(font_size)?,
                bold,
                character_fill: CharacterFill {
                    color: Color::Rgba(color),
                },
            },
        })
    }
}

#[derive(Serialize)]
struct InsetsPt {
    left: Finite,
    top: Finite,
    right: Finite,
    bottom: Finite,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum VerticalAlignment {
    Top,
}

/// Uniform probe padding in points and the measured top-alignment setting.
#[derive(Serialize)]
pub struct TextLayout {
    padding: InsetsPt,
    vertical_alignment: VerticalAlignment,
    shrink_to_fit: bool,
}

impl TextLayout {
    pub fn new(padding: f64, shrink_to_fit: bool) -> Result<Self, InvalidValue> {
        let padding = Finite::checked(
            padding,
            |v| (0.0..=50_000_000.0).contains(&v),
            "padding must be finite and between 0 and 50000000 points",
        )?;
        Ok(Self {
            padding: InsetsPt {
                left: padding,
                top: padding,
                right: padding,
                bottom: padding,
            },
            vertical_alignment: VerticalAlignment::Top,
            shrink_to_fit,
        })
    }
}

/// Absence inherits; null explicitly clears; a value overrides.
#[derive(Default)]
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

impl<T> Property<T> {
    pub(super) fn is_omitted(&self) -> bool {
        matches!(self, Self::Omitted)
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
    pub geometry: FramePt,
    #[serde(serialize_with = "super::package::serialize_preset_ref")]
    pub preset_identifier: PresetRef<'package, TextboxPreset>,
    pub text: Text,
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
pub(super) struct Text {
    paragraphs: Vec<Paragraph>,
}

impl Text {
    pub(super) fn paragraphs(paragraphs: impl IntoIterator<Item = String>) -> Self {
        Self {
            paragraphs: paragraphs
                .into_iter()
                .map(|string| Paragraph {
                    contents: vec![Constituent::Run(TextRun { string })],
                })
                .collect(),
        }
    }

    pub(super) fn single(text: impl Into<String>) -> Self {
        Self {
            paragraphs: vec![Paragraph {
                contents: vec![Constituent::Run(TextRun {
                    string: text.into(),
                })],
            }],
        }
    }
}

#[derive(Clone, Serialize)]
struct Paragraph {
    contents: Vec<Constituent>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "snake_case")]
enum Constituent {
    Run(TextRun),
}

#[derive(Clone, Serialize)]
struct TextRun {
    string: String,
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
            assert!(TextLayout::new(bad, false).is_err());
        }
        assert!(TextLayout::new(-1.0, false).is_err());
        assert!(TextLayout::new(50_000_001.0, false).is_err());
        assert!(TextLayout::new(0.0, false).is_ok());
        for bad in [f64::NAN, f64::INFINITY, -0.01, 1.01] {
            assert!(RgbColor::new(bad, 0.0, 0.0).is_err());
            assert!(RgbColor::new(0.0, bad, 0.0).is_err());
            assert!(RgbColor::new(0.0, 0.0, bad).is_err());
        }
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
