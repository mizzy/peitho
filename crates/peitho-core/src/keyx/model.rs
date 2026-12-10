//! Typed JSON properties, preserving omitted, cleared and explicit values.

use serde::{Serialize, Serializer};
use std::{fmt, num::NonZeroU32};

use super::diagnostic::{
    format_diagnostic_points, CellPaddingCollector, CellPaddingRaise, CellSide,
};
use super::package::{
    CharacterPreset, DataRef, LayoutRef, ListPreset, ParagraphPreset, PngRef, PresetRef,
    TextboxPreset,
};
use super::text::{NumberSuffix, RunContents};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InvalidValue(&'static str);

impl InvalidValue {
    pub(super) fn new(message: &'static str) -> Self {
        Self(message)
    }
}

impl fmt::Display for InvalidValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for InvalidValue {}

#[derive(Debug)]
pub(super) struct InvalidBorderWidth(crate::export::measured::design::LineWidth);

// Stroke.Line.schema.json, properties.width: 0.25..=100 pt (12,700 EMU per pt).
const STROKE_WIDTH_EMU: std::ops::RangeInclusive<u32> = 3_175..=1_270_000;

impl fmt::Display for InvalidBorderWidth {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let width = format_diagnostic_points(f64::from(self.0.get()) / 12_700.0);
        write!(f, "a {width} pt border cannot be written to Keynote: its file format accepts border widths from 0.25 pt to 100 pt; change the border width in the layout CSS")
    }
}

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
        spacing: crate::export::measured::design::LetterSpacing,
        size: crate::export::measured::design::FontSize,
    ) -> Self {
        Self::ratio(
            i64::from(spacing.get()),
            NonZeroU32::new(size.get()).expect("checked positive font size"),
        )
    }

    pub(super) fn baseline(
        shift: crate::export::measured::design::Baseline,
        size: crate::export::measured::design::FontSize,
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

    /// A measured number without soft wraps keeps derivation's no-wrap choice.
    /// Measurement 5, slide 225 (right-aligned) established natural width with
    /// width_valid = false.
    pub(super) fn number(frame: FramePt, wrap: crate::export::measured::design::BodyWrap) -> Self {
        Self(FramePt {
            width_valid: Some(matches!(
                wrap,
                crate::export::measured::design::BodyWrap::Square
            )),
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
    pub(super) fn from_checked(color: crate::export::measured::design::RgbColor) -> Self {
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

    #[cfg(any(test, feature = "keyx-test-support"))]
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

#[derive(Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Alignment {
    Left,
    Center,
    Right,
    Justified,
}

/// Sparse properties: omitted values inherit from the adopted paragraph preset.
#[derive(Clone, Default, PartialEq, Serialize)]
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

#[derive(Clone, PartialEq, Serialize)]
pub(super) struct ParagraphLineSpacing {
    kind: LineSpacingKind,
    value: Finite,
}

#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum LineSpacingKind {
    Exact,
    #[cfg(feature = "keyx-test-support")]
    Relative,
}

impl ParagraphLineSpacing {
    pub(super) fn exact(spacing: crate::export::measured::design::LineSpacing) -> Self {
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
    #[cfg(any(test, feature = "keyx-test-support"))]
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

#[derive(Clone, PartialEq, Serialize)]
struct InsetsPt {
    left: Finite,
    top: Finite,
    right: Finite,
    bottom: Finite,
}

#[derive(Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum VerticalAlignment {
    Top,
}

/// Padding in points, vertical alignment and the text-fit choice.
#[derive(PartialEq, Serialize)]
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<SlideBackground<'package>>,
    pub contents: Vec<SlideObject<'package>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<super::text::Note<'package>>,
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
    Movie(Movie<'package>),
    Shape(PaintShape),
    Table(Table<'package>),
}

/// Dense native grid. Counts are serialized from the checked vectors, never stored
/// independently. Measurement 2 (Keynote 16.0): the explicit grid determines
/// size; disabling auto-resize preserves every row height and clips overflow.
#[derive(Clone)]
pub(super) struct Table<'package> {
    geometry: FramePt,
    columns: Vec<TableColumn>,
    rows: Vec<TableRow<'package>>,
}

impl<'package> Table<'package> {
    pub(super) fn new(
        geometry: FramePt,
        widths: Vec<f64>,
        rows: Vec<(f64, Vec<TableCell<'package>>)>,
    ) -> Result<Self, InvalidValue> {
        if widths.is_empty() || rows.is_empty() {
            // Internal invariant: validate_measurement requires a nonempty
            // rectangular table, retained by derivation's TableOverrides.
            return Err(InvalidValue(
                "Keynote tables require at least one column and one row",
            ));
        }
        let columns = widths
            .into_iter()
            .map(|width| {
                Ok(TableColumn {
                    column_width: Finite::positive(width)?,
                    kind: "body",
                    visibility_state: "visible",
                })
            })
            .collect::<Result<Vec<_>, InvalidValue>>()?;
        let rows = rows
            .into_iter()
            .map(|(height, cells)| {
                if cells.len() != columns.len() {
                    return Err(InvalidValue(
                        "Keynote tables require each row to have one cell per column",
                    ));
                }
                Ok(TableRow {
                    row_height: Finite::positive(height)?,
                    cells,
                    kind: "body",
                    visibility_state: "visible",
                })
            })
            .collect::<Result<Vec<_>, InvalidValue>>()?;
        Ok(Self {
            geometry,
            columns,
            rows,
        })
    }
}

impl Serialize for Table<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let mut out = serializer.serialize_struct("Table", 15)?;
        out.serialize_field("geometry", &self.geometry)?;
        out.serialize_field("number_of_columns", &self.columns.len())?;
        out.serialize_field("number_of_rows", &self.rows.len())?;
        out.serialize_field("number_of_header_rows", &0)?;
        out.serialize_field("number_of_header_columns", &0)?;
        out.serialize_field("number_of_footer_rows", &0)?;
        out.serialize_field("default_column_width", &self.columns[0].column_width)?;
        out.serialize_field("default_row_height", &self.rows[0].row_height)?;
        out.serialize_field("aspect_ratio_locked", &false)?;
        out.serialize_field("table_name_border_enabled", &false)?;
        // Labels default to visible in Apple's schema. Hide them explicitly;
        // the derived table owns no title or caption outside its grid.
        out.serialize_field("title", &HiddenTableLabel { is_visible: false })?;
        out.serialize_field("caption", &HiddenTableLabel { is_visible: false })?;
        out.serialize_field("column_headers", &self.columns)?;
        out.serialize_field("content", &self.rows)?;
        out.serialize_field("visual_properties", &TableVisualProperties::explicit())?;
        out.end()
    }
}

#[derive(Serialize)]
struct HiddenTableLabel {
    is_visible: bool,
}

#[derive(Clone, Serialize)]
struct TableColumn {
    column_width: Finite,
    kind: &'static str,
    visibility_state: &'static str,
}

#[derive(Clone, Serialize)]
struct TableRow<'package> {
    row_height: Finite,
    kind: &'static str,
    visibility_state: &'static str,
    cells: Vec<TableCell<'package>>,
}

/// Fill is always present (null means unfilled), and all four strokes are
/// mandatory, including explicit empty strokes. Measurement 2: omitted fill
/// draws white, null is transparent, and empty outer strokes draw nothing.
#[derive(Clone, Serialize)]
pub(super) struct TableCell<'package> {
    value: String,
    unformatted_value: RichCellValue<'package>,
    cell_format: TextCellFormat,
    cell_properties: CellProperties,
    strokes: CellStrokes,
    text_properties: ParagraphFormatting<'package>,
}

impl<'package> TableCell<'package> {
    pub(super) fn new(
        text: CellText<'package>,
        derived_padding: [crate::export::measured::design::CellMargin; 4],
        fill: Option<CharacterFill>,
        edges: [Stroke; 4],
        row: usize,
        column: usize,
        diagnostics: &mut CellPaddingCollector<'_>,
    ) -> Self {
        let (padding, sides) = KeynoteCellPadding::compensate(derived_padding, &edges);
        diagnostics.record(row, column, sides);
        let [left_stroke, top_stroke, right_stroke, bottom_stroke] = edges;
        Self {
            value: text.plain_value(),
            text_properties: text.text_properties.clone(),
            unformatted_value: RichCellValue { rich_text: text },
            cell_format: TextCellFormat {
                format_type: "text",
            },
            cell_properties: CellProperties {
                fill,
                padding,
                vertical_alignment: VerticalAlignment::Top,
                // Measurement 2: false spills into empty neighbours. Derivation
                // supplies no soft-wrap decision for cells, so keep wrapping.
                text_wrap: true,
            },
            strokes: CellStrokes {
                left: left_stroke,
                top: top_stroke,
                right: right_stroke,
                bottom: bottom_stroke,
            },
        }
    }
}

#[derive(Clone, Serialize)]
struct RichCellValue<'package> {
    rich_text: CellText<'package>,
}

