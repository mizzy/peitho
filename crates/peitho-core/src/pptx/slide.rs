//! Editable slide text from checked, layout-relative derivation output.

use std::fmt;

use super::{
    capture::{CaptureDiagnostic, DiagnosticKind},
    design::{Bullet, LayoutParts, ListLevel, Placeholder, Rect, RgbColor},
    layout::{
        transform, xml_attribute, xml_text_lossy, BorderInput, BoxInput, ContentOverrides,
        DecorationInput, PageOverrides, ParagraphOverrides, RunOverrides, RunStyleOverrides,
        SlotGeometry, GROUP,
    },
    links::{LinkTarget, PlainTextReason},
    master::color_xml,
    measure::{DecorationOwnership, MeasurementLocation},
    package::{MediaKind, Package, SlideHandle},
};

/// Content that requires independent shapes beyond a text placeholder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnsupportedContent {
    Table,
    Picture,
    Raster,
    IndependentCodeBlock,
    NonVerticalTextFlow,
}

impl fmt::Display for UnsupportedContent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Table => "table",
            Self::Picture => "picture",
            Self::Raster => "raster picture",
            Self::IndependentCodeBlock => "code block requiring an independent text box",
            Self::NonVerticalTextFlow => "text fragments outside one vertical flow",
        })
    }
}

/// Shared refusal for content that needs Task 14's independent shapes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnsupportedContentError {
    pub location: MeasurementLocation,
    pub content: UnsupportedContent,
}
impl fmt::Display for UnsupportedContentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}: slide text emission cannot emit {} yet",
            self.location, self.content
        )
    }
}
impl std::error::Error for UnsupportedContentError {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SlideEmissionError {
    UnsupportedContent(UnsupportedContentError),
    MissingPlaceholder { location: MeasurementLocation },
    MissingFrame { location: MeasurementLocation },
    InvalidFragmentLocation { location: MeasurementLocation },
}

impl fmt::Display for SlideEmissionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedContent(error) => error.fmt(f),
            Self::MissingPlaceholder { location } => {
                write!(
                    f,
                    "{location}: text has no placeholder in the attached layout"
                )
            }
            Self::MissingFrame { location } => {
                write!(f, "{location}: text has no shape frame")
            }
            Self::InvalidFragmentLocation { location } => {
                write!(
                    f,
                    "{location}: internal invariant: text requires a fragment location"
                )
            }
        }
    }
}

impl std::error::Error for SlideEmissionError {}

/// One emission session retains structured diagnostics across all page copies.
/// The page is borrowed so its page-number override remains available to callers.
#[derive(Default)]
pub(crate) struct SlideEmitter {
    diagnostics: Vec<CaptureDiagnostic>,
}

impl SlideEmitter {
    pub(crate) fn into_diagnostics(self) -> Vec<CaptureDiagnostic> {
        self.diagnostics
    }

