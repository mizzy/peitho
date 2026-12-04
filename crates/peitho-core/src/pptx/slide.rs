//! Editable slide shapes from checked, layout-relative derivation output.

use std::fmt;

use super::{
    capture::{CaptureDiagnostic, DiagnosticKind},
    design::{
        Alpha, Bullet, CornerAdjustment, LayoutParts, ListLevel, Name, Placeholder, Rect, RgbColor,
        SourceCrop, NOTES_BODY_NAME,
    },
    layout::{
        transform, xml_attribute, xml_text_lossy, BorderInput, BoxInput, ContentOverrides,
        DecorationInput, PageNumberContent, PageNumberOverrides, PageOverrides, ParagraphOverrides,
        ParagraphStyleOverrides, RunOverrides, RunStyleOverrides, SlotGeometry, SlotGroup,
        TableOverrides, GROUP, SLIDE_NUMBER_FIELD_ID,
    },
    links::{LinkTarget, PlainTextReason},
    master::color_xml,
    measure::{DecorationOwnership, MeasurementLocation},
    package::{MediaKind, Package, PartWriter, SlideHandle},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SlideEmissionError {
    ShapeIdOverflow { location: MeasurementLocation },
    MissingPlaceholder { location: MeasurementLocation },
    MissingFrame { location: MeasurementLocation },
    InvalidFragmentLocation { location: MeasurementLocation },
    NotesAlreadyPresent { location: MeasurementLocation },
}

impl fmt::Display for SlideEmissionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ShapeIdOverflow { location } => {
                write!(f, "{location}: OOXML shape ID range exhausted")
            }
            Self::MissingPlaceholder { location } => write!(
                f,
                "{location}: content has no placeholder in the attached layout"
            ),
            Self::MissingFrame { location } => write!(f, "{location}: text has no shape frame"),
            Self::InvalidFragmentLocation { location } => write!(
                f,
                "{location}: internal invariant: text requires a fragment location"
            ),
            Self::NotesAlreadyPresent { location } => {
                write!(f, "{location}: slide already has notes")
            }
        }
    }
}
impl std::error::Error for SlideEmissionError {}

/// One emission session retains structured diagnostics across all page copies.
#[derive(Default)]
pub(crate) struct SlideEmitter {
    diagnostics: Vec<CaptureDiagnostic>,
}

impl SlideEmitter {
    pub(crate) fn into_diagnostics(self) -> Vec<CaptureDiagnostic> {
        self.diagnostics
    }

