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
    diagnostic: &peitho_core::pptx::capture::CaptureDiagnostic,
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
    use peitho_core::keyx::{
        AutomaticNumberingLostReason, CellSide, KeynoteDiagnosticKind, KeyxDiagnostic,
    };
    use peitho_core::pptx::capture::DiagnosticSeverity;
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
                            let amount = format!("{:.6}", raise.amount_emu() / 12700.0);
                            let amount = amount.trim_end_matches('0').trim_end_matches('.');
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
    diagnostic: &peitho_core::pptx::capture::CaptureDiagnostic,
    format: ExportFormat,
    style: LabelStyle,
) -> String {
    use peitho_core::pptx::capture::{DiagnosticKind, DiagnosticSeverity, FontScript};
    use peitho_core::pptx::links::PlainTextReason;
    use peitho_core::pptx::measure::{FragmentRasterReason, TableRasterReason};
    let label = match diagnostic.severity() {
        DiagnosticSeverity::Note => style.note(),
        DiagnosticSeverity::Warning => style.warning(),
    };
    let message = match &diagnostic.kind {
        DiagnosticKind::NetworkIdleTimeout { budget, in_flight_urls } => {
            let pending = if in_flight_urls.is_empty() {
                "no requests currently in flight".to_owned()
            } else {
                format!("in-flight URLs: {}", in_flight_urls.iter().take(3)
                    .map(|url| format!("{url:?}")).collect::<Vec<_>>().join(", "))
            };
            let export = match format { ExportFormat::PowerPoint => "PPTX", ExportFormat::Keynote => "Keynote .keyx" };
            format!("{export} network activity did not stop within {} seconds; {pending}; continuing with page measurement", budget.as_secs_f64())
        }
        DiagnosticKind::AdjacentOrderedLists => match format {
            ExportFormat::PowerPoint => "adjacent ordered lists are numbered as one list in PowerPoint",
            ExportFormat::Keynote => "adjacent ordered lists were written with explicit item numbers",
        }.into(),
        DiagnosticKind::ListLevelClamped { .. } => "list nesting exceeds nine levels; nesting and numbering beyond level nine are flattened".into(),
        DiagnosticKind::ForbiddenXmlCharacters { characters } => {
            let characters = characters.iter().map(|c| format!("U+{:04X}", u32::from(*c))).collect::<Vec<_>>().join(", ");
            format!("removed characters forbidden in XML 1.0: {characters}")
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
            use peitho_core::pptx::capture::PptxDecorationKind;
            let mut message = if *kind == PptxDecorationKind::ClipText {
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
            let others = others.iter().map(|font| format!("{:?}", font.family.as_str())).collect::<Vec<_>>().join(", ");
            match format {
                ExportFormat::PowerPoint => format!("{script} font probe {variant} for {css_family:?} resolves to {:?}; other glyphs use {others}; per-glyph fallback fonts are not written to the pptx; PowerPoint will use the written family there", selected.family.as_str()),
                // This probe's winner can differ from the aggregate family
                // selected for emission, which this fact does not carry.
                ExportFormat::Keynote => format!("{script} font probe {variant} for {css_family:?} resolves to {:?}; other glyphs use {others}; per-glyph fallback fonts are not written to the {}", selected.family.as_str(), format.extension()),
            }
        }
        DiagnosticKind::FontVariant { css_family, script, variant, actual, selected } => {
            let script = match script { FontScript::Latin => "Latin", FontScript::EastAsian => "East Asian" };
            match format {
                ExportFormat::PowerPoint => format!("{script} font variant {variant} for {css_family:?} draws {:?}; this drawn font is not written to the pptx for this variant; PowerPoint will use the written family {:?} there", actual.family.as_str(), selected.family.as_str()),
                ExportFormat::Keynote => format!("{script} font variant {variant} for {css_family:?} draws {:?}; this drawn font is not written to the {} for this variant; peitho wrote family {:?} with the measured bold and italic flags", actual.family.as_str(), format.extension(), selected.family.as_str()),
            }
        }
        DiagnosticKind::CustomFont { family } => match format {
            ExportFormat::PowerPoint => format!("font {family:?} is not embedded; recipients without it will see substitution and different line breaks"),
            ExportFormat::Keynote => format!("font {family:?} is not embedded in the {}", format.extension()),
        },
        DiagnosticKind::PrivateSystemFont { family } => match format {
            ExportFormat::PowerPoint => format!("PowerPoint cannot use the system UI font {family:?}; it will substitute it with different widths and line breaks; naming a real font in the theme's font-family avoids this"),
            ExportFormat::Keynote => format!("system UI font {family:?} is not embedded in the {}; name a portable font in the theme's font-family", format.extension()),
        },
        DiagnosticKind::MissingPageNumber { pages, first } => {
            let affected = if *pages == 1 { "page has" } else { "pages have" };
            format!("page numbers are enabled but {pages} {affected} no measured page number, first: {first}")
        }
    };
    format!("{label}{}: {message}", diagnostic.location)
}

fn decoration_name(kind: peitho_core::pptx::capture::PptxDecorationKind) -> &'static str {
    use peitho_core::pptx::capture::PptxDecorationKind;
    match kind {
        PptxDecorationKind::Gradient => "in-content gradient",
        PptxDecorationKind::Shadow => "in-content shadow",
        PptxDecorationKind::Image => "in-content background image",
        PptxDecorationKind::Border => "in-content border",
        PptxDecorationKind::Radius => "in-content corner radius",
        PptxDecorationKind::Fill => "in-content fill",
        PptxDecorationKind::Generated => "generated content",
        PptxDecorationKind::Outline => "in-content outline",
        PptxDecorationKind::Filter => "in-content filter",
        PptxDecorationKind::BackdropFilter => "in-content backdrop filter",
        PptxDecorationKind::MixBlendMode => "in-content blend mode",
        PptxDecorationKind::ListImage => "list marker image",
        PptxDecorationKind::PageNumberDecoration => "page-number decoration",
        PptxDecorationKind::ClipText => "gradient text",
        PptxDecorationKind::GeneratedDecoration => "generated decoration",
        PptxDecorationKind::JoiningDecoration => "joined-fragment decoration",
        PptxDecorationKind::BorderImage => "in-content border image",
    }
}

