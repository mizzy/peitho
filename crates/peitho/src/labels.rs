//! Colored `note:` / `help:` / `warning:` prefixes for the CLI's
//! cargo-shaped report lines.
//!
//! Every such label the CLI prints must come from [`LabelStyle`]. A
//! hardcoded `"note: "` literal silently loses its color, which is exactly
//! how the watch notes went plain (issue #514) while the neighbouring
//! `error:` / `help:` block stayed styled.
//!
//! This lives in the library rather than next to the binary's `diagnostics`
//! module because warning sites exist on both sides of that split (browser
//! auto-open warnings are emitted from `browser.rs`, which the binary cannot
//! lend its private modules to).

use std::io::IsTerminal;

/// Whether colored output is wanted at all, independent of the stream: the
/// same gate the terminal diagnostic renderer uses, so a single `NO_COLOR`
/// setting governs every styled byte the CLI writes.
pub fn colors_enabled_by_env() -> bool {
    let no_color = std::env::var_os("NO_COLOR").is_some_and(|value| !value.is_empty());
    let dumb_term = std::env::var_os("TERM").is_some_and(|term| term == "dumb");
    !no_color && !dumb_term
}

/// Colored `label: ` prefixes, gated on the target stream being a TTY plus
/// [`colors_enabled_by_env`].
///
/// Sites that write to a `&mut dyn Write` cannot derive the style themselves
/// (a trait object carries no `IsTerminal`), so they take a `LabelStyle`
/// threaded down from wherever the concrete stream was created.
#[derive(Clone, Copy)]
pub struct LabelStyle {
    colors: bool,
}

impl LabelStyle {
    pub const PLAIN: Self = Self { colors: false };

    pub const COLORED: Self = Self { colors: true };

    pub fn for_stream(stream: &impl IsTerminal) -> Self {
        Self {
            colors: stream.is_terminal() && colors_enabled_by_env(),
        }
    }

    /// The style for the process's real stderr, for `eprintln!` sites that
    /// write there directly instead of through a passed-in writer.
    pub fn for_stderr() -> Self {
        Self::for_stream(&std::io::stderr())
    }

    pub fn warning(self) -> &'static str {
        self.pick("warning: ", "\x1b[1;33mwarning:\x1b[0m ")
    }

    pub fn note(self) -> &'static str {
        self.pick("note: ", "\x1b[1;32mnote:\x1b[0m ")
    }

    pub fn help(self) -> &'static str {
        self.pick("help: ", "\x1b[1;33mhelp:\x1b[0m ")
    }

    fn pick(self, plain: &'static str, styled: &'static str) -> &'static str {
        if self.colors {
            styled
        } else {
            plain
        }
    }
}

/// Render a retained planning diagnostic when export has successfully built.
/// This function performs no I/O and always obtains severity labels from the
/// same style as the CLI's other diagnostics.
pub fn render_pptx_diagnostic(
    diagnostic: &peitho_core::export::measured::capture::CaptureDiagnostic,
    style: LabelStyle,
) -> String {
    render_shared_diagnostic(diagnostic, ExportFormat::PowerPoint, style)
}

#[derive(Clone, Copy)]
enum ExportFormat {
    PowerPoint,
    Keynote,
}

impl ExportFormat {
    fn extension(self) -> &'static str {
        match self {
            Self::PowerPoint => ".pptx",
            Self::Keynote => ".keyx",
        }
    }
}

/// Render the public Keynote stream, preserving structured severity and source
/// locations without assuming another application's font or list behavior.
pub fn render_keyx_diagnostic(
    diagnostic: &peitho_core::keyx::KeyxDiagnostic,
    style: LabelStyle,
) -> String {
    use peitho_core::export::measured::capture::DiagnosticSeverity;
    use peitho_core::keyx::{
        format_diagnostic_points, AutomaticNumberingLostReason, CellSide, KeynoteDiagnosticKind,
        KeyxDiagnostic,
    };
    match diagnostic {
        KeyxDiagnostic::Shared(fact) => {
            render_shared_diagnostic(fact, ExportFormat::Keynote, style)
        }
        KeyxDiagnostic::Keynote(fact) => {
            let label = match fact.severity() {
                DiagnosticSeverity::Note => style.note(),
                DiagnosticSeverity::Warning => style.warning(),
            };
            let message = match fact.kind() {
                KeynoteDiagnosticKind::CellPaddingRaisedToMinimum(cell) => {
                    let sides = cell
                        .sides()
                        .iter()
                        .map(|raise| {
                            let side = match raise.side() {
                                CellSide::Left => "left",
                                CellSide::Top => "top",
                                CellSide::Right => "right",
                                CellSide::Bottom => "bottom",
                            };
                            let amount = format_diagnostic_points(raise.amount_emu() / 12700.0);
                            format!("{side} +{amount} pt")
                        })
                        .collect::<Vec<_>>()
                        .join(", ");
                    format!(
                        "row {} column {}: cell padding raised to Keynote's minimum: {sides}",
                        cell.row(),
                        cell.column()
                    )
                }
                KeynoteDiagnosticKind::AutomaticNumberingLost {
                    reason,
                    pages,
                    first,
                } => {
                    let reason = match reason {
                        AutomaticNumberingLostReason::Prefix => "the measured number has a prefix",
                        AutomaticNumberingLostReason::LineBreakInNumberText => {
                            "the measured number text contains a line or paragraph break"
                        }
                        AutomaticNumberingLostReason::NotPhysicalNumber => {
                            "a measured number differs from its physical slide position"
                        }
                    };
                    let unit = if *pages == 1 { "page" } else { "pages" };
                    format!("automatic page numbering was replaced with measured text on {pages} {unit} because {reason}; first: {first}")
                }
            };
            format!("{label}{}: {message}", fact.location())
        }
    }
}