    /// Attach a complete text slide to this layout's own handle. All validation
    /// and XML preparation precede package mutation.
    pub(crate) fn emit<'package>(
        &mut self,
        package: &mut Package<'package>,
        layout: &LayoutParts<'package>,
        page: &PageOverrides,
    ) -> Result<SlideHandle<'package>, SlideEmissionError> {
        let mut shapes = Vec::new();
        for slot in page.slots() {
            let mut fragments = Vec::new();
            // Every content variant is examined, even in a slot without a frame.
            for fragment in slot.fragments() {
                let unsupported = |content| {
                    SlideEmissionError::UnsupportedContent(UnsupportedContentError {
                        location: fragment.location().clone(),
                        content,
                    })
                };
                let paragraphs = match fragment.content() {
                    ContentOverrides::Text { paragraphs } => paragraphs.as_slice(),
                    ContentOverrides::BoxlessText => &[],
                    ContentOverrides::Table { .. } => {
                        return Err(unsupported(UnsupportedContent::Table))
                    }
                    ContentOverrides::Picture { .. } => {
                        return Err(unsupported(UnsupportedContent::Picture))
                    }
                    ContentOverrides::Raster { .. } => {
                        return Err(unsupported(UnsupportedContent::Raster))
                    }
                };
                if fragment.is_code() && slot.fragments().len() > 1 {
                    return Err(unsupported(UnsupportedContent::IndependentCodeBlock));
                }
                fragments.push(TextFragment {
                    paragraphs,
                    box_style: fragment.box_style(),
                    decorations: fragment.decorations(),
                    location: FragmentLocation::new(fragment.location())?,
                });
            }
            if fragments.is_empty()
                || (slot.geometry() == SlotGeometry::NoPlaceholder
                    && fragments
                        .iter()
                        .all(|fragment| fragment.paragraphs.is_empty()))
            {
                continue;
            }
            let location = || {
                MeasurementLocation::slot(&page.page().key, page.page().step, slot.name().as_str())
            };
            let placeholder = layout
                .placeholders()
                .iter()
                .find(|p| p.name() == slot.name())
                .ok_or_else(|| SlideEmissionError::MissingPlaceholder {
                    location: location(),
                })?;
            let transform = match slot.geometry() {
                SlotGeometry::Inherited => None,
                SlotGeometry::Override(frame) => Some(frame),
                SlotGeometry::NoFrame | SlotGeometry::NoPlaceholder => {
                    return Err(SlideEmissionError::MissingFrame {
                        location: location(),
                    });
                }
            };
            shapes.push(TextShape {
                placeholder,
                transform,
                fragments,
            });
        }

        let mut diagnostics = Vec::new();
        let mut xml = String::from(GROUP);
        let mut ids = ShapeIds::default();
        // All representable decoration is below all editable text. Keeping the
        // box at its original frame also preserves padding above the first line.
        for shape in &shapes {
            for fragment in &shape.fragments {
                if let Some(frame) = fragment.box_style.frame() {
                    if fragment.box_style.ownership() == DecorationOwnership::Shape
                        && (fragment.box_style.fill().is_some()
                            || fragment.box_style.border().is_some())
                    {
                        xml.push_str(&box_shape(ids.next(), frame, fragment.box_style));
                    }
                }
                for decoration in fragment.decorations {
                    xml.push_str(&decoration_shape(ids.next(), decoration));
                }
            }
        }
        for shape in shapes {
            shape.write(&mut xml, ids.next(), &mut diagnostics);
        }
        let handle = package.add_slide(layout.handle(), |writer| {
            let background = page.background().map_or_else(String::new, |png| {
                let (_, id) = writer.add_media(png.as_slice(), MediaKind::Png);
                format!("<p:bg><p:bgPr><a:blipFill><a:blip r:embed=\"{id}\"/><a:stretch><a:fillRect/></a:stretch></a:blipFill><a:effectLst/></p:bgPr></p:bg>")
            });
            format!("<p:cSld>{background}<p:spTree>{xml}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>")
        });
        self.diagnostics.extend(diagnostics);
        Ok(handle)
    }
}

struct ShapeIds(u32);
impl Default for ShapeIds {
    fn default() -> Self {
        Self(1)
    }
}

impl ShapeIds {
    fn next(&mut self) -> u32 {
        self.0 = self
            .0
            .checked_add(1)
            .expect("OOXML shape ID range exhausted");
        self.0
    }
}

/// A text shape cannot exist without its attached layout's placeholder.
struct TextShape<'a> {
    placeholder: &'a Placeholder,
    transform: Option<Rect>,
    fragments: Vec<TextFragment<'a>>,
}

struct TextFragment<'a> {
    paragraphs: &'a [ParagraphOverrides],
    box_style: &'a BoxInput,
    decorations: &'a [DecorationInput],
    location: FragmentLocation<'a>,
}

/// Checked once before emission so every paragraph has a diagnostic slot.
struct FragmentLocation<'a> {
    measured: &'a MeasurementLocation,
    slot: MeasurementLocation,
}

impl<'a> FragmentLocation<'a> {
    fn new(measured: &'a MeasurementLocation) -> Result<Self, SlideEmissionError> {
        let MeasurementLocation::Fragment {
            key, step, slot, ..
        } = measured
        else {
            return Err(SlideEmissionError::InvalidFragmentLocation {
                location: measured.clone(),
            });
        };
        Ok(Self {
            measured,
            slot: MeasurementLocation::slot(key, *step, slot),
        })
    }
}

