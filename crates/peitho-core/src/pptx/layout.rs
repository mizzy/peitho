//! Layout XML prepared from design inputs, before entering the package scope.

use super::design::{
    LayoutInput, Name, Placeholder, PlaceholderContent, PlaceholderKind, PngBytes, Rect,
    TextStyles, SLIDE_NUMBER_NAME,
};
use super::master;
use super::package::{MediaKind, PartWriter};

pub(super) const GROUP: &str = concat!(
    "<p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>",
    "<p:grpSpPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/>",
    "<a:chOff x=\"0\" y=\"0\"/><a:chExt cx=\"0\" cy=\"0\"/></a:xfrm></p:grpSpPr>"
);

const SLIDE_NUMBER_FIELD_ID: &str = "{7D01B867-1873-4EE1-85C6-786748B35920}";

/// DrawingML placeholder types, including the notes-only slide image.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum PlaceholderType {
    Title,
    Body,
    Picture,
    SlideNumber,
    SlideImage,
}

impl From<PlaceholderKind> for PlaceholderType {
    fn from(kind: PlaceholderKind) -> Self {
        match kind {
            PlaceholderKind::Title => Self::Title,
            PlaceholderKind::Body => Self::Body,
            PlaceholderKind::Picture => Self::Picture,
            PlaceholderKind::SlideNumber => Self::SlideNumber,
        }
    }
}

impl PlaceholderType {
    pub(super) fn as_str(self) -> &'static str {
        match self {
            Self::Title => "title",
            Self::Body => "body",
            Self::Picture => "pic",
            Self::SlideNumber => "sldNum",
            Self::SlideImage => "sldImg",
        }
    }

    pub(super) fn reference_xml(self, index: u32) -> String {
        let kind = self.as_str();
        match self {
            Self::Title => format!("<p:ph type=\"{kind}\"/>"),
            _ => format!("<p:ph type=\"{kind}\" idx=\"{index}\"/>"),
        }
    }
}

pub(super) struct PreparedLayout<'input> {
    pub body: LayoutBody<'input>,
    pub placeholders: Vec<Placeholder>,
    pub page_number: Option<Placeholder>,
}

pub(super) struct LayoutBody<'input> {
    name: String,
    shapes: String,
    background_png: Option<&'input PngBytes>,
}

impl LayoutBody<'_> {
    pub fn write(self, writer: &mut PartWriter<'_, '_>) -> String {
        let background = match self.background_png {
            Some(png) => {
                let (_, id) = writer.add_media(png.as_slice(), MediaKind::Png);
                format!("<p:bg><p:bgPr><a:blipFill><a:blip r:embed=\"{id}\"/><a:stretch><a:fillRect/></a:stretch></a:blipFill><a:effectLst/></p:bgPr></p:bg>")
            }
            None => String::new(),
        };
        format!("<p:cSld name=\"{}\">{background}<p:spTree>{GROUP}{}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>", self.name, self.shapes)
    }
}

pub(super) fn prepare(input: &LayoutInput) -> PreparedLayout<'_> {
    let mut next_index = 1_u32;
    let placeholders: Vec<_> = input
        .placeholders()
        .iter()
        .map(|input| {
            let kind = match input.content {
                PlaceholderContent::Title(_) => PlaceholderKind::Title,
                PlaceholderContent::Body(_) => PlaceholderKind::Body,
                PlaceholderContent::Picture => PlaceholderKind::Picture,
            };
            let index = if kind == PlaceholderKind::Title {
                0
            } else {
                let index = next_index;
                next_index = next_index
                    .checked_add(1)
                    .expect("OOXML placeholder index range exhausted");
                index
            };
            Placeholder {
                name: input.name.clone(),
                index,
                kind,
                frame: input.frame,
                text_styles: input.content.text_styles().cloned(),
            }
        })
        .collect();
    let page_number = input.page_number().map(|number| Placeholder {
        name: Name::new(SLIDE_NUMBER_NAME).expect("constant is non-empty XML text"),
        index: next_index,
        kind: PlaceholderKind::SlideNumber,
        frame: number.frame,
        text_styles: Some(
            TextStyles::new(number.style.clone(), vec![]).expect("single style fits level limit"),
        ),
    });
    let mut shapes = String::new();
    for placeholder in placeholders.iter().chain(&page_number) {
        shapes.push_str(&placeholder_shape(placeholder));
    }
    PreparedLayout {
        body: LayoutBody {
            name: xml_attribute(input.name().as_str()),
            shapes,
            background_png: input.background_png(),
        },
        placeholders,
        page_number,
    }
}

fn placeholder_shape(placeholder: &Placeholder) -> String {
    shape_xml(
        placeholder.name.as_str(),
        placeholder.index,
        placeholder.kind.into(),
        placeholder.frame,
        placeholder.text_styles.as_ref(),
        placeholder.reference_xml(),
    )
}

pub(super) fn notes_placeholder_shape(
    name: &str,
    index: u32,
    kind: PlaceholderType,
    frame: Rect,
    styles: Option<&TextStyles>,
) -> String {
    shape_xml(name, index, kind, frame, styles, kind.reference_xml(index))
}

fn shape_xml(
    name: &str,
    index: u32,
    kind: PlaceholderType,
    frame: Rect,
    styles: Option<&TextStyles>,
    reference_xml: String,
) -> String {
    let shape_id = index
        .checked_add(2)
        .expect("OOXML shape ID range exhausted");
    let mut xml = format!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"{shape_id}\" name=\"{}\"/><p:cNvSpPr><a:spLocks noGrp=\"1\"/></p:cNvSpPr><p:nvPr>{reference_xml}</p:nvPr></p:nvSpPr><p:spPr>{}<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom><a:noFill/><a:ln><a:noFill/></a:ln></p:spPr>",
        xml_attribute(name), transform(frame),
    );
    if let Some(styles) = styles {
        xml.push_str("<p:txBody><a:bodyPr wrap=\"square\" anchor=\"t\" lIns=\"0\" tIns=\"0\" rIns=\"0\" bIns=\"0\"><a:noAutofit/></a:bodyPr><a:lstStyle>");
        xml.push_str(&master::text_styles(styles));
        xml.push_str("</a:lstStyle>");
        if kind == PlaceholderType::SlideNumber {
            xml.push_str(&format!("<a:p><a:fld id=\"{SLIDE_NUMBER_FIELD_ID}\" type=\"slidenum\">{}<a:pPr/><a:t>‹#›</a:t></a:fld></a:p>", master::run_properties(styles.first(), "rPr")));
        } else {
            xml.push_str("<a:p/>");
        }
        xml.push_str("</p:txBody>");
    }
    xml.push_str("</p:sp>");
    xml
}

fn transform(frame: Rect) -> String {
    format!(
        "<a:xfrm><a:off x=\"{}\" y=\"{}\"/><a:ext cx=\"{}\" cy=\"{}\"/></a:xfrm>",
        frame.x, frame.y, frame.width, frame.height
    )
}

pub(super) fn xml_attribute(value: &str) -> String {
    // Preserve whitespace against XML attribute normalization too.
    html_escape::encode_double_quoted_attribute(value)
        .replace('\t', "&#9;")
        .replace('\n', "&#10;")
        .replace('\r', "&#13;")
}