fn render_shared_diagnostic(
    diagnostic: &peitho_core::export::measured::capture::CaptureDiagnostic,
    format: ExportFormat,
    style: LabelStyle,
) -> String {
    use peitho_core::export::measured::capture::{DiagnosticKind, DiagnosticSeverity, FontScript};
    use peitho_core::export::measured::links::PlainTextReason;
    use peitho_core::export::measured::measure::{FragmentRasterReason, TableRasterReason};
    let label = match diagnostic.severity() {
        DiagnosticSeverity::Note => style.note(),
        DiagnosticSeverity::Warning => style.warning(),
    };
    let message = match &diagnostic.kind {
        DiagnosticKind::UnconfirmedWebfontFamily { family, reason } => {
            use peitho_core::export::measured::font_names::FontNameReason;
            let reason = match reason {
                FontNameReason::NoReadableMatch => "no readable deck font file matches it",
                FontNameReason::InapplicableNames => "its name records do not establish a family using the export rule",
                FontNameReason::ConflictingResults => "matching deck font files disagree on its family",
            };
            format!("font {family:?} keeps Chrome's reported family name because {reason}")
        }
        DiagnosticKind::NetworkIdleTimeout { budget, in_flight_urls } => {
            let pending = if in_flight_urls.is_empty() {
                "no requests currently in flight".to_owned()
            } else {
                format!("in-flight URLs: {}", in_flight_urls.iter().take(3)
                    .map(|url| format!("{url:?}")).collect::<Vec<_>>().join(", "))
            };
            match format {
                ExportFormat::PowerPoint => format!("PPTX network activity did not stop within {} seconds; {pending}; continuing with page measurement", budget.as_secs_f64()),
                ExportFormat::Keynote => format!("network activity did not stop within {} seconds before the Keynote export measured the page; {pending}; continuing with page measurement", budget.as_secs_f64()),
            }
        }
        // keyx::build rejects these two emitter-only facts at its shared boundary.
        DiagnosticKind::AdjacentOrderedLists => match format {
            ExportFormat::PowerPoint => "adjacent ordered lists are numbered as one list in PowerPoint",
            ExportFormat::Keynote => "adjacent ordered lists occur in the source",
        }.into(),
        DiagnosticKind::ListLevelClamped { .. } => match format {
            ExportFormat::PowerPoint => "list nesting exceeds nine levels; nesting and numbering beyond level nine are flattened",
            ExportFormat::Keynote => "list levels deeper than nine were written at level nine",
        }.into(),
        DiagnosticKind::ForbiddenXmlCharacters { characters } => {
            let characters = characters.iter().map(|c| format!("U+{:04X}", u32::from(*c))).collect::<Vec<_>>().join(", ");
            match format {
                ExportFormat::PowerPoint => format!("removed characters forbidden in XML 1.0: {characters}"),
                // keyx::build rejects this fact; keyx does not remove these characters.
                ExportFormat::Keynote => format!("text contains {characters}"),
            }
        }
        DiagnosticKind::UnfilledSlot { layout, slot } => format!("layout {layout:?}, slot {slot:?}: no slide fills this slot; no placeholder is created"),
        DiagnosticKind::RasterizedTable { reason } => {
            let cause = match reason {
                TableRasterReason::NonTilingCells => "its cells do not tile the table box",
                TableRasterReason::ClippedOrTransformed => "the table is clipped or transformed by CSS",
                TableRasterReason::ConflictingCellBorders => "adjacent cells draw different borders on one edge",
                TableRasterReason::SeparateCellBorders => "adjacent cells draw separate borders on one edge",
                TableRasterReason::UnsupportedCellBorders => "its borders cannot be represented as table cell borders",
            };
            format!("table was exported as an image because {cause}")
        },
        DiagnosticKind::RasterizedFragment { reason: None | Some(FragmentRasterReason::UnsupportedPicturePainting) } => "content is rasterized as a picture".into(),
        DiagnosticKind::RasterizedFragment { reason: Some(reason) } => {
            let detail = fragment_raster_reason(reason, format);
            format!("content was exported as an image because {detail}")
        },
        DiagnosticKind::RasterizedSlot { reasons } => {
            let causes = reasons.iter().map(|trigger| format!("fragment '{}': {}", trigger.fragment, fragment_raster_reason(&trigger.reason, format))).collect::<Vec<_>>().join("; ");
            format!("the whole slot was exported as one image because {causes}")
        },
        DiagnosticKind::HiddenFragment => "content is hidden by the layout's CSS and was not exported".into(),
        DiagnosticKind::Decoration { kind, detail } => {
            use peitho_core::export::measured::capture::ExportDecorationKind;
            let mut message = if *kind == ExportDecorationKind::ClipText {
                match format {
                    ExportFormat::PowerPoint => "gradient text remains in the background; editing the text in PowerPoint will not change its visible ink",
                    ExportFormat::Keynote => "gradient text ink was written into the captured background image",
                }.into()
            } else {
                format!("{} remains in the background", decoration_name(*kind))
            };
            if let Some(detail) = detail {
                message.push_str(": ");
                for character in detail.chars() {
                    if character.is_control() {
                        message.extend(character.escape_default());
                    } else {
                        message.push(character);
                    }
                }
            }
            message
        }
        DiagnosticKind::PlainTextLink { href, reason } => {
            let detail = match reason {
                PlainTextReason::Relative => "is kept as plain text",
                PlainTextReason::UnsupportedScheme => match format {
                    ExportFormat::PowerPoint => "uses a scheme a pptx hyperlink does not support and is kept as plain text",
                    ExportFormat::Keynote => "was written as plain text because its scheme is outside peitho's supported hyperlink schemes",
                },
            };
            format!("link {href:?} {detail}")
        }
        DiagnosticKind::FontFallback { css_family, script, variant, selected, others } => {
            let script = match script { FontScript::Latin => "Latin", FontScript::EastAsian => "East Asian" };
            let others = others.iter().map(|font| format!("{:?}", font.family().as_str())).collect::<Vec<_>>().join(", ");
            match format {
                ExportFormat::PowerPoint => format!("{script} font probe {variant} for {css_family:?} resolves to {:?}; other glyphs use {others}; per-glyph fallback fonts are not written to the pptx; PowerPoint will use the written family there", selected.family().as_str()),
                // This probe's winner can differ from the aggregate family
                // selected for emission, which this fact does not carry.
                ExportFormat::Keynote => format!("{script} font probe {variant} for {css_family:?} resolves to {:?}; other glyphs use {others}; per-glyph fallback fonts are not written to the {}", selected.family().as_str(), format.extension()),
            }
        }
        DiagnosticKind::FontVariant { css_family, script, variant, actual, selected } => {
            let script = match script { FontScript::Latin => "Latin", FontScript::EastAsian => "East Asian" };
            match format {
                ExportFormat::PowerPoint => format!("{script} font variant {variant} for {css_family:?} draws {:?}; this drawn font is not written to the pptx for this variant; PowerPoint will use the written family {:?} there", actual.family().as_str(), selected.family().as_str()),
                ExportFormat::Keynote => format!("{script} font variant {variant} for {css_family:?} draws {:?}; this drawn font is not written to the {} for this variant; peitho wrote family {:?} with the measured bold and italic flags", actual.family().as_str(), format.extension(), selected.family().as_str()),
            }
        }
        DiagnosticKind::CustomFont { family } => match format {
            ExportFormat::PowerPoint => format!("font {family:?} is not embedded; recipients without it will see substitution and different line breaks"),
            ExportFormat::Keynote => format!("font {family:?} is not embedded in the {}; Keynote shows a substitute font on a computer without it", format.extension()),
        },
        DiagnosticKind::PrivateSystemFont { family } => match format {
            ExportFormat::PowerPoint => format!("PowerPoint cannot use the system UI font {family:?}; it will substitute it with different widths and line breaks; naming a real font in the theme's font-family avoids this"),
            ExportFormat::Keynote => format!("private system font family {family:?} was written as is; name a portable font in the theme's font-family"),
        },
        DiagnosticKind::MissingPageNumber { pages, first } => {
            let affected = if *pages == 1 { "page has" } else { "pages have" };
            format!("page numbers are enabled but {pages} {affected} no measured page number, first: {first}")
        }
    };
    format!("{label}{}: {message}", diagnostic.location)
}

fn decoration_name(
    kind: peitho_core::export::measured::capture::ExportDecorationKind,
) -> &'static str {
    use peitho_core::export::measured::capture::ExportDecorationKind;
    match kind {
        ExportDecorationKind::Gradient => "in-content gradient",
        ExportDecorationKind::Shadow => "in-content shadow",
        ExportDecorationKind::Image => "in-content background image",
        ExportDecorationKind::Border => "in-content border",
        ExportDecorationKind::Radius => "in-content corner radius",
        ExportDecorationKind::Fill => "in-content fill",
        ExportDecorationKind::Generated => "generated content",
        ExportDecorationKind::Outline => "in-content outline",
        ExportDecorationKind::Filter => "in-content filter",
        ExportDecorationKind::BackdropFilter => "in-content backdrop filter",
        ExportDecorationKind::MixBlendMode => "in-content blend mode",
        ExportDecorationKind::ListImage => "list marker image",
        ExportDecorationKind::PageNumberDecoration => "page-number decoration",
        ExportDecorationKind::ClipText => "gradient text",
        ExportDecorationKind::GeneratedDecoration => "generated decoration",
        ExportDecorationKind::JoiningDecoration => "joined-fragment decoration",
        ExportDecorationKind::BorderImage => "in-content border image",
    }
}