impl TextShape<'_> {
    fn write(&self, xml: &mut String, id: u32, diagnostics: &mut Vec<CaptureDiagnostic>) {
        let reference = self.placeholder.reference_xml();
        let frame = self.transform.map_or_else(
            || "<p:spPr/>".into(),
            |frame| format!("<p:spPr>{}</p:spPr>", transform(frame)),
        );
        xml.push_str(&format!("<p:sp><p:nvSpPr><p:cNvPr id=\"{id}\" name=\"{}\"/><p:cNvSpPr><a:spLocks noGrp=\"1\"/></p:cNvSpPr><p:nvPr>{reference}</p:nvPr></p:nvSpPr>{frame}<p:txBody><a:bodyPr wrap=\"square\" anchor=\"t\" lIns=\"0\" tIns=\"0\" rIns=\"0\" bIns=\"0\"><a:noAutofit/></a:bodyPr><a:lstStyle/>", xml_attribute(self.placeholder.name())));
        let mut count = 0;
        for fragment in &self.fragments {
            for paragraph in fragment.paragraphs {
                paragraph_xml(xml, paragraph, &fragment.location, diagnostics);
                count += 1;
            }
        }
        if count == 0 {
            xml.push_str("<a:p/>");
        }
        xml.push_str("</p:txBody></p:sp>");
    }
}

fn paragraph_xml(
    xml: &mut String,
    paragraph: &ParagraphOverrides,
    location: &FragmentLocation<'_>,
    diagnostics: &mut Vec<CaptureDiagnostic>,
) {
    if let Some(list) = paragraph.list() {
        if list.adjacent_ordered_list() {
            diagnostics.push(CaptureDiagnostic {
                location: location.slot.clone(),
                kind: DiagnosticKind::AdjacentOrderedLists,
            });
        }
        if list.clamped() {
            diagnostics.push(CaptureDiagnostic {
                location: location.measured.clone(),
                kind: DiagnosticKind::ListLevelClamped { list: list.id() },
            });
        }
    }
    xml.push_str("<a:p>");
    let properties = paragraph_properties(paragraph);
    xml.push_str(&properties);
    for run in paragraph.runs() {
        run_xml(xml, run, location.measured, diagnostics);
    }
    xml.push_str("</a:p>");
}

fn paragraph_properties(paragraph: &ParagraphOverrides) -> String {
    let style = paragraph.style();
    let mut attributes = String::new();
    if paragraph.level() != ListLevel::One {
        attributes.push_str(&format!(" lvl=\"{}\"", paragraph.level().number() - 1));
    }
    if let Some(alignment) = style.alignment() {
        attributes.push_str(&format!(" algn=\"{}\"", alignment.as_str()));
    }
    if let Some(margin) = style.margin_left() {
        attributes.push_str(&format!(" marL=\"{}\"", margin.get()));
    }
    if let Some(margin) = style.margin_right() {
        attributes.push_str(&format!(" marR=\"{}\"", margin.get()));
    }
    if let Some(indent) = style.first_line() {
        attributes.push_str(&format!(" indent=\"{}\"", indent.get()));
    }
    let mut children = String::new();
    if let Some(spacing) = style.line_spacing() {
        children.push_str(&format!(
            "<a:lnSpc><a:spcPts val=\"{}\"/></a:lnSpc>",
            spacing.get()
        ));
    }
    if let Some(spacing) = style.space_before() {
        children.push_str(&format!(
            "<a:spcBef><a:spcPts val=\"{}\"/></a:spcBef>",
            spacing.get()
        ));
    }
    if let Some(color) = style
        .bullet_color()
        .filter(|_| style.bullet() != Some(Bullet::None))
    {
        children.push_str(&color.map_or_else(
            || "<a:buClrTx/>".into(),
            |color| format!("<a:buClr>{}</a:buClr>", color_xml(color)),
        ));
    }
    if let Some(bullet) = style.bullet() {
        match bullet {
            Bullet::None => children.push_str("<a:buNone/>"),
            Bullet::Character(character) => children.push_str(&format!(
                "<a:buChar char=\"{}\"/>",
                xml_attribute(&character)
            )),
            Bullet::AutoNumber { scheme, start_at } => {
                children.push_str(&format!(
                    "<a:buAutoNum type=\"{}\" startAt=\"{}\"/>",
                    scheme.as_str(),
                    start_at.get()
                ));
            }
        }
    }
    if attributes.is_empty() && children.is_empty() {
        String::new()
    } else if children.is_empty() {
        format!("<a:pPr{attributes}/>")
    } else {
        format!("<a:pPr{attributes}>{children}</a:pPr>")
    }
}