#[derive(Clone, Serialize)]
pub(super) struct CellText<'package> {
    #[serde(serialize_with = "serialize_cell_paragraphs")]
    paragraphs: Vec<CellParagraph<'package>>,
    #[serde(skip)]
    text_properties: ParagraphFormatting<'package>,
}

/// Every cell paragraph carries its complete style, even when it has no overrides.
#[derive(Clone, Serialize)]
struct CellParagraph<'package> {
    contents: RunContents<'package>,
    style: ParagraphFormatting<'package>,
    #[serde(flatten)]
    list: Option<ListFormatting<'package>>,
}

fn serialize_cell_paragraphs<S: Serializer>(
    paragraphs: &[CellParagraph<'_>],
    serializer: S,
) -> Result<S::Ok, S::Error> {
    if paragraphs.is_empty() {
        #[derive(Serialize)]
        struct EmptyCellParagraph {
            contents: [(); 0],
        }
        [EmptyCellParagraph { contents: [] }].serialize(serializer)
    } else {
        paragraphs.serialize(serializer)
    }
}

impl<'package> CellText<'package> {
    /// Measurement 2: plain cells use only cell-level properties; rich cells
    /// use inline styles. Derive both from the same complete first style, and
    /// require a style on every nonempty cell paragraph, including root ones.
    pub(super) fn from_paragraphs(
        paragraphs: Vec<Paragraph<'package>>,
        root: ParagraphFormatting<'package>,
    ) -> Self {
        let paragraphs: Vec<_> = paragraphs
            .into_iter()
            .map(|paragraph| CellParagraph {
                contents: paragraph.contents,
                style: paragraph.style.unwrap_or_else(|| root.clone()),
                list: paragraph.list,
            })
            .collect();
        let text_properties = paragraphs.first().map_or(root, |p| p.style.clone());
        Self {
            paragraphs,
            text_properties,
        }
    }

    fn plain_value(&self) -> String {
        self.paragraphs
            .iter()
            .map(|p| p.contents.plain_value())
            .collect::<Vec<_>>()
            .join("\n")
    }
}

// Measurement 2 (Keynote 16.0): content starts at the grid edge plus the
// greater of 1 pt and half the facing stroke, then the written padding.
const MEASUREMENT_2_CELL_EDGE_INSET_EMU: i64 = 12_700;
const MEASUREMENT_2_HORIZONTAL_PADDING_MIN_EMU: i64 = 25_400;
const MEASUREMENT_2_VERTICAL_PADDING_MIN_EMU: i64 = 0;

/// Only compensation can construct padding that is writable on a native cell.
#[derive(Clone, Serialize)]
#[serde(transparent)]
struct KeynoteCellPadding(InsetsPt);

impl KeynoteCellPadding {
    fn compensate(
        derived: [crate::export::measured::design::CellMargin; 4],
        strokes: &[Stroke; 4],
    ) -> (Self, Vec<CellPaddingRaise>) {
        let mut raised = Vec::new();
        let [left, top, right, bottom] = std::array::from_fn(|i| {
            let width = match &strokes[i] {
                Stroke::Empty => 0,
                Stroke::Line(line) => i64::from(line.width.get()),
            };
            let minimum = if i % 2 == 0 {
                MEASUREMENT_2_HORIZONTAL_PADDING_MIN_EMU
            } else {
                MEASUREMENT_2_VERTICAL_PADDING_MIN_EMU
            };
            // Twice EMU preserves the half-EMU inset of an odd-width stroke.
            // Clamp before the sole conversion to points, retaining the exact
            // increase in the grid-edge-to-text distance as an emission fact.
            // Bottom follows top; it was not separately measured.
            let inset = width.max(2 * MEASUREMENT_2_CELL_EDGE_INSET_EMU);
            let compensated = 2 * i64::from(derived[i].get()) - inset;
            let padding = compensated.max(2 * minimum);
            if padding > compensated {
                raised.push(CellPaddingRaise::from_twice_emu(
                    [
                        CellSide::Left,
                        CellSide::Top,
                        CellSide::Right,
                        CellSide::Bottom,
                    ][i],
                    (padding - compensated) as u64,
                ));
            }
            Finite::ratio(
                padding,
                NonZeroU32::new(25_400).expect("twice EMU per point"),
            )
        });
        (
            Self(InsetsPt {
                left,
                top,
                right,
                bottom,
            }),
            raised,
        )
    }
}

#[derive(Clone, Serialize)]
struct TextCellFormat {
    format_type: &'static str,
}
#[derive(Clone, Serialize)]
struct CellProperties {
    fill: Option<CharacterFill>,
    padding: KeynoteCellPadding,
    vertical_alignment: VerticalAlignment,
    text_wrap: bool,
}
#[derive(Clone, Serialize)]
struct CellStrokes {
    // Measurement 2: strokes are centred; the right/lower cell wins a shared
    // edge. Derivation resolves that edge identically on both facing sides.
    left: Stroke,
    top: Stroke,
    right: Stroke,
    bottom: Stroke,
}

#[derive(Serialize)]
struct TableVisualProperties {
    overall_properties: TableOverallProperties,
    body_stroke_properties: TableBodyStrokes,
}
#[derive(Serialize)]
struct TableOverallProperties {
    auto_resize: bool,
    has_alternating_rows: bool,
    alternating_rows_fill: Option<CharacterFill>,
    behaves_like_spreadsheet: bool,
    rounded_corners: bool,
    writing_direction: &'static str,
}
#[derive(Serialize)]
struct TableBodyStrokes {
    border_strokes_visible: bool,
    horizontal_strokes_visible: bool,
    vertical_strokes_visible: bool,
    horizontal_border_stroke: Stroke,
    vertical_border_stroke: Stroke,
    horizontal_stroke: Stroke,
    vertical_stroke: Stroke,
}
impl TableVisualProperties {
    fn explicit() -> Self {
        Self {
            overall_properties: TableOverallProperties {
                // Measurement 2: true grows rows and perturbs even fitting
                // heights (40 -> 41 pt, 30 -> 30.52 pt).
                auto_resize: false,
                has_alternating_rows: false,
                alternating_rows_fill: None,
                behaves_like_spreadsheet: false,
                rounded_corners: false,
                writing_direction: "left_to_right",
            },
            body_stroke_properties: TableBodyStrokes {
                border_strokes_visible: true,
                horizontal_strokes_visible: true,
                vertical_strokes_visible: true,
                horizontal_border_stroke: Stroke::Empty,
                vertical_border_stroke: Stroke::Empty,
                horizontal_stroke: Stroke::Empty,
                vertical_stroke: Stroke::Empty,
            },
        }
    }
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
    #[serde(serialize_with = "serialize_stroke_width")]
    width: crate::export::measured::design::LineWidth,
    pattern: StrokePattern,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "snake_case")]
