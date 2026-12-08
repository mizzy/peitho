//! The slide-independent presentation design and its scoped package handles.
//!
//! All measurements here describe layouts. Slide content, per-page geometry,
//! and per-page overrides belong to the later slide emitter.

use std::collections::BTreeSet;
use std::fmt;

use super::package::{DesignBodies, DesignXml, LayoutHandle, Package};
use super::{layout, master};
use crate::Result;

pub(super) const SLIDE_NUMBER_NAME: &str = "Slide number";
pub(super) const NOTES_BODY_INDEX: u32 = 1;
pub(super) const NOTES_BODY_NAME: &str = "Notes body";

/// A rejected value at the boundary into the typed design model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvalidDesignValue {
    message: String,
    source: Option<Box<Self>>,
}

impl InvalidDesignValue {
    fn new(message: String) -> Self {
        Self {
            message,
            source: None,
        }
    }

    fn context(self, message: &str) -> Self {
        Self {
            message: message.into(),
            source: Some(Box::new(self)),
        }
    }
}

impl fmt::Display for InvalidDesignValue {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)?;
        if let Some(source) = &self.source {
            write!(formatter, ": {source}")?;
        }
        Ok(())
    }
}

impl std::error::Error for InvalidDesignValue {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.source.as_deref().map(|source| source as _)
    }
}

pub(super) fn is_xml_character(character: char) -> bool {
    matches!(character, '\t' | '\n' | '\r' | '\u{20}'..='\u{d7ff}' | '\u{e000}'..='\u{fffd}' | '\u{10000}'..='\u{10ffff}')
}

fn check_nonempty_xml_text(
    value: &str,
    label: &str,
) -> std::result::Result<(), InvalidDesignValue> {
    if value.trim().is_empty() || !value.chars().all(is_xml_character) {
        return Err(InvalidDesignValue::new(format!(
            "{label} {value:?} must be non-empty XML text"
        )));
    }
    Ok(())
}

/// A non-empty, XML-safe layout or placeholder name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Name(String);

