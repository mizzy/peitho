// Regression coverage for the private projection's DOM and annotation seams.

fn pptx_review_strip_annotations(html: &str) -> String {
    rewrite_str(
        html,
        RewriteStrSettings {
            element_content_handlers: vec![element!("*", |element| {
                for attribute in [
                    "data-peitho-slot",
                    "data-peitho-accepts",
                    "data-peitho-frag",
                    "data-peitho-pptx-raster",
                    "data-peitho-step",
                ] {
                    element.remove_attribute(attribute);
                }
                Ok(())
            })],
            document_content_handlers: vec![doc_comments!(|comment| {
                if comment.text().starts_with("peitho-frag") {
                    comment.remove();
                }
                Ok(())
            })],
            ..RewriteStrSettings::new()
        },
    )
    .unwrap()
}

fn pptx_review_assert_identity(deck: &Deck<Rendered>) {
    let document = render_pptx_measure_document(deck).unwrap();
    let body = pptx_measure_slide_body(&document);
    let measured = body
        .strip_prefix("  <div class=\"peitho-slide-wrap\">")
        .unwrap()
        .strip_suffix("</div>\n")
        .unwrap();
    assert_eq!(
        pptx_review_strip_annotations(measured),
        deck.slides()[0].html()
    );
}

fn pptx_review_render_ir(accepts: Accepts, fragments: Vec<SourceFragment>) -> Deck<Rendered> {
    let layout = parse_layout("review", &format!(r#"<section><h2><slot name="empty" accepts="inline" arity="0..*"></slot></h2><slot name="body" accepts="{accepts}" arity="0..*"></slot><footer>Static</footer></section>"#)).unwrap();
    let fragments = fragments
        .into_iter()
        .map(|fragment| {
            fragment
                .try_map_image_src::<ResolvedImagePath, (), _>(|_| {
                    Ok(
                        ResolvedImagePath::from_hashed_asset("0123456789abcdef", "image.png")
                            .unwrap(),
                    )
                })
                .unwrap()
        })
        .collect();
    let checked = CheckedSlide::new(
        0,
        0,
        SlideKey::new("review").unwrap(),
        layout,
        BTreeMap::from([(SlotName::new("body").unwrap(), fragments)]),
        false,
        3,
        false,
        None,
    )
    .unwrap();
    render_deck(
        Deck::checked(DeckSettings::default(), vec![checked]),
        &Highlighter::defaults(),
        ThemeCss::new(String::new()),
        EditAnnotations::Off,
        &LayoutAssets::default(),
    )
    .unwrap()
}

#[test]
fn pptx_measure_review_identity_covers_all_fragment_seams() {
    let inline = render_checked_deck_with_layout(
        "::: {slot=title}\n\n# First\n\n## Second\n\n::: ",
        multi_title_layout(),
    );
    pptx_review_assert_identity(&inline);
    for (accepts, fragments) in [
        (
            Accepts::Text,
            vec![SourceFragment::text_for_test(7, "Text **slot**.")],
        ),
        (
            Accepts::List,
            vec![SourceFragment::list(7, "- one\n- two\n")],
        ),
        (
            Accepts::Image,
            vec![SourceFragment::image(
                7,
                "Picture",
                RawImagePath::new("image.png", 7).unwrap(),
            )],
        ),
        (
            Accepts::Image,
            vec![
                SourceFragment::image(7, "Revealed", RawImagePath::new("image.png", 7).unwrap())
                    .with_reveal_span(RevealSpan { start: 1, len: 1 }),
            ],
        ),
        (
            Accepts::Blocks,
            vec![SourceFragment::math(7, "<span>math</span>", "x")],
        ),
        (
            Accepts::Blocks,
            vec![SourceFragment::math(7, "<span>math</span>", "x")
                .with_reveal_span(RevealSpan { start: 1, len: 1 })],
        ),
        (
            Accepts::Blocks,
            vec![SourceFragment::embed_card(
                7,
                "<article>Card</article>",
                "Card",
            )],
        ),
        (
            Accepts::Blocks,
            vec![
                SourceFragment::embed_card(7, "<article>Card</article>", "Card")
                    .with_reveal_span(RevealSpan { start: 1, len: 1 }),
            ],
        ),
        (
            Accepts::Blocks,
            vec![SourceFragment::generic_embed_card(
                7,
                None::<RawImagePath>,
                "",
                Some("Generic".into()),
                None,
                None,
                "https://example.com",
                "Generic",
            )],
        ),
        (
            Accepts::Blocks,
            vec![SourceFragment::generic_embed_card(
                7,
                None::<RawImagePath>,
                "",
                Some("Generic".into()),
                None,
                None,
                "https://example.com",
                "Generic",
            )
            .with_reveal_span(RevealSpan { start: 1, len: 1 })],
        ),
        (
            Accepts::Blocks,
            vec![SourceFragment::heading(7, 2, "## Revealed", "Revealed")
                .with_reveal_span(RevealSpan { start: 1, len: 1 })],
        ),
        (
            Accepts::Blocks,
            vec![SourceFragment::blockquote(
                7,
                "> | A | B |\n> | :- | -: |\n> | a | b |\n",
            )],
        ),
    ] {
        pptx_review_assert_identity(&pptx_review_render_ir(accepts, fragments));
    }
    let breaks = render_checked_deck_with_layout(
        "---\nbreaks: true\n---\n# T\n\nFirst line\nsecond line.\n\n> Quote line\n> next line.",
        title_body_layout(),
    );
    assert!(breaks.slides()[0].html().contains("<br />"));
    pptx_review_assert_identity(&breaks);
}

#[test]
fn pptx_measure_review_empty_slots_have_no_element_and_root_keeps_containing_block() {
    let deck = render_checked_deck_with_layout("# T", title_body_layout());
    let document = render_pptx_measure_document(&deck).unwrap();
    assert!(document.contains(".peitho-slide { transform: scale(1); }"));
    let records = pptx_page_records(&document);
    assert_eq!(
        records[0]["slots"],
        serde_json::json!([
            {"name":"title","empty":false},{"name":"body","empty":true}
        ])
    );
    assert!(!pptx_measure_slide_body(&document).contains("<slot"));
    pptx_review_assert_identity(&deck);
}

#[test]
fn pptx_measure_review_step_records_keep_deleted_and_hidden_slots_distinct() {
    let deck = render_checked_deck_with_layout("---\npublic_reveal: steps\n---\n# Reveal\n\n::: {reveal}\n\nFuture.\n\n:::\n\n---\n# Plain\n\n---\n# Emphasis\n\n```rust {|1@2|2@1}\nlet a = 1;\nlet b = 2;\n```", title_body_code_layout());
    let document = render_pptx_measure_document(&deck).unwrap();
    let records = pptx_page_records(&document);
    assert_eq!(
        records
            .as_array()
            .unwrap()
            .iter()
            .map(|record| serde_json::json!([record["key"], record["step"]]))
            .collect::<Vec<_>>(),
        vec![
            serde_json::json!(["reveal", 0]),
            serde_json::json!(["reveal", 1]),
            serde_json::json!(["plain", 0]),
            serde_json::json!(["emphasis", 0]),
            serde_json::json!(["emphasis", 1]),
            serde_json::json!(["emphasis", 2])
        ]
    );
    for (page, body_empty, code_empty) in [
        (0, false, true),
        (1, false, true),
        (2, true, true),
        (3, true, false),
        (4, true, false),
        (5, true, false),
    ] {
        assert_eq!(
            records[page]["slots"],
            serde_json::json!([
                {"name":"title","empty":false},{"name":"body","empty":body_empty},{"name":"code","empty":code_empty}
            ])
        );
    }
}

#[test]
fn pptx_measure_review_slot_seam_rejects_missing_and_unexpected_fragment_ids() {
    let deck = pptx_review_render_ir(
        Accepts::Blocks,
        vec![SourceFragment::math(7, "<span>math</span>", "x")],
    );
    let name = SlotName::new("body").unwrap();
    let slot = deck.slides()[0].slots().get(&name).unwrap();
    for (html, id) in [
        ("<div>unannotated math</div>", "body:0"),
        (
            r#"<div data-peitho-frag="body:0"></div><div data-peitho-frag="extra:9"></div>"#,
            "extra:9",
        ),
    ] {
        let error = verify_measure_slot_annotations(html, "review", &name, slot).unwrap_err();
        for expected in ["slide 'review'", "slot 'body'", &format!("fragment '{id}'")] {
            assert!(error.message.contains(expected), "{error}");
        }
    }
    verify_measure_slot_annotations(
        r#"<div data-peitho-frag="body:0"></div>"#,
        "review",
        &name,
        slot,
    )
    .unwrap();
}

#[test]
fn pptx_measure_review_table_after_inline_output_matches_pulldown_bytes() {
    let source = SourceFragment::table(7, "| H |\n| - |\n| C |\n")
        .try_map_image_src::<ResolvedImagePath, (), _>(|_| unreachable!())
        .unwrap();
    let annotation = MeasureFragment {
        key: "table",
        slot: "body",
        id: "body:0".into(),
        source: &source,
        raster: false,
    };
    let events = || {
        std::iter::once(BodyMarkdownEvent {
            event: Event::Text("prefix".into()),
            range: 0..0,
            reveal_step: None,
        })
        .chain(
            Parser::new_ext(source.markdown(), BODY_MARKDOWN_OPTIONS)
                .into_offset_iter()
                .map(|(event, range)| BodyMarkdownEvent {
                    event,
                    range,
                    reveal_step: None,
                }),
        )
    };
    let mut ordinary = String::new();
    html::push_html(&mut ordinary, events().map(|event| event.event));
    let sources = [BodyMarkdownSource {
        range: 0..source.markdown().len(),
        fragment: BodyMarkdownFragment {
            measure_fragment: MeasureAnnotations::On(&annotation),
            ..BodyMarkdownFragment::from_source(&source)
        },
    }];
    let mut annotated = String::new();
    render_body_markdown_events(
        &mut annotated,
        &sources,
        events(),
        off_body_render_context(false, &BTreeMap::new(), &Highlighter::defaults()),
    )
    .unwrap();
    assert_eq!(pptx_review_strip_annotations(&annotated), ordinary);
}

fn pptx_review_document_fixture() -> String {
    let layout = parse_layout("fixture", r#"<section><h2><slot name="subtitle" accepts="inline" arity="0..*"></slot></h2><slot name="body" accepts="blocks" arity="0..*"></slot><slot name="code" accepts="code" arity="0..*"></slot><img class="logo" src="assets/broken.png"><script>
window.layoutRuns = (window.layoutRuns ?? 0) + 1;
window.hadBacklog = Array.isArray(window.__peithoShadowRoots);
window.addEventListener("peitho:shadow-mounted", (event) => {
  window.announcements = (window.announcements ?? 0) + 1;
  event.detail.root.setAttribute("data-announced", "true");
});
if (window.task7Scenario === "layout-error") {
  window.dispatchEvent(new ErrorEvent("error", { message: "first layout failure" }));
  window.dispatchEvent(new ErrorEvent("error", { message: "later layout failure" }));
}
if (window.task7Scenario === "resource-error") {
  document.querySelector(".logo").dispatchEvent(new Event("error", { bubbles: false }));
}
if (window.task7Scenario === "canvas-error") {
  const canvas = document.createElement("canvas");
  document.querySelector("section").append(canvas);
}
</script></section>"#).unwrap();
    let deck = render_checked_deck_with_layout("---\npublic_reveal: steps\npage_numbers: current\n---\n<!-- {\"key\":\"slide\"} -->\n::: {reveal}\n\nFirst.\n\nSecond.\n\n:::\n", layout);
    render_pptx_measure_document(&deck).unwrap()
}

#[test]
fn pptx_measure_review_document_fixture_matches_rust_output() {
    // Keep an independently runnable TS fixture, with Rust as the drift authority.
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../packages/peitho-present/test/fixtures/pptx-measure-document.html");
    let rendered = pptx_review_document_fixture();
    if std::env::var_os("UPDATE_PPTX_MEASURE_FIXTURE").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &rendered).unwrap();
    }
    assert_eq!(
        std::fs::read_to_string(path).expect("generate the Rust-owned PPTX document fixture"),
        rendered
    );
}