enum StrokePattern {
    Solid,
}

fn serialize_stroke_width<S: Serializer>(
    width: &crate::export::measured::design::LineWidth,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    Finite::emu(width.get()).serialize(serializer)
}

impl Stroke {
    #[cfg(feature = "keyx-test-support")]
    pub(super) fn probe_line(width: f64, color: RgbColor) -> Result<Self, InvalidValue> {
        Finite::checked(
            width,
            |v| (0.25..=100.0).contains(&v),
            "probe stroke width outside Keynote range",
        )?;
        Ok(Self::Line(LineStroke {
            color: Color::Rgba(color),
            width: crate::export::measured::design::LineWidth::new(
                (width * 12_700.0).round() as u32
            )
            .expect("probe width checked against Keynote range"),
            pattern: StrokePattern::Solid,
        }))
    }
    pub(super) fn from_border(
        border: Option<&crate::export::measured::layout::BorderInput>,
    ) -> Result<Self, InvalidBorderWidth> {
        border.map_or(Ok(Self::Empty), |border| {
            let width = border.width();
            if !STROKE_WIDTH_EMU.contains(&width.get()) {
                return Err(InvalidBorderWidth(width));
            }
            Ok(Self::Line(LineStroke {
                color: Color::Rgba(RgbColor::from_checked(border.color())),
                width,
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
        frame: crate::export::measured::design::Rect,
        corner: crate::export::measured::design::CornerAdjustment,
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
        Some(Self::rounded_points(width, height, radius))
    }

    fn rounded_points(width: f64, height: f64, radius: f64) -> Self {
        let right = width - radius;
        let bottom = height - radius;
        // Apple's Path accepts all SVG commands, including exact circular arcs.
        // Tight path bounds equal geometry, so no rescaling space is necessary.
        Self { bezier: BezierPath { path: format!("M {radius} 0 L {right} 0 A {radius} {radius} 0 0 1 {width} {radius} L {width} {bottom} A {radius} {radius} 0 0 1 {right} {height} L {radius} {height} A {radius} {radius} 0 0 1 0 {bottom} L 0 {radius} A {radius} {radius} 0 0 1 {radius} 0 Z") } }
    }
}

/// The only choice between the still and animated emitters. Both layout
/// samples and slide pictures use this exhaustive match on registered facts.
pub(super) enum Picture<'package> {
    Image(Image<'package>),
    Movie(Movie<'package>),
}

pub(super) struct PictureEffects<'a> {
    pub opacity: crate::export::measured::design::Alpha,
    pub crop: Option<crate::export::measured::design::SourceCrop>,
    pub corner: crate::export::measured::design::CornerAdjustment,
    pub description: &'a str,
}

impl<'package> Picture<'package> {
    pub(super) fn new(frame: FramePt, data: super::package::PictureRef<'package>) -> Self {
        use super::package::PictureRef;
        match data {
            PictureRef::Still(data) => Self::Image(Image::new(frame, data)),
            PictureRef::Animated(data) => Self::Movie(Movie::new(frame, data, None)),
        }
    }

    pub(super) fn native(
        frame: FramePt,
        data: super::package::PictureRef<'package>,
        effects: PictureEffects<'_>,
    ) -> Result<Self, super::media::ImageMediaError> {
        use super::{media::ImageMediaError, package::PictureRef};
        Ok(match data {
            PictureRef::Still(data) => Self::Image(
                Image::native(
                    frame,
                    data,
                    effects.opacity,
                    effects.crop,
                    effects.corner,
                    effects.description,
                )
                .map_err(ImageMediaError::InvalidValue)?,
            ),
            PictureRef::Animated(data) => {
                if effects.crop.is_some() || effects.corner.get() != 0 {
                    return Err(ImageMediaError::AnimatedMask);
                }
                Self::Movie(Movie::new(frame, data, Some(effects)))
            }
        })
    }

    pub(super) fn into_placeholder(self) -> Self {
        match self {
            Self::Image(image) => Self::Image(image.into_placeholder()),
            // Tagged movie placeholders are supported by SlideObject.PlaceholderInfo;
            // unlike Image, Movie has no is_placeholder field of its own.
            Self::Movie(movie) => Self::Movie(movie),
        }
    }

    pub(super) fn described(self, description: Option<&str>) -> Self {
        match self {
            Self::Image(image) => Self::Image(image.described(description)),
            Self::Movie(mut movie) => {
                movie.description = description.map(str::to_owned);
                Self::Movie(movie)
            }
        }
    }

    pub(super) fn into_object(self) -> CanvasObject<'package> {
        match self {
            Self::Image(image) => CanvasObject::Image(image),
            Self::Movie(movie) => CanvasObject::Movie(movie),
        }
    }
}

#[derive(Clone, Serialize)]
pub(super) struct Movie<'package> {
    geometry: FramePt,
    resource: Resource<'package>,
    opacity: Finite,
    aspect_ratio_locked: bool,
    playback_options: PlaybackOptions,
    poster_time: MovieTime,
    stroke: Stroke,
    title_is_positioned_on_top: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    description: Option<String>,
}

#[derive(Clone, Serialize)]
struct MovieTime {
    seconds: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum MovieLoop {
    None,
    Repeating,
}

impl From<super::media::AnimationLoop> for MovieLoop {
    fn from(looping: super::media::AnimationLoop) -> Self {
        use super::media::AnimationLoop;
        match looping {
            AnimationLoop::Forever => Self::Repeating,
            // Keynote has no finite repeat count, so finite animations play once.
            AnimationLoop::NotForever => Self::None,
        }
    }
}

#[derive(Clone, Serialize)]
struct PlaybackOptions {
    loop_option: MovieLoop,
    plays_across_slides: bool,
    volume: u8,
}

impl<'package> Movie<'package> {
    fn new(
        frame: FramePt,
        data: super::package::AnimatedRef<'package>,
        effects: Option<PictureEffects<'_>>,
    ) -> Self {
        Self {
            geometry: frame,
            resource: Resource::Indirect(IndirectResource {
                filename: data.data(),
            }),
            opacity: effects.as_ref().map_or(Finite(1.0), |e| {
                Finite(f64::from(e.opacity.get()) / 100000.0)
            }),
            aspect_ratio_locked: true,
            playback_options: PlaybackOptions {
                loop_option: data.looping().into(),
                plays_across_slides: false,
                volume: 0,
            },
            poster_time: MovieTime { seconds: 0 },
            stroke: Stroke::Empty,
            title_is_positioned_on_top: true,
            description: effects.map(|e| e.description.to_owned()),
        }
    }
}

/// An image always owns a checked frame and a package-registered still resource.
#[derive(Clone, Serialize)]
pub(super) struct Image<'package> {
    geometry: FramePt,
    resource: Resource<'package>,
    is_placeholder: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    opacity: Option<Finite>,
    #[serde(skip_serializing_if = "Option::is_none")]
    description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    mask: Option<ImageMask>,
}

impl<'package> Image<'package> {
    pub(super) fn new(frame: FramePt, data: super::package::ImageRef<'package>) -> Self {
        Self {
            geometry: frame,
            resource: Resource::Indirect(IndirectResource {
                filename: data.data(),
            }),
            is_placeholder: false,
            opacity: None,
            description: None,
            mask: None,
        }
    }

    pub(super) fn described(mut self, description: Option<&str>) -> Self {
        self.description = description.map(str::to_owned);
        self
    }

    pub(super) fn with_opacity(mut self, opacity: crate::export::measured::design::Alpha) -> Self {
        self.opacity = Some(Finite(f64::from(opacity.get()) / 100000.0));
        self
    }

    pub(super) fn into_placeholder(mut self) -> Self {
        self.is_placeholder = true;
        self
    }

    /// Measurement 3, Keynote 16.0: uncropped image geometry, visible mask
    /// geometry, and circular arcs in mask-local points (p4, p8 and p9).
    pub(super) fn native(
        frame: FramePt,
        data: super::package::ImageRef<'package>,
        opacity: crate::export::measured::design::Alpha,
        crop: Option<crate::export::measured::design::SourceCrop>,
        corner: crate::export::measured::design::CornerAdjustment,
        description: &str,
    ) -> Result<Self, InvalidValue> {
        let mapped = map_picture(frame, crop, corner)?;
        Ok(Self {
            geometry: mapped.geometry,
            mask: mapped.mask,
            ..Self::new(frame, data)
                .with_opacity(opacity)
                .described(Some(description))
        })
    }
}

#[derive(Clone, Serialize)]
struct ImageMask {
    geometry: FramePt,
    #[serde(skip_serializing_if = "Option::is_none")]
    path: Option<ShapePath>,
}

struct MappedPicture {
    geometry: FramePt,
    mask: Option<ImageMask>,
}

fn map_picture(
    visible: FramePt,
    crop: Option<crate::export::measured::design::SourceCrop>,
    corner: crate::export::measured::design::CornerAdjustment,
) -> Result<MappedPicture, InvalidValue> {
    // Measurement 3 (p4-p7): expand and offset the whole image rectangle;
    // the mask geometry is the object's visible position and size in Keynote.
    let [left, top, right, bottom] = crop.map_or([0.0; 4], |c| {
        c.sides().map(|side| f64::from(side.get()) / 100000.0)
    });
    let width = visible.size.width.0;
    let height = visible.size.height.0;
    let full_width = width / (1.0 - left - right);
    let full_height = height / (1.0 - top - bottom);
    let geometry = FramePt::new(
        visible.position.x.0 - left * full_width,
        visible.position.y.0 - top * full_height,
        full_width,
        full_height,
    )?;
    // Measurement 3 (p8-p9): four circular arcs in mask-local points preserve
    // the written radius, including when the whole image is cropped.
    let radius = width.min(height) * f64::from(corner.get()) / 100000.0;
    let mask = (crop.is_some() || radius != 0.0).then(|| ImageMask {
        geometry: visible,
        path: (radius != 0.0).then(|| ShapePath::rounded_points(width, height, radius)),
    });
    Ok(MappedPicture { geometry, mask })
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
    #[serde(skip_serializing_if = "Option::is_none")]
    is_visible: Option<bool>,
}

impl PlaceholderDefinition {
    pub(super) fn title() -> Self {
        Self {
            kind: PlaceholderKind::Title,
            is_visible: None,
        }
    }

    pub(super) fn body() -> Self {
        Self {
            kind: PlaceholderKind::Body,
            is_visible: None,
        }
    }
}

#[derive(Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum PlaceholderKind {
    Title,
    Body,
    SlideNumber,
}

/// The automatic number is a predefined placeholder, never an inline field.
/// Its text can only be the suffix of the automatic field. Production numbers
/// are visible; omission is the only production way to hide one.
pub(super) struct SlideNumber<'package> {
    geometry: TextFramePt,
    suffix: NumberSuffix<'package>,
    is_visible: bool,
}

impl<'package> SlideNumber<'package> {
    pub(super) fn new(
        frame: FramePt,
        wrap: crate::export::measured::design::BodyWrap,
        suffix: NumberSuffix<'package>,
    ) -> Self {
        Self {
            geometry: TextFramePt::number(frame, wrap),
            suffix,
            is_visible: true,
        }
    }

