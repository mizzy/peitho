use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
    error::Error,
    rc::Rc,
};

use lol_html::{element, errors::RewritingError, HtmlRewriter, Settings};

use crate::{
    domain::{Accepts, Arity, ResolvedImagePath, SlotContract, SlotMap, SlotName},
    error::{BuildError, ErrorKind, Result},
};

/// The element/attribute pairs that load a subresource, in document order per
/// element. `<a href>` is deliberately absent: it navigates rather than loading,
/// and rewriting it would collide with `open_external_links_in_new_tab`.
///
/// This is the single definition shared by discovery here and the rewrite in
/// `render.rs`. Two tables would let the renderer skip an attribute the parser
/// resolved, leaving a copied asset that nothing points at.
pub const ASSET_ATTRIBUTES: &[(&str, &[&str])] = &[
    ("img", &["src"]),
    ("video", &["src", "poster"]),
    ("audio", &["src"]),
    ("source", &["src"]),
    ("track", &["src"]),
    ("script", &["src"]),
    ("link", &["href"]),
    ("object", &["data"]),
    ("embed", &["src"]),
    ("iframe", &["src"]),
];

/// Attributes carrying a candidate list rather than a single URL. Refused with a
/// named error instead of ignored, so a layout author never gets a silent 404
/// (pillar ③). Parsing the descriptor grammar is deferred until there is demand;
/// slides render at a resolution peitho decides, so one high-resolution image is
/// the simpler answer today.
const REFUSED_CANDIDATE_LIST_ATTRIBUTES: &[&str] = &["srcset", "imagesrcset"];

/// One deck-relative asset reference written directly in a layout's HTML.
///
/// Values are produced only by [`parse_layout`], which is what keeps "what a
/// layout references" a parser-owned answer rather than something each consumer
/// re-derives from the HTML string.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayoutAssetRef {
    element: String,
    attribute: String,
    raw: String,
}

impl LayoutAssetRef {
    /// Tag name the reference was found on, for error messages.
    pub fn element(&self) -> &str {
        &self.element
    }

    /// Attribute name the reference was found in, for error messages.
    pub fn attribute(&self) -> &str {
        &self.attribute
    }

    /// The attribute value exactly as the layout author wrote it. This is also
    /// the lookup key used to rewrite the attribute at render time.
    pub fn raw(&self) -> &str {
        &self.raw
    }
}

/// Resolved distribution paths for every layout's own asset references, keyed by
/// layout name and then by the raw attribute value the layout author wrote.
///
/// The renderer rewrites a layout attribute only when its raw value appears
/// here, so an unresolved reference is emitted unchanged rather than pointing at
/// a path that was never copied. Empty for a deck whose layouts reference
/// nothing, which is what keeps such decks byte-identical.
#[derive(Debug, Clone, Default)]
pub struct LayoutAssets {
    by_layout: BTreeMap<String, BTreeMap<String, ResolvedImagePath>>,
}

impl LayoutAssets {
    pub fn new(by_layout: BTreeMap<String, BTreeMap<String, ResolvedImagePath>>) -> Self {
        Self { by_layout }
    }

    pub fn is_empty(&self) -> bool {
        self.by_layout.values().all(BTreeMap::is_empty)
    }

    /// Resolved path for one raw reference in one layout, if it was resolved.
    pub fn get(&self, layout: &str, raw: &str) -> Option<&ResolvedImagePath> {
        self.by_layout.get(layout)?.get(raw)
    }

    /// Does this layout have any resolved references at all? Used to skip the
    /// rewrite entirely for layouts that reference nothing.
    pub fn has_any(&self, layout: &str) -> bool {
        self.by_layout
            .get(layout)
            .is_some_and(|refs| !refs.is_empty())
    }
}

#[derive(Debug, Clone)]
pub struct Layout {
    name: String,
    html: String,
    slots: SlotMap<SlotContract>,
    root_classes: BTreeSet<String>,
    asset_refs: Vec<LayoutAssetRef>,
}

impl Layout {
    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn html(&self) -> &str {
        &self.html
    }

    pub fn slots(&self) -> &SlotMap<SlotContract> {
        &self.slots
    }

    /// Class attribute tokens from this layout's single root `<section>`;
    /// `build_theme_css` validates root-class `width`/`height` overrides
    /// against these classes.
    pub fn root_classes(&self) -> &BTreeSet<String> {
        &self.root_classes
    }