impl Name {
    pub fn new(value: impl Into<String>) -> std::result::Result<Self, InvalidDesignValue> {
        let value = value.into();
        check_nonempty_xml_text(&value, "design name")?;
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A resolved, non-empty font family, excluding DrawingML theme-font references.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Typeface(String);

impl Typeface {
    pub fn new(value: impl Into<String>) -> std::result::Result<Self, InvalidDesignValue> {
        let value = value.into();
        check_nonempty_xml_text(&value, "typeface")?;
        if value.starts_with('+') {
            return Err(InvalidDesignValue::new(format!(
                "typeface {value:?} is a DrawingML theme-font reference; use a resolved typeface"
            )));
        }
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// An sRGB color with checked opacity. `new` constructs an opaque color.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RgbColor(u8, u8, u8, Alpha);

impl RgbColor {
    pub const fn new(red: u8, green: u8, blue: u8) -> Self {
        Self(red, green, blue, Alpha(100000))
    }

    pub fn from_measurement(
        color: super::measure::MeasuredColor,
    ) -> std::result::Result<Self, InvalidDesignValue> {
        Ok(Self(
            color.r,
            color.g,
            color.b,
            Alpha::from_fraction(color.a)?,
        ))
    }

    pub fn alpha(self) -> Alpha {
        self.3
    }

    pub(crate) fn channels(self) -> [u8; 3] {
        [self.0, self.1, self.2]
    }

    /// Composite a checked measured colour once at the opaque scheme boundary.
    pub fn over(self, background: OpaqueColor) -> OpaqueColor {
        let alpha = self.3.get();
        let blend = |foreground, background| {
            ((u32::from(foreground) * alpha + u32::from(background) * (100000 - alpha) + 50000)
                / 100000) as u8
        };
        OpaqueColor::new(
            blend(self.0, background.0),
            blend(self.1, background.1),
            blend(self.2, background.2),
        )
    }

    pub(super) fn hex(self) -> String {
        format!("{:02X}{:02X}{:02X}", self.0, self.1, self.2)
    }
}

/// An opaque sRGB scheme colour. Alpha cannot be represented.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OpaqueColor(u8, u8, u8);

impl OpaqueColor {
    pub const fn new(red: u8, green: u8, blue: u8) -> Self {
        Self(red, green, blue)
    }

    pub fn channels(self) -> [u8; 3] {
        [self.0, self.1, self.2]
    }
}

impl From<OpaqueColor> for RgbColor {
    fn from(color: OpaqueColor) -> Self {
        Self::new(color.0, color.1, color.2)
    }
}

/// Presentation dimensions in EMU, within PresentationML's 1–56 inch range.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SlideSize {
    width: u32,
    height: u32,
}

impl SlideSize {
    pub fn from_px(width: f64, height: f64) -> std::result::Result<Self, InvalidDesignValue> {
        let width = measurement_integer(width, 9525.0, 914400..=51206400, "slide width")?;
        let height = measurement_integer(height, 9525.0, 914400..=51206400, "slide height")?;
        Self::new(width as u32, height as u32)
    }

    pub fn new(width: u32, height: u32) -> std::result::Result<Self, InvalidDesignValue> {
        if !(914400..=51206400).contains(&width) || !(914400..=51206400).contains(&height) {
            return Err(InvalidDesignValue::new(format!(
                "slide width {width} and height {height} must each be in 914400..=51206400 EMU"
            )));
        }
        Ok(Self { width, height })
    }

    pub fn width(self) -> u32 {
        self.width
    }
    pub fn height(self) -> u32 {
        self.height
    }
}

/// Layout geometry in EMU. Signed offsets and nonnegative extents fit DrawingML.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl Rect {
    /// Positive pixel extents can round to zero EMU. Such a rectangle cannot
    /// place visible content; absence must be represented separately.
    pub(super) fn require_positive_size(self) -> std::result::Result<Self, InvalidDesignValue> {
        if self.width == 0 || self.height == 0 {
            return Err(InvalidDesignValue::new(
                "rectangle size must be positive after EMU conversion".into(),
            ));
        }
        Ok(self)
    }

    pub fn from_px(rect: super::measure::Rect) -> std::result::Result<Self, InvalidDesignValue> {
        Ok(Self {
            x: EmuOffset::from_px(rect.x)
                .map_err(|error| error.context("rectangle x"))?
                .get(),
            y: EmuOffset::from_px(rect.y)
                .map_err(|error| error.context("rectangle y"))?
                .get(),
            width: EmuExtent::from_px(rect.w)
                .map_err(|error| error.context("rectangle width"))?
                .get(),
            height: EmuExtent::from_px(rect.h)
                .map_err(|error| error.context("rectangle height"))?
                .get(),
        })
    }
}

/// The single floating-point conversion boundary. Emitters and mode selection
/// only receive checked integers; range checks precede every narrowing cast.
fn measurement_integer(
    value: f64,
    scale: f64,
    range: std::ops::RangeInclusive<i64>,
    field: &str,
) -> std::result::Result<i64, InvalidDesignValue> {
    if !value.is_finite() {
        return Err(InvalidDesignValue::new(format!(
            "{field} measurement {value} must be finite"
        )));
    }
    let rounded = (value * scale).round();
    if !rounded.is_finite() || rounded < *range.start() as f64 || rounded > *range.end() as f64 {
        return Err(InvalidDesignValue::new(format!(
            "{field} measurement {value} converts to {rounded}, outside {range:?}"
        )));
    }
    Ok(rounded as i64)
}

macro_rules! bounded_value {
    ($name:ident, $storage:ty, $range:expr, $description:literal, $error:literal) => {
        #[doc = $description]
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub struct $name($storage);

        impl $name {
            pub(super) fn range() -> std::ops::RangeInclusive<$storage> {
                $range
            }

            pub fn new(value: $storage) -> std::result::Result<Self, InvalidDesignValue> {
                if !Self::range().contains(&value) {
                    return Err(InvalidDesignValue::new(format!($error, value)));
                }
                Ok(Self(value))
            }

            pub fn get(self) -> $storage {
                self.0
            }
        }
    };
}

bounded_value!(
    FontSize,
    u32,
    100..=400000,
    "Font size in hundredths of a point (1–4000 pt).",
    "font size {} is outside 100..=400000 hundredths of a point"
);
bounded_value!(
    LineSpacing,
    u32,
    100..=158400,
    "Exact line spacing in hundredths of a point (at least 1 pt).",
    "line spacing {} is outside 100..=158400 hundredths of a point"
);
bounded_value!(
    TextSpacing,
    u32,
    0..=158400,
    "Paragraph spacing in hundredths of a point; zero is allowed.",
    "text spacing {} is outside 0..=158400 hundredths of a point"
);
bounded_value!(
    BulletStart,
    u16,
    1..=32767,
    "The first number of an automatically numbered list.",
    "bullet start {} is outside 1..=32767"
);

bounded_value!(
    EmuOffset,
    i32,
    i32::MIN..=i32::MAX,
    "A signed EMU offset within the design geometry's integer range.",
    "EMU offset {} is outside the signed 32-bit range"
);
bounded_value!(
    EmuExtent,
    u32,
    0..=u32::MAX,
    "A nonnegative EMU extent, also used for table columns and row heights.",
    "EMU extent {} is outside the unsigned 32-bit range"
);
bounded_value!(
    ParagraphMargin,
    u32,
    0..=51206400,
    "A paragraph's left margin in EMU.",
    "paragraph margin {} is outside 0..=51206400 EMU"
);
bounded_value!(
    FirstLineIndent,
    i32,
    -51206400..=51206400,
    "A paragraph's signed first-line indent in EMU.",
    "first-line indent {} is outside -51206400..=51206400 EMU"
);
bounded_value!(
    LetterSpacing,
    i32,
    -400000..=400000,
    "Letter spacing in hundredths of a point.",
    "letter spacing {} is outside -400000..=400000 hundredths of a point"
);
bounded_value!(
    LineWidth,
    u32,
    0..=20116800,
    "A DrawingML solid line width in EMU.",
    "line width {} is outside 0..=20116800 EMU"
);
bounded_value!(
    CellMargin,
    u32,
    0..=2147483647,
    "A nonnegative DrawingML table-cell margin in EMU.",
    "cell margin {} is outside 0..=2147483647 EMU"
);
bounded_value!(
    Alpha,
    u32,
    0..=100000,
    "Opacity in 1/1000-percent units.",
    "alpha {} is outside 0..=100000"
);
impl Alpha {
    pub const OPAQUE: Self = Self(100000);
}
bounded_value!(
    CornerAdjustment,
    u32,
    0..=50000,
    "A rounded rectangle's radius as a fraction of its shorter side.",
    "corner adjustment {} is outside 0..=50000"
);
bounded_value!(
    CropInset,
    u32,
    0..=99999,
    "A source crop inset in 1/1000-percent units.",
    "source crop inset {} is outside 0..=99999"
);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SourceCrop([CropInset; 4]);
impl SourceCrop {
    pub fn from_measurement(
        crop: super::measure::ValidatedSourceCrop,
    ) -> std::result::Result<Self, InvalidDesignValue> {
        let [l, t, r, b] = crop.fractions().map(CropInset::from_fraction);
        let sides = [l?, t?, r?, b?];
        if sides[0].get() + sides[2].get() >= 100000 || sides[1].get() + sides[3].get() >= 100000 {
            return Err(InvalidDesignValue::new(
                "source crop must leave a positive image after conversion".into(),
            ));
        }
        Ok(Self(sides))
    }
    pub fn sides(self) -> [CropInset; 4] {
        self.0
    }
}

bounded_value!(
    Baseline,
    i32,
    -100000..=100000,
    "Text baseline displacement in 1/1000-percent units.",
    "baseline {} is outside -100000..=100000"
);

impl CornerAdjustment {
    pub const ZERO: Self = Self(0);
    pub fn from_radius(
        radius: EmuExtent,
        frame: Rect,
    ) -> std::result::Result<Self, InvalidDesignValue> {
        let side = frame.width.min(frame.height);
        if side == 0 {
            return Err(InvalidDesignValue::new(
                "picture corner requires a positive frame".into(),
            ));
        }
        // Radius and side cross the px/EMU boundary independently. An odd
        // side may therefore have a rounded half-radius one half EMU above it.
        if u64::from(radius.get()) * 2 > u64::from(side) + 1 {
            return Err(InvalidDesignValue::new(
                "picture corner radius exceeds half the short side beyond EMU rounding".into(),
            ));
        }
        let value =
            ((u64::from(radius.get()) * 100000 + u64::from(side) / 2) / u64::from(side)).min(50000);
        Self::new(value as u32)
    }

    pub(super) fn for_frame(
        radius: EmuExtent,
        frame: Rect,
    ) -> std::result::Result<Self, InvalidDesignValue> {
        // Box paint accepts authored CSS radii; CSS limits their used value.
        // Pictures already carry the page's used radius and must be checked.
        let used = radius.get().min(frame.width.min(frame.height).div_ceil(2));
        Self::from_radius(EmuExtent::new(used)?, frame)
    }
}

macro_rules! measurement_constructor {
    ($name:ident, $storage:ty, $method:ident, $scale:expr, $field:literal) => {
        impl $name {
            pub fn $method(value: f64) -> std::result::Result<Self, InvalidDesignValue> {
                let range = Self::range();
                let integer = measurement_integer(
                    value,
                    $scale,
                    i64::from(*range.start())..=i64::from(*range.end()),
                    $field,
                )?;
                Self::new(integer as $storage)
            }
        }
    };
}

measurement_constructor!(FontSize, u32, from_px, 75.0, "font size");
measurement_constructor!(LineSpacing, u32, from_px, 75.0, "line spacing");
measurement_constructor!(TextSpacing, u32, from_px, 75.0, "text spacing");
measurement_constructor!(LetterSpacing, i32, from_px, 75.0, "letter spacing");
measurement_constructor!(EmuOffset, i32, from_px, 9525.0, "EMU offset");
measurement_constructor!(EmuExtent, u32, from_px, 9525.0, "EMU extent");
measurement_constructor!(ParagraphMargin, u32, from_px, 9525.0, "paragraph margin");
measurement_constructor!(FirstLineIndent, i32, from_px, 9525.0, "first-line indent");
measurement_constructor!(LineWidth, u32, from_px, 9525.0, "line width");
measurement_constructor!(CropInset, u32, from_fraction, 100000.0, "source crop inset");
measurement_constructor!(
    CellMargin,
    u32,
    from_px,
    super::EMU_PER_CSS_PX,
    "cell margin"
);
measurement_constructor!(Alpha, u32, from_fraction, 100000.0, "alpha");

impl BulletStart {
    pub fn from_measurement(value: u64) -> std::result::Result<Self, InvalidDesignValue> {
        let integer = u16::try_from(value).map_err(|_| {
            InvalidDesignValue::new(format!("bullet start {value} is outside 1..=32767"))
        })?;
        Self::new(integer)
    }
}

/// The nine DrawingML list-style levels. Level One also styles ordinary text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum ListLevel {
    One = 1,
    Two,
    Three,
    Four,
    Five,
    Six,
    Seven,
    Eight,
    Nine,
}

impl ListLevel {
    pub(super) const ALL: [Self; 9] = [
        Self::One,
        Self::Two,
        Self::Three,
        Self::Four,
        Self::Five,
        Self::Six,
        Self::Seven,
        Self::Eight,
        Self::Nine,
    ];

