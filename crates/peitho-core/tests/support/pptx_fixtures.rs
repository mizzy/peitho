//! Shared design fixtures for package, schema, and visual checks.

use peitho_core::export::measured::design::{
    BodyWrap, Bullet, BulletCharacter, DesignInput, FontPair, FontSize, LayoutInput, LetterSpacing,
    LineSpacing, Name, OpaqueColor, PageNumberInput, ParagraphIndent, PlaceholderContent,
    PlaceholderInput, PlaceholderKind, PngBytes, Rect, RgbColor, SlideSize, TextAlignment,
    TextSpacing, TextStyle, TextStyles, ThemeColors, ThemeFonts, ThemeInput, Typeface,
};

// A real 1x1 RGB PNG, so the fixture can also be opened by desktop renderers.
const BACKGROUND: &[u8] = &[
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 2, 0,
    0, 0, 144, 119, 83, 222, 0, 0, 0, 12, 73, 68, 65, 84, 120, 156, 99, 248, 255, 255, 63, 0, 5,
    254, 2, 254, 13, 239, 70, 184, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];
const GROUP: &str = concat!(
    "<p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>",
    "<p:grpSpPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/>",
    "<a:chOff x=\"0\" y=\"0\"/><a:chExt cx=\"0\" cy=\"0\"/></a:xfrm></p:grpSpPr>"
);

pub fn text_style() -> TextStyle {
    TextStyle {
        font_size: FontSize::new(2400).unwrap(),
        letter_spacing: LetterSpacing::new(0).unwrap(),
        color: RgbColor::new(0x12, 0x34, 0x56),
        bold: false,
        italic: false,
        fonts: FontPair {
            latin: Typeface::new("Arial").unwrap(),
            east_asian: Typeface::new("Hiragino Sans").unwrap(),
        },
        alignment: TextAlignment::Left,
        line_spacing: LineSpacing::new(3000).unwrap(),
        space_before: TextSpacing::new(600).unwrap(),
        indent: ParagraphIndent::new(0, 0).unwrap(),
        bullet: Bullet::None,
        bullet_color: None,
    }
}

pub fn design_input() -> DesignInput {
    let mut title = text_style();
    title.font_size = FontSize::new(4400).unwrap();
    title.bold = true;
    let mut nested = text_style();
    nested.font_size = FontSize::new(2100).unwrap();
    nested.italic = true;
    nested.alignment = TextAlignment::Center;
    nested.line_spacing = LineSpacing::new(2700).unwrap();
    nested.space_before = TextSpacing::new(300).unwrap();
    nested.indent = ParagraphIndent::new(457200, -228600).unwrap();
    nested.bullet = Bullet::Character(BulletCharacter::new('•').unwrap());
    let mut deepest = text_style();
    deepest.font_size = FontSize::new(1200).unwrap();
    let body_styles = TextStyles::new(text_style(), vec![nested, deepest]).unwrap();
    let title = PlaceholderInput {
        name: Name::new("title").unwrap(),
        frame: Rect {
            x: 457200,
            y: 457200,
            width: 11277600,
            height: 914400,
        },
        content: PlaceholderContent::Title(TextStyles::new(title, vec![]).unwrap()),
    };
    let body = PlaceholderInput {
        name: Name::new("zeta").unwrap(),
        frame: Rect {
            x: 457200,
            y: 1600200,
            width: 11277600,
            height: 4572000,
        },
        content: PlaceholderContent::Body(body_styles),
    };
    let picture = PlaceholderInput {
        name: Name::new("alpha").unwrap(),
        frame: Rect {
            x: 9601200,
            y: 457200,
            width: 914400,
            height: 914400,
        },
        content: PlaceholderContent::Picture,
    };
    DesignInput::new(
        SlideSize::new(12192000, 6858000).unwrap(),
        ThemeInput {
            fonts: ThemeFonts {
                major: title.content.text_styles().unwrap().first().fonts.clone(),
                minor: text_style().fonts,
            },
            colors: ThemeColors {
                dark1: OpaqueColor::new(0x12, 0x34, 0x56),
                light1: OpaqueColor::new(0xff, 0xff, 0xff),
                dark2: OpaqueColor::new(0x23, 0x45, 0x67),
                light2: OpaqueColor::new(0xee, 0xee, 0xee),
                accents: [
                    OpaqueColor::new(0x25, 0x63, 0xeb),
                    OpaqueColor::new(0x16, 0xa3, 0x4a),
                    OpaqueColor::new(0xdc, 0x26, 0x26),
                    OpaqueColor::new(0x7c, 0x3a, 0xed),
                    OpaqueColor::new(0x08, 0x91, 0xb2),
                    OpaqueColor::new(0xca, 0x8a, 0x04),
                ],
                hyperlink: OpaqueColor::new(0x25, 0x63, 0xeb),
                followed_hyperlink: OpaqueColor::new(0x7c, 0x3a, 0xed),
            },
        },
        text_style(),
        title.content.text_styles().unwrap().first().clone(),
        LayoutInput::new(
            Name::new("Title & Body").unwrap(),
            Some(PngBytes::new(BACKGROUND).unwrap()),
            vec![title.clone(), body.clone(), picture],
            Some(PageNumberInput {
                wrap: BodyWrap::Square,
                frame: Rect {
                    x: 10668000,
                    y: 6400800,
                    width: 1066800,
                    height: 228600,
                },
                style: text_style(),
            }),
        )
        .unwrap(),
        vec![LayoutInput::new(
            Name::new("Body before title").unwrap(),
            None,
            vec![body, title],
            None,
        )
        .unwrap()],
    )
    .unwrap()
}

