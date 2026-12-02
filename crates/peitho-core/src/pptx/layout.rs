//! Layout XML prepared from design inputs, before entering the package scope.

use super::design::{
    LayoutInput, ListLevel, Name, Placeholder, PlaceholderContent, PlaceholderKind, Rect,
    TextStyles,
};
use super::master;
use super::package::{MediaKind, PartWriter};

pub(super) const GROUP: &str = concat!(
    "<p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>",
    "<p:grpSpPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/>",
    "<a:chOff x=\"0\" y=\"0\"/><a:chExt cx=\"0\" cy=\"0\"/></a:xfrm></p:grpSpPr>"
);

pub(super) struct PreparedLayout<'input> {
    pub body: LayoutBody<'input>,
    pub placeholders: Vec<Placeholder>,
    pub page_number: Option<Placeholder>,
}

pub(super) struct LayoutBody<'input> {
    name: String,
    shapes: String,
    background_png: Option<&'input [u8]>,
}

impl LayoutBody<'_> {
    pub fn write(self, writer: &mut PartWriter<'_, '_>) -> String {
        let background = match self.background_png {
            Some(png) => {
                let (_, id) = writer.add_media(png, MediaKind::Png);
                format!("<p:bg><p:bgPr><a:blipFill><a:blip r:embed=\"{id}\"/><a:stretch><a:fillRect/></a:stretch></a:blipFill><a:effectLst/></p:bgPr></p:bg>")
            }
            None => String::new(),
        };
        format!("<p:cSld name=\"{}\">{background}<p:spTree>{GROUP}{}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>", self.name, self.shapes)
    }
}

pub(super) fn prepare(input: &LayoutInput) -> PreparedLayout<'_> {
    let placeholders: Vec<_> = input
        .placeholders
        .iter()
        .enumerate()
        .map(|(index, input)| {
            let kind = match input.content {
                PlaceholderContent::Title(_) => PlaceholderKind::Title,
                PlaceholderContent::Body(_) => PlaceholderKind::Body,
                PlaceholderContent::Picture => PlaceholderKind::Picture,
            };
            Placeholder {
                name: input.name.clone(),
                index: u32::try_from(index).expect("OOXML placeholder index range exhausted"),
                kind,
                frame: input.frame,
                text_styles: input.content.text_styles().cloned(),
            }
        })
        .collect();
    let page_number = input.page_number.as_ref().map(|number| Placeholder {
        name: Name::new("Slide number").expect("constant is non-empty XML text"),
        index: u32::try_from(placeholders.len()).expect("OOXML placeholder index range exhausted"),
        kind: PlaceholderKind::SlideNumber,
        frame: number.frame,
        text_styles: Some(TextStyles::new(ListLevel::One, number.style.clone())),
    });
    let mut shapes = String::new();
    for placeholder in placeholders.iter().chain(&page_number) {
        shapes.push_str(&placeholder_shape(
            placeholder,
            placeholder
                .index
                .checked_add(2)
                .expect("OOXML shape ID range exhausted"),
            placeholder.kind.as_str(),
        ));
    }
    PreparedLayout {
        body: LayoutBody {
            name: xml_attribute(input.name.as_str()),
            shapes,
            background_png: input.background_png.as_deref(),
        },
        placeholders,
        page_number,
    }
}

pub(super) fn placeholder_shape(placeholder: &Placeholder, shape_id: u32, kind: &str) -> String {
    let mut xml = format!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"{shape_id}\" name=\"{}\"/><p:cNvSpPr><a:spLocks noGrp=\"1\"/></p:cNvSpPr><p:nvPr><p:ph type=\"{}\" idx=\"{}\"/></p:nvPr></p:nvSpPr><p:spPr>{}<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom><a:noFill/><a:ln><a:noFill/></a:ln></p:spPr>",
        xml_attribute(placeholder.name.as_str()), kind, placeholder.index, transform(placeholder.frame),
    );
    if let Some(styles) = &placeholder.text_styles {
        xml.push_str("<p:txBody><a:bodyPr wrap=\"square\" anchor=\"t\" lIns=\"0\" tIns=\"0\" rIns=\"0\" bIns=\"0\"><a:noAutofit/></a:bodyPr><a:lstStyle>");
        xml.push_str(&master::text_styles(styles));
        xml.push_str("</a:lstStyle><a:p/></p:txBody>");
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