    pub fn number(self) -> u8 {
        self as u8
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FontPair {
    pub latin: Typeface,
    pub east_asian: Typeface,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextAlignment {
    Left,
    Center,
    Right,
    Justify,
}

impl TextAlignment {
    pub(super) fn as_str(self) -> &'static str {
        match self {
            Self::Left => "l",
            Self::Center => "ctr",
            Self::Right => "r",
            Self::Justify => "just",
        }
    }
}

/// Paragraph left margin and first-line offset in EMU.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ParagraphIndent {
    margin_left: u32,
    first_line: i32,
}

impl ParagraphIndent {
    pub fn new(margin_left: u32, first_line: i32) -> std::result::Result<Self, InvalidDesignValue> {
        if margin_left > 51206400 || !(-51206400..=51206400).contains(&first_line) {
            return Err(InvalidDesignValue::new(format!(
                "paragraph left margin {margin_left} must be in 0..=51206400 EMU; first-line indent {first_line} must be in -51206400..=51206400 EMU"
            )));
        }
        Ok(Self {
            margin_left,
            first_line,
        })
    }

    pub fn margin_left(self) -> u32 {
        self.margin_left
    }
    pub fn first_line(self) -> i32 {
        self.first_line
    }
}

/// A single XML-safe bullet glyph without whitespace or control characters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BulletCharacter(char);

impl BulletCharacter {
    pub fn new(character: char) -> std::result::Result<Self, InvalidDesignValue> {
        if !is_xml_character(character) || character.is_whitespace() || character.is_control() {
            return Err(InvalidDesignValue::new(format!(
                "bullet character {character:?} must be XML text without whitespace or controls"
            )));
        }
        Ok(Self(character))
    }

