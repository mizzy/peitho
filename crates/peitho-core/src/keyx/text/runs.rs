//! The only construction seam for serializable runs, after separator auditing.

use serde::Serialize;

use crate::export::measured::script::script_neutral;
use crate::export::measured::{
    design::{FontPair, Typeface},
    layout::RunStyleOverrides,
    links::{ExternalUrl, LinkTarget, RelationshipTarget},
    script::east_asian,
};

use super::super::{
    model::{CharacterDelta, CharacterFormatting, CharacterProperties},
    package::Registrations,
};

/// Unstyled notes and counted breaks inherit their font. Authored text always
/// supplies its checked base pair, with each script override resolved here.
#[derive(Clone, Copy)]
pub(super) struct EffectiveFonts<'font>(Option<(&'font Typeface, &'font Typeface)>);

impl<'font> EffectiveFonts<'font> {
    pub(super) fn base(fonts: &'font FontPair) -> Self {
        Self(Some((&fonts.latin, &fonts.east_asian)))
    }

    pub(super) fn for_run(fonts: &'font FontPair, style: &'font RunStyleOverrides) -> Self {
        Self(Some((
            style.latin().unwrap_or(&fonts.latin),
            style.east_asian().unwrap_or(&fonts.east_asian),
        )))
    }

    fn distinct_east_asian(self) -> Option<&'font Typeface> {
        self.0
            .and_then(|(latin, east_asian)| (latin != east_asian).then_some(east_asian))
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "snake_case")]
enum Constituent<'package> {
    Run(TextRun<'package>),
    Hyperlink(HyperlinkField<'package>),
}

#[derive(Clone, Serialize)]
struct TextRun<'package> {
    string: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    style: Option<CharacterFormatting<'package>>,
}

/// A hyperlink accepts a text stretch; counted breaks are never linked.
#[derive(Clone, Serialize)]
struct HyperlinkField<'package> {
    target: HyperlinkTarget,
    run: TextRun<'package>,
}

#[derive(Clone, Serialize)]
struct HyperlinkTarget {
    #[serde(serialize_with = "serialize_relationship_target")]
    url: RelationshipTarget,
}

fn serialize_relationship_target<S: serde::Serializer>(
    target: &RelationshipTarget,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(target.as_str())
}

/// Private run fields prevent any sibling emitter from skipping the splitter.
/// Even inherited, unstyled text goes through the same construction seam.
#[derive(Clone, Serialize)]
#[serde(transparent)]
pub(in crate::keyx) struct RunContents<'package>(Vec<Constituent<'package>>);

impl<'package> RunContents<'package> {
    pub(super) fn styled(
        package: &mut Registrations<'package>,
        text: &str,
        fonts: EffectiveFonts<'_>,
        properties: CharacterProperties,
        link: Option<&LinkTarget>,
    ) -> Self {
        Self::split(text, fonts, properties, link, |delta| {
            CharacterFormatting::new(package.add_character_preset(delta))
        })
    }

    pub(super) fn speaker_note(text: &str) -> Self {
        Self::inherited(text)
    }

    /// An accumulator with no runs; it cannot introduce fontless authored text.
    pub(in crate::keyx) fn empty() -> Self {
        Self(Vec::new())
    }

    /// Preserve the empty run required by the number placeholder's wire form.
    pub(super) fn empty_number_prompt() -> Self {
        Self::inherited("")
    }

    #[cfg(any(test, feature = "keyx-test-support"))]
    pub(super) fn for_probe(text: &str) -> Self {
        Self::inherited(text)
    }

    fn inherited(text: &str) -> Self {
        Self::split(
            text,
            EffectiveFonts(None),
            CharacterProperties::default(),
            None,
            |_| unreachable!("inherited unstyled text has no character delta"),
        )
    }