    #[cfg(feature = "keyx-test-support")]
    pub(super) fn hidden_for_probe(
        frame: FramePt,
        wrap: crate::export::measured::design::BodyWrap,
        suffix: NumberSuffix<'package>,
    ) -> Self {
        Self {
            is_visible: false,
            ..Self::new(frame, wrap, suffix)
        }
    }

    pub(super) fn into_object(self) -> SlideObject<'package> {
        let text = self.suffix.into_text();
        SlideObject {
            source_kind: SourceKind::Placeholder,
            object: CanvasObject::Textbox(Textbox {
                geometry: self.geometry,
                preset_identifier: text.preset(),
                text,
            }),
            placeholder_info: Some(PlaceholderInfo::Defined(PlaceholderDefinition {
                kind: PlaceholderKind::SlideNumber,
                is_visible: Some(self.is_visible),
            })),
        }
    }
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
                    contents: super::text::probe_contents(string),
                    style: None,
                    list: None,
                })
                .collect(),
        }
    }

    #[cfg(any(test, feature = "keyx-test-support"))]
    pub(super) fn single(
        preset: PresetRef<'package, TextboxPreset>,
        text: impl Into<String>,
    ) -> Result<Self, InvalidValue> {
        Ok(Self::from_layout_prompt(
            preset,
            super::text::literal_contents(text.into())?,
        ))
    }

    pub(super) fn from_layout_prompt(
        preset: PresetRef<'package, TextboxPreset>,
        contents: RunContents<'package>,
    ) -> Self {
        Self {
            preset,
            paragraphs: vec![Paragraph {
                contents,
                style: None,
                list: None,
            }],
        }
    }
}