    /// Resolve every shape/media input before mutating the package. The group
    /// partition and all style/geometry comparisons belong solely to derivation.
    pub(crate) fn emit<'package>(
        &mut self,
        package: &mut Package<'package>,
        layout: &LayoutParts<'package>,
        page: &PageOverrides<std::sync::Arc<super::NativeImage>>,
        notes_body_reference: &str,
    ) -> Result<SlideHandle<'package>, SlideEmissionError> {
        self.emit_with_ids(
            package,
            layout,
            page,
            notes_body_reference,
            ShapeIds::default(),
        )
    }

    pub(super) fn emit_with_ids<'package>(
        &mut self,
        package: &mut Package<'package>,
        layout: &LayoutParts<'package>,
        page: &PageOverrides<std::sync::Arc<super::NativeImage>>,
        notes_body_reference: &str,
        mut ids: ShapeIds,
    ) -> Result<SlideHandle<'package>, SlideEmissionError> {
        let mut shapes = Vec::new();
        for slot in page.slots() {
            let placeholder = || {
                layout
                    .placeholders()
                    .iter()
                    .find(|p| p.name() == slot.name())
                    .ok_or_else(|| SlideEmissionError::MissingPlaceholder {
                        location: MeasurementLocation::slot(
                            &page.page().key,
                            page.page().step,
                            slot.name().as_str(),
                        ),
                    })
            };
            for group in slot.groups() {
                match group {
                    SlotGroup::Placeholder { fragments } => {
                        let fragments = text_fragments(fragments)?;
                        if fragments.iter().all(|f| f.paragraphs.is_empty())
                            && slot.geometry() == SlotGeometry::NoPlaceholder
                        {
                            continue;
                        }
                        let transform = match slot.geometry() {
                            SlotGeometry::Inherited => None,
                            SlotGeometry::Override(frame) => Some(frame),
                            SlotGeometry::NoFrame
                            | SlotGeometry::NoPlaceholder
                            | SlotGeometry::Content => {
                                return Err(SlideEmissionError::MissingFrame {
                                    location: MeasurementLocation::slot(
                                        &page.page().key,
                                        page.page().step,
                                        slot.name().as_str(),
                                    ),
                                })
                            }
                        };
                        shapes.push(Shape::Text(TextShape {
                            target: TextTarget::Placeholder {
                                placeholder: placeholder()?,
                                transform,
                            },
                            fragments,
                        }));
                    }
                    SlotGroup::TextBox { fragments, frame } => {
                        shapes.push(Shape::Text(TextShape {
                            target: TextTarget::Box {
                                frame: *frame,
                                name: slot.name(),
                            },
                            fragments: text_fragments(fragments)?,
                        }))
                    }
                    SlotGroup::EmptyText { .. } => (), // Explicit, positionless IR accounting.
                    SlotGroup::Content { fragment } => {
                        let location = FragmentLocation::new(fragment.location())?;
                        match fragment.content() {
                            ContentOverrides::Table { frame, table } => shapes.push(Shape::Table {
                                frame: *frame,
                                table,
                                location,
                            }),
                            ContentOverrides::Picture {
                                src,
                                opacity,
                                crop,
                                corner,
                                picture,
                                ..
                            } => {
                                shapes.push(Shape::Picture(PictureShape {
                                    media: PictureMedia::Native(src),
                                    transform: picture.transform(),
                                    placeholder: if picture.inherits_placeholder() {
                                        Some(placeholder()?)
                                    } else {
                                        None
                                    },
                                    crop: *crop,
                                    corner: *corner,
                                    alt: picture.alt(),
                                    opacity: *opacity,
                                    location,
                                }));
                            }
                            ContentOverrides::Raster {
                                png,
                                placement,
                                picture,
                                ..
                            } => {
                                let (transform, inherited, alt) = match picture {
                                    Some(picture) => (
                                        picture.transform(),
                                        if picture.inherits_placeholder() {
                                            Some(placeholder()?)
                                        } else {
                                            None
                                        },
                                        picture.alt(),
                                    ),
                                    None => (Some(*placement), None, ""),
                                };
                                shapes.push(Shape::Picture(PictureShape {
                                    media: PictureMedia::Capture(png),
                                    transform,
                                    placeholder: inherited,
                                    crop: None,
                                    corner: CornerAdjustment::ZERO,
                                    alt,
                                    opacity: Alpha::OPAQUE,
                                    location,
                                }));
                            }
                        }
                    }
                }
            }
        }
        let mut diagnostics = Vec::new();
        let number = page
            .page_number()
            .map(|number| {
                layout
                    .page_number()
                    .map(|placeholder| (number, placeholder))
                    .ok_or_else(|| SlideEmissionError::MissingPlaceholder {
                        location: MeasurementLocation::PageNumber {
                            key: page.page().key.clone(),
                            step: page.page().step,
                        },
                    })
            })
            .transpose()?;
        let mut xml = String::from(GROUP);
        // Every fragment's box/decoration is below all slot groups, even when
        // its editable content is a table or picture instead of text.
        for slot in page.slots() {
            for group in slot.groups() {
                for fragment in group.text_fragments() {
                    fragment_decoration(&mut xml, &mut ids, fragment)?;
                }
                if let Some(fragment) = group.content_fragment() {
                    fragment_decoration(&mut xml, &mut ids, fragment)?;
                }
            }
        }

        let location = page.page().location();
        let shapes = shapes
            .into_iter()
            .map(|shape| ids.next(&location).map(|id| (id, shape)))
            .collect::<Result<Vec<_>, _>>()?;
        let number = number
            .map(|(number, placeholder)| ids.next(&location).map(|id| (id, number, placeholder)))
            .transpose()?;
        let handle = package.add_slide(layout.handle(), |writer| {
            let background = page.background().map_or_else(String::new, |png| {
                let (_, id) = writer.add_media(png.as_slice(), MediaKind::Png);
                format!("<p:bg><p:bgPr><a:blipFill><a:blip r:embed=\"{id}\"/><a:stretch><a:fillRect/></a:stretch></a:blipFill><a:effectLst/></p:bgPr></p:bg>")
            });
            for (id, shape) in shapes {
                match shape {
                    Shape::Text(shape) => shape.write(&mut xml, id, writer, &mut diagnostics),
                    Shape::Table { frame, table, location } => table_xml(&mut xml, id, frame, table, &location, writer, &mut diagnostics),
                    Shape::Picture(picture) => picture.write(&mut xml, id, writer, &mut diagnostics),
                }
            }
            if let Some((id, number, placeholder)) = number {
                page_number_xml(&mut xml, id, number, placeholder, &MeasurementLocation::PageNumber {
                    key: page.page().key.clone(), step: page.page().step,
                }, &mut diagnostics);
            }
            format!("<p:cSld>{background}<p:spTree>{xml}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>")
        });
        if let Some(notes) = page.notes() {
            let location = MeasurementLocation::notes_body(&page.page().key, page.page().step);
            package
                .add_notes(handle, |_| {
                    notes_xml(notes, notes_body_reference, &location, &mut diagnostics)
                })
                .map_err(|super::package::NotesAlreadyPresent| {
                    SlideEmissionError::NotesAlreadyPresent { location }
                })?;
        }
        self.diagnostics.extend(diagnostics);
        Ok(handle)
    }
}