    /// This is the sole TextRun constructor. Equal pairs retain one run, even
    /// for mixed scripts or empty text, preserving the original wire bytes.
    fn split(
        text: &str,
        fonts: EffectiveFonts<'_>,
        properties: CharacterProperties,
        link: Option<&LinkTarget>,
        mut register: impl FnMut(CharacterDelta) -> CharacterFormatting<'package>,
    ) -> Self {
        let east_asian_font = fonts.distinct_east_asian();
        let mut stretches = Vec::new();
        let mut start = 0;
        let mut previous = None;
        if east_asian_font.is_some() {
            for (offset, character) in text.char_indices() {
                // Neutrals continue the current stretch. Before any script is
                // known they remain in the first stretch; all-neutral text
                // falls back to Latin below.
                if script_neutral(character) {
                    continue;
                }
                let script = east_asian(character);
                if let Some(previous) = previous.filter(|previous| *previous != script) {
                    stretches.push((&text[start..offset], previous));
                    start = offset;
                }
                previous = Some(script);
            }
        }
        stretches.push((&text[start..], previous.unwrap_or(false)));
        Self(
            stretches
                .into_iter()
                .map(|(string, is_east_asian)| {
                    let mut properties = properties.clone();
                    if let Some(font) = east_asian_font.filter(|_| is_east_asian) {
                        properties.font_name = font.as_str().to_owned().into();
                    }
                    let run = TextRun {
                        string: string.to_owned(),
                        style: CharacterDelta::new(properties).map(&mut register),
                    };
                    match link {
                        Some(LinkTarget::External(url)) if !string.is_empty() => {
                            Constituent::Hyperlink(HyperlinkField {
                                target: target(url),
                                run,
                            })
                        }
                        Some(LinkTarget::External(_)) | Some(LinkTarget::PlainText(_)) | None => {
                            Constituent::Run(run)
                        }
                    }
                })
                .collect(),
        )
    }

    pub(super) fn with_breaks(self, count: usize) -> Self {
        if count == 0 {
            return self;
        }
        let mut contents = Self::inherited(&super::KEYNOTE_LINE_BREAK.repeat(count));
        contents.append(self);
        contents
    }

    pub(super) fn append(&mut self, contents: Self) {
        self.0.extend(contents.0);
    }

    pub(in crate::keyx) fn plain_value(&self) -> String {
        self.0
            .iter()
            .map(|part| match part {
                Constituent::Run(run) => run.string.as_str(),
                Constituent::Hyperlink(field) => field.run.string.as_str(),
            })
            .collect()
    }
}