#[derive(Clone, Serialize)]
pub(super) struct NoteParagraph<'package> {
    contents: RunContents<'package>,
    list_style: ListAdoption<'package>,
    list_level: u8,
}

impl<'package> NoteParagraph<'package> {
    /// Keynote 16, slide 178: omit style to inherit Presenter Notes defaults.
    pub(super) fn new(
        presets: &super::text::NotePresets<'package>,
        contents: RunContents<'package>,
    ) -> Self {
        Self {
            contents,
            list_style: ListAdoption {
                preset_identifier: presets.list(),
            },
            list_level: 0,
        }
    }
}

#[derive(Clone, Serialize)]
pub(super) struct Paragraph<'package> {
    contents: RunContents<'package>,
    #[serde(skip_serializing_if = "Option::is_none")]
    style: Option<ParagraphFormatting<'package>>,
    #[serde(flatten)]
    list: Option<ListFormatting<'package>>,
}

impl<'package> Paragraph<'package> {
    pub(super) fn number(
        level: &super::text::LevelPresets<'_, 'package>,
        properties: ParagraphStyle,
        contents: RunContents<'package>,
    ) -> Self {
        Self {
            contents,
            style: (!properties.is_empty())
                .then(|| ParagraphFormatting::with_level(level, properties)),
            list: None,
        }
    }