fn run_xml(
    xml: &mut String,
    run: &RunOverrides,
    location: &MeasurementLocation,
    diagnostics: &mut Vec<CaptureDiagnostic>,
) {
    // Task 15 adds the hyperlink element for each link target.
    let text = match run.link() {
        None => run.text(),
        Some(LinkTarget::External(_)) => run.text(),
        Some(LinkTarget::PlainText(PlainTextReason::Relative)) => run.text(),
        Some(LinkTarget::PlainText(PlainTextReason::UnsupportedScheme)) => run.text(),
    };
    let escaped = xml_text_lossy(text, |characters| {
        if !characters.is_empty() {
            diagnostics.push(CaptureDiagnostic {
                location: location.clone(),
                kind: DiagnosticKind::ForbiddenXmlCharacters { characters },
            });
        }
    });
    for _ in 0..run.break_before() {
        xml.push_str("<a:br/>");
    }
    xml.push_str("<a:r>");
    xml.push_str(&run_properties(run.style()));
    xml.push_str(&format!("<a:t>{escaped}</a:t></a:r>"));
}

fn run_properties(style: &RunStyleOverrides) -> String {
    let mut attributes = String::new();
    if let Some(size) = style.font_size() {
        attributes.push_str(&format!(" sz=\"{}\"", size.get()));
    }
    if let Some(bold) = style.bold() {
        attributes.push_str(&format!(" b=\"{}\"", u8::from(bold)));
    }
    if let Some(italic) = style.italic() {
        attributes.push_str(&format!(" i=\"{}\"", u8::from(italic)));
    }
    if style.underline() {
        attributes.push_str(" u=\"sng\"");
    }
    if style.strike() {
        attributes.push_str(" strike=\"sngStrike\"");
    }
    if let Some(spacing) = style.letter_spacing() {
        attributes.push_str(&format!(" spc=\"{}\"", spacing.get()));
    }
    if let Some(baseline) = style.baseline_shift() {
        attributes.push_str(&format!(" baseline=\"{}\"", baseline.get()));
    }
    let mut children = String::new();
    if let Some(color) = style.color() {
        children.push_str(&fill(Some(color)));
    }
    if let Some(color) = style.highlight() {
        children.push_str(&format!("<a:highlight>{}</a:highlight>", color_xml(color)));
    }
    if let Some(font) = style.latin() {
        children.push_str(&format!("<a:latin typeface=\"{}\"/>", xml_attribute(font)));
    }
    if let Some(font) = style.east_asian() {
        children.push_str(&format!("<a:ea typeface=\"{}\"/>", xml_attribute(font)));
    }
    if attributes.is_empty() && children.is_empty() {
        String::new()
    } else if children.is_empty() {
        format!("<a:rPr{attributes}/>")
    } else {
        format!("<a:rPr{attributes}>{children}</a:rPr>")
    }
}

fn fill(color: Option<RgbColor>) -> String {
    color.map_or_else(
        || "<a:noFill/>".into(),
        |color| format!("<a:solidFill>{}</a:solidFill>", color_xml(color)),
    )
}

fn border(border: Option<&BorderInput>) -> String {
    border.map_or_else(
        || "<a:ln><a:noFill/></a:ln>".into(),
        |border| {
            format!(
                "<a:ln w=\"{}\">{}<a:prstDash val=\"solid\"/></a:ln>",
                border.width().get(),
                fill(Some(border.color()))
            )
        },
    )
}

fn rectangle(
    id: u32,
    frame: Rect,
    geometry: &str,
    fill_color: Option<RgbColor>,
    line: Option<&BorderInput>,
) -> String {
    format!("<p:sp><p:nvSpPr><p:cNvPr id=\"{id}\" name=\"Decoration {id}\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr>{}{geometry}{}{}</p:spPr></p:sp>",transform(frame),fill(fill_color),border(line))
}

fn box_shape(id: u32, frame: Rect, box_style: &BoxInput) -> String {
    let geometry = if box_style.radius().get() == 0 {
        "<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom>".into()
    } else {
        format!("<a:prstGeom prst=\"roundRect\"><a:avLst><a:gd name=\"adj\" fmla=\"val {}\"/></a:avLst></a:prstGeom>",box_style.corner_adjustment().get())
    };
    rectangle(id, frame, &geometry, box_style.fill(), box_style.border())
}

fn decoration_shape(id: u32, decoration: &DecorationInput) -> String {
    rectangle(
        id,
        decoration.frame(),
        "<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom>",
        decoration.fill(),
        decoration.border(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paragraph_location_rejects_non_fragment_context() {
        let location = MeasurementLocation::slot("slide", 0, "body");
        assert!(matches!(
            FragmentLocation::new(&location),
            Err(SlideEmissionError::InvalidFragmentLocation { location: rejected }) if rejected == location
        ));
    }
}