    pub fn get(self) -> char {
        self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NumberingScheme {
    DecimalPeriod,
    DecimalParenRight,
    LowerAlphaPeriod,
    UpperAlphaPeriod,
    LowerRomanPeriod,
    UpperRomanPeriod,
}

impl NumberingScheme {
    pub(super) fn as_str(self) -> &'static str {
        match self {
            Self::DecimalPeriod => "arabicPeriod",
            Self::DecimalParenRight => "arabicParenR",
            Self::LowerAlphaPeriod => "alphaLcPeriod",
            Self::UpperAlphaPeriod => "alphaUcPeriod",
            Self::LowerRomanPeriod => "romanLcPeriod",
            Self::UpperRomanPeriod => "romanUcPeriod",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bullet {
    None,
    Character(BulletCharacter),
    AutoNumber {
        scheme: NumberingScheme,
        start_at: BulletStart,
    },
}

/// Resolved layout paragraph/run defaults, without any slide content.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextStyle {
    pub font_size: FontSize,
    pub letter_spacing: LetterSpacing,
    pub color: RgbColor,
    pub bold: bool,
    pub italic: bool,
    pub fonts: FontPair,
    pub alignment: TextAlignment,
    pub line_spacing: LineSpacing,
    pub space_before: TextSpacing,
    pub indent: ParagraphIndent,
    pub bullet: Bullet,
    /// The marker's own text fill; `None` inherits the run's color.
    pub bullet_color: Option<RgbColor>,
}

/// Level One is required; the following zero to eight levels are contiguous.
///
/// ```compile_fail
/// use peitho_core::pptx::design::{TextStyle, TextStyles};
/// fn missing_first(deeper: Vec<TextStyle>) {
///     let _ = TextStyles::new(deeper);
/// }
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextStyles {
    first: TextStyle,
    deeper: Vec<TextStyle>,
}

impl TextStyles {
    pub fn new(
        first: TextStyle,
        deeper: Vec<TextStyle>,
    ) -> std::result::Result<Self, InvalidDesignValue> {
        if deeper.len() > 8 {
            return Err(InvalidDesignValue::new(format!(
                "text styles have {} deeper levels; at most 8 are supported",
                deeper.len()
            )));
        }
        Ok(Self { first, deeper })
    }

    pub fn first(&self) -> &TextStyle {
        &self.first
    }
    pub fn deeper(&self) -> &[TextStyle] {
        &self.deeper
    }

    pub fn levels(&self) -> impl Iterator<Item = (ListLevel, &TextStyle)> {
        ListLevel::ALL
            .into_iter()
            .zip(std::iter::once(&self.first).chain(&self.deeper))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlaceholderContent {
    Title(TextStyles),
    Body(TextStyles),
    Picture,
}

impl PlaceholderContent {
    pub fn text_styles(&self) -> Option<&TextStyles> {
        match self {
            Self::Title(styles) | Self::Body(styles) => Some(styles),
            Self::Picture => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlaceholderInput {
    pub name: Name,
    pub frame: Rect,
    pub content: PlaceholderContent,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageNumberInput {
    pub frame: Rect,
    pub style: TextStyle,
    pub wrap: BodyWrap,
}

/// DrawingML text-body wrapping decided by the measured content.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum BodyWrap {
    Square,
    NoWrap,
}

impl BodyWrap {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Square => "square",
            Self::NoWrap => "none",
        }
    }
}

/// Signature-checked PNG bytes. Decodability is not guaranteed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PngBytes(Vec<u8>);

impl PngBytes {
    /// Check the complete PNG signature at the capture boundary.
    pub fn new(bytes: impl Into<Vec<u8>>) -> std::result::Result<Self, InvalidDesignValue> {
        let bytes = bytes.into();
        if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            return Err(InvalidDesignValue::new(format!(
                "PNG signature {:02X?} from {} bytes does not match [89, 50, 4E, 47, 0D, 0A, 1A, 0A]",
                &bytes[..bytes.len().min(8)], bytes.len()
            )));
        }
        Ok(Self(bytes))
    }

    pub fn as_slice(&self) -> &[u8] {
        &self.0
    }
}

/// A validated layout with unique placeholder names and at most one title.
///
/// Placeholder definitions cannot be replaced after validation:
///
/// ```compile_fail
/// use peitho_core::pptx::design::LayoutInput;
/// fn bypass_validation(mut layout: LayoutInput) {
///     layout.placeholders.clear();
/// }
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LayoutInput {
    name: Name,
    /// A captured PNG, or inheritance from the slide master's background.
    background_png: Option<PngBytes>,
    /// HTML declaration order, including picture slots.
    placeholders: Vec<PlaceholderInput>,
    /// `None` disables the layout's slide-number placeholder.
    page_number: Option<PageNumberInput>,
}

impl LayoutInput {
    pub fn new(
        name: Name,
        background_png: Option<PngBytes>,
        placeholders: Vec<PlaceholderInput>,
        page_number: Option<PageNumberInput>,
    ) -> std::result::Result<Self, InvalidDesignValue> {
        let mut names = BTreeSet::new();
        if page_number
            .as_ref()
            .is_some_and(|number| number.frame.width == 0 || number.frame.height == 0)
        {
            return Err(InvalidDesignValue::new(
                "page-number frame size must be positive".into(),
            ));
        }
        if page_number.is_some() {
            names.insert(SLIDE_NUMBER_NAME);
        }
        let mut first_title: Option<&str> = None;
        for placeholder in &placeholders {
            if placeholder.frame.width == 0 || placeholder.frame.height == 0 {
                return Err(InvalidDesignValue::new(format!(
                    "placeholder frame size must be positive for {:?} in layout {:?}",
                    placeholder.name.as_str(),
                    name.as_str()
                )));
            }
            if !names.insert(placeholder.name.as_str()) {
                if page_number.is_some() && placeholder.name.as_str() == SLIDE_NUMBER_NAME {
                    return Err(InvalidDesignValue::new(format!(
                        "placeholder name {SLIDE_NUMBER_NAME:?} is reserved for the page-number placeholder in layout {:?}",
                        name.as_str()
                    )));
                }
                return Err(InvalidDesignValue::new(format!(
                    "duplicate placeholder name {:?}",
                    placeholder.name.as_str()
                )));
            }
            if matches!(placeholder.content, PlaceholderContent::Title(_)) {
                if let Some(previous) = first_title {
                    return Err(InvalidDesignValue::new(format!(
                        "multiple title placeholders {previous:?} and {:?} in layout {:?}",
                        placeholder.name.as_str(),
                        name.as_str()
                    )));
                }
                first_title = Some(placeholder.name.as_str());
            }
        }
        Ok(Self {
            name,
            background_png,
            placeholders,
            page_number,
        })
    }

    pub fn name(&self) -> &Name {
        &self.name
    }
    pub fn background_png(&self) -> Option<&PngBytes> {
        self.background_png.as_ref()
    }
    pub fn placeholders(&self) -> &[PlaceholderInput] {
        &self.placeholders
    }
    pub fn page_number(&self) -> Option<&PageNumberInput> {
        self.page_number.as_ref()
    }
}

/// Scheme colours cannot carry transparency.
///
/// ```compile_fail
/// use peitho_core::pptx::design::{ThemeColors, RgbColor};
/// fn translucent_theme(colors: &mut ThemeColors) {
///     colors.dark1 = RgbColor::new(1, 2, 3);
/// }
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThemeColors {
    pub dark1: OpaqueColor,
    pub light1: OpaqueColor,
    pub dark2: OpaqueColor,
    pub light2: OpaqueColor,
    pub accents: [OpaqueColor; 6],
    pub hyperlink: OpaqueColor,
    pub followed_hyperlink: OpaqueColor,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThemeFonts {
    pub major: FontPair,
    pub minor: FontPair,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThemeInput {
    pub fonts: ThemeFonts,
    pub colors: ThemeColors,
}

/// Only a design can mint a layout identity. Derived pages retain it with the
/// same design through image loading and package construction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct LayoutId(usize);

/// The complete design, requiring a first layout and unique layout names.
///
/// ```compile_fail
/// use peitho_core::pptx::design::{DesignInput, SlideSize, ThemeInput};
/// fn missing_first_layout(slide_size: SlideSize, theme: ThemeInput) {
///     let _ = DesignInput::new(slide_size, theme, vec![]);
/// }
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DesignInput {
    slide_size: SlideSize,
    theme: ThemeInput,
    root_style: TextStyle,
    title_style: TextStyle,
    first_layout: LayoutInput,
    remaining_layouts: Vec<LayoutInput>,
}

impl DesignInput {
    pub fn new(
        slide_size: SlideSize,
        theme: ThemeInput,
        root_style: TextStyle,
        title_style: TextStyle,
        first_layout: LayoutInput,
        remaining_layouts: Vec<LayoutInput>,
    ) -> std::result::Result<Self, InvalidDesignValue> {
        let mut names = BTreeSet::from([first_layout.name().as_str()]);
        for layout in &remaining_layouts {
            if !names.insert(layout.name().as_str()) {
                return Err(InvalidDesignValue::new(format!(
                    "duplicate layout name {:?}",
                    layout.name().as_str()
                )));
            }
        }
        Ok(Self {
            slide_size,
            theme,
            root_style,
            title_style,
            first_layout,
            remaining_layouts,
        })
    }

    pub fn slide_size(&self) -> SlideSize {
        self.slide_size
    }
    pub fn theme(&self) -> &ThemeInput {
        &self.theme
    }
    /// Modal, converted slide-root metrics used by presentation and body defaults.
    pub fn root_style(&self) -> &TextStyle {
        &self.root_style
    }
    /// Modal level-one title text, falling back to the modal root style.
    pub fn title_style(&self) -> &TextStyle {
        &self.title_style
    }
    pub fn first_layout(&self) -> &LayoutInput {
        &self.first_layout
    }
    pub fn remaining_layouts(&self) -> &[LayoutInput] {
        &self.remaining_layouts
    }

    pub(crate) fn identified_layouts(&self) -> impl Iterator<Item = (LayoutId, &LayoutInput)> {
        self.layouts()
            .enumerate()
            .map(|(index, layout)| (LayoutId(index), layout))
    }

    pub fn layouts(&self) -> impl Iterator<Item = &LayoutInput> {
        std::iter::once(&self.first_layout).chain(&self.remaining_layouts)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaceholderKind {
    Title,
    Body,
    Picture,
    SlideNumber,
}

/// A placeholder identity and inheritance defaults, scoped by its `LayoutParts`.
#[derive(Clone, Debug)]
pub struct Placeholder {
    pub(super) name: Name,
    pub(super) index: u32,
    pub(super) kind: PlaceholderKind,
    pub(super) frame: Rect,
    pub(super) text_styles: Option<TextStyles>,
    pub(super) wrap: BodyWrap,
}

impl Placeholder {
    /// Reference this layout placeholder from a slide with the same type/index
    /// pairing. Titles use the schema's implicit index zero.
    pub fn reference_xml(&self) -> String {
        layout::PlaceholderType::from(self.kind).reference_xml(self.index)
    }

    pub fn name(&self) -> &Name {
        &self.name
    }
    pub fn index(&self) -> u32 {
        self.index
    }
    pub fn kind(&self) -> PlaceholderKind {
        self.kind
    }
    pub fn frame(&self) -> Rect {
        self.frame
    }
    pub fn text_styles(&self) -> Option<&TextStyles> {
        self.text_styles.as_ref()
    }
}

/// A branded layout handle and its immutable placeholder definitions.
pub struct LayoutParts<'package> {
    handle: LayoutHandle<'package>,
    placeholders: Vec<Placeholder>,
    page_number: Option<Placeholder>,
}

impl<'package> LayoutParts<'package> {
    pub fn handle(&self) -> LayoutHandle<'package> {
        self.handle
    }
    pub fn placeholders(&self) -> &[Placeholder] {
        &self.placeholders
    }
    pub fn page_number(&self) -> Option<&Placeholder> {
        self.page_number.as_ref()
    }
}

/// The design's first and remaining layouts, usable only inside `build`'s scope.
/// The notes master is implicit in `Package::add_notes`.
pub struct DesignParts<'package> {
    first_layout: LayoutParts<'package>,
    remaining_layouts: Vec<LayoutParts<'package>>,
}

impl<'package> DesignParts<'package> {
    /// Reference the notes master's body placeholder from a notes slide.
    pub fn notes_body_reference_xml(&self) -> String {
        layout::PlaceholderType::Body.reference_xml(NOTES_BODY_INDEX)
    }

    pub(crate) fn layout(&self, id: LayoutId) -> &LayoutParts<'package> {
        match id.0 {
            0 => &self.first_layout,
            index => &self.remaining_layouts[index - 1],
        }
    }

    pub fn first_layout(&self) -> &LayoutParts<'package> {
        &self.first_layout
    }
    pub fn remaining_layouts(&self) -> &[LayoutParts<'package>] {
        &self.remaining_layouts
    }
    pub fn layouts(&self) -> impl Iterator<Item = &LayoutParts<'package>> {
        std::iter::once(&self.first_layout).chain(&self.remaining_layouts)
    }
}

/// Register the entire design before calling a scope that adds slides or simply
/// calls `finish()`. The package is owned, because `finish(self)` consumes it.
///
/// Branded design parts cannot escape their package scope:
///
/// ```compile_fail
/// use peitho_core::pptx::{design::DesignInput, test_support::build_design};
/// fn escape(input: &DesignInput) {
///     let _ = build_design(input, |_, parts| Ok(parts));
/// }
/// ```
///
/// ```no_run
/// use peitho_core::pptx::{design::DesignInput, test_support::build_design};
/// fn escape(input: &DesignInput) {
///     let _ = build_design(input, |_, parts| Ok(()));
/// }
/// ```
///
/// Nor can a layout from one design own a slide in another package:
///
/// ```compile_fail
/// use peitho_core::pptx::{design::DesignInput, test_support::build_design};
/// fn foreign_layout(input: &DesignInput) {
///     build_design(input, |_, first| {
///         build_design(input, |mut second, second_parts| {
///             second.add_slide(first.first_layout().handle(), |_| "<p:cSld/>");
///             Ok(())
///         })
///     }).unwrap();
/// }
/// ```
///
/// ```no_run
/// use peitho_core::pptx::{design::DesignInput, test_support::build_design};
/// fn foreign_layout(input: &DesignInput) {
///     build_design(input, |_, first| {
///         build_design(input, |mut second, second_parts| {
///             second.add_slide(second_parts.first_layout().handle(), |_| "<p:cSld/>");
///             Ok(())
///         })
///     }).unwrap();
/// }
/// ```
pub(crate) fn build<T>(
    input: &DesignInput,
    build: impl for<'package> FnOnce(Package<'package>, DesignParts<'package>) -> Result<T>,
) -> Result<T> {
    let xml = DesignXml {
        presentation_body: master::presentation(input),
        slide_theme_body: master::theme(&input.theme),
        notes_theme_body: master::theme(&input.theme),
    };
    let slide_master = master::slide_master(input);
    let notes_master = master::notes_master(input);
    let first = layout::prepare(&input.first_layout);
    let remaining: Vec<_> = input
        .remaining_layouts
        .iter()
        .map(layout::prepare)
        .collect();
    let design = DesignBodies::new(
        xml,
        move |_| slide_master,
        move |writer: &mut super::package::PartWriter<'_, '_>| first.body.write(writer),
        move |_| notes_master,
    );
    Package::build(design, |mut package, master, first_handle| {
        let first_layout = LayoutParts {
            handle: first_handle,
            placeholders: first.placeholders,
            page_number: first.page_number,
        };
        let remaining_layouts = remaining
            .into_iter()
            .map(|layout| {
                let handle = package.add_layout(master, |writer| layout.body.write(writer));
                LayoutParts {
                    handle,
                    placeholders: layout.placeholders,
                    page_number: layout.page_number,
                }
            })
            .collect();
        build(
            package,
            DesignParts {
                first_layout,
                remaining_layouts,
            },
        )
    })
}