fn target(url: &ExternalUrl) -> HyperlinkTarget {
    HyperlinkTarget {
        url: url.relationship_target(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        export::measured::{
            design::{FontPair, Typeface},
            links::classify_link,
        },
        keyx::{model::SizePt, package::Package},
    };
    use serde_json::{json, Value};
    use std::collections::BTreeMap;

    fn pair(equal: bool) -> FontPair {
        FontPair {
            latin: Typeface::new("Helvetica").unwrap(),
            east_asian: Typeface::new(if equal {
                "Helvetica"
            } else {
                "Hiragino Mincho ProN"
            })
            .unwrap(),
        }
    }

    fn split(
        text: &str,
        equal: bool,
        properties: CharacterProperties,
        linked: bool,
        breaks: usize,
    ) -> Vec<(String, Value, bool)> {
        Package::build(SizePt::new(960.0, 540.0).unwrap(), |mut package| {
            let fonts = pair(equal);
            let link = classify_link("https://example.com/scripts").unwrap();
            let mut styles = BTreeMap::new();
            let contents = RunContents::split(
                text,
                EffectiveFonts::base(&fonts),
                properties,
                linked.then_some(&link),
                |delta| {
                    let properties = serde_json::to_value(&delta).unwrap();
                    let style = CharacterFormatting::new(
                        package.registrations().add_character_preset(delta),
                    );
                    let id = serde_json::to_value(&style).unwrap()["preset_identifier"]
                        .as_str()
                        .unwrap()
                        .to_owned();
                    styles.insert(id, properties);
                    style
                },
            )
            .with_breaks(breaks);
            let wire = serde_json::to_value(contents).unwrap();
            wire.as_array()
                .unwrap()
                .iter()
                .map(|part| {
                    let linked = part.get("hyperlink").is_some();
                    let run = if linked {
                        assert_eq!(
                            part["hyperlink"]["target"]["url"],
                            "https://example.com/scripts"
                        );
                        &part["hyperlink"]["run"]
                    } else {
                        &part["run"]
                    };
                    let delta = run["style"]["preset_identifier"]
                        .as_str()
                        .map(|id| styles[id].clone())
                        .unwrap_or(json!({}));
                    (run["string"].as_str().unwrap().to_owned(), delta, linked)
                })
                .collect()
        })
    }

    #[test]
    fn keyx_split_mixed_scripts() {
        assert_eq!(
            split(
                "Latin 日本語 text",
                false,
                CharacterProperties::default(),
                false,
                0
            ),
            [
                ("Latin ".into(), json!({}), false),
                (
                    "日本語".into(),
                    json!({"font_name":"Hiragino Mincho ProN"}),
                    false
                ),
                (" text".into(), json!({}), false),
            ]
        );
    }

    #[test]
    fn keyx_split_ivs_after_kanji_stays_with_its_base() {
        assert_eq!(
            split(
                "葛\u{e0100}飾",
                false,
                CharacterProperties::default(),
                false,
                0
            ),
            [(
                "葛\u{e0100}飾".into(),
                json!({"font_name":"Hiragino Mincho ProN"}),
                false
            )]
        );
    }

    #[test]
    fn keyx_split_variation_selector_after_kanji_stays_with_its_base() {
        assert_eq!(
            split(
                "葛\u{fe0f}飾",
                false,
                CharacterProperties::default(),
                false,
                0
            ),
            [(
                "葛\u{fe0f}飾".into(),
                json!({"font_name":"Hiragino Mincho ProN"}),
                false
            )]
        );
    }

    #[test]
    fn keyx_split_joiner_between_kanji_stays_in_the_stretch() {
        assert_eq!(
            split(
                "葛\u{200d}飾",
                false,
                CharacterProperties::default(),
                false,
                0
            ),
            [(
                "葛\u{200d}飾".into(),
                json!({"font_name":"Hiragino Mincho ProN"}),
                false
            )]
        );
    }

    #[test]
    fn keyx_split_leading_neutrals_join_the_first_script() {
        for (text, expected) in [
            (
                "\u{fe0f}\u{200d}葛A",
                vec![
                    (
                        "\u{fe0f}\u{200d}葛".into(),
                        json!({"font_name":"Hiragino Mincho ProN"}),
                        false,
                    ),
                    ("A".into(), json!({}), false),
                ],
            ),
            (
                "\u{e0100}\u{200c}A葛",
                vec![
                    ("\u{e0100}\u{200c}A".into(), json!({}), false),
                    (
                        "葛".into(),
                        json!({"font_name":"Hiragino Mincho ProN"}),
                        false,
                    ),
                ],
            ),
        ] {
            assert_eq!(
                split(text, false, CharacterProperties::default(), false, 0),
                expected
            );
        }
    }

    #[test]
    fn keyx_split_only_neutrals_is_one_latin_stretch() {
        let text = "\u{fe00}\u{fe0f}\u{e0100}\u{e01ef}\u{200c}\u{200d}";
        assert_eq!(
            split(text, false, CharacterProperties::default(), false, 0),
            [(text.into(), json!({}), false)]
        );
    }

    #[test]
    fn keyx_split_leading_trailing_and_only_east_asian() {
        for (text, expected) in [
            ("日本語 text", vec!["日本語", " text"]),
            ("text 日本語", vec!["text ", "日本語"]),
            ("日本語", vec!["日本語"]),
            ("日本語 text 日本語", vec!["日本語", " text ", "日本語"]),
        ] {
            let runs = split(text, false, CharacterProperties::default(), false, 0);
            assert_eq!(
                runs.iter().map(|(s, _, _)| s.as_str()).collect::<Vec<_>>(),
                expected
            );
            for (string, properties, _) in runs {
                assert_eq!(
                    properties,
                    if string == "日本語" {
                        json!({"font_name":"Hiragino Mincho ProN"})
                    } else {
                        json!({})
                    }
                );
            }
        }
    }

    #[test]
    fn keyx_split_only_latin_and_equal_pairs_preserve_the_original_run() {
        for text in ["Latin only text", "", " spaces  and\ttabs "] {
            assert_eq!(
                split(text, false, CharacterProperties::default(), false, 0),
                split(text, true, CharacterProperties::default(), false, 0)
            );
        }
        assert_eq!(
            split(
                "Latin 日本語 text",
                true,
                CharacterProperties::default(),
                false,
                0
            ),
            [("Latin 日本語 text".into(), json!({}), false)]
        );
    }

    #[test]
    fn keyx_split_supplementary_plane_character() {
        assert_eq!(
            split(
                "A\u{20000}B",
                false,
                CharacterProperties::default(),
                false,
                0
            ),
            [
                ("A".into(), json!({}), false),
                (
                    "\u{20000}".into(),
                    json!({"font_name":"Hiragino Mincho ProN"}),
                    false
                ),
                ("B".into(), json!({}), false),
            ]
        );
    }

    #[test]
    fn keyx_split_preserves_counted_break_between_scripts() {
        let following = split(
            "日本語 text",
            false,
            CharacterProperties {
                bold: true.into(),
                ..CharacterProperties::default()
            },
            false,
            2,
        );
        let mut runs = split("Latin", false, CharacterProperties::default(), false, 0);
        runs.extend(following);
        assert_eq!(
            runs,
            [
                ("Latin".into(), json!({}), false),
                ("\u{2028}\u{2028}".into(), json!({}), false),
                (
                    "日本語".into(),
                    json!({"bold":true,"font_name":"Hiragino Mincho ProN"}),
                    false
                ),
                (" text".into(), json!({"bold":true}), false),
            ]
        );
    }

    #[test]
    fn keyx_split_keeps_links_and_every_character_property() {
        use crate::keyx::model::{Color, Finite, RgbColor, TextLine};
        let properties = CharacterProperties {
            font_name: "Courier".to_owned().into(),
            font_size: Finite::hundredths(3600).into(),
            bold: true.into(),
            italic: true.into(),
            character_fill: super::super::fill(crate::export::measured::design::RgbColor::new(
                17, 34, 51,
            ))
            .into(),
            tracking: Finite::hundredths(10).into(),
            strikethrough: TextLine::Single.into(),
            underline: TextLine::Single.into(),
            baseline_shift: Finite::hundredths(300).into(),
            background_color: Color::Rgba(RgbColor::new(1.0, 0.5, 0.0).unwrap()).into(),
        };
        let expected = serde_json::to_value(&properties).unwrap();
        let runs = split("Latin 日本語", false, properties, true, 1);
        assert_eq!(runs[0], ("\u{2028}".into(), json!({}), false));
        assert_eq!(runs.len(), 3);
        for (text, delta, linked) in &runs[1..] {
            assert!(*linked);
            let mut expected = expected.clone();
            if text == "日本語" {
                expected["font_name"] = json!("Hiragino Mincho ProN");
            }
            assert_eq!(delta, &expected);
        }
    }

    #[test]
    fn keyx_split_empty_linked_text_is_an_ordinary_run() {
        assert_eq!(
            split("", false, CharacterProperties::default(), true, 0),
            [("".into(), json!({}), false)]
        );
    }
}