pub fn design_only_package() -> Vec<u8> {
    peitho_core::pptx::test_support::build_design(&design_input(), |package, _| {
        Ok(package.finish().unwrap())
    })
    .unwrap()
}

/// One slide per layout; all text inherits geometry and styles from its layout.
pub fn minimal_package(with_notes: bool) -> Vec<u8> {
    peitho_core::pptx::test_support::build_design(&design_input(), |mut package, parts| {
        let notes_body_reference = parts.notes_body_reference_xml();
        for layout in parts.layouts() {
        let slide = package.add_slide(layout.handle(), |_| {
            let mut shapes = String::new();
            for placeholder in layout.placeholders().iter().take(2) {
                let text = match placeholder.kind() {
                    PlaceholderKind::Title => "Inherited title",
                    PlaceholderKind::Body => "Editable body inheriting layout geometry and text styles.",
                    other => panic!("unexpected text fixture placeholder: {other:?}"),
                };
                shapes.push_str(&format!(
                    "<p:sp><p:nvSpPr><p:cNvPr id=\"{}\" name=\"{}\"/><p:cNvSpPr/>",
                    placeholder.index() + 2, placeholder.name().as_str(),
                ));
                shapes.push_str(&format!(
                    "<p:nvPr>{}</p:nvPr></p:nvSpPr><p:spPr/>",
                    placeholder.reference_xml(),
                ));
                shapes.push_str(&format!(
                    "<p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>{text}</a:t></a:r></a:p></p:txBody></p:sp>"
                ));
            }
            format!("<p:cSld><p:spTree>{GROUP}{shapes}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>")
        });
        if with_notes {
            package.add_notes(slide, |_| format!(
                "<p:cSld><p:spTree>{GROUP}<p:sp><p:nvSpPr><p:cNvPr id=\"2\" name=\"Notes\"/><p:cNvSpPr/><p:nvPr>{notes_body_reference}</p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>Speaker notes</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>"
            )).unwrap();
        }
        }
        Ok(package.finish().unwrap())
    }).unwrap()
}

pub fn save_artifact(name: &str, bytes: &[u8]) {
    if let Some(directory) = std::env::var_os("PPTX_ARTIFACT_DIR") {
        let directory = std::path::PathBuf::from(directory);
        std::fs::create_dir_all(&directory).unwrap();
        std::fs::write(directory.join(name), bytes).unwrap();
    }
}