    /// Deck-relative asset references written directly in this layout's HTML,
    /// deduplicated by raw value, in first-occurrence order.
    ///
    /// External (`http:`, `https:`, `//`), `data:`, and fragment-only values are
    /// already filtered out, so every entry is a path to resolve against the
    /// deck directory.
    pub fn asset_refs(&self) -> &[LayoutAssetRef] {
        &self.asset_refs
    }

    pub fn slot(&self, name: &str) -> Option<&SlotContract> {
        self.slots.get_by_str(name)
    }

    pub fn slot_by_name(&self, name: &SlotName) -> Option<&SlotContract> {
        self.slots.get(name)
    }
}

/// The ordered set of layouts a deck can dispatch to. Names are unique;
/// the order is the CLI order and keeps dispatch reporting deterministic.
#[derive(Debug, Clone)]
pub struct Layouts {
    layouts: Vec<Layout>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayoutSummary {
    pub name: String,
    pub slots: Vec<SlotSummary>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlotSummary {
    pub name: String,
    pub accepts: String,
    pub arity: String,
}

impl Layouts {
    pub fn new(layouts: Vec<Layout>) -> Result<Self> {
        if layouts.is_empty() {
            return Err(BuildError::new(
                ErrorKind::Layout,
                None,
                "no layouts provided",
                "pass at least one layout HTML",
            ));
        }
        for (index, layout) in layouts.iter().enumerate() {
            if layouts[..index].iter().any(|l| l.name() == layout.name()) {
                return Err(BuildError::new(
                    ErrorKind::Layout,
                    None,
                    format!("duplicate layout name '{}'", layout.name()),
                    "layout names come from file stems; rename one file",
                ));
            }
        }
        Ok(Self { layouts })
    }

    pub fn single(layout: Layout) -> Self {
        Self {
            layouts: vec![layout],
        }
    }

    pub fn get(&self, name: &str) -> Option<&Layout> {
        self.layouts.iter().find(|layout| layout.name() == name)
    }

    pub fn iter(&self) -> impl Iterator<Item = &Layout> {
        self.layouts.iter()
    }

    pub fn len(&self) -> usize {
        self.layouts.len()
    }

    pub fn is_empty(&self) -> bool {
        self.layouts.is_empty()
    }

    pub fn names(&self) -> Vec<&str> {
        self.layouts.iter().map(Layout::name).collect()
    }

    /// Slot class names across all provided layouts; bare `.slot-*`
    /// selectors in theme CSS are validated against this union.
    pub fn slot_classes(&self) -> BTreeSet<String> {
        self.layouts
            .iter()
            .flat_map(|layout| layout.slots().keys().map(SlotName::class_name))
            .collect::<BTreeSet<_>>()
    }

    /// Class attribute tokens from the single root `<section>` of every
    /// provided layout; `build_theme_css` validates root-class `width`/`height`
    /// overrides against this union.
    pub fn root_classes(&self) -> BTreeSet<String> {
        self.layouts
            .iter()
            .flat_map(|layout| layout.root_classes().iter().cloned())
            .collect()
    }
}

pub fn describe_layouts(layouts: &Layouts) -> Vec<LayoutSummary> {
    layouts
        .iter()
        .map(|layout| {
            let mut slots = layout
                .slots()
                .values()
                .map(|slot| SlotSummary {
                    name: slot.name.as_str().to_owned(),
                    accepts: slot.accepts.to_string(),
                    arity: slot.arity.to_string(),
                })
                .collect::<Vec<_>>();
            // Keep CLI summaries alphabetical regardless of declaration order.
            slots.sort_by(|left, right| left.name.cmp(&right.name));
            LayoutSummary {
                name: layout.name().to_owned(),
                slots,
            }
        })
        .collect()
}

pub fn parse_layout(name: impl Into<String>, html: &str) -> Result<Layout> {
    let name = name.into();
    let slots = Rc::new(RefCell::new(SlotMap::new()));
    let sink = slots.clone();
    let section_count = Rc::new(RefCell::new(0usize));
    let section_sink = section_count.clone();
    let root_classes = Rc::new(RefCell::new(BTreeSet::new()));
    let root_classes_sink = root_classes.clone();
    let asset_refs = Rc::new(RefCell::new(Vec::new()));
    let mut handlers = vec![
        element!("section", move |el| {
            *section_sink.borrow_mut() += 1;
            if let Some(classes) = el.get_attribute("class") {
                root_classes_sink
                    .borrow_mut()
                    .extend(classes.split_whitespace().map(str::to_owned));
            }
            Ok(())
        }),
        element!("slot", move |el| {
            let contract = SlotContract::from_element(el).map_err(box_build_error)?;
            let key = contract.name.clone();
            let mut slots = sink.borrow_mut();
            if let Err(key) = slots.insert(key, contract) {
                return Err(box_build_error(BuildError::new(
                    ErrorKind::Layout,
                    None,
                    format!("duplicate slot '{}'", key.as_str()),
                    "rename one slot so every slot contract has a unique name",
                )));
            }
            Ok(())
        }),
    ];

    for (tag, attributes) in ASSET_ATTRIBUTES {
        let sink = asset_refs.clone();
        let layout_name = name.clone();
        handlers.push(element!(*tag, move |el| {
            for attribute in *attributes {
                let Some(raw) = el.get_attribute(attribute) else {
                    continue;
                };
                if !is_deck_relative_reference(raw.trim()) {
                    continue;
                }
                let mut sink = sink.borrow_mut();
                if sink
                    .iter()
                    .any(|existing: &LayoutAssetRef| existing.raw == raw)
                {
                    continue;
                }
                sink.push(LayoutAssetRef {
                    element: (*tag).to_owned(),
                    attribute: (*attribute).to_owned(),
                    raw,
                });
            }
            for attribute in REFUSED_CANDIDATE_LIST_ATTRIBUTES {
                if el.get_attribute(attribute).is_some() {
                    return Err(box_build_error(BuildError::new(
                        ErrorKind::Layout,
                        None,
                        format!(
                            "layout '{layout_name}' uses unsupported '{attribute}' on <{tag}>"
                        ),
                        format!(
                            "use a single {} with one high-resolution file; slides render at a fixed resolution, so candidate lists are not resolved",
                            if *tag == "link" { "href" } else { "src" }
                        ),
                    )));
                }
            }
            Ok(())
        }));
    }

    let mut rewriter = HtmlRewriter::new(
        Settings {
            element_content_handlers: handlers,
            ..Settings::default()
        },
        |_chunk: &[u8]| {},
    );
    rewriter
        .write(html.as_bytes())
        .map_err(layout_parse_error)?;
    rewriter.end().map_err(layout_parse_error)?;

    let section_count = Rc::try_unwrap(section_count).unwrap().into_inner();
    if section_count != 1 {
        return Err(BuildError::new(
            ErrorKind::Layout,
            None,
            format!("layout must contain exactly one <section>, found {section_count}"),
            "wrap each slide layout in one slide host <section> element",
        ));
    }

    Ok(Layout {
        name,
        html: html.to_owned(),
        slots: Rc::try_unwrap(slots).unwrap().into_inner(),
        root_classes: Rc::try_unwrap(root_classes).unwrap().into_inner(),
        asset_refs: Rc::try_unwrap(asset_refs).unwrap().into_inner(),
    })
}

impl SlotContract {
    fn from_element(el: &mut lol_html::html_content::Element<'_, '_>) -> Result<Self> {
        let raw_name = required_attr(el, "name")?;
        let raw_accepts = required_attr(el, "accepts")?;
        let raw_arity = required_attr(el, "arity")?;
        Ok(Self {
            name: SlotName::new(raw_name).map_err(|message| {
                BuildError::new(ErrorKind::Layout, None, message, "rename the slot")
            })?,
            accepts: raw_accepts.parse::<Accepts>().map_err(|message| {
                BuildError::new(
                    ErrorKind::Layout,
                    None,
                    message,
                    "use one of inline, blocks, text, code, image, list",
                )
            })?,
            arity: raw_arity.parse::<Arity>().map_err(|message| {
                BuildError::new(
                    ErrorKind::Layout,
                    None,
                    message,
                    "use one of 1, 0..1, 1..*, 0..*",
                )
            })?,
        })
    }
}

fn required_attr(el: &lol_html::html_content::Element<'_, '_>, name: &str) -> Result<String> {
    el.get_attribute(name).ok_or_else(|| {
        BuildError::new(
            ErrorKind::Layout,
            None,
            format!("slot is missing '{name}'"),
            r#"write <slot name="title" accepts="inline" arity="1"></slot>"#,
        )
    })
}

/// Is this attribute value a path to resolve against the deck directory?
///
/// Mirrors `open_external_links_in_new_tab`'s treatment of hrefs: anything with
/// a scheme, a protocol-relative `//` prefix, or a bare fragment is left for the
/// browser to fetch as written. A rooted path (`/x.png`) is also left alone —
/// peitho serves slides from a subdirectory, so a rooted path is not
/// deck-relative and rewriting it would silently change where it points.
/// Callers trim whitespace according to their URL context before calling.
pub(crate) fn is_deck_relative_reference(reference: &str) -> bool {
    if reference.is_empty() || reference.starts_with('#') || reference.starts_with("//") {
        return false;
    }
    if reference.starts_with('/') {
        return false;
    }
    // A scheme is `ALPHA *( ALPHA / DIGIT / "+" / "-" / "." ) ":"` (RFC 3986), so
    // a Windows-style `C:` or a `mailto:` is excluded while `a.png` is not.
    let scheme_end = reference.find(':');
    if let Some(end) = scheme_end {
        let scheme = &reference[..end];
        let looks_like_scheme = !scheme.is_empty()
            && scheme.starts_with(|c: char| c.is_ascii_alphabetic())
            && scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'));
        if looks_like_scheme {
            return false;
        }
    }
    true
}

fn box_build_error(err: BuildError) -> Box<dyn Error + Send + Sync> {
    Box::new(err)
}

fn layout_parse_error(err: RewritingError) -> BuildError {
    match err {
        RewritingError::ContentHandlerError(inner) => match inner.downcast::<BuildError>() {
            Ok(build_error) => *build_error,
            Err(inner) => BuildError::new(
                ErrorKind::Layout,
                None,
                format!("layout content handler failed: {inner}"),
                "keep the layout HTML well-formed and slot attributes complete",
            ),
        },
        other => BuildError::new(
            ErrorKind::Layout,
            None,
            format!("failed to parse layout: {other}"),
            "keep the layout HTML well-formed and slot attributes complete",
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{Accepts, Arity};

    fn asset_refs(html: &str) -> Vec<(String, String, String)> {
        parse_layout("test", html)
            .unwrap()
            .asset_refs()
            .iter()
            .map(|reference| {
                (
                    reference.element().to_owned(),
                    reference.attribute().to_owned(),
                    reference.raw().to_owned(),
                )
            })
            .collect()
    }

    #[test]
    fn collects_a_video_src_a_poster_and_a_source_src() {
        let html = r#"<section class="slide">
  <video src="hero.mp4" poster="hero-still.png" muted>
    <source src="hero.webm">
  </video>
  <slot name="body" accepts="blocks" arity="0..*"></slot>
</section>"#;

        assert_eq!(
            asset_refs(html),
            vec![
                ("video".to_owned(), "src".to_owned(), "hero.mp4".to_owned()),
                (
                    "video".to_owned(),
                    "poster".to_owned(),
                    "hero-still.png".to_owned()
                ),
                (
                    "source".to_owned(),
                    "src".to_owned(),
                    "hero.webm".to_owned()
                ),
            ]
        );
    }

    #[test]
    fn collects_img_script_link_audio_track_object_embed_and_iframe_references() {
        let html = r#"<section class="slide">
  <img src="bg.png">
  <script src="mount.js"></script>
  <link rel="stylesheet" href="extra.css">
  <audio src="chime.mp3"></audio>
  <video><track src="captions.vtt"></video>
  <object data="model.svg"></object>
  <embed src="widget.svg">
  <iframe src="frame.html"></iframe>
  <slot name="body" accepts="blocks" arity="0..*"></slot>
</section>"#;

        let refs = asset_refs(html);
        let raws: Vec<&str> = refs.iter().map(|(_, _, raw)| raw.as_str()).collect();
        assert_eq!(
            raws,
            vec![
                "bg.png",
                "mount.js",
                "extra.css",
                "chime.mp3",
                "captions.vtt",
                "model.svg",
                "widget.svg",
                "frame.html",
            ]
        );
    }

    #[test]
    fn deduplicates_repeated_references_keeping_first_occurrence_order() {
        let html = r#"<section class="slide">
  <img src="bg.png">
  <video src="hero.mp4" poster="bg.png"></video>
  <img src="bg.png">
  <slot name="body" accepts="blocks" arity="0..*"></slot>
</section>"#;

        let refs = asset_refs(html);
        let raws: Vec<&str> = refs.iter().map(|(_, _, raw)| raw.as_str()).collect();
        assert_eq!(raws, vec!["bg.png", "hero.mp4"]);
    }

    #[test]
    fn ignores_external_data_protocol_relative_and_fragment_references() {
        let html = r##"<section class="slide">
  <img src="https://example.com/a.png">
  <img src="HTTP://example.com/b.png">
  <img src="//cdn.example.com/c.png">
  <img src="data:image/png;base64,AAAA">
  <img src="#anchor-only">
  <link rel="stylesheet" href="https://fonts.example.com/f.css">
  <img src="">
  <img src="   ">
  <slot name="body" accepts="blocks" arity="0..*"></slot>
</section>"##;

        assert_eq!(asset_refs(html), Vec::new());
    }

    #[test]
    fn ignores_anchor_hrefs_which_are_navigation_not_subresources() {
        let html = r#"<section class="slide">
  <a href="notes.html">speaker notes</a>
  <slot name="body" accepts="blocks" arity="0..*"></slot>
</section>"#;

        assert_eq!(asset_refs(html), Vec::new());
    }

    #[test]
    fn a_layout_without_asset_references_collects_nothing() {
        let html = r#"<section class="slide">
  <h1><slot name="title" accepts="inline" arity="1"></slot></h1>
</section>"#;

        assert_eq!(asset_refs(html), Vec::new());
    }

    #[test]
    fn srcset_is_refused_rather_than_silently_ignored() {
        let html = r#"<section class="slide">
  <img src="bg.png" srcset="bg.png 1x, bg@2x.png 2x">
  <slot name="body" accepts="blocks" arity="0..*"></slot>
</section>"#;

        let err = parse_layout("cover", html).unwrap_err();
        assert!(
            err.to_string().contains("srcset"),
            "message should name the attribute: {err}"
        );
        assert!(
            err.to_string().contains("cover"),
            "message should name the layout: {err}"
        );
    }

    #[test]
    fn extracts_title_body_code_slot_contracts() {
        let html = r#"<section class="slide">
  <h1><slot name="title" accepts="inline" arity="1"></slot></h1>
  <div><slot name="body" accepts="blocks" arity="0..*"></slot></div>
  <figure><slot name="code" accepts="code" arity="0..1"></slot></figure>
  <footer><slot name="footnotes" accepts="blocks" arity="0..1"></slot></footer>
</section>"#;

        let layout = parse_layout("title-body-code", html).unwrap();

        assert_eq!(layout.slot("title").unwrap().accepts, Accepts::Inline);
        assert_eq!(layout.slot("body").unwrap().arity, Arity::ZeroOrMore);
        assert_eq!(layout.slot("code").unwrap().accepts, Accepts::Code);
        assert_eq!(layout.slot("footnotes").unwrap().accepts, Accepts::Blocks);
        assert_eq!(layout.slot("footnotes").unwrap().arity, Arity::ZeroOrOne);
    }

    #[test]
    fn extracts_root_section_classes() {
        let layout = parse_layout(
            "root",
            r#"<section class="cover code-images"><slot name="title" accepts="inline" arity="1"></slot></section>"#,
        )
        .unwrap();

        assert_eq!(
            layout
                .root_classes()
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            vec!["code-images", "cover"]
        );
    }

    #[test]
    fn root_section_classes_are_empty_without_class_attribute() {
        let layout = parse_layout(
            "root",
            r#"<section><slot name="title" accepts="inline" arity="1"></slot></section>"#,
        )
        .unwrap();

        assert!(layout.root_classes().is_empty());
    }

    #[test]
    fn root_section_classes_split_whitespace() {
        let layout = parse_layout(
            "root",
            "<section class=\"  cover\tstatement\nwide  \"><slot name=\"title\" accepts=\"inline\" arity=\"1\"></slot></section>",
        )
        .unwrap();

        assert_eq!(
            layout
                .root_classes()
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            vec!["cover", "statement", "wide"]
        );
    }

    #[test]
    fn layouts_root_classes_are_union_across_layouts() {
        let cover = parse_layout(
            "cover",
            r#"<section class="cover shared"><slot name="title" accepts="inline" arity="1"></slot></section>"#,
        )
        .unwrap();
        let body = parse_layout(
            "body",
            r#"<section class="body shared"><slot name="title" accepts="inline" arity="1"></slot></section>"#,
        )
        .unwrap();
        let layouts = Layouts::new(vec![cover, body]).unwrap();

        assert_eq!(
            layouts
                .root_classes()
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            vec!["body", "cover", "shared"]
        );
    }

    #[test]
    fn rejects_unknown_accepts_value_with_help() {
        let err = parse_layout(
            "bad",
            r#"<section><slot name="title" accepts="heading" arity="1"></slot></section>"#,
        )
        .unwrap_err();

        assert_eq!(err.kind, ErrorKind::Layout);
        assert!(err.to_string().contains("unknown accepts value 'heading'"));
        assert_eq!(
            err.help,
            "use one of inline, blocks, text, code, image, list"
        );
    }

    #[test]
    fn rejects_duplicate_slot_name() {
        let err = parse_layout(
            "bad",
            r#"<section>
               <slot name="title" accepts="inline" arity="1"></slot>
               <slot name="title" accepts="blocks" arity="0..*"></slot>
               </section>"#,
        )
        .unwrap_err();

        assert!(err.to_string().contains("duplicate slot 'title'"));
    }

    #[test]
    fn rejects_layout_without_section() {
        let err = parse_layout(
            "bad",
            r#"<div><slot name="title" accepts="inline" arity="1"></slot></div>"#,
        )
        .unwrap_err();

        assert_eq!(err.kind, ErrorKind::Layout);
        assert!(err
            .to_string()
            .contains("layout must contain exactly one <section>, found 0"));
        assert_eq!(
            err.help,
            "wrap each slide layout in one slide host <section> element"
        );
    }

    #[test]
    fn rejects_layout_with_multiple_sections() {
        let err = parse_layout(
            "bad",
            r#"<section><slot name="title" accepts="inline" arity="1"></slot></section><section></section>"#,
        )
        .unwrap_err();

        assert_eq!(err.kind, ErrorKind::Layout);
        assert!(err
            .to_string()
            .contains("layout must contain exactly one <section>, found 2"));
        assert_eq!(
            err.help,
            "wrap each slide layout in one slide host <section> element"
        );
    }

    #[test]
    fn describes_layouts_in_cli_order_with_sorted_slots() {
        let cover = parse_layout(
            "cover",
            r#"<section><slot name="title" accepts="inline" arity="1"></slot></section>"#,
        )
        .unwrap();
        let statement = parse_layout(
            "statement",
            r#"<section>
               <slot name="title" accepts="inline" arity="1"></slot>
               <slot name="body" accepts="blocks" arity="1..*"></slot>
               </section>"#,
        )
        .unwrap();
        let title_body_code = parse_layout(
            "title-body-code",
            r#"<section>
               <slot name="title" accepts="inline" arity="1"></slot>
               <slot name="body" accepts="blocks" arity="0..*"></slot>
               <slot name="code" accepts="code" arity="0..1"></slot>
               <slot name="footnotes" accepts="blocks" arity="0..1"></slot>
               </section>"#,
        )
        .unwrap();
        let layouts = Layouts::new(vec![cover, statement, title_body_code]).unwrap();

        let summaries = describe_layouts(&layouts);

        assert_eq!(
            summaries
                .iter()
                .map(|summary| summary.name.as_str())
                .collect::<Vec<_>>(),
            vec!["cover", "statement", "title-body-code"]
        );
        assert_eq!(
            summaries[2]
                .slots
                .iter()
                .map(|slot| (
                    slot.name.as_str(),
                    slot.accepts.as_str(),
                    slot.arity.as_str()
                ))
                .collect::<Vec<_>>(),
            vec![
                ("body", "blocks", "0..*"),
                ("code", "code", "0..1"),
                ("footnotes", "blocks", "0..1"),
                ("title", "inline", "1")
            ]
        );
    }
}