fn text_fragments(
    fragments: &[super::layout::FragmentOverrides<super::layout::TextContent>],
) -> Result<Vec<TextFragment<'_>>, SlideEmissionError> {
    fragments
        .iter()
        .map(|f| {
            Ok(TextFragment {
                paragraphs: f.content().paragraphs(),
                location: FragmentLocation::new(f.location())?,
            })
        })
        .collect()
}

fn fragment_decoration<C>(
    xml: &mut String,
    ids: &mut ShapeIds,
    fragment: &super::layout::FragmentOverrides<C>,
) -> Result<(), SlideEmissionError> {
    let box_style = fragment.box_style();
    if let Some(frame) = box_style.frame() {
        if box_style.ownership() == DecorationOwnership::Shape
            && (box_style.fill().is_some() || box_style.border().is_some())
        {
            xml.push_str(&box_shape(ids.next(fragment.location())?, frame, box_style));
        }
    }
    for decoration in fragment.decorations() {
        xml.push_str(&decoration_shape(
            ids.next(fragment.location())?,
            decoration,
        ));
    }
    Ok(())
}

pub(super) struct ShapeIds(pub(super) u32);
impl Default for ShapeIds {
    fn default() -> Self {
        Self(1)
    }
}

impl ShapeIds {
    fn next(&mut self, location: &MeasurementLocation) -> Result<u32, SlideEmissionError> {
        self.0 = self
            .0
            .checked_add(1)
            .ok_or_else(|| SlideEmissionError::ShapeIdOverflow {
                location: location.clone(),
            })?;
        Ok(self.0)
    }
}

enum Shape<'a> {
    Text(TextShape<'a>),
    Table {
        frame: Rect,
        table: &'a TableOverrides,
        location: FragmentLocation<'a>,
    },
    Picture(PictureShape<'a>),
}

/// Each shape has either its own frame or this attached layout's placeholder.
enum TextTarget<'a> {
    Placeholder {
        placeholder: &'a Placeholder,
        transform: Option<Rect>,
    },
    Box {
        frame: Rect,
        name: &'a Name,
    },
}
struct TextShape<'a> {
    target: TextTarget<'a>,
    fragments: Vec<TextFragment<'a>>,
}
struct TextFragment<'a> {
    paragraphs: &'a [ParagraphOverrides],
    location: FragmentLocation<'a>,
}

