//! Presentation, theme, and master bodies derived solely from the design.

use std::collections::BTreeSet;

use super::design::{
    Bullet, DesignInput, FontPair, FontSize, ListLevel, Name, ParagraphIndent, Placeholder,
    PlaceholderKind, Rect, TextAlignment, TextSpacing, TextStyle, TextStyles, ThemeInput,
};
use super::layout::{placeholder_shape, xml_attribute, GROUP};
use super::package::SplitXml;

const COLOR_MAP: &str = "<p:clrMap bg1=\"lt1\" tx1=\"dk1\" bg2=\"lt2\" tx2=\"dk2\" accent1=\"accent1\" accent2=\"accent2\" accent3=\"accent3\" accent4=\"accent4\" accent5=\"accent5\" accent6=\"accent6\" hlink=\"hlink\" folHlink=\"folHlink\"/>";

pub(super) fn presentation(input: &DesignInput) -> String {
    format!("<p:sldSz cx=\"{}\" cy=\"{}\"/><p:notesSz cx=\"6858000\" cy=\"9144000\"/><p:defaultTextStyle>{}</p:defaultTextStyle>", input.slide_size.width(), input.slide_size.height(), text_styles(&default_styles(input, false, 2400)))
}

pub(super) fn slide_master(input: &DesignInput) -> SplitXml {
    let before_ids = format!(
        "<p:cSld>{}<p:spTree>{GROUP}</p:spTree></p:cSld>{COLOR_MAP}",
        background(input)
    );
    let mut after_ids = String::from("<p:txStyles>");
    for (tag, heading, size) in [
        ("titleStyle", true, 4400),
        ("bodyStyle", false, 2400),
        ("otherStyle", false, 2400),
    ] {
        after_ids.push_str(&format!(
            "<p:{tag}>{}</p:{tag}>",
            text_styles(&default_styles(input, heading, size))
        ));
    }
    after_ids.push_str("</p:txStyles>");
    SplitXml::new(before_ids, after_ids)
}

pub(super) fn notes_master(input: &DesignInput) -> String {
    let styles = default_styles(input, false, 1200);
    let mut shapes = String::new();
    // Notes pages use a fixed portrait size; body idx=1 is the notes-slide seam.
    for (index, kind, label, frame) in [
        (
            1,
            PlaceholderKind::Body,
            "Notes body",
            Rect {
                x: 457200,
                y: 4572000,
                width: 5943600,
                height: 3657600,
            },
        ),
        (
            2,
            PlaceholderKind::Picture,
            "Slide image",
            Rect {
                x: 457200,
                y: 914400,
                width: 5943600,
                height: 3343275,
            },
        ),
        (
            3,
            PlaceholderKind::SlideNumber,
            "Slide number",
            Rect {
                x: 5943600,
                y: 8686800,
                width: 457200,
                height: 228600,
            },
        ),
    ] {
        let placeholder = Placeholder {
            name: Name::new(label).expect("constant is non-empty XML text"),
            index,
            kind,
            frame,
            text_styles: (kind != PlaceholderKind::Picture).then(|| styles.clone()),
        };
        // Slide images occur only on notes pages, never among layout slots.
        let kind = if kind == PlaceholderKind::Picture {
            "sldImg"
        } else {
            kind.as_str()
        };
        shapes.push_str(&placeholder_shape(&placeholder, index + 2, kind));
    }
    format!("<p:cSld>{}<p:spTree>{GROUP}{shapes}</p:spTree></p:cSld>{COLOR_MAP}<p:notesStyle>{}</p:notesStyle>", background(input), text_styles(&styles))
}

fn background(input: &DesignInput) -> String {
    format!("<p:bg><p:bgPr><a:solidFill><a:srgbClr val=\"{}\"/></a:solidFill><a:effectLst/></p:bgPr></p:bg>", input.theme.colors.light1.hex())
}

fn default_styles(input: &DesignInput, heading: bool, size: u32) -> TextStyles {
    let fonts = if heading {
        &input.theme.fonts.major
    } else {
        &input.theme.fonts.minor
    };
    let style = TextStyle {
        font_size: FontSize::new(size).expect("constant font size is in range"),
        color: input.theme.colors.dark1,
        bold: heading,
        italic: false,
        fonts: fonts.clone(),
        alignment: TextAlignment::Left,
        line_spacing: TextSpacing::new(size * 5 / 4).expect("constant line spacing is in range"),
        space_before: TextSpacing::new(0).expect("zero paragraph spacing is in range"),
        indent: ParagraphIndent::default(),
        bullet: Bullet::None,
    };
    let mut levels = BTreeSet::from([ListLevel::One]);
    for layout in input.layouts() {
        for placeholder in &layout.placeholders {
            if let Some(styles) = placeholder.content.text_styles() {
                levels.extend(styles.levels().keys().copied());
            }
        }
    }
    let mut styles = TextStyles::new(ListLevel::One, style.clone());
    for level in levels.into_iter().filter(|level| *level != ListLevel::One) {
        styles
            .add_level(level, style.clone())
            .expect("set contains each level once");
    }
    styles
}

pub(super) fn text_styles(styles: &TextStyles) -> String {
    let mut xml = String::new();
    for (level, style) in styles.levels() {
        let level = level.number();
        xml.push_str(&format!("<a:lvl{level}pPr algn=\"{}\" marL=\"{}\" indent=\"{}\"><a:lnSpc><a:spcPts val=\"{}\"/></a:lnSpc><a:spcBef><a:spcPts val=\"{}\"/></a:spcBef>", style.alignment.as_str(), style.indent.margin_left(), style.indent.first_line(), style.line_spacing.get(), style.space_before.get()));
        match style.bullet {
            Bullet::None => xml.push_str("<a:buNone/>"),
            Bullet::Character(character) => xml.push_str(&format!(
                "<a:buChar char=\"{}\"/>",
                xml_attribute(&character.get().to_string())
            )),
            Bullet::AutoNumber { scheme, start_at } => xml.push_str(&format!(
                "<a:buAutoNum type=\"{}\" startAt=\"{}\"/>",
                scheme.as_str(),
                start_at.get()
            )),
        }
        xml.push_str(&format!("<a:defRPr sz=\"{}\" b=\"{}\" i=\"{}\"><a:solidFill><a:srgbClr val=\"{}\"/></a:solidFill>{}</a:defRPr></a:lvl{level}pPr>", style.font_size.get(), u8::from(style.bold), u8::from(style.italic), style.color.hex(), fonts(&style.fonts, false)));
    }
    xml
}

fn fonts(fonts: &FontPair, complex_script: bool) -> String {
    let mut xml = format!(
        "<a:latin typeface=\"{}\"/><a:ea typeface=\"{}\"/>",
        xml_attribute(fonts.latin.as_str()),
        xml_attribute(fonts.east_asian.as_str())
    );
    if complex_script {
        xml.push_str(&format!(
            "<a:cs typeface=\"{}\"/>",
            xml_attribute(fonts.latin.as_str())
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
        xml.push_str(&format!(
            "<a:{name}><a:srgbClr val=\"{}\"/></a:{name}>",
            color.hex()
        ));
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
