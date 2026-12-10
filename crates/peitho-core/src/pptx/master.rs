//! Presentation, theme, and master bodies derived solely from the design.

use super::layout::{shape_xml, xml_attribute, PlaceholderType, GROUP};
use super::package::SplitXml;
use crate::export::measured::design::Name;
use {
    super::layout::{NOTES_BODY_INDEX, NOTES_BODY_NAME},
    crate::export::measured::design::{
        BodyWrap, Bullet, DesignInput, FontPair, FontSize, LineSpacing, ParagraphIndent, Rect,
        TextAlignment, TextSpacing, TextStyle, TextStyles, ThemeInput,
    },
};

const COLOR_MAP: &str = "<p:clrMap bg1=\"lt1\" tx1=\"dk1\" bg2=\"lt2\" tx2=\"dk2\" accent1=\"accent1\" accent2=\"accent2\" accent3=\"accent3\" accent4=\"accent4\" accent5=\"accent5\" accent6=\"accent6\" hlink=\"hlink\" folHlink=\"folHlink\"/>";

pub(super) fn presentation(input: &DesignInput) -> String {
    format!("<p:sldSz cx=\"{}\" cy=\"{}\"/><p:notesSz cx=\"6858000\" cy=\"9144000\"/><p:defaultTextStyle>{}</p:defaultTextStyle>", input.slide_size().width(), input.slide_size().height(), text_styles(&default_styles(input, input.root_style())))
}

pub(super) fn slide_master(input: &DesignInput) -> SplitXml {
    let before_ids = format!(
        "<p:cSld>{}<p:spTree>{GROUP}</p:spTree></p:cSld>{COLOR_MAP}",
        background(input)
    );
    let mut after_ids = String::from("<p:txStyles>");
    for (tag, style) in [
        ("titleStyle", input.title_style()),
        ("bodyStyle", input.root_style()),
        ("otherStyle", input.root_style()),
    ] {
        after_ids.push_str(&format!(
            "<p:{tag}>{}</p:{tag}>",
            text_styles(&default_styles(input, style))
        ));
    }
    after_ids.push_str("</p:txStyles>");
    SplitXml::new(before_ids, after_ids)
}

pub(super) fn notes_master(input: &DesignInput) -> String {
    let styles = default_styles(input, &notes_default_style(input));
    let mut shapes = String::new();
    // Notes pages use a fixed portrait size and the shared notes-body identity.
    for (index, kind, label, frame, text_styles) in [
        (
            NOTES_BODY_INDEX,
            PlaceholderType::Body,
            NOTES_BODY_NAME,
            Rect {
                x: 457200,
                y: 4572000,
                width: 5943600,
                height: 3657600,
            },
            Some(&styles),
        ),
        (
            2,
            PlaceholderType::SlideImage,
            "Slide image",
            Rect {
                x: 457200,
                y: 914400,
                width: 5943600,
                height: 3343275,
            },
            None,
        ),
        (
            3,
            PlaceholderType::SlideNumber,
            "Slide number",
            Rect {
                x: 5943600,
                y: 8686800,
                width: 457200,
                height: 228600,
            },
            Some(&styles),
        ),
    ] {
        shapes.push_str(&shape_xml(
            &Name::new(label).expect("static XML name"),
            index,
            kind,
            frame,
            text_styles,
            BodyWrap::Square,
        ));
    }
    format!("<p:cSld>{}<p:spTree>{GROUP}{shapes}</p:spTree></p:cSld>{COLOR_MAP}<p:notesStyle>{}</p:notesStyle>", background(input), text_styles(&styles))
}

fn background(input: &DesignInput) -> String {
    format!(
        "<p:bg><p:bgPr><a:solidFill>{}</a:solidFill><a:effectLst/></p:bgPr></p:bg>",
        color_xml(input.theme().colors.light1.into())
    )
}

fn notes_default_style(input: &DesignInput) -> TextStyle {
    // PowerPoint's notes default is 12 pt. Notes are not slide content, so their
    // sizing does not derive from measured slide-root or placeholder text.
    const POWERPOINT_NOTES_FONT_SIZE: u32 = 1200;
    TextStyle {
        font_size: FontSize::new(POWERPOINT_NOTES_FONT_SIZE).expect("notes default is in range"),
        letter_spacing: crate::export::measured::design::LetterSpacing::new(0)
            .expect("notes use normal spacing"),
        color: input.theme().colors.dark1.into(),
        bold: false,
        italic: false,
        fonts: input.theme().fonts.minor.clone(),
        alignment: TextAlignment::Left,
        line_spacing: LineSpacing::new(POWERPOINT_NOTES_FONT_SIZE * 5 / 4)
            .expect("notes spacing is in range"),
        space_before: TextSpacing::new(0).expect("zero paragraph spacing is in range"),
        indent: ParagraphIndent::default(),
        bullet: Bullet::None,
        bullet_color: None,
    }
}