fn fragment_raster_reason(
    reason: &peitho_core::pptx::measure::FragmentRasterReason,
    format: ExportFormat,
) -> String {
    use peitho_core::pptx::measure::FragmentRasterReason;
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
                "its EXIF orientation was sent to browser capture by the shared image classifier"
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
    fn pptx_diagnostic_strings_are_pinned_before_format_parameterization() {
        use peitho_core::pptx::{
            capture::{
                CaptureDiagnostic, DiagnosticKind, FontScript, FontVariant, PptxDecorationKind,
            },
            design::Typeface,
            links::PlainTextReason,
            measure::{
                FragmentRasterReason, MeasurementLocation, ResolvedFont, SlotRasterReason,
                TableRasterReason,
            },
        };
        let font = |family: &str| ResolvedFont {
            family: Typeface::new(family).unwrap(),
            custom: false,
        };
        // An exhaustive match makes adding a diagnostic require a wording pin.
        fn expected(kind: &DiagnosticKind) -> (&'static str, bool) {
            match kind {
                DiagnosticKind::NetworkIdleTimeout { .. } => ("PPTX network activity did not stop within 20 seconds; in-flight URLs: \"https://example.test/pending\"; continuing with page measurement", false),
                DiagnosticKind::AdjacentOrderedLists => ("adjacent ordered lists are numbered as one list in PowerPoint", true),
                DiagnosticKind::ListLevelClamped { .. } => ("list nesting exceeds nine levels; nesting and numbering beyond level nine are flattened", false),
                DiagnosticKind::ForbiddenXmlCharacters { .. } => ("removed characters forbidden in XML 1.0: U+000B, U+FFFE", false),
                DiagnosticKind::UnfilledSlot { .. } => ("layout \"layout\", slot \"aside\": no slide fills this slot; no placeholder is created", false),
                DiagnosticKind::RasterizedFragment { .. } => ("content was exported as an image because its EXIF orientation cannot be safely carried by a native PPTX picture", false),
                DiagnosticKind::RasterizedSlot { .. } => ("the whole slot was exported as one image because fragment 'body:1': its EXIF orientation cannot be safely carried by a native PPTX picture", false),
                DiagnosticKind::HiddenFragment => ("content is hidden by the layout's CSS and was not exported", false),
                DiagnosticKind::RasterizedTable { .. } => ("table was exported as an image because its cells do not tile the table box", false),
                DiagnosticKind::Decoration { .. } => ("gradient text remains in the background; editing the text in PowerPoint will not change its visible ink: paint detail", false),
                DiagnosticKind::PlainTextLink { .. } => ("link \"javascript:alert(1)\" uses a scheme a pptx hyperlink does not support and is kept as plain text", false),
                DiagnosticKind::FontFallback { .. } => ("East Asian font probe normal 400 for \"Brand, serif\" resolves to \"Actual\"; other glyphs use \"Fallback\"; per-glyph fallback fonts are not written to the pptx; PowerPoint will use the written family there", false),
                DiagnosticKind::FontVariant { .. } => ("Latin font variant italic 700 for \"Brand, serif\" draws \"Actual\"; this drawn font is not written to the pptx for this variant; PowerPoint will use the written family \"Fallback\" there", false),
                DiagnosticKind::CustomFont { .. } => ("font \"Custom\" is not embedded; recipients without it will see substitution and different line breaks", true),
                DiagnosticKind::PrivateSystemFont { .. } => ("PowerPoint cannot use the system UI font \".Private\"; it will substitute it with different widths and line breaks; naming a real font in the theme's font-family avoids this", true),
                DiagnosticKind::MissingPageNumber { .. } => ("page numbers are enabled but 2 pages have no measured page number, first: slide 'intro' step 1, page number", true),
            }
        }
        fn keynote_expected(kind: &DiagnosticKind) -> &'static str {
            match kind {
                DiagnosticKind::NetworkIdleTimeout { .. } => "Keynote .keyx network activity did not stop within 20 seconds; in-flight URLs: \"https://example.test/pending\"; continuing with page measurement",
                DiagnosticKind::AdjacentOrderedLists => "adjacent ordered lists were written with explicit item numbers",
                DiagnosticKind::Decoration { .. } => "gradient text ink was written into the captured background image: paint detail",
                DiagnosticKind::PlainTextLink { .. } => "link \"javascript:alert(1)\" was written as plain text because its scheme is outside peitho's supported hyperlink schemes",
                DiagnosticKind::FontFallback { .. } => "East Asian font probe normal 400 for \"Brand, serif\" resolves to \"Actual\"; other glyphs use \"Fallback\"; per-glyph fallback fonts are not written to the .keyx",
                DiagnosticKind::FontVariant { .. } => "Latin font variant italic 700 for \"Brand, serif\" draws \"Actual\"; this drawn font is not written to the .keyx for this variant; peitho wrote family \"Fallback\" with the measured bold and italic flags",
                DiagnosticKind::CustomFont { .. } => "font \"Custom\" is not embedded in the .keyx",
                DiagnosticKind::PrivateSystemFont { .. } => "system UI font \".Private\" is not embedded in the .keyx; name a portable font in the theme's font-family",
                DiagnosticKind::RasterizedFragment { .. } => "content was exported as an image because its EXIF orientation was sent to browser capture by the shared image classifier",
                DiagnosticKind::RasterizedSlot { .. } => "the whole slot was exported as one image because fragment 'body:1': its EXIF orientation was sent to browser capture by the shared image classifier",
                DiagnosticKind::ListLevelClamped { .. }
                | DiagnosticKind::ForbiddenXmlCharacters { .. }
                | DiagnosticKind::UnfilledSlot { .. }
                | DiagnosticKind::HiddenFragment
                | DiagnosticKind::RasterizedTable { .. }
                | DiagnosticKind::MissingPageNumber { .. } => expected(kind).0,
            }
        }
        let cases = [
            DiagnosticKind::NetworkIdleTimeout {
                budget: std::time::Duration::from_secs(20),
                in_flight_urls: vec!["https://example.test/pending".into()],
            },
            DiagnosticKind::AdjacentOrderedLists,
            DiagnosticKind::ListLevelClamped { list: 9 },
            DiagnosticKind::ForbiddenXmlCharacters {
                characters: vec!['\u{b}', '\u{fffe}'],
            },
            DiagnosticKind::UnfilledSlot {
                layout: "layout".into(),
                slot: "aside".into(),
            },
            DiagnosticKind::RasterizedFragment {
                reason: Some(FragmentRasterReason::ExifOrientation),
            },
            DiagnosticKind::RasterizedSlot {
                reasons: vec![SlotRasterReason {
                    fragment: "body:1".into(),
                    reason: FragmentRasterReason::ExifOrientation,
                }],
            },
            DiagnosticKind::HiddenFragment,
            DiagnosticKind::RasterizedTable {
                reason: TableRasterReason::NonTilingCells,
            },
            DiagnosticKind::Decoration {
                kind: PptxDecorationKind::ClipText,
                detail: Some("paint detail".into()),
            },
            DiagnosticKind::PlainTextLink {
                href: "javascript:alert(1)".into(),
                reason: PlainTextReason::UnsupportedScheme,
            },
            DiagnosticKind::FontFallback {
                css_family: "Brand, serif".into(),
                script: FontScript::EastAsian,
                variant: FontVariant::default(),
                selected: font("Actual"),
                others: vec![font("Fallback")],
            },
            DiagnosticKind::FontVariant {
                css_family: "Brand, serif".into(),
                script: FontScript::Latin,
                variant: FontVariant {
                    bold: true,
                    italic: true,
                },
                actual: font("Actual"),
                selected: font("Fallback"),
            },
            DiagnosticKind::CustomFont {
                family: "Custom".into(),
            },
            DiagnosticKind::PrivateSystemFont {
                family: ".Private".into(),
            },
            DiagnosticKind::MissingPageNumber {
                pages: 2,
                first: MeasurementLocation::PageNumber {
                    key: "intro".into(),
                    step: 1,
                },
            },
        ];
        for kind in cases {
            let (message, warning) = expected(&kind);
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
                    format!("{label}deck: {message}")
                );
                let keynote = render_keyx_diagnostic(
                    &peitho_core::keyx::KeyxDiagnostic::Shared(diagnostic.clone()),
                    style,
                );
                assert_eq!(
                    keynote,
                    format!("{label}deck: {}", keynote_expected(&diagnostic.kind))
                );
                for forbidden in ["PowerPoint", "PPTX", ".pptx"] {
                    assert!(!keynote.contains(forbidden), "{keynote}");
                }
            }
        }
    }

    #[test]
    fn legacy_css_clipped_picture_keeps_main_terminal_note() {
        let diagnostic = peitho_core::pptx::capture::CaptureDiagnostic {
            location: peitho_core::pptx::measure::MeasurementLocation::Deck,
            kind: peitho_core::pptx::capture::DiagnosticKind::RasterizedFragment {
                reason: Some(
                    peitho_core::pptx::measure::FragmentRasterReason::UnsupportedPicturePainting,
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
        use peitho_core::pptx::{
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
        use peitho_core::pptx::{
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
        use peitho_core::pptx::{
            capture::{CaptureDiagnostic, DiagnosticKind, PptxDecorationKind},
            measure::MeasurementLocation,
        };
        let diagnostic = CaptureDiagnostic {
            location: MeasurementLocation::Deck,
            kind: DiagnosticKind::Decoration {
                kind: PptxDecorationKind::Gradient,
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
        use peitho_core::pptx::{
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
        use peitho_core::pptx::{
            capture::{
                CaptureDiagnostic, DiagnosticKind, FontScript, FontVariant, PptxDecorationKind,
            },
            design::Typeface,
            links::PlainTextReason,
            measure::{MeasurementLocation, ResolvedFont},
        };
        let actual = ResolvedFont {
            family: Typeface::new("Actual").unwrap(),
            custom: false,
        };
        let fallback = ResolvedFont {
            family: Typeface::new("Fallback").unwrap(),
            custom: true,
        };
        let cases = [
            (DiagnosticKind::NetworkIdleTimeout { budget: std::time::Duration::from_secs(20), in_flight_urls: vec!["https://example.test/pending".into()] }, false, "PPTX network activity did not stop within 20 seconds; in-flight URLs: \"https://example.test/pending\"; continuing with page measurement"),
            (DiagnosticKind::RasterizedFragment { reason: None }, false, "rasterized"),
            (DiagnosticKind::RasterizedTable { reason: peitho_core::pptx::measure::TableRasterReason::NonTilingCells }, false, "table was exported as an image because its cells do not tile the table box"),
            (DiagnosticKind::Decoration { kind: PptxDecorationKind::Shadow, detail: Some("paint detail".into()) }, false, "shadow remains in the background: paint detail"),
            (DiagnosticKind::Decoration { kind: PptxDecorationKind::ClipText, detail: None }, false, "editing the text in PowerPoint"),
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
        use peitho_core::pptx::{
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
        use peitho_core::pptx::{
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
            peitho_core::pptx::test_support::deduplicate_diagnostics(&mut diagnostics);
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
        use peitho_core::pptx::{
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
        use peitho_core::pptx::{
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
        use peitho_core::pptx::{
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