    #[cfg(feature = "keyx-test-support")]
    pub(super) fn empty() -> Self {
        Self {
            contents: RunContents::empty(),
            style: None,
            list: None,
        }
    }
    /// Format the sealed preset, list-start decision and paragraph indents.
    /// Callers cannot supply an ordinal independently of its start decision.
    pub(super) fn resolved(
        level: &super::text::LevelPresets<'_, 'package>,
        plan: &super::text::ListPlan<'package>,
        mut properties: ParagraphStyle,
        contents: RunContents<'package>,
    ) -> Self {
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
        let list = plan.list().map(|list| ListFormatting {
            list_style: ListAdoption {
                preset_identifier: list.preset(),
            },
            list_level: list.level(),
            list_start: list
                .start()
                .and_then(|start| start.written())
                .map(NonZeroU32::get),
        });
        let style = (list.is_some() || level.is_level || !properties.is_empty())
            .then(|| ParagraphFormatting::with_level(level, properties));
        Self {
            contents,
            style,
            list,
        }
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
    #[cfg(feature = "keyx-test-support")]
    pub(super) fn probe_base(preset_identifier: PresetRef<'package, ParagraphPreset>) -> Self {
        Self {
            preset_identifier,
            properties: ParagraphStyle::default(),
        }
    }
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
    standard: Fill<'package>,
}

impl<'package> SlideBackground<'package> {
    pub(super) fn image(png: PngRef<'package>) -> Self {
        Self {
            standard: Fill::Image(ImageFill {
                resource: Resource::Indirect(IndirectResource {
                    filename: png.data(),
                }),
                technique: ImageTechnique::Stretch,
            }),
        }
    }