fn default_styles(input: &DesignInput, style: &TextStyle) -> TextStyles {
    let max_depth = input
        .layouts()
        .flat_map(|layout| layout.placeholders())
        .filter_map(|placeholder| placeholder.content.text_styles())
        .map(|styles| styles.deeper().len())
        .max()
        .unwrap_or(0);
    TextStyles::new(style.clone(), vec![style.clone(); max_depth])
        .expect("validated layout styles have at most eight deeper levels")
}

pub(super) fn text_styles(styles: &TextStyles) -> String {
    let mut xml = String::new();
    for (level, style) in styles.levels() {
        let level = level.number();
        xml.push_str(&format!("<a:lvl{level}pPr algn=\"{}\" marL=\"{}\" marR=\"0\" indent=\"{}\"><a:lnSpc><a:spcPts val=\"{}\"/></a:lnSpc><a:spcBef><a:spcPts val=\"{}\"/></a:spcBef>", style.alignment.as_str(), style.indent.margin_left(), style.indent.first_line(), style.line_spacing.get(), style.space_before.get()));
        if let Some(color) = style.bullet_color {
            xml.push_str(&format!("<a:buClr>{}</a:buClr>", color_xml(color)));
        }
        match style.bullet {
            Bullet::None => xml.push_str("<a:buNone/>"),
            Bullet::Character(character) => xml.push_str(&format!(
                "<a:buChar char=\"{}\"/>",
                xml_attribute(&character)
            )),
            Bullet::AutoNumber { scheme, start_at } => xml.push_str(&format!(
                "<a:buAutoNum type=\"{}\" startAt=\"{}\"/>",
                scheme.as_str(),
                start_at.get()
            )),
        }
        xml.push_str(&run_properties(style, "defRPr"));
        xml.push_str(&format!("</a:lvl{level}pPr>"));
    }
    xml
}

pub(super) fn run_properties(style: &TextStyle, tag: &str) -> String {
    format!(
        "<a:{tag} sz=\"{}\" b=\"{}\" i=\"{}\" spc=\"{}\"><a:solidFill>{}</a:solidFill>{}</a:{tag}>",
        style.font_size.get(),
        u8::from(style.bold),
        u8::from(style.italic),
        style.letter_spacing.get(),
        color_xml(style.color),
        fonts(&style.fonts, false)
    )
}

pub(super) fn color_xml(color: crate::export::measured::design::RgbColor) -> String {
    if color.alpha().get() == 100000 {
        format!("<a:srgbClr val=\"{}\"/>", color.hex())
    } else {
        format!(
            "<a:srgbClr val=\"{}\"><a:alpha val=\"{}\"/></a:srgbClr>",
            color.hex(),
            color.alpha().get()
        )
    }
}

fn fonts(fonts: &FontPair, complex_script: bool) -> String {
    let mut xml = format!(
        "<a:latin typeface=\"{}\"/><a:ea typeface=\"{}\"/>",
        xml_attribute(&fonts.latin),
        xml_attribute(&fonts.east_asian)
    );
    if complex_script {
        xml.push_str(&format!(
            "<a:cs typeface=\"{}\"/>",
            xml_attribute(&fonts.latin)
        ));
    }
    xml
}

pub(super) fn theme(theme: &ThemeInput) -> String {
    let colors = &theme.colors;
    let mut xml = String::from("<a:themeElements><a:clrScheme name=\"Peitho\">");
    for (name, color) in [
        ("dk1", colors.dark1),
        ("lt1", colors.light1),
        ("dk2", colors.dark2),
        ("lt2", colors.light2),
        ("accent1", colors.accents[0]),
        ("accent2", colors.accents[1]),
        ("accent3", colors.accents[2]),
        ("accent4", colors.accents[3]),
        ("accent5", colors.accents[4]),
        ("accent6", colors.accents[5]),
        ("hlink", colors.hyperlink),
        ("folHlink", colors.followed_hyperlink),
    ] {
        xml.push_str(&format!("<a:{name}>{}</a:{name}>", color_xml(color.into())));
    }
    xml.push_str(&format!("</a:clrScheme><a:fontScheme name=\"Peitho\"><a:majorFont>{}</a:majorFont><a:minorFont>{}</a:minorFont></a:fontScheme><a:fmtScheme name=\"Peitho\"><a:fillStyleLst>", fonts(&theme.fonts.major, true), fonts(&theme.fonts.minor, true)));
    const FILL: &str = "<a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill>";
    xml.push_str(&FILL.repeat(3));
    xml.push_str("</a:fillStyleLst><a:lnStyleLst>");
    for width in [9525, 25400, 38100] {
        xml.push_str(&format!(
            "<a:ln w=\"{width}\">{FILL}<a:prstDash val=\"solid\"/></a:ln>"
        ));
    }
    xml.push_str("</a:lnStyleLst><a:effectStyleLst>");
    xml.push_str(&"<a:effectStyle><a:effectLst/></a:effectStyle>".repeat(3));
    xml.push_str("</a:effectStyleLst><a:bgFillStyleLst>");
    xml.push_str(&FILL.repeat(3));
    xml.push_str("</a:bgFillStyleLst></a:fmtScheme></a:themeElements>");
    xml
}