/// A signature-checked native image or capture PNG.
enum PictureMedia<'a> {
    Native(&'a super::NativeImage),
    Capture(&'a super::design::PngBytes),
}
impl PictureMedia<'_> {
    fn bytes(&self) -> &[u8] {
        match self {
            Self::Native(image) => image.bytes(),
            Self::Capture(png) => png.as_slice(),
        }
    }
    fn kind(&self) -> MediaKind {
        match self {
            Self::Native(image) => image.kind(),
            Self::Capture(_) => MediaKind::Png,
        }
    }
}
struct PictureShape<'a> {
    media: PictureMedia<'a>,
    transform: Option<Rect>,
    placeholder: Option<&'a Placeholder>,
    alt: &'a str,
    opacity: Alpha,
    crop: Option<SourceCrop>,
    corner: CornerAdjustment,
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
    fn write(
        &self,
        xml: &mut String,
        id: u32,
        writer: &mut PartWriter<'_, '_>,
        diagnostics: &mut Vec<CaptureDiagnostic>,
    ) {
        let (reference, frame, nonvisual, name) = match &self.target {
            TextTarget::Placeholder {
                placeholder,
                transform: frame,
            } => (
                placeholder.reference_xml(),
                *frame,
                "<p:cNvSpPr><a:spLocks noGrp=\"1\"/></p:cNvSpPr>",
                xml_attribute(placeholder.name()).to_string(),
            ),
            TextTarget::Box { frame, name } => (
                String::new(),
                Some(*frame),
                "<p:cNvSpPr txBox=\"1\"/>",
                format!("{} group {id}", xml_attribute(*name)),
            ),
        };
        let frame = frame.map_or_else(
            || "<p:spPr/>".into(),
            |frame| {
                let paint = match self.target {
                    TextTarget::Placeholder { .. } => "",
                    TextTarget::Box { .. } => "<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom><a:noFill/><a:ln><a:noFill/></a:ln>",
                };
                format!("<p:spPr>{}{paint}</p:spPr>", transform(frame))
            },
        );
        xml.push_str(&format!("<p:sp><p:nvSpPr><p:cNvPr id=\"{id}\" name=\"{name}\"/>{nonvisual}<p:nvPr>{reference}</p:nvPr></p:nvSpPr>{frame}<p:txBody><a:bodyPr wrap=\"square\" anchor=\"t\" lIns=\"0\" tIns=\"0\" rIns=\"0\" bIns=\"0\"><a:noAutofit/></a:bodyPr><a:lstStyle/>"));
        let mut count = 0;
        for fragment in &self.fragments {
            for paragraph in fragment.paragraphs {
                paragraph_xml(xml, paragraph, &fragment.location, writer, diagnostics);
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
    writer: &mut PartWriter<'_, '_>,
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
    let properties = paragraph_properties(paragraph.style(), paragraph.level());
    xml.push_str(&properties);
    for run in paragraph.runs() {
        run_xml(xml, run, location.measured, writer, diagnostics);
    }
    xml.push_str("</a:p>");
}

fn table_xml(
    xml: &mut String,
    id: u32,
    frame: Rect,
    table: &TableOverrides,
    location: &FragmentLocation<'_>,
    writer: &mut PartWriter<'_, '_>,
    diagnostics: &mut Vec<CaptureDiagnostic>,
) {
    xml.push_str(&format!("<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id=\"{id}\" name=\"Table {id}\"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x=\"{}\" y=\"{}\"/><a:ext cx=\"{}\" cy=\"{}\"/></p:xfrm><a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/table\"><a:tbl><a:tblPr/><a:tblGrid>", frame.x, frame.y, frame.width, frame.height));
    for column in table.columns() {
        xml.push_str(&format!("<a:gridCol w=\"{}\"/>", column.get()));
    }
    xml.push_str("</a:tblGrid>");
    for row in table.rows() {
        // DrawingML treats this measured height as a minimum. No compensation
        // is applied for a tall line or the cell's measured first-line inset.
        xml.push_str(&format!("<a:tr h=\"{}\">", row.height().get()));
        for cell in row.cells() {
            xml.push_str("<a:tc><a:txBody><a:bodyPr wrap=\"square\" lIns=\"0\" tIns=\"0\" rIns=\"0\" bIns=\"0\"><a:noAutofit/></a:bodyPr><a:lstStyle/>");
            if cell.paragraphs().is_empty() {
                xml.push_str("<a:p/>");
            } else {
                for paragraph in cell.paragraphs() {
                    paragraph_xml(xml, paragraph, location, writer, diagnostics);
                }
            }
            let [l, t, r, b] = cell.padding();
            xml.push_str(&format!(
                "</a:txBody><a:tcPr marL=\"{}\" marT=\"{}\" marR=\"{}\" marB=\"{}\" anchor=\"t\">",
                l.get(),
                t.get(),
                r.get(),
                b.get()
            ));
            for (tag, index) in [("lnL", 0), ("lnR", 2), ("lnT", 1), ("lnB", 3)] {
                xml.push_str(&border_tag(cell.borders()[index].as_ref(), tag));
            }
            xml.push_str(&fill(cell.fill()));
            xml.push_str("</a:tcPr></a:tc>");
        }
        xml.push_str("</a:tr>");
    }
    xml.push_str("</a:tbl></a:graphicData></a:graphic></p:graphicFrame>");
}

impl PictureShape<'_> {
    fn write(
        &self,
        xml: &mut String,
        id: u32,
        writer: &mut PartWriter<'_, '_>,
        diagnostics: &mut Vec<CaptureDiagnostic>,
    ) {
        let (_, relationship) = writer.add_media(self.media.bytes(), self.media.kind());
        let reference = self
            .placeholder
            .map_or_else(String::new, Placeholder::reference_xml);
        let alt = xml_text_lossy(self.alt, |characters| {
            if !characters.is_empty() {
                diagnostics.push(CaptureDiagnostic {
                    location: self.location.measured.clone(),
                    kind: DiagnosticKind::ForbiddenXmlCharacters { characters },
                });
            }
        });
        let frame = self.transform.map_or_else(String::new, transform);
        let alpha = if self.opacity.get() == 100000 {
            String::new()
        } else {
            format!("<a:alphaModFix amt=\"{}\"/>", self.opacity.get())
        };
        let crop = self.crop.map_or_else(String::new, |crop| {
            let [l, t, r, b] = crop.sides();
            format!(
                "<a:srcRect l=\"{}\" t=\"{}\" r=\"{}\" b=\"{}\"/>",
                l.get(),
                t.get(),
                r.get(),
                b.get()
            )
        });
        let geometry = if self.corner.get() == 0 {
            "<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom>".into()
        } else {
            format!("<a:prstGeom prst=\"roundRect\"><a:avLst><a:gd name=\"adj\" fmla=\"val {}\"/></a:avLst></a:prstGeom>",self.corner.get())
        };
        xml.push_str(&format!("<p:pic><p:nvPicPr><p:cNvPr id=\"{id}\" name=\"Picture {id}\" descr=\"{alt}\"/><p:cNvPicPr><a:picLocks noChangeAspect=\"1\"/></p:cNvPicPr><p:nvPr>{reference}</p:nvPr></p:nvPicPr><p:blipFill><a:blip r:embed=\"{relationship}\">{alpha}</a:blip>{crop}<a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr>{frame}{geometry}<a:noFill/><a:ln><a:noFill/></a:ln></p:spPr></p:pic>"));
    }
}

fn paragraph_properties(style: &ParagraphStyleOverrides, level: ListLevel) -> String {
    let mut attributes = String::new();
    if level != ListLevel::One {
        attributes.push_str(&format!(" lvl=\"{}\"", level.number() - 1));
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
    writer: &mut PartWriter<'_, '_>,
    diagnostics: &mut Vec<CaptureDiagnostic>,
) {
    let hyperlink = match run.link() {
        None
        | Some(LinkTarget::PlainText(
            PlainTextReason::Relative | PlainTextReason::UnsupportedScheme,
        )) => String::new(),
        Some(LinkTarget::External(external)) => {
            let id = writer.add_external_hyperlink(&external.relationship_target());
            format!("<a:hlinkClick r:id=\"{id}\"><a:extLst><a:ext uri=\"{{A12FA001-AC4F-418D-AE19-62706E023703}}\"><ahyp:hlinkClr xmlns:ahyp=\"http://schemas.microsoft.com/office/drawing/2018/hyperlinkcolor\" val=\"tx\"/></a:ext></a:extLst></a:hlinkClick>")
        }
    };
    let escaped = xml_text_lossy(run.text(), |characters| {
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
    xml.push_str(&run_properties(run.style(), &hyperlink));
    xml.push_str(&format!("<a:t>{escaped}</a:t></a:r>"));
}

fn run_properties(style: &RunStyleOverrides, hyperlink: &str) -> String {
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
    children.push_str(hyperlink);
    if attributes.is_empty() && children.is_empty() {
        String::new()
    } else if children.is_empty() {
        format!("<a:rPr{attributes}/>")
    } else {
        format!("<a:rPr{attributes}>{children}</a:rPr>")
    }
}

fn page_number_xml(
    xml: &mut String,
    id: u32,
    number: &PageNumberOverrides,
    placeholder: &Placeholder,
    location: &MeasurementLocation,
    diagnostics: &mut Vec<CaptureDiagnostic>,
) {
    let reference = placeholder.reference_xml();
    let name = xml_attribute(placeholder.name());
    let frame = number.transform().map_or_else(String::new, transform);
    let paragraph = paragraph_properties(number.style(), ListLevel::One);
    let properties = run_properties(number.run_style(), "");
    xml.push_str(&format!("<p:sp><p:nvSpPr><p:cNvPr id=\"{id}\" name=\"{name}\"/><p:cNvSpPr><a:spLocks noGrp=\"1\"/></p:cNvSpPr><p:nvPr>{reference}</p:nvPr></p:nvSpPr><p:spPr>{frame}</p:spPr><p:txBody><a:bodyPr wrap=\"square\" anchor=\"t\" lIns=\"0\" tIns=\"0\" rIns=\"0\" bIns=\"0\"><a:noAutofit/></a:bodyPr><a:lstStyle/><a:p>{paragraph}"));
    let mut text = |value: &str| {
        xml_text_lossy(value, |characters| {
            if !characters.is_empty() {
                diagnostics.push(CaptureDiagnostic {
                    location: location.clone(),
                    kind: DiagnosticKind::ForbiddenXmlCharacters { characters },
                });
            }
        })
    };
    match number.content() {
        PageNumberContent::Literal(parts) => {
            xml.push_str(&format!(
                "<a:r>{properties}<a:t>{}</a:t></a:r>",
                text(&parts.plain_text())
            ));
        }
        PageNumberContent::Field(parts) => {
            let (prefix, current, suffix) = (parts.prefix(), parts.current(), parts.suffix());
            if !prefix.is_empty() {
                xml.push_str(&format!(
                    "<a:r>{properties}<a:t>{}</a:t></a:r>",
                    text(prefix)
                ));
            }
            let field_properties = if properties.is_empty() {
                "<a:rPr/>"
            } else {
                &properties
            };
            xml.push_str(&format!("<a:fld id=\"{SLIDE_NUMBER_FIELD_ID}\" type=\"slidenum\">{field_properties}<a:pPr/><a:t>{}</a:t></a:fld>", text(current)));
            if !suffix.is_empty() {
                xml.push_str(&format!(
                    "<a:r>{properties}<a:t>{}</a:t></a:r>",
                    text(suffix)
                ));
            }
        }
    }
    xml.push_str("</a:p></p:txBody></p:sp>");
}

fn notes_xml(
    notes: &str,
    reference: &str,
    location: &MeasurementLocation,
    diagnostics: &mut Vec<CaptureDiagnostic>,
) -> String {
    let mut paragraphs = String::new();
    // CRLF, LF and lone CR are line boundaries. split retains the empty body
    // and every blank/trailing paragraph.
    let normalized = notes.replace("\r\n", "\n").replace('\r', "\n");
    for line in normalized.split('\n') {
        let text = xml_text_lossy(line, |characters| {
            if !characters.is_empty() {
                diagnostics.push(CaptureDiagnostic {
                    location: location.clone(),
                    kind: DiagnosticKind::ForbiddenXmlCharacters { characters },
                });
            }
        });
        if line.is_empty() {
            paragraphs.push_str("<a:p/>");
        } else {
            paragraphs.push_str(&format!("<a:p><a:r><a:t>{text}</a:t></a:r></a:p>"));
        }
    }
    format!("<p:cSld><p:spTree>{GROUP}<p:sp><p:nvSpPr><p:cNvPr id=\"2\" name=\"{NOTES_BODY_NAME}\"/><p:cNvSpPr/><p:nvPr>{reference}</p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/>{paragraphs}</p:txBody></p:sp></p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>")
}

fn fill(color: Option<RgbColor>) -> String {
    color.map_or_else(
        || "<a:noFill/>".into(),
        |color| format!("<a:solidFill>{}</a:solidFill>", color_xml(color)),
    )
}

fn border(border: Option<&BorderInput>) -> String {
    border_tag(border, "ln")
}

fn border_tag(border: Option<&BorderInput>, tag: &str) -> String {
    border.map_or_else(
        || format!("<a:{tag}><a:noFill/></a:{tag}>"),
        |border| {
            format!(
                "<a:{tag} w=\"{}\">{}<a:prstDash val=\"solid\"/></a:{tag}>",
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
    fn shape_id_exhaustion_is_a_located_error() {
        let location = MeasurementLocation::page("too-many-shapes", 2);
        assert_eq!(
            ShapeIds(u32::MAX).next(&location),
            Err(SlideEmissionError::ShapeIdOverflow { location })
        );
    }

    #[test]
    fn shape_id_exhaustion_in_fragment_emission_keeps_the_fragment_location() {
        let fragment = super::super::layout::decorated_fragment_fixture();
        let mut xml = String::new();
        let error =
            fragment_decoration(&mut xml, &mut ShapeIds(u32::MAX - 1), &fragment).unwrap_err();
        // The box consumes the last ID; its decoration reaches the real failure path.
        assert!(xml.contains("id=\"4294967295\""));
        assert_eq!(xml.matches("<p:sp>").count(), 1);
        assert_eq!(
            error,
            SlideEmissionError::ShapeIdOverflow {
                location: fragment.location().clone(),
            }
        );
    }

    #[test]
    fn empty_notes_have_a_paragraph_and_blank_lines_remain_paragraphs() {
        let location = MeasurementLocation::notes_body("notes", 0);
        for (text, paragraphs) in [("", 1), ("\n", 2), ("first\r\n\r\nlast\n", 4)] {
            let mut diagnostics = Vec::new();
            let xml = notes_xml(
                text,
                "<p:ph type=\"body\" idx=\"1\"/>",
                &location,
                &mut diagnostics,
            );
            assert_eq!(xml.matches("<a:p").count(), paragraphs);
            assert!(xml.contains("<a:p/>"));
            assert!(!xml.contains("&#13;"));
            assert!(diagnostics.is_empty());
        }
    }

    #[test]
    fn notes_preserve_inline_whitespace_and_split_all_line_boundaries() {
        let mut diagnostics = Vec::new();
        let xml = notes_xml(
            "\t <&> \rnext\r\n\nlast\r",
            "<p:ph type=\"body\" idx=\"1\"/>",
            &MeasurementLocation::notes_body("notes", 0),
            &mut diagnostics,
        );
        assert!(xml.contains("<a:t>&#9; &lt;&amp;&gt; </a:t>"));
        assert!(!xml.contains("&#13;"));
        assert_eq!(xml.matches("<a:p>").count(), 3);
        assert_eq!(xml.matches("<a:p/>").count(), 2);
        assert!(diagnostics.is_empty());
    }

    #[test]
    fn paragraph_location_rejects_non_fragment_context() {
        let location = MeasurementLocation::slot("slide", 0, "body");
        assert!(matches!(
            FragmentLocation::new(&location),
            Err(SlideEmissionError::InvalidFragmentLocation { location: rejected }) if rejected == location
        ));
    }
}