    pub(super) fn solid(color: RgbColor) -> Self {
        Self {
            standard: Fill::Color(Color::Rgba(color)),
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Fill<'package> {
    Image(ImageFill<'package>),
    Color(Color),
}

#[derive(Serialize)]
pub(super) struct ImageFill<'package> {
    resource: Resource<'package>,
    technique: ImageTechnique,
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
    fn keyx_movie_loop_policy_preserves_only_infinite_repetition() {
        use super::super::media::AnimationLoop;
        assert_eq!(MovieLoop::from(AnimationLoop::NotForever), MovieLoop::None);
        assert_eq!(
            MovieLoop::from(AnimationLoop::Forever),
            MovieLoop::Repeating
        );
    }

    #[test]
    fn keyx_cell_text_shares_the_complete_first_style_and_styles_every_paragraph() {
        use super::super::package::Package;
        use crate::export::measured::design::CellMargin;
        Package::build(SizePt::new(960.0, 540.0).unwrap(), |mut package| {
            let preset = package.add_paragraph_preset(
                ParagraphStyle::new(
                    "Helvetica",
                    24.0,
                    false,
                    RgbColor::new(0.0, 0.0, 0.0).unwrap(),
                )
                .unwrap(),
            );
            let root = ParagraphFormatting {
                preset_identifier: preset,
                properties: ParagraphStyle::default(),
            };
            let first_style = ParagraphFormatting {
                preset_identifier: preset,
                properties: ParagraphStyle {
                    alignment: Alignment::Right.into(),
                    left_indent: Finite::emu(25_400).into(),
                    first_line_indent: Finite::emu(38_100).into(),
                    line_spacing: ParagraphLineSpacing::exact(
                        crate::export::measured::design::LineSpacing::new(3000).unwrap(),
                    )
                    .into(),
                    ..ParagraphStyle::default()
                },
            };
            let first = Paragraph {
                contents: super::super::text::literal_contents("First".into()).unwrap(),
                style: Some(first_style.clone()),
                list: None,
            };
            let second = Paragraph {
                contents: super::super::text::literal_contents("Second".into()).unwrap(),
                style: None,
                list: None,
            };
            for paragraphs in [vec![first.clone()], vec![first, second]] {
                let count = paragraphs.len();
                let strokes = [Stroke::Empty, Stroke::Empty, Stroke::Empty, Stroke::Empty];
                let location = crate::export::measured::measure::MeasurementLocation::Fragment {
                    key: "cell-style".into(),
                    step: 0,
                    slot: "body".into(),
                    fragment: "body:0".into(),
                    line: None,
                };
                let mut diagnostics = Vec::new();
                let cell = TableCell::new(
                    CellText::from_paragraphs(paragraphs, root.clone()),
                    [CellMargin::new(0).unwrap(); 4],
                    None,
                    strokes,
                    1,
                    1,
                    &mut CellPaddingCollector::new(&location, &mut diagnostics),
                );
                assert_eq!(diagnostics.len(), 1);
                let wire = serde_json::to_value(cell).unwrap();
                let paragraphs = wire["unformatted_value"]["rich_text"]["paragraphs"]
                    .as_array()
                    .unwrap();
                assert_eq!(paragraphs.len(), count);
                assert_eq!(
                    wire["text_properties"],
                    serde_json::to_value(&first_style).unwrap()
                );
                assert_eq!(wire["text_properties"], paragraphs[0]["style"]);
                assert_eq!(paragraphs[0]["style"]["alignment"], "right");
                assert_eq!(paragraphs[0]["style"]["left_indent"], 2.0);
                assert_eq!(paragraphs[0]["style"]["first_line_indent"], 3.0);
                assert_eq!(paragraphs[0]["style"]["line_spacing"]["value"], 30.0);
                assert_eq!(
                    paragraphs[0]["contents"][0],
                    serde_json::json!({"run":{"string":"First"}})
                );
                if count == 2 {
                    assert_eq!(paragraphs[1]["style"], serde_json::to_value(&root).unwrap());
                }
            }
        });
    }

    #[test]
    fn keyx_cell_padding_compensates_measurement_2_insets_in_retained_units() {
        use crate::export::measured::design::{CellMargin, LineWidth};

        let line = |width| {
            Stroke::Line(LineStroke {
                color: Color::Rgba(RgbColor::new(0.0, 0.0, 0.0).unwrap()),
                width: LineWidth::new(width).unwrap(),
                pattern: StrokePattern::Solid,
            })
        };
        for (derived, strokes, expected, expected_raised) in [
            (
                [63_500, 50_800, 76_200, 38_100],
                [Stroke::Empty, Stroke::Empty, Stroke::Empty, Stroke::Empty],
                [4.0, 3.0, 5.0, 2.0],
                vec![],
            ),
            (
                [127_000; 4],
                [line(76_200), line(101_600), line(25_400), line(6_350)],
                [7.0, 6.0, 9.0, 9.0],
                vec![],
            ),
            (
                [127_000; 4],
                [line(76_201), line(101_601), line(25_401), line(6_351)],
                [
                    177_799.0 / 25_400.0,
                    152_399.0 / 25_400.0,
                    228_599.0 / 25_400.0,
                    9.0,
                ],
                vec![],
            ),
            (
                [0, 3_175, 12_700, 1],
                [Stroke::Empty, Stroke::Empty, line(101_600), line(76_200)],
                [2.0, 0.0, 2.0, 0.0],
                vec![
                    (CellSide::Left, 76_200),
                    (CellSide::Top, 19_050),
                    (CellSide::Right, 127_000),
                    (CellSide::Bottom, 76_198),
                ],
            ),
            (
                [38_100, 12_700, 38_099, 12_701],
                [Stroke::Empty, line(25_400), Stroke::Empty, Stroke::Empty],
                [2.0, 0.0, 2.0, 1.0 / 12_700.0],
                vec![(CellSide::Right, 2)],
            ),
            (
                [38_100, 12_700, 38_100, 12_700],
                [line(25_401), line(25_401), line(25_400), line(25_400)],
                [2.0, 0.0, 2.0, 0.0],
                vec![(CellSide::Left, 1), (CellSide::Top, 1)],
            ),
        ] {
            let (padding, raised) = KeynoteCellPadding::compensate(
                derived.map(|v| CellMargin::new(v).unwrap()),
                &strokes,
            );
            let [left, top, right, bottom] = expected;
            assert_eq!(
                serde_json::to_value(padding).unwrap(),
                serde_json::json!({"left":left,"top":top,"right":right,"bottom":bottom})
            );
            assert_eq!(
                raised,
                expected_raised
                    .into_iter()
                    .map(|(side, amount_twice_emu)| {
                        CellPaddingRaise::from_twice_emu(side, amount_twice_emu)
                    })
                    .collect::<Vec<_>>()
            );
        }
    }

    #[test]
    fn keyx_table_grid_construction_rejects_missing_and_ragged_dimensions() {
        let frame = FramePt::new(54.0, 100.0, 400.0, 120.0).unwrap();
        assert!(Table::new(frame, Vec::new(), Vec::new()).is_err());
        assert!(Table::new(frame, vec![120.0], Vec::new()).is_err());
        assert!(Table::new(frame, vec![120.0], vec![(40.0, Vec::new())]).is_err());
        assert!(Table::new(frame, vec![0.0], vec![(40.0, Vec::new())]).is_err());
    }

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
