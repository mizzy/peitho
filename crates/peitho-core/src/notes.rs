use std::collections::BTreeMap;

use serde::Serialize;

use crate::{
    domain::{RenderedSlide, SlideKey},
    error::Result,
    json::pretty_json,
};

#[cfg_attr(any(test, feature = "ts-bindings"), derive(ts_rs::TS))]
#[cfg_attr(
    any(test, feature = "ts-bindings"),
    ts(export, export_to = "../../bindings/")
)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Notes {
    version: u8,
    #[cfg_attr(
        any(test, feature = "ts-bindings"),
        ts(type = "Record<string, string>")
    )]
    notes: BTreeMap<SlideKey, String>,
}

impl Notes {
    pub fn empty() -> Self {
        Self {
            version: 1,
            notes: BTreeMap::new(),
        }
    }

    pub fn new(notes: BTreeMap<SlideKey, String>) -> Self {
        Self { version: 1, notes }
    }

    /// Collect speaker notes from a rendered deck. Slides without notes are
    /// omitted from the map (they are represented by `hasNotes: false` in the
    /// manifest, and by absence in `notes.json`).
    pub fn from_slides(slides: &[RenderedSlide]) -> Self {
        let map = slides
            .iter()
            .filter_map(|slide| {
                slide
                    .notes()
                    .map(|text| (slide.key().clone(), text.to_owned()))
            })
            .collect();
        Self::new(map)
    }
}

pub fn notes_json(notes: &Notes) -> Result<String> {
    pretty_json(notes, "notes", "keep notes fields serializable")
}

/// Return every note paragraph, including empty and trailing paragraphs.
/// CRLF and lone CR are normalized to LF before splitting.
///
/// `pptx/slide.rs` still carries its own inline copy because that file is under
/// the PowerPoint attestation. Replace that copy with this function the next
/// time the attested files change. The parity test covers LF, lone CR and
/// blank/trailing paragraphs through the real PPTX emitter. CRLF is normalised
/// upstream and is covered only by this function's own unit test.
pub(crate) fn paragraphs(note: &str) -> Vec<String> {
    note.replace("\r\n", "\n")
        .replace('\r', "\n")
        .split('\n')
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
#[path = "notes_splitter_tests.rs"]
mod splitter_tests;

#[cfg(test)]
mod tests {
    use std::{collections::BTreeMap, fs, path::Path};

    use ts_rs::{Config, TS};

    use super::Notes;
    use crate::domain::SlideKey;

    #[test]
    fn serializes_empty_notes_schema() {
        let notes = Notes::empty();
        let json = serde_json::to_string_pretty(&notes).unwrap();

        assert!(json.contains(r#""version": 1"#));
        assert!(json.contains(r#""notes": {}"#));
    }

    #[test]
    fn serializes_notes_json_with_trailing_newline() {
        let json = super::notes_json(&Notes::empty()).unwrap();

        assert_eq!(json, "{\n  \"version\": 1,\n  \"notes\": {}\n}\n");
    }

    #[test]
    fn exports_notes_binding_as_keyed_record() {
        let cfg = Config::from_env();
        Notes::export_all(&cfg).unwrap();

        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../bindings/Notes.ts");
        let ts = fs::read_to_string(path).unwrap();
        assert!(ts.contains("notes: Record<string, string>"));
    }

    #[test]
    fn notes_are_keyed_by_slide_key_not_index() {
        let mut map = BTreeMap::new();
        map.insert(SlideKey::new("arch-1").unwrap(), "speaker note".to_owned());
        let notes = Notes::new(map);
        let json = serde_json::to_string(&notes).unwrap();

        assert!(json.contains(r#""arch-1":"speaker note""#));
    }

    #[test]
    fn from_slides_skips_slides_without_notes() {
        use crate::{
            check::check_deck,
            highlight::Highlighter,
            layout::{parse_layout, LayoutAssets},
            mapping::map_by_convention,
            parser::{parse_frontmatter, parse_markdown},
            phase::resolve_image_paths,
            render::{render_deck, EditAnnotations},
            theme::ThemeCss,
        };

        let markdown = "# Intro\n\n<!-- only the intro has a note -->\n\n---\n\n# Plain\n\n---\n\n# Outro\n\n<!-- closing thought -->\n";
        let layout = parse_layout(
            "title",
            r#"<section><slot name="title" accepts="inline" arity="1"></slot></section>"#,
        )
        .unwrap();
        let highlighter = Highlighter::defaults();
        let parsed =
            parse_markdown(markdown, parse_frontmatter(markdown).unwrap(), &highlighter).unwrap();
        let checked = check_deck(map_by_convention(parsed, &layout).unwrap()).unwrap();
        let (resolved, _) =
            resolve_image_paths(checked, |_| panic!("fixture has no images")).unwrap();
        let rendered = render_deck(
            resolved,
            &highlighter,
            ThemeCss::new(String::new()),
            EditAnnotations::Off,
            &LayoutAssets::default(),
        )
        .unwrap();
        let notes = Notes::new(
            [
                (
                    SlideKey::new("intro").unwrap(),
                    "only the intro has a note".to_owned(),
                ),
                (
                    SlideKey::new("outro").unwrap(),
                    "closing thought".to_owned(),
                ),
            ]
            .into_iter()
            .collect(),
        );
        assert_eq!(super::Notes::from_slides(rendered.slides()), notes);
    }
}