fn fragment_raster_reason(
    reason: &peitho_core::export::measured::measure::FragmentRasterReason,
    format: ExportFormat,
) -> String {
    use peitho_core::export::measured::measure::FragmentRasterReason;
    match reason {
        FragmentRasterReason::EmbeddedElement { tag } => {
            format!("it contains an embedded <{tag}> element")
        }
        FragmentRasterReason::UnseparableMarkerPaint => {
            "its retained list marker paint cannot be separated from item text".into()
        }
        FragmentRasterReason::NonLeftListMarker => {
            "a native list marker requires left-aligned paragraph text".into()
        }
        FragmentRasterReason::MultipleCellParagraphs => {
            "a table cell contains multiple paragraphs".into()
        }
        FragmentRasterReason::TextLeavingCell => "text leaves its table cell".into(),
        FragmentRasterReason::RightToLeft => {
            "right-to-left text cannot be represented as native text".into()
        }
        FragmentRasterReason::UnsupportedAlignment { value } => {
            format!("text-align {value:?} cannot be represented as native text")
        }
        FragmentRasterReason::TextAlignLast { value } => {
            format!("text-align-last {value:?} cannot be represented as native text")
        }
        FragmentRasterReason::PartiallyHidden => "CSS hides part of its content".into(),
        FragmentRasterReason::FlexOrGrid => {
            "its text is directly inside a flex or grid container".into()
        }
        FragmentRasterReason::MultiColumn => "its text uses multiple CSS columns".into(),
        FragmentRasterReason::NonStackedParagraphs => {
            "its paragraphs are not vertically stacked in source order".into()
        }
        FragmentRasterReason::FirstParagraphAboveBox => "its text starts above its own box".into(),
        FragmentRasterReason::InlineMidLineWrap => {
            "an inline fragment starts mid-line and wraps".into()
        }
        FragmentRasterReason::AmbiguousInlineStart => {
            "a shifted inline makes its starting line ambiguous".into()
        }
        FragmentRasterReason::InlineProbeRewrap => {
            "line measurement probes rewrap its inline text".into()
        }
        FragmentRasterReason::UnrepresentableInlineContent => {
            "in-flow content cannot share its native text geometry".into()
        }
        FragmentRasterReason::RawHtmlInContainer => {
            "raw HTML inside a list or blockquote needs browser painting".into()
        }
        FragmentRasterReason::ThematicBreakInContainer => {
            "a thematic break inside a list or blockquote needs browser painting".into()
        }
        FragmentRasterReason::BoxlessRoot => {
            "its root has no box but its descendants are visible".into()
        }
        FragmentRasterReason::NoGlyphInk => {
            "its glyphs have no measurable native line geometry".into()
        }
        FragmentRasterReason::ZeroLineExtent => "its text has a zero-height line box".into(),
        FragmentRasterReason::UnsupportedPicturePainting => {
            "its CSS painting cannot be represented as a native picture".into()
        }
        FragmentRasterReason::ExifOrientation => match format {
            ExportFormat::PowerPoint => {
                "its EXIF orientation cannot be safely carried by a native PPTX picture"
            }
            ExportFormat::Keynote => {
                "the image has an EXIF orientation, so peitho wrote what the browser drew"
            }
        }
        .into(),
        FragmentRasterReason::UnreliableImageOrientation => {
            "its orientation metadata could not be read reliably".into()
        }
        FragmentRasterReason::UnsupportedPictureGeometry { property, value } => {
            format!("computed {property} {value:?} cannot be represented as a native picture")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_diagnostic_strings_pin_every_variant_for_both_formats() {
        use peitho_core::export::measured::{
            capture::{
                CaptureDiagnostic, DiagnosticKind, ExportDecorationKind, FontScript, FontVariant,
            },
            links::PlainTextReason,
            measure::{
                FragmentRasterReason, MeasurementLocation, SlotRasterReason, TableRasterReason,
            },
        };
        // Each exhaustive match and its fixtures come from the same entries.
        // Adding an enum variant cannot leave the pin/sweep corpus unchanged.
        macro_rules! exhaustive {
            ($ty:ty; $($pattern:pat => $values:expr),+ $(,)?) => {{
                let cases = [$($values),+].into_iter().flatten().collect::<Vec<_>>();
                for (kind, _) in &cases {
                    let kind: &$ty = kind;
                    match kind { $($pattern => ()),+ }
                }
                cases
            }};
        }
        let font = |family: &str| {
            peitho_core::export::measured::test_support::resolved_font(family, false)
        };
        // PowerPoint literals below are transcribed from main's labels.rs.
        // Neither formatter supplies any expected text.
        let tables = exhaustive! { TableRasterReason;
            TableRasterReason::NonTilingCells => vec![(TableRasterReason::NonTilingCells, "table was exported as an image because its cells do not tile the table box")],
            TableRasterReason::ClippedOrTransformed => vec![(TableRasterReason::ClippedOrTransformed, "table was exported as an image because the table is clipped or transformed by CSS")],
            TableRasterReason::ConflictingCellBorders => vec![(TableRasterReason::ConflictingCellBorders, "table was exported as an image because adjacent cells draw different borders on one edge")],
            TableRasterReason::SeparateCellBorders => vec![(TableRasterReason::SeparateCellBorders, "table was exported as an image because adjacent cells draw separate borders on one edge")],
            TableRasterReason::UnsupportedCellBorders => vec![(TableRasterReason::UnsupportedCellBorders, "table was exported as an image because its borders cannot be represented as table cell borders")],
        };
        let fragments = exhaustive! { FragmentRasterReason;
            FragmentRasterReason::EmbeddedElement { .. } => vec![(
                FragmentRasterReason::EmbeddedElement { tag: "svg".into() },
                (
                    "content was exported as an image because it contains an embedded <svg> element",
                    "content was exported as an image because it contains an embedded <svg> element",
                    "the whole slot was exported as one image because fragment 'body:1': it contains an embedded <svg> element",
                    "the whole slot was exported as one image because fragment 'body:1': it contains an embedded <svg> element",
                ),
            )],
            FragmentRasterReason::UnseparableMarkerPaint => vec![(
                FragmentRasterReason::UnseparableMarkerPaint,
                (
                    "content was exported as an image because its retained list marker paint cannot be separated from item text",
                    "content was exported as an image because its retained list marker paint cannot be separated from item text",
                    "the whole slot was exported as one image because fragment 'body:1': its retained list marker paint cannot be separated from item text",
                    "the whole slot was exported as one image because fragment 'body:1': its retained list marker paint cannot be separated from item text",
                ),
            )],
            FragmentRasterReason::NonLeftListMarker => vec![(
                FragmentRasterReason::NonLeftListMarker,
                (
                    "content was exported as an image because a native list marker requires left-aligned paragraph text",
                    "content was exported as an image because a native list marker requires left-aligned paragraph text",
                    "the whole slot was exported as one image because fragment 'body:1': a native list marker requires left-aligned paragraph text",
                    "the whole slot was exported as one image because fragment 'body:1': a native list marker requires left-aligned paragraph text",
                ),
            )],
            FragmentRasterReason::MultipleCellParagraphs => vec![(
                FragmentRasterReason::MultipleCellParagraphs,
                (
                    "content was exported as an image because a table cell contains multiple paragraphs",
                    "content was exported as an image because a table cell contains multiple paragraphs",
                    "the whole slot was exported as one image because fragment 'body:1': a table cell contains multiple paragraphs",
                    "the whole slot was exported as one image because fragment 'body:1': a table cell contains multiple paragraphs",
                ),
            )],
            FragmentRasterReason::TextLeavingCell => vec![(
                FragmentRasterReason::TextLeavingCell,
                (
                    "content was exported as an image because text leaves its table cell",
                    "content was exported as an image because text leaves its table cell",
                    "the whole slot was exported as one image because fragment 'body:1': text leaves its table cell",
                    "the whole slot was exported as one image because fragment 'body:1': text leaves its table cell",
                ),
            )],
            FragmentRasterReason::RightToLeft => vec![(
                FragmentRasterReason::RightToLeft,
                (
                    "content was exported as an image because right-to-left text cannot be represented as native text",
                    "content was exported as an image because right-to-left text cannot be represented as native text",
                    "the whole slot was exported as one image because fragment 'body:1': right-to-left text cannot be represented as native text",
                    "the whole slot was exported as one image because fragment 'body:1': right-to-left text cannot be represented as native text",
                ),
            )],
            FragmentRasterReason::UnsupportedAlignment { .. } => vec![(
                FragmentRasterReason::UnsupportedAlignment { value: "match-parent".into() },
                (
                    "content was exported as an image because text-align \"match-parent\" cannot be represented as native text",
                    "content was exported as an image because text-align \"match-parent\" cannot be represented as native text",
                    "the whole slot was exported as one image because fragment 'body:1': text-align \"match-parent\" cannot be represented as native text",
                    "the whole slot was exported as one image because fragment 'body:1': text-align \"match-parent\" cannot be represented as native text",
                ),
            )],
            FragmentRasterReason::TextAlignLast { .. } => vec![(
                FragmentRasterReason::TextAlignLast { value: "center".into() },
                (
                    "content was exported as an image because text-align-last \"center\" cannot be represented as native text",
                    "content was exported as an image because text-align-last \"center\" cannot be represented as native text",
                    "the whole slot was exported as one image because fragment 'body:1': text-align-last \"center\" cannot be represented as native text",
                    "the whole slot was exported as one image because fragment 'body:1': text-align-last \"center\" cannot be represented as native text",
                ),
            )],
            FragmentRasterReason::PartiallyHidden => vec![(
                FragmentRasterReason::PartiallyHidden,
                (
                    "content was exported as an image because CSS hides part of its content",
                    "content was exported as an image because CSS hides part of its content",
                    "the whole slot was exported as one image because fragment 'body:1': CSS hides part of its content",
                    "the whole slot was exported as one image because fragment 'body:1': CSS hides part of its content",
                ),
            )],
            FragmentRasterReason::FlexOrGrid => vec![(
                FragmentRasterReason::FlexOrGrid,
                (
                    "content was exported as an image because its text is directly inside a flex or grid container",
                    "content was exported as an image because its text is directly inside a flex or grid container",
                    "the whole slot was exported as one image because fragment 'body:1': its text is directly inside a flex or grid container",
                    "the whole slot was exported as one image because fragment 'body:1': its text is directly inside a flex or grid container",
                ),
            )],
            FragmentRasterReason::MultiColumn => vec![(
                FragmentRasterReason::MultiColumn,
                (
                    "content was exported as an image because its text uses multiple CSS columns",
                    "content was exported as an image because its text uses multiple CSS columns",
                    "the whole slot was exported as one image because fragment 'body:1': its text uses multiple CSS columns",
                    "the whole slot was exported as one image because fragment 'body:1': its text uses multiple CSS columns",
                ),
            )],
            FragmentRasterReason::NonStackedParagraphs => vec![(
                FragmentRasterReason::NonStackedParagraphs,
                (
                    "content was exported as an image because its paragraphs are not vertically stacked in source order",
                    "content was exported as an image because its paragraphs are not vertically stacked in source order",
                    "the whole slot was exported as one image because fragment 'body:1': its paragraphs are not vertically stacked in source order",
                    "the whole slot was exported as one image because fragment 'body:1': its paragraphs are not vertically stacked in source order",
                ),
            )],
            FragmentRasterReason::FirstParagraphAboveBox => vec![(
                FragmentRasterReason::FirstParagraphAboveBox,
                (
                    "content was exported as an image because its text starts above its own box",
                    "content was exported as an image because its text starts above its own box",
                    "the whole slot was exported as one image because fragment 'body:1': its text starts above its own box",
                    "the whole slot was exported as one image because fragment 'body:1': its text starts above its own box",
                ),
            )],
            FragmentRasterReason::InlineMidLineWrap => vec![(
                FragmentRasterReason::InlineMidLineWrap,
                (
                    "content was exported as an image because an inline fragment starts mid-line and wraps",
                    "content was exported as an image because an inline fragment starts mid-line and wraps",
                    "the whole slot was exported as one image because fragment 'body:1': an inline fragment starts mid-line and wraps",
                    "the whole slot was exported as one image because fragment 'body:1': an inline fragment starts mid-line and wraps",
                ),
            )],
            FragmentRasterReason::AmbiguousInlineStart => vec![(
                FragmentRasterReason::AmbiguousInlineStart,
                (
                    "content was exported as an image because a shifted inline makes its starting line ambiguous",
                    "content was exported as an image because a shifted inline makes its starting line ambiguous",
                    "the whole slot was exported as one image because fragment 'body:1': a shifted inline makes its starting line ambiguous",
                    "the whole slot was exported as one image because fragment 'body:1': a shifted inline makes its starting line ambiguous",
                ),
            )],
            FragmentRasterReason::InlineProbeRewrap => vec![(
                FragmentRasterReason::InlineProbeRewrap,
                (
                    "content was exported as an image because line measurement probes rewrap its inline text",
                    "content was exported as an image because line measurement probes rewrap its inline text",
                    "the whole slot was exported as one image because fragment 'body:1': line measurement probes rewrap its inline text",
                    "the whole slot was exported as one image because fragment 'body:1': line measurement probes rewrap its inline text",
                ),
            )],
            FragmentRasterReason::UnrepresentableInlineContent => vec![(
                FragmentRasterReason::UnrepresentableInlineContent,
                (
                    "content was exported as an image because in-flow content cannot share its native text geometry",
                    "content was exported as an image because in-flow content cannot share its native text geometry",
                    "the whole slot was exported as one image because fragment 'body:1': in-flow content cannot share its native text geometry",
                    "the whole slot was exported as one image because fragment 'body:1': in-flow content cannot share its native text geometry",
                ),
            )],
            FragmentRasterReason::RawHtmlInContainer => vec![(
                FragmentRasterReason::RawHtmlInContainer,
                (
                    "content was exported as an image because raw HTML inside a list or blockquote needs browser painting",
                    "content was exported as an image because raw HTML inside a list or blockquote needs browser painting",
                    "the whole slot was exported as one image because fragment 'body:1': raw HTML inside a list or blockquote needs browser painting",
                    "the whole slot was exported as one image because fragment 'body:1': raw HTML inside a list or blockquote needs browser painting",
                ),
            )],
            FragmentRasterReason::ThematicBreakInContainer => vec![(
                FragmentRasterReason::ThematicBreakInContainer,
                (
                    "content was exported as an image because a thematic break inside a list or blockquote needs browser painting",
                    "content was exported as an image because a thematic break inside a list or blockquote needs browser painting",
                    "the whole slot was exported as one image because fragment 'body:1': a thematic break inside a list or blockquote needs browser painting",
                    "the whole slot was exported as one image because fragment 'body:1': a thematic break inside a list or blockquote needs browser painting",
                ),
            )],
            FragmentRasterReason::BoxlessRoot => vec![(
                FragmentRasterReason::BoxlessRoot,
                (
                    "content was exported as an image because its root has no box but its descendants are visible",
                    "content was exported as an image because its root has no box but its descendants are visible",
                    "the whole slot was exported as one image because fragment 'body:1': its root has no box but its descendants are visible",
                    "the whole slot was exported as one image because fragment 'body:1': its root has no box but its descendants are visible",
                ),
            )],
            FragmentRasterReason::NoGlyphInk => vec![(
                FragmentRasterReason::NoGlyphInk,
                (
                    "content was exported as an image because its glyphs have no measurable native line geometry",
                    "content was exported as an image because its glyphs have no measurable native line geometry",
                    "the whole slot was exported as one image because fragment 'body:1': its glyphs have no measurable native line geometry",
                    "the whole slot was exported as one image because fragment 'body:1': its glyphs have no measurable native line geometry",
                ),
            )],
            FragmentRasterReason::ZeroLineExtent => vec![(
                FragmentRasterReason::ZeroLineExtent,
                (
                    "content was exported as an image because its text has a zero-height line box",
                    "content was exported as an image because its text has a zero-height line box",
                    "the whole slot was exported as one image because fragment 'body:1': its text has a zero-height line box",
                    "the whole slot was exported as one image because fragment 'body:1': its text has a zero-height line box",
                ),
            )],
            FragmentRasterReason::UnsupportedPicturePainting => vec![(
                FragmentRasterReason::UnsupportedPicturePainting,
                (
                    "content is rasterized as a picture",
                    "content is rasterized as a picture",
                    "the whole slot was exported as one image because fragment 'body:1': its CSS painting cannot be represented as a native picture",
                    "the whole slot was exported as one image because fragment 'body:1': its CSS painting cannot be represented as a native picture",
                ),
            )],
            FragmentRasterReason::ExifOrientation => vec![(
                FragmentRasterReason::ExifOrientation,
                (
                    "content was exported as an image because its EXIF orientation cannot be safely carried by a native PPTX picture",
                    "content was exported as an image because the image has an EXIF orientation, so peitho wrote what the browser drew",
                    "the whole slot was exported as one image because fragment 'body:1': its EXIF orientation cannot be safely carried by a native PPTX picture",
                    "the whole slot was exported as one image because fragment 'body:1': the image has an EXIF orientation, so peitho wrote what the browser drew",
                ),
            )],
            FragmentRasterReason::UnreliableImageOrientation => vec![(
                FragmentRasterReason::UnreliableImageOrientation,
                (
                    "content was exported as an image because its orientation metadata could not be read reliably",
                    "content was exported as an image because its orientation metadata could not be read reliably",
                    "the whole slot was exported as one image because fragment 'body:1': its orientation metadata could not be read reliably",
                    "the whole slot was exported as one image because fragment 'body:1': its orientation metadata could not be read reliably",
                ),
            )],
            FragmentRasterReason::UnsupportedPictureGeometry { .. } => vec![(
                FragmentRasterReason::UnsupportedPictureGeometry { property: "object-position".into(), value: "min(10px, 20%) 50%".into() },
                (
                    "content was exported as an image because computed object-position \"min(10px, 20%) 50%\" cannot be represented as a native picture",
                    "content was exported as an image because computed object-position \"min(10px, 20%) 50%\" cannot be represented as a native picture",
                    "the whole slot was exported as one image because fragment 'body:1': computed object-position \"min(10px, 20%) 50%\" cannot be represented as a native picture",
                    "the whole slot was exported as one image because fragment 'body:1': computed object-position \"min(10px, 20%) 50%\" cannot be represented as a native picture",
                ),
            )],
        };
        let decorations = exhaustive! { ExportDecorationKind;
            ExportDecorationKind::Gradient => vec![(
                ExportDecorationKind::Gradient,
                (
                    "in-content gradient remains in the background",
                    "in-content gradient remains in the background",
                    "in-content gradient remains in the background: paint detail",
                    "in-content gradient remains in the background: paint detail",
                ),
            )],
            ExportDecorationKind::Shadow => vec![(
                ExportDecorationKind::Shadow,
                (
                    "in-content shadow remains in the background",
                    "in-content shadow remains in the background",
                    "in-content shadow remains in the background: paint detail",
                    "in-content shadow remains in the background: paint detail",
                ),
            )],
            ExportDecorationKind::Image => vec![(
                ExportDecorationKind::Image,
                (
                    "in-content background image remains in the background",
                    "in-content background image remains in the background",
                    "in-content background image remains in the background: paint detail",
                    "in-content background image remains in the background: paint detail",
                ),
            )],
            ExportDecorationKind::Border => vec![(
                ExportDecorationKind::Border,
                (
                    "in-content border remains in the background",
                    "in-content border remains in the background",
                    "in-content border remains in the background: paint detail",
                    "in-content border remains in the background: paint detail",
                ),
            )],
            ExportDecorationKind::Radius => vec![(
                ExportDecorationKind::Radius,
                (
                    "in-content corner radius remains in the background",
                    "in-content corner radius remains in the background",
                    "in-content corner radius remains in the background: paint detail",
                    "in-content corner radius remains in the background: paint detail",
                ),
            )],
            ExportDecorationKind::Fill => vec![(
                ExportDecorationKind::Fill,
                (
                    "in-content fill remains in the background",
                    "in-content fill remains in the background",
                    "in-content fill remains in the background: paint detail",
                    "in-content fill remains in the background: paint detail",
                ),
            )],
            ExportDecorationKind::Generated => vec![(
                ExportDecorationKind::Generated,
                (
                    "generated content remains in the background",
                    "generated content remains in the background",
                    "generated content remains in the background: paint detail",
                    "generated content remains in the background: paint detail",
                ),
            )],
            ExportDecorationKind::Outline => vec![(
                ExportDecorationKind::Outline,
                (
                    "in-content outline remains in the background",
                    "in-content outline remains in the background",
                    "in-content outline remains in the background: paint detail",
                    "in-content outline remains in the background: paint detail",
                ),
            )],
            ExportDecorationKind::Filter => vec![(
                ExportDecorationKind::Filter,
                (
                    "in-content filter remains in the background",
                    "in-content filter remains in the background",
                    "in-content filter remains in the background: paint detail",
                    "in-content filter remains in the background: paint detail",
                ),
            )],
            ExportDecorationKind::BackdropFilter => vec![(
                ExportDecorationKind::BackdropFilter,
                (
                    "in-content backdrop filter remains in the background",
                    "in-content backdrop filter remains in the background",
                    "in-content backdrop filter remains in the background: paint detail",
                    "in-content backdrop filter remains in the background: paint detail",
                ),
            )],
            ExportDecorationKind::MixBlendMode => vec![(
                ExportDecorationKind::MixBlendMode,
                (
                    "in-content blend mode remains in the background",
                    "in-content blend mode remains in the background",
                    "in-content blend mode remains in the background: paint detail",
                    "in-content blend mode remains in the background: paint detail",
                ),
            )],
            ExportDecorationKind::ListImage => vec![(
                ExportDecorationKind::ListImage,
                (
                    "list marker image remains in the background",
                    "list marker image remains in the background",
                    "list marker image remains in the background: paint detail",
                    "list marker image remains in the background: paint detail",
                ),
            )],
            ExportDecorationKind::PageNumberDecoration => vec![(
                ExportDecorationKind::PageNumberDecoration,
                (
                    "page-number decoration remains in the background",
                    "page-number decoration remains in the background",
                    "page-number decoration remains in the background: paint detail",
                    "page-number decoration remains in the background: paint detail",
                ),
            )],
            ExportDecorationKind::ClipText => vec![(
                ExportDecorationKind::ClipText,
                (
                    "gradient text remains in the background; editing the text in PowerPoint will not change its visible ink",
                    "gradient text ink was written into the captured background image",
                    "gradient text remains in the background; editing the text in PowerPoint will not change its visible ink: paint detail",
                    "gradient text ink was written into the captured background image: paint detail",
                ),
            )],
            ExportDecorationKind::GeneratedDecoration => vec![(
                ExportDecorationKind::GeneratedDecoration,
                (
                    "generated decoration remains in the background",
                    "generated decoration remains in the background",
                    "generated decoration remains in the background: paint detail",
                    "generated decoration remains in the background: paint detail",
                ),
            )],
            ExportDecorationKind::JoiningDecoration => vec![(
                ExportDecorationKind::JoiningDecoration,
                (
                    "joined-fragment decoration remains in the background",
                    "joined-fragment decoration remains in the background",
                    "joined-fragment decoration remains in the background: paint detail",
                    "joined-fragment decoration remains in the background: paint detail",
                ),
            )],
            ExportDecorationKind::BorderImage => vec![(
                ExportDecorationKind::BorderImage,
                (
                    "in-content border image remains in the background",
                    "in-content border image remains in the background",
                    "in-content border image remains in the background: paint detail",
                    "in-content border image remains in the background: paint detail",
                ),
            )],
        };
        let links = exhaustive! { PlainTextReason;
            PlainTextReason::Relative => vec![(
                PlainTextReason::Relative,
                (
                    "#local",
                    "link \"#local\" is kept as plain text",
                    "link \"#local\" is kept as plain text",
                ),
            )],
            PlainTextReason::UnsupportedScheme => vec![(
                PlainTextReason::UnsupportedScheme,
                (
                    "javascript:alert(1)",
                    "link \"javascript:alert(1)\" uses a scheme a pptx hyperlink does not support and is kept as plain text",
                    "link \"javascript:alert(1)\" was written as plain text because its scheme is outside peitho's supported hyperlink schemes",
                ),
            )],
        };
        let cases = exhaustive! { DiagnosticKind;
            DiagnosticKind::UnconfirmedWebfontFamily { .. } => [
                (peitho_core::export::measured::font_names::FontNameReason::NoReadableMatch, "font \"Custom\" keeps Chrome's reported family name because no readable deck font file matches it"),
                (peitho_core::export::measured::font_names::FontNameReason::InapplicableNames, "font \"Custom\" keeps Chrome's reported family name because its name records do not establish a family using the export rule"),
                (peitho_core::export::measured::font_names::FontNameReason::ConflictingResults, "font \"Custom\" keeps Chrome's reported family name because matching deck font files disagree on its family"),
            ].into_iter().map(|(reason,message)| (DiagnosticKind::UnconfirmedWebfontFamily {family:"Custom".into(),reason},(message,message,false))).collect::<Vec<_>>(),
            DiagnosticKind::NetworkIdleTimeout { .. } => vec![
                (DiagnosticKind::NetworkIdleTimeout { budget: std::time::Duration::from_secs(20), in_flight_urls: vec!["https://example.test/pending".into()] },
                    (
                        "PPTX network activity did not stop within 20 seconds; in-flight URLs: \"https://example.test/pending\"; continuing with page measurement",
                        "network activity did not stop within 20 seconds before the Keynote export measured the page; in-flight URLs: \"https://example.test/pending\"; continuing with page measurement",
                        false,
                    ),
                ),
                (DiagnosticKind::NetworkIdleTimeout { budget: std::time::Duration::from_secs(20), in_flight_urls: vec![] },
                    (
                        "PPTX network activity did not stop within 20 seconds; no requests currently in flight; continuing with page measurement",
                        "network activity did not stop within 20 seconds before the Keynote export measured the page; no requests currently in flight; continuing with page measurement",
                        false,
                    ),
                ),
                (DiagnosticKind::NetworkIdleTimeout { budget: std::time::Duration::from_millis(1250), in_flight_urls: vec!["one".into(), "two".into(), "three".into(), "four".into()] },
                    (
                        "PPTX network activity did not stop within 1.25 seconds; in-flight URLs: \"one\", \"two\", \"three\"; continuing with page measurement",
                        "network activity did not stop within 1.25 seconds before the Keynote export measured the page; in-flight URLs: \"one\", \"two\", \"three\"; continuing with page measurement",
                        false,
                    ),
                ),
            ],
            DiagnosticKind::AdjacentOrderedLists => vec![
                (DiagnosticKind::AdjacentOrderedLists,
                    (
                        "adjacent ordered lists are numbered as one list in PowerPoint",
                        "adjacent ordered lists occur in the source",
                        true,
                    ),
                ),
            ],
            DiagnosticKind::ListLevelClamped { .. } => vec![
                (DiagnosticKind::ListLevelClamped { list: 9 },
                    (
                        "list nesting exceeds nine levels; nesting and numbering beyond level nine are flattened",
                        "list levels deeper than nine were written at level nine",
                        false,
                    ),
                ),
            ],
            DiagnosticKind::ForbiddenXmlCharacters { .. } => vec![
                (DiagnosticKind::ForbiddenXmlCharacters { characters: vec!['\u{b}', '\u{fffe}'] },
                    (
                        "removed characters forbidden in XML 1.0: U+000B, U+FFFE",
                        "text contains U+000B, U+FFFE",
                        false,
                    ),
                ),
            ],
            DiagnosticKind::UnfilledSlot { .. } => vec![
                (DiagnosticKind::UnfilledSlot { layout: "layout".into(), slot: "aside".into() },
                    (
                        "layout \"layout\", slot \"aside\": no slide fills this slot; no placeholder is created",
                        "layout \"layout\", slot \"aside\": no slide fills this slot; no placeholder is created",
                        false,
                    ),
                ),
            ],
            DiagnosticKind::RasterizedTable { .. } => tables.into_iter().map(|(reason, message)| (DiagnosticKind::RasterizedTable { reason }, (message, message, false))).collect(),
            DiagnosticKind::RasterizedFragment { .. } => std::iter::once((DiagnosticKind::RasterizedFragment { reason: None }, ("content is rasterized as a picture", "content is rasterized as a picture", false))).chain(fragments.iter().map(|(reason, (pptx, keynote, _, _))| (DiagnosticKind::RasterizedFragment { reason: Some(reason.clone()) }, (*pptx, *keynote, false)))).collect(),
            DiagnosticKind::RasterizedSlot { .. } => fragments.iter().map(|(reason, (_, _, pptx, keynote))| (DiagnosticKind::RasterizedSlot { reasons: vec![SlotRasterReason { fragment: "body:1".into(), reason: reason.clone() }] }, (*pptx, *keynote, false))).collect(),
            DiagnosticKind::Decoration { .. } => decorations.into_iter().flat_map(|(kind, (pptx, keynote, pptx_detail, keynote_detail))| [(DiagnosticKind::Decoration { kind, detail: None }, (pptx, keynote, false)), (DiagnosticKind::Decoration { kind, detail: Some("paint detail".into()) }, (pptx_detail, keynote_detail, false))]).collect(),
            DiagnosticKind::PlainTextLink { .. } => links.into_iter().map(|(reason, (href, pptx, keynote))| (DiagnosticKind::PlainTextLink { href: href.into(), reason }, (pptx, keynote, false))).collect(),
            DiagnosticKind::HiddenFragment => vec![
                (DiagnosticKind::HiddenFragment,
                    (
                        "content is hidden by the layout's CSS and was not exported",
                        "content is hidden by the layout's CSS and was not exported",
                        false,
                    ),
                ),
            ],
            DiagnosticKind::FontFallback { .. } => vec![
                (DiagnosticKind::FontFallback { css_family: "Brand, serif".into(), script: FontScript::EastAsian, variant: FontVariant::default(), selected: font("Actual"), others: vec![font("Fallback")] },
                    (
                        "East Asian font probe normal 400 for \"Brand, serif\" resolves to \"Actual\"; other glyphs use \"Fallback\"; per-glyph fallback fonts are not written to the pptx; PowerPoint will use the written family there",
                        "East Asian font probe normal 400 for \"Brand, serif\" resolves to \"Actual\"; other glyphs use \"Fallback\"; per-glyph fallback fonts are not written to the .keyx",
                        false,
                    ),
                ),
            ],
            DiagnosticKind::FontVariant { .. } => vec![
                (DiagnosticKind::FontVariant { css_family: "Brand, serif".into(), script: FontScript::Latin, variant: FontVariant { bold: true, italic: true }, actual: font("Actual"), selected: font("Fallback") },
                    (
                        "Latin font variant italic 700 for \"Brand, serif\" draws \"Actual\"; this drawn font is not written to the pptx for this variant; PowerPoint will use the written family \"Fallback\" there",
                        "Latin font variant italic 700 for \"Brand, serif\" draws \"Actual\"; this drawn font is not written to the .keyx for this variant; peitho wrote family \"Fallback\" with the measured bold and italic flags",
                        false,
                    ),
                ),
            ],
            DiagnosticKind::CustomFont { .. } => vec![
                (DiagnosticKind::CustomFont { family: "Custom".into() },
                    (
                        "font \"Custom\" is not embedded; recipients without it will see substitution and different line breaks",
                        "font \"Custom\" is not embedded in the .keyx; Keynote shows a substitute font on a computer without it",
                        true,
                    ),
                ),
            ],
            DiagnosticKind::PrivateSystemFont { .. } => vec![
                (DiagnosticKind::PrivateSystemFont { family: ".Private".into() },
                    (
                        "PowerPoint cannot use the system UI font \".Private\"; it will substitute it with different widths and line breaks; naming a real font in the theme's font-family avoids this",
                        "private system font family \".Private\" was written as is; name a portable font in the theme's font-family",
                        true,
                    ),
                ),
            ],
            DiagnosticKind::MissingPageNumber { .. } => vec![
                (DiagnosticKind::MissingPageNumber { pages: 1, first: MeasurementLocation::PageNumber { key: "intro".into(), step: 1 } },
                    (
                        "page numbers are enabled but 1 page has no measured page number, first: slide 'intro' step 1, page number",
                        "page numbers are enabled but 1 page has no measured page number, first: slide 'intro' step 1, page number",
                        true,
                    ),
                ),
                (DiagnosticKind::MissingPageNumber { pages: 2, first: MeasurementLocation::PageNumber { key: "intro".into(), step: 1 } },
                    (
                        "page numbers are enabled but 2 pages have no measured page number, first: slide 'intro' step 1, page number",
                        "page numbers are enabled but 2 pages have no measured page number, first: slide 'intro' step 1, page number",
                        true,
                    ),
                ),
            ],
        };
        for (kind, (pptx, keynote, warning)) in cases {
            let diagnostic = CaptureDiagnostic {
                location: MeasurementLocation::Deck,
                kind,
            };
            for style in [LabelStyle::PLAIN, LabelStyle::COLORED] {
                let label = if warning {
                    style.warning()
                } else {
                    style.note()
                };
                assert_eq!(
                    render_pptx_diagnostic(&diagnostic, style),
                    format!("{label}deck: {pptx}"),
                    "{:?}",
                    diagnostic.kind
                );
                let rendered = render_keyx_diagnostic(
                    &peitho_core::keyx::KeyxDiagnostic::Shared(diagnostic.clone()),
                    style,
                );
                assert_eq!(
                    rendered,
                    format!("{label}deck: {keynote}"),
                    "{:?}",
                    diagnostic.kind
                );
                let lowercase = rendered.to_ascii_lowercase();
                for forbidden in ["powerpoint", "pptx"] {
                    assert!(!lowercase.contains(forbidden), "{rendered}");
                }
            }
        }
    }

    #[test]
    fn legacy_css_clipped_picture_keeps_main_terminal_note() {
        let diagnostic = peitho_core::export::measured::capture::CaptureDiagnostic {
            location: peitho_core::export::measured::measure::MeasurementLocation::Deck,
            kind: peitho_core::export::measured::capture::DiagnosticKind::RasterizedFragment {
                reason: Some(
                    peitho_core::export::measured::measure::FragmentRasterReason::UnsupportedPicturePainting,
                ),
            },
        };
        assert_eq!(
            render_pptx_diagnostic(&diagnostic, LabelStyle::PLAIN),
            "note: deck: content is rasterized as a picture"
        );
    }

    #[test]
    fn rasterized_table_notes_report_the_typed_cause_once() {
        use peitho_core::export::measured::{
            capture::{CaptureDiagnostic, DiagnosticKind},
            measure::{MeasurementLocation, TableRasterReason},
        };
        for (reason, cause) in [
            (
                TableRasterReason::NonTilingCells,
                "its cells do not tile the table box",
            ),
            (
                TableRasterReason::ClippedOrTransformed,
                "the table is clipped or transformed by CSS",
            ),
            (
                TableRasterReason::ConflictingCellBorders,
                "adjacent cells draw different borders on one edge",
            ),
            (
                TableRasterReason::SeparateCellBorders,
                "adjacent cells draw separate borders on one edge",
            ),
            (
                TableRasterReason::UnsupportedCellBorders,
                "its borders cannot be represented as table cell borders",
            ),
        ] {
            let diagnostic = CaptureDiagnostic {
                location: MeasurementLocation::Deck,
                kind: DiagnosticKind::RasterizedTable { reason },
            };
            let rendered = render_pptx_diagnostic(&diagnostic, LabelStyle::PLAIN);
            assert_eq!(
                rendered,
                format!("note: deck: table was exported as an image because {cause}")
            );
            assert_eq!(rendered.matches("note:").count(), 1);
        }
    }

    #[test]
    fn pptx_unfilled_slot_note_names_the_layout_and_slot() {
        use peitho_core::export::measured::{
            capture::{CaptureDiagnostic, DiagnosticKind},
            measure::MeasurementLocation,
        };
        let diagnostic = CaptureDiagnostic {
            location: MeasurementLocation::Deck,
            kind: DiagnosticKind::UnfilledSlot {
                layout: "title-body-code".into(),
                slot: "code".into(),
            },
        };
        let rendered = render_pptx_diagnostic(&diagnostic, LabelStyle::PLAIN);
        assert_eq!(rendered, "note: deck: layout \"title-body-code\", slot \"code\": no slide fills this slot; no placeholder is created");
        assert!(render_pptx_diagnostic(&diagnostic, LabelStyle::COLORED)
            .starts_with(LabelStyle::COLORED.note()));
    }

    #[test]
    fn pptx_decoration_details_escape_terminal_controls() {
        use peitho_core::export::measured::{
            capture::{CaptureDiagnostic, DiagnosticKind, ExportDecorationKind},
            measure::MeasurementLocation,
        };
        let diagnostic = CaptureDiagnostic {
            location: MeasurementLocation::Deck,
            kind: DiagnosticKind::Decoration {
                kind: ExportDecorationKind::Gradient,
                detail: Some("page\n\r\t\0\x1b[31m\u{7f}\u{85}".into()),
            },
        };
        let rendered = render_pptx_diagnostic(&diagnostic, LabelStyle::PLAIN);
        assert!(!rendered.chars().any(char::is_control), "{rendered:?}");
        assert!(
            rendered.contains(r"page\n\r\t\u{0}\u{1b}[31m\u{7f}\u{85}"),
            "{rendered}"
        );
    }

    #[test]
    fn pptx_missing_page_number_warning_describes_all_affected_pages() {
        use peitho_core::export::measured::{
            capture::{CaptureDiagnostic, DiagnosticKind},
            measure::MeasurementLocation,
        };
        for (pages, affected) in [(1, "1 page has"), (3, "3 pages have")] {
            let diagnostic = CaptureDiagnostic {
                location: MeasurementLocation::Deck,
                kind: DiagnosticKind::MissingPageNumber {
                    pages,
                    first: MeasurementLocation::PageNumber {
                        key: "intro".into(),
                        step: 1,
                    },
                },
            };
            for style in [LabelStyle::PLAIN, LabelStyle::COLORED] {
                assert_eq!(render_pptx_diagnostic(&diagnostic, style), format!("{}deck: page numbers are enabled but {affected} no measured page number, first: slide 'intro' step 1, page number", style.warning()));
            }
        }
    }

    #[test]
    fn pptx_renderer_covers_every_diagnostic_kind() {
        use peitho_core::export::measured::{
            capture::{
                CaptureDiagnostic, DiagnosticKind, ExportDecorationKind, FontScript, FontVariant,
            },
            links::PlainTextReason,
            measure::MeasurementLocation,
        };
        let actual = peitho_core::export::measured::test_support::resolved_font("Actual", false);
        let fallback = peitho_core::export::measured::test_support::resolved_font("Fallback", true);
        let cases = [
            (DiagnosticKind::NetworkIdleTimeout { budget: std::time::Duration::from_secs(20), in_flight_urls: vec!["https://example.test/pending".into()] }, false, "PPTX network activity did not stop within 20 seconds; in-flight URLs: \"https://example.test/pending\"; continuing with page measurement"),
            (DiagnosticKind::RasterizedFragment { reason: None }, false, "rasterized"),
            (DiagnosticKind::RasterizedTable { reason: peitho_core::export::measured::measure::TableRasterReason::NonTilingCells }, false, "table was exported as an image because its cells do not tile the table box"),
            (DiagnosticKind::Decoration { kind: ExportDecorationKind::Shadow, detail: Some("paint detail".into()) }, false, "shadow remains in the background: paint detail"),
            (DiagnosticKind::Decoration { kind: ExportDecorationKind::ClipText, detail: None }, false, "editing the text in PowerPoint"),
            (DiagnosticKind::PlainTextLink { href: "#local".into(), reason: PlainTextReason::Relative }, false, "link \"#local\" is kept as plain text"),
            (DiagnosticKind::PlainTextLink { href: "javascript:alert(1)".into(), reason: PlainTextReason::UnsupportedScheme }, false, "link \"javascript:alert(1)\" uses a scheme a pptx hyperlink does not support and is kept as plain text"),
            (DiagnosticKind::FontFallback { css_family: "Brand, serif".into(), script: FontScript::EastAsian, variant: FontVariant::default(), selected: actual.clone(), others: vec![fallback.clone()] }, false, "East Asian font probe normal 400 for \"Brand, serif\" resolves to \"Actual\"; other glyphs use \"Fallback\"; per-glyph fallback fonts are not written to the pptx; PowerPoint will use the written family there"),
            (DiagnosticKind::FontVariant { css_family: "Brand, serif".into(), script: FontScript::Latin, variant: FontVariant { bold: true, italic: true }, actual, selected: fallback }, false, "Latin font variant italic 700 for \"Brand, serif\" draws \"Actual\"; this drawn font is not written to the pptx for this variant; PowerPoint will use the written family \"Fallback\" there"),
            (DiagnosticKind::CustomFont { family: "Custom".into() }, true, "font \"Custom\" is not embedded"),
            (DiagnosticKind::PrivateSystemFont { family: ".Private".into() }, true, "PowerPoint cannot use the system UI font \".Private\""),
            (DiagnosticKind::MissingPageNumber { pages: 2, first: MeasurementLocation::PageNumber { key: "intro".into(), step: 1 } }, true, "page numbers are enabled but 2 pages have no measured page number, first: slide 'intro' step 1, page number"),
        ];
        for (kind, warning, expected) in cases {
            let diagnostic = CaptureDiagnostic {
                location: if matches!(kind, DiagnosticKind::MissingPageNumber { .. }) {
                    MeasurementLocation::Deck
                } else {
                    MeasurementLocation::Page {
                        key: "intro".into(),
                        step: 1,
                    }
                },
                kind,
            };
            for style in [LabelStyle::PLAIN, LabelStyle::COLORED] {
                let rendered = render_pptx_diagnostic(&diagnostic, style);
                assert!(
                    rendered.starts_with(if warning {
                        style.warning()
                    } else {
                        style.note()
                    }),
                    "{rendered}"
                );
                assert!(rendered.contains(expected), "{rendered}");
                assert_eq!(rendered.matches("slide 'intro' step 1").count(), 1);
            }
        }
    }

    #[test]
    fn pptx_diagnostics_render_severity_through_label_style() {
        use peitho_core::export::measured::{
            capture::{CaptureDiagnostic, DiagnosticKind},
            measure::MeasurementLocation,
        };
        let diagnostic = CaptureDiagnostic {
            location: MeasurementLocation::Fragment {
                key: "intro".into(),
                step: 1,
                slot: "body".into(),
                fragment: "body:2".into(),
                line: Some(12),
            },
            kind: DiagnosticKind::RasterizedFragment { reason: None },
        };
        for style in [LabelStyle::PLAIN, LabelStyle::COLORED] {
            let rendered = render_pptx_diagnostic(&diagnostic, style);
            assert!(rendered.starts_with(style.note()));
            assert!(rendered.contains(
                "slide 'intro' step 1, slot 'body', fragment 'body:2' at source line 12"
            ));
            assert!(rendered.contains("rasterized"));
            let private = CaptureDiagnostic {
                kind: DiagnosticKind::PrivateSystemFont {
                    family: ".SF NS".into(),
                },
                ..diagnostic.clone()
            };
            let rendered = render_pptx_diagnostic(&private, style);
            assert!(rendered.starts_with(style.warning()));
            for text in [
                ".SF NS",
                "PowerPoint cannot use",
                "substitute",
                "widths",
                "line breaks",
                "font-family",
            ] {
                assert!(rendered.contains(text), "{rendered}");
            }
        }
    }

    #[test]
    fn pptx_emission_notes_use_the_existing_label_renderer() {
        use peitho_core::export::measured::{
            capture::{CaptureDiagnostic, DiagnosticKind},
            measure::MeasurementLocation,
        };
        for (kind, expected) in [
            (
                DiagnosticKind::ListLevelClamped { list: 9 },
                "nesting and numbering beyond level nine are flattened",
            ),
            (
                DiagnosticKind::ForbiddenXmlCharacters {
                    characters: vec!['\u{b}', '\u{c}', '\u{fffe}'],
                },
                "U+000B, U+000C, U+FFFE",
            ),
            (
                DiagnosticKind::ForbiddenXmlCharacters {
                    characters: vec!['\u{fffe}', '\u{b}', '\u{c}', '\u{b}'],
                },
                "U+FFFE, U+000B, U+000C, U+000B",
            ),
        ] {
            let diagnostic = CaptureDiagnostic {
                location: MeasurementLocation::Slot {
                    key: "slide".into(),
                    step: 2,
                    slot: "body".into(),
                },
                kind,
            };
            let mut diagnostics = vec![diagnostic];
            peitho_core::export::measured::test_support::deduplicate_diagnostics(&mut diagnostics);
            assert_eq!(diagnostics.len(), 1);
            for style in [LabelStyle::PLAIN, LabelStyle::COLORED] {
                let text = render_pptx_diagnostic(&diagnostics[0], style);
                assert!(text.starts_with(style.note()));
                assert!(text.contains("slide 'slide' step 2, slot 'body'"));
                assert!(text.contains(expected), "{text}");
            }
        }
    }

    #[test]
    fn pptx_adjacent_ordered_lists_use_a_located_warning() {
        use peitho_core::export::measured::{
            capture::{CaptureDiagnostic, DiagnosticKind},
            measure::MeasurementLocation,
        };
        let diagnostic = CaptureDiagnostic {
            location: MeasurementLocation::Slot {
                key: "lists".into(),
                step: 0,
                slot: "body".into(),
            },
            kind: DiagnosticKind::AdjacentOrderedLists,
        };
        for style in [LabelStyle::PLAIN, LabelStyle::COLORED] {
            assert_eq!(render_pptx_diagnostic(&diagnostic, style), format!(
                "{}slide 'lists' step 0, slot 'body': adjacent ordered lists are numbered as one list in PowerPoint",
                style.warning()
            ));
        }
    }

    #[test]
    fn pptx_notes_body_location_cannot_collide_with_a_layout_slot() {
        use peitho_core::export::measured::{
            capture::{CaptureDiagnostic, DiagnosticKind},
            measure::MeasurementLocation,
        };
        let notes = MeasurementLocation::NotesBody {
            key: "slide".into(),
            step: 2,
        };
        let slot = MeasurementLocation::Slot {
            key: "slide".into(),
            step: 2,
            slot: "Notes body".into(),
        };
        assert_ne!(notes, slot);
        for style in [LabelStyle::PLAIN, LabelStyle::COLORED] {
            for (location, expected) in [
                (notes.clone(), "slide 'slide' step 2, speaker notes"),
                (slot.clone(), "slide 'slide' step 2, slot 'Notes body'"),
            ] {
                let diagnostic = CaptureDiagnostic {
                    location,
                    kind: DiagnosticKind::ForbiddenXmlCharacters {
                        characters: vec!['\u{b}'],
                    },
                };
                assert_eq!(
                    render_pptx_diagnostic(&diagnostic, style),
                    format!(
                        "{}{expected}: removed characters forbidden in XML 1.0: U+000B",
                        style.note()
                    )
                );
            }
        }
    }

    #[test]
    fn fragment_fallback_notes_explain_each_typed_reason_and_hidden_state() {
        use peitho_core::export::measured::{
            capture::{CaptureDiagnostic, DiagnosticKind},
            measure::{FragmentRasterReason, MeasurementLocation},
        };
        let location = MeasurementLocation::Fragment {
            key: "fallback".into(),
            step: 0,
            slot: "body".into(),
            fragment: "body:0".into(),
            line: Some(3),
        };
        // One table supplies both fixtures and an exhaustive match. A new
        // variant cannot silently miss the diagnostic wording test.
        macro_rules! reasons {
            ($fixtures:ident, $expected_fn:ident; $($pattern:pat => $value:expr => $expected:literal),* $(,)?) => {
                fn $expected_fn(reason: &FragmentRasterReason) -> &'static str {
                    match reason { $($pattern => $expected),* }
                }
                let $fixtures = [$($value),*];
            }
        }
        reasons! { reasons, expected;
            FragmentRasterReason::EmbeddedElement { .. } => FragmentRasterReason::EmbeddedElement { tag: "svg".into() } => "embedded <svg>",
            FragmentRasterReason::UnseparableMarkerPaint => FragmentRasterReason::UnseparableMarkerPaint => "retained list marker paint",
            FragmentRasterReason::NonLeftListMarker => FragmentRasterReason::NonLeftListMarker => "left-aligned paragraph",
            FragmentRasterReason::MultipleCellParagraphs => FragmentRasterReason::MultipleCellParagraphs => "multiple paragraphs",
            FragmentRasterReason::TextLeavingCell => FragmentRasterReason::TextLeavingCell => "text leaves its table cell",
            FragmentRasterReason::RightToLeft => FragmentRasterReason::RightToLeft => "right-to-left",
            FragmentRasterReason::UnsupportedAlignment { .. } => FragmentRasterReason::UnsupportedAlignment { value: "match-parent".into() } => "text-align \"match-parent\"",
            FragmentRasterReason::TextAlignLast { .. } => FragmentRasterReason::TextAlignLast { value: "center".into() } => "text-align-last \"center\"",
            FragmentRasterReason::PartiallyHidden => FragmentRasterReason::PartiallyHidden => "CSS hides part",
            FragmentRasterReason::FlexOrGrid => FragmentRasterReason::FlexOrGrid => "flex or grid",
            FragmentRasterReason::MultiColumn => FragmentRasterReason::MultiColumn => "multiple CSS columns",
            FragmentRasterReason::NonStackedParagraphs => FragmentRasterReason::NonStackedParagraphs => "paragraphs are not vertically stacked in source order",
            FragmentRasterReason::FirstParagraphAboveBox => FragmentRasterReason::FirstParagraphAboveBox => "its text starts above its own box",
            FragmentRasterReason::InlineMidLineWrap => FragmentRasterReason::InlineMidLineWrap => "starts mid-line and wraps",
            FragmentRasterReason::AmbiguousInlineStart => FragmentRasterReason::AmbiguousInlineStart => "starting line ambiguous",
            FragmentRasterReason::InlineProbeRewrap => FragmentRasterReason::InlineProbeRewrap => "probes rewrap",
            FragmentRasterReason::UnrepresentableInlineContent => FragmentRasterReason::UnrepresentableInlineContent => "in-flow content",
            FragmentRasterReason::RawHtmlInContainer => FragmentRasterReason::RawHtmlInContainer => "raw HTML",
            FragmentRasterReason::ThematicBreakInContainer => FragmentRasterReason::ThematicBreakInContainer => "thematic break",
            FragmentRasterReason::BoxlessRoot => FragmentRasterReason::BoxlessRoot => "root has no box",
            FragmentRasterReason::NoGlyphInk => FragmentRasterReason::NoGlyphInk => "no measurable native line geometry",
            FragmentRasterReason::ZeroLineExtent => FragmentRasterReason::ZeroLineExtent => "zero-height line box",
            FragmentRasterReason::UnsupportedPicturePainting => FragmentRasterReason::UnsupportedPicturePainting => "content is rasterized as a picture",
            FragmentRasterReason::ExifOrientation => FragmentRasterReason::ExifOrientation => "EXIF orientation cannot be safely carried by a native PPTX picture",
            FragmentRasterReason::UnreliableImageOrientation => FragmentRasterReason::UnreliableImageOrientation => "orientation metadata could not be read reliably",
            FragmentRasterReason::UnsupportedPictureGeometry { .. } => FragmentRasterReason::UnsupportedPictureGeometry { property: "object-position".into(), value: "min(10px, 20%) 50%".into() } => "computed object-position",
        };
        for reason in reasons {
            let expected = expected(&reason);
            let rendered = super::render_pptx_diagnostic(
                &CaptureDiagnostic {
                    location: location.clone(),
                    kind: DiagnosticKind::RasterizedFragment {
                        reason: Some(reason),
                    },
                },
                LabelStyle::PLAIN,
            );
            for text in [
                "note:",
                "slide 'fallback'",
                "slot 'body'",
                "fragment 'body:0'",
                expected,
            ] {
                assert!(rendered.contains(text), "{rendered}");
            }
        }
        let rendered = super::render_pptx_diagnostic(
            &CaptureDiagnostic {
                location,
                kind: DiagnosticKind::HiddenFragment,
            },
            LabelStyle::PLAIN,
        );
        assert!(rendered.starts_with("note:"));
        assert!(rendered.contains("hidden by the layout's CSS and was not exported"));
    }

    #[test]
    fn plain_style_emits_bare_labels() {
        assert_eq!(LabelStyle::PLAIN.note(), "note: ");
        assert_eq!(LabelStyle::PLAIN.help(), "help: ");
        assert_eq!(LabelStyle::PLAIN.warning(), "warning: ");
    }

    #[test]
    fn colored_style_wraps_each_label_in_sgr() {
        assert_eq!(LabelStyle::COLORED.note(), "\x1b[1;32mnote:\x1b[0m ");
        assert_eq!(LabelStyle::COLORED.help(), "\x1b[1;33mhelp:\x1b[0m ");
        assert_eq!(LabelStyle::COLORED.warning(), "\x1b[1;33mwarning:\x1b[0m ");
    }

    #[test]
    fn a_non_terminal_stream_is_never_colored() {
        // A plain file handle is never a terminal, standing in for the piped
        // stdout and the in-memory writers the tests use.
        let file = std::fs::File::open("Cargo.toml").expect("crate manifest");
        assert_eq!(LabelStyle::for_stream(&file).note(), "note: ");
    }
}
