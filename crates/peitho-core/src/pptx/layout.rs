//! Layout XML prepared from design inputs, before entering the package scope.

mod derivation;
pub use derivation::*;

use super::design::{
    is_xml_character, BodyWrap, BulletCharacter, LayoutInput, Name, Placeholder,
    PlaceholderContent, PlaceholderKind, PngBytes, Rect, TextStyles, Typeface, SLIDE_NUMBER_NAME,
};
use super::master;
use super::package::{MediaKind, PartWriter};

pub(super) const GROUP: &str = concat!(
    "<p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>",
    "<p:grpSpPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/>",
    "<a:chOff x=\"0\" y=\"0\"/><a:chExt cx=\"0\" cy=\"0\"/></a:xfrm></p:grpSpPr>"
);

pub(super) const SLIDE_NUMBER_FIELD_ID: &str = "{7D01B867-1873-4EE1-85C6-786748B35920}";

/// PresentationML `ST_PlaceholderType`, including the notes-only slide image.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum PlaceholderType {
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
    fn as_str(self) -> &'static str {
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
    name: EscapedXml,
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
                wrap: BodyWrap::Square,
            }
        })
        .collect();
    let page_number = input.page_number().map(|number| Placeholder {
        name: Name::new(SLIDE_NUMBER_NAME).expect("constant is non-empty XML text"),
        index: next_index,
        kind: PlaceholderKind::SlideNumber,
        frame: number.frame,
        wrap: number.wrap,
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
            name: xml_attribute(input.name()),
            shapes,
            background_png: input.background_png(),
        },
        placeholders,
        page_number,
    }
}

fn placeholder_shape(placeholder: &Placeholder) -> String {
    shape_xml(
        &placeholder.name,
        placeholder.index,
        placeholder.kind.into(),
        placeholder.frame,
        placeholder.text_styles.as_ref(),
        placeholder.wrap,
    )
}

pub(super) fn shape_xml(
    name: &Name,
    index: u32,
    kind: PlaceholderType,
    frame: Rect,
    styles: Option<&TextStyles>,
    wrap: BodyWrap,
) -> String {
    let reference_xml = kind.reference_xml(index);
    let shape_id = index
        .checked_add(2)
        .expect("OOXML shape ID range exhausted");
    let mut xml = format!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"{shape_id}\" name=\"{}\"/><p:cNvSpPr><a:spLocks noGrp=\"1\"/></p:cNvSpPr><p:nvPr>{reference_xml}</p:nvPr></p:nvSpPr><p:spPr>{}<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom><a:noFill/><a:ln><a:noFill/></a:ln></p:spPr>",
        xml_attribute(name), transform(frame),
    );
    if let Some(styles) = styles {
        xml.push_str(&format!("<p:txBody><a:bodyPr wrap=\"{}\" anchor=\"t\" lIns=\"0\" tIns=\"0\" rIns=\"0\" bIns=\"0\"><a:noAutofit/></a:bodyPr><a:lstStyle>", wrap.as_str()));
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

pub(super) fn transform(frame: Rect) -> String {
    format!(
        "<a:xfrm><a:off x=\"{}\" y=\"{}\"/><a:ext cx=\"{}\" cy=\"{}\"/></a:xfrm>",
        frame.x, frame.y, frame.width, frame.height
    )
}

/// Only checked XML values implement this private escaping input.
mod sealed {
    pub trait XmlValue {}
    impl XmlValue for super::Name {}
    impl XmlValue for super::Typeface {}
    impl XmlValue for super::BulletCharacter {}
    impl XmlValue for super::super::links::RelationshipTarget {}
    impl XmlValue for super::super::package::InternalRelationshipPath {}
}

pub(super) trait XmlValue: sealed::XmlValue {
    fn xml_value(&self) -> std::borrow::Cow<'_, str>;
}
impl XmlValue for Name {
    fn xml_value(&self) -> std::borrow::Cow<'_, str> {
        self.as_str().into()
    }
}
impl XmlValue for Typeface {
    fn xml_value(&self) -> std::borrow::Cow<'_, str> {
        self.as_str().into()
    }
}
impl XmlValue for BulletCharacter {
    fn xml_value(&self) -> std::borrow::Cow<'_, str> {
        self.get().to_string().into()
    }
}
impl XmlValue for super::links::RelationshipTarget {
    fn xml_value(&self) -> std::borrow::Cow<'_, str> {
        self.as_str().into()
    }
}
impl XmlValue for super::package::InternalRelationshipPath {
    fn xml_value(&self) -> std::borrow::Cow<'_, str> {
        self.as_str().into()
    }
}

/// XML-safe content can only be constructed by the shared escaping boundary.
pub(super) struct EscapedXml(String);
impl std::fmt::Display for EscapedXml {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

pub(super) fn xml_attribute(value: &impl XmlValue) -> EscapedXml {
    escape_xml(&value.xml_value())
}

/// The mandatory sink receives the complete, deduplicated removal report, even
/// when empty. Free text cannot reach the lossless, typed attribute escape.
pub(super) fn xml_text_lossy(value: &str, removed: impl FnOnce(Vec<char>)) -> EscapedXml {
    let mut characters = std::collections::BTreeSet::new();
    let clean: String = value
        .chars()
        .filter(|&character| {
            if is_xml_character(character) {
                true
            } else {
                characters.insert(character);
                false
            }
        })
        .collect();
    removed(characters.into_iter().collect());
    escape_xml(&clean)
}

fn escape_xml(value: &str) -> EscapedXml {
    // Character references preserve whitespace in attributes and text alike.
    EscapedXml(
        html_escape::encode_double_quoted_attribute(value)
            .replace('\t', "&#9;")
            .replace('\n', "&#10;")
            .replace('\r', "&#13;"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xml_escape_requires_validated_values_or_a_mandatory_removal_sink() {
        let name = Name::new("<&\"'\t\n\r>").unwrap();
        assert_eq!(
            xml_attribute(&name).to_string(),
            "&lt;&amp;&quot;'&#9;&#10;&#13;&gt;"
        );
        let mut removed = Vec::new();
        let escaped = xml_text_lossy("<&\"'\t\n\r\u{b}\u{c}\u{fffe}\u{ffff}>", |characters| {
            removed = characters
        });
        assert_eq!(escaped.to_string(), "&lt;&amp;&quot;'&#9;&#10;&#13;&gt;");
        assert_eq!(removed, ['\u{b}', '\u{c}', '\u{fffe}', '\u{ffff}']);
        assert!(Name::new("bad\u{b}").is_err());
        assert!(super::super::design::Typeface::new("bad\u{fffe}").is_err());
        assert!(super::super::design::BulletCharacter::new('\u{c}').is_err());
    }
}
