# Inline-slot heading edit markers (Issue #751)

Implement the approved comment-marker design from [Issue #751](https://github.com/mizzy/peitho/issues/751), preserving [PR #679](https://github.com/mizzy/peitho/pull/679)'s invariant that edit annotations never add elements. Apply the author's review corrections before implementation, use failing tests first, and do not commit or run Chrome.

References: [CLAUDE.md](../../CLAUDE.md), the [inline-edit spec](../specs/2026-09-20-preview-inline-edit-design.md), and the [PR #679 plan](2026-09-27-inline-slot-edit-annotation.md).

## Current code and constraints (including review of 7feeaab)

- `crates/peitho-core/src/render.rs::render_slot`, `Accepts::Inline`, joins fragments with one space and annotates the slot span only for `[(_, Some(annotation))]`. Keep that single-fragment path and every `Off` byte unchanged.
- `edit_annotations_on_minus_annotations_equals_off` already has a two-heading `multi_title_layout` case. Strengthen it rather than adding a duplicate. Both stripping helpers remove edit attributes and marker comments without unwrapping elements.
- `packages/peitho-present/src/preview.ts::finishSlideEdit` keeps the inner editor span and its new Markdown text after a successful save. Follow that existing LI / `display: contents` behavior, keeping `inline_edit_display_contents_uses_an_inner_editor_and_restores_on_cancel_or_commit` unchanged. Cancel, unchanged close, and destroy restore the exact original nodes.
- `render_heading_inline_fragment` returns an optional annotation. Emit a marker before every fragment in a multi-fragment `On` slot: serialize `Some(payload)` as the object and `None` as `null`. A null marker is a noneditable boundary, so ineligible headings cannot be absorbed into the preceding segment.

## Task 1: Render safe markers and prove existing source authority

**Tests first** in `crates/peitho-core/src/render.rs`:

- Replace `edit_annotations_on_omits_annotation_for_multiple_inline_fragments` with `edit_annotations_on_marks_each_multi_inline_fragment_with_comment`: two headings, ordered payload comments with exact parser-authorized ranges/Markdown plus a null separator boundary, existing direct `<em>`/`<strong>` children, and no fragment wrappers or slot-level edit attributes. It must fail before implementation.
- Add `edit_annotations_marker_json_is_comment_safe_and_round_trips_markdown`: exercise `--`, `-->`, `>`, a trailing `-`, quotes, ampersands, backslashes, literal Unicode-escape text, Unicode, and CRLF. Parse actual comments with lol_html, deserialize their payloads, and compare exact source bytes. The payload must contain no literal `-` or `>`, hence no `--`, `-->`, or trailing `-`.
- Keep `edit_comment_prefix_matches_preview_shell` for prefix parity, and add `edit_annotations_marker_literal` plus `inline_slot_marker_literal_matches_rust_renderer`: Rust asserts exact marker bytes, and Vitest parses the same literal through `innerHTML` and verifies start/end/Markdown containing hyphens, angle brackets, quotes, and non-ASCII text. Remove the redundant explicit binding-export test; rely on the binding drift gate, and use the default `usize` mapping to `number`, as `ManifestSlide` does.
- Extend the multi-fragment render coverage with an ineligible heading after an eligible heading: require `<!--peitho-edit null-->` before the ineligible fragment and preserve the exact joined `Off` HTML. Retain the single-fragment and revealed-single-fragment tests unchanged.

**Implementation:** next to `EDIT_SOURCE_SPAN_ATTRIBUTE` / `EDIT_MARKDOWN_ATTRIBUTE`, define one Rust marker prefix, `EDIT_COMMENT_PREFIX = "peitho-edit "`, and the payload format `{start,end,md}`. A serializable payload with ts-rs derives (under tests or `ts-bindings`) plus `push_edit_annotation_comment` serializes `Option<payload>` and owns the delimiters: `<!--peitho-edit {"start":N,"end":M,"md":"..."}-->` or `<!--peitho-edit null-->`. After `serde_json::to_string`, replace every `-` and `>` with literal JSON escapes `\u002d` and `\u003e`; do not HTML-entity-encode or double-serialize. Re-export the prefix through `crates/peitho-core/src/lib.rs` for CLI detection/test helpers instead of duplicating it.

In the multi-fragment `On` branch only, emit a null marker before each inter-fragment space, then the space, then the next fragment's marker. This keeps separator text outside editable slices without changing shell segmentation. Keep comments inside the existing slot span. Generate `bindings/EditCommentPayload.ts` from Rust and import it in `parseEditComment`; add no metadata file, manifest field, or fetch. Add a Rust test reading `preview.ts` to verify prefix parity, since the prefix itself cannot be generated.

**Backend evidence, tests before any backend change:** the heading-end arm in `parser.rs` calls `with_source_provenance`; `authorized_editable_spans` / `editable_spans_for_markdown` create each heading's own absolute span. `phase.rs::ParsedSlide::editable_spans` recurses into explicit slot groups. Existing tests `editable_spans_are_verbatim_renderer_inputs_in_all_supported_contexts`, `only_atx_headings_carry_their_level_and_line`, and `editable_spans_survive_parsed_mapped_and_checked` establish that authority and propagation. `crates/peitho/src/main.rs::write_preview_slide_edit` selects the fresh span by exact range, independent of layout or heading position.

Add `write_preview_slide_edit_rewrites_second_heading_in_inline_slot` beside the existing writer tests in `crates/peitho/src/main.rs`: use an `accepts="inline" arity="1..*"` layout and an explicit `slot=title` group with two headings; verify two distinct spans, save the second heading through the existing writer, and assert the entire file equals the expected one-span replacement, including the unchanged first heading and fences. This characterization should already pass; it proves no production parser, `/slide-edit`, server, or rewrite changes are needed. Keep the request `{key,start,end,old,new}` unchanged.

## Task 2: Extend annotation erasure without hiding wrappers

**Tests first:** strengthen `render.rs::edit_annotations_on_minus_annotations_equals_off`'s existing two-heading case to require two payload markers and a null separator boundary before erasure. Add `strip_edit_annotations_preserves_elements_and_unrelated_comments`: marker comments disappear, ordinary comments survive, and injecting a wrapper still makes stripped `On` differ from `Off`. The marker-removal assertion must initially fail.

**Implementation:** extend `render.rs::strip_edit_annotations` and `crates/peitho/src/main.rs::strip_example_edit_annotations` with lol_html document comment handlers that remove only comments whose text starts with the shared prefix. Keep attribute pairing checks; never remove, unwrap, or reorder elements or whitespace. Rename attribute-only helper/test wording to annotations where appropriate.

Run `edit_annotations_on_minus_annotations_equals_off_for_examples` across every example deck using the updated helper. Keep `edit_annotations_off_example_slide_hashes` and `crates/peitho/src/snapshots/peitho__tests__edit_annotations_off_example_slide_hashes.snap` untouched; no snapshot updates are acceptable.

## Task 3: Reject marker contamination during publish

**Tests first:**

- In `render.rs`, add `find_edit_annotation_returns_typed_hits` to check all enum variants and their diagnostic display names. Add `find_edit_annotation_detects_marker_comments` (nested and document-level comments, including malformed JSON) and extend the escaped-content test with `&lt;!--peitho-edit ...--&gt;`. Also distinguish marker-like text inside script/raw text or an unrelated comment from a comment starting with the prefix. Real-marker detection must initially fail.
- In `crates/peitho/tests/publish.rs`, add `publish_rejects_preview_edit_marker` with a real marker comment in a slide. Assert the relative filename and marker identifier appear in the error and the publish-command probe is never created. Extend the existing escaped-text acceptance test with an escaped marker. Reuse existing traversal/extension coverage instead of adding near-duplicate tests.

**Implementation:** use a closed `EditAnnotationHit::{SourceSpanAttribute, MarkdownAttribute, MarkerComment}` result with a display-name method, and make publish consume that enum without string comparisons. Extend `find_edit_annotation` with `document_content_handlers: vec![doc_comments!(...)]`, checking `comment.text().starts_with(EDIT_COMMENT_PREFIX)`. Document handlers cover comments outside any element too. Keep existing attribute detection, first-hit behavior, and HTML parse-error propagation. Reject prefix comments without requiring valid JSON. Update `main.rs::reject_preview_edit_annotations_in_dir`'s attribute-specific diagnostic for marker results; reuse the existing recursive traversal, including its symlink handling. No substring scan.

## Task 4: Resolve marker clicks by DOM position and Range geometry

**Failing vitest tests first** in `packages/peitho-present/test/preview.test.ts` (combine overlapping geometry and lifecycle assertions):

- `inline_slot_marker_commit_retires_only_saved_segment`, parameterized for normal and `display: contents` slots: click segment 2's link, verify its exact source metadata/Markdown bytes, edit only that slice, and preserve neighboring nodes/markers. After success, the saved segment stays closed and the other heading still opens. Include escaped punctuation, Unicode, and CRLF in `old`.
- `inline_slot_marker_element_descendant_uses_dom_position_without_geometry`: a nested element inside segment 2's direct-child link selects segment 2 even when the mocked rectangles point to segment 1, without querying geometry. Null and malformed markers do not fall back to another segment. Direct-text tests still query Range geometry.
- `inline_slot_marker_null_invalid_and_geometry_misses_do_not_edit`: cover a gap between wrapped-line rectangles, an outside click, a null-marked ineligible heading, and invalid JSON/schema/ranges. Assert Range containers/offsets so null and malformed boundaries cannot be absorbed into a preceding slice.
- `inline_slot_marker_modified_link_keeps_browser_behavior`: reuse the existing Meta/Ctrl/Alt/Shift pattern. Keep existing grid, thumbnail, non-current-root, single-fragment, and LI coverage.

**Implementation** in `packages/peitho-present/src/preview.ts`:

- Define the prefix/payload parser in one TS place, import the generated `EditCommentPayload`, and reuse the prefix in test fixtures. Use `JSON.parse` inside a catch boundary; require nonnegative safe-integer `start`, larger safe-integer `end`, and string `md`. Fail closed without throwing.
- Extend `editableClickTarget`, preserving its initial `composedPath()` attribute-target search. Only when it finds none, consider path `SPAN`s with a `slot-*` class in the current stage shadow root and direct-child marker comments. Capture `throughLink` between the origin and each candidate, as today.
- Segment nodes are the contiguous direct children after a marker up to the next marker or slot end, excluding markers. If `composedPath()` contains an element whose parent is the slot, its index identifies the nearest preceding marker; select only that segment, with no geometry fallback for null, malformed, or retired markers. For direct text clicked on the slot span itself, use `Range.setStart` / `setEnd` over each slice and compare `clientX/clientY` with individual nonempty client rectangles. A geometry miss edits nothing; never use caret APIs or one bounding rectangle.
- Normalize `EditableClickTarget` to carry `start/end/old`, plus the explicit node slice and marker reference when applicable. Attribute targets still read exact `old` bytes through `getAttribute`. Pass normalized metadata through `tryStartSlideEdit` rather than rereading missing slot attributes.
- Keep the jsdom seam minimal: one optional `rangeClientRects(range)` provider in `PreviewShellOptions`, defaulting to `Array.from(range.getClientRects())`. Test doubles assert the Range's real containers/offsets before returning rectangles; extend the click helper to accept coordinates. Preserve test cleanup of shells/listeners/providers.

## Task 5: Edit and restore only the selected slice

**Tests first:** extend the segment-click test above with Enter/blur request deduplication and successful retention of the inner span. Keep `inline_slot_marker_first_segment_preserves_separator`. The segment commit test must reject reopening the saved segment while allowing the other heading to open. Extend the existing attribute commit test to require removal of both edit attributes from the saved target and allow another block to open. Add `inline_slot_marker_restores_exact_nodes_on_%s`, parameterized for Escape, unchanged Enter, unchanged blur, and destroy: compare exact original node identities/order and HTML, and verify Escape then `u` reopens the same segment draft before canceling again. Reuse existing save-lock, transition/deferred-reload, pagehide, and display-contents tests; keep `inline_edit_display_contents_uses_an_inner_editor_and_restores_on_cancel_or_commit` unchanged.

**Implementation** in `packages/peitho-present/src/preview.ts`: generalize `startSlideEdit` with an optional explicit contiguous slice. That slice forces the existing inner-span path, independent of tag/display; LI leading-inline selection and ordinary `display: contents` selection keep their current defaults. Save the exact detached nodes, insert the editor at their original position, and leave marker comments and neighboring nodes in place. Never use `innerHTML`, `normalize()`, or whole-slot replacement to restore a slice.

Carry the marker identity and node slice through `ActiveSlideEdit`, inline `DiscardedDraftData`, `cancelSlideEdit`, and `restoreDiscardedDraft`. Unchanged close, cancel, and disposal via `destroy` call `restoreSlideEdit` for exact-node restoration. Successful commit follows `finishSlideEdit`'s existing behavior: retain the inner span and new Markdown until the watch generation reloads. In `finishSlideEdit`, retain main's removal of `data-peitho-src` and `data-peitho-md` from the edited target. For a marker segment, add only its comment to a generation-local `WeakSet<Comment>` checked in `editableInlineSlotSegment`; keep the comment data and node boundaries intact. Other annotations keep their normal click behavior. Failed saves keep the draft/editor and existing save lock, navigation gates, and error handling.

## Task 6: Update the three documentation surfaces

**Checks first:** compare the guide's current exclusion, the spec's existing superseded note, and CLAUDE's attribute-only description against the new behavior. These passages currently fail that check; no new prose-test harness is needed.

- `site/content/guide/cli.md`: remove the shared-inline-slot-heading exclusion. Say each eligible heading can be clicked separately. Mention that preview multi-heading slots contain comment nodes: layout scripts reading `childNodes`/`firstChild` see them; CSS selectors and element parent-child relationships are unaffected.
- `docs/specs/2026-09-20-preview-inline-edit-design.md`, section “2. Preview-only render annotations”: append a dated superseded note to the PR #679 / 2026-09-27 note. Explain comment markers for multiple eligible headings, unchanged single-heading attributes, and the no-added-elements invariant; link this plan and #751. Preserve the historical decision.
- `CLAUDE.md`, “Inline slide text editing in preview”: update its annotation/property/publish description in one or two sentences to cover multi-fragment comment markers, DOM-position selection for element children, Range geometry for direct text, per-block retirement, and erasing/rejecting both annotation kinds. Preserve the parser-authority and server-write contracts.

## Task 7: Final gates and manual Chrome handoff

**Verification after implementation:** follow the author's review override: run the workspace tests once, clippy, `cargo fmt --all`, and the package build/tests/typecheck below. Check that bindings and the `Off` snapshot remain unchanged and that only the intended preview bundle changes. Do not stage or commit. Chrome is a manual handoff to Opus.

```sh
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all
git diff --exit-code bindings/
(cd packages/peitho-present && npm run build && npm test && npm run typecheck)
git diff --exit-code packages/peitho-present/dist/shell.js
git diff --exit-code packages/peitho-present/dist/remote.js
git diff --exit-code packages/peitho-present/dist/viewer.js
```

**Manual Chrome checklist — Opus runs this; the planning agent does not run Chrome:**

- Use a temporary deck/layout with `accepts="inline" arity="1..*"`, two eligible headings, a third heading containing an inline comment (noneditable), `.slot-title > em`, a link in segment 2, and a `display: contents` slot inside a flex heading. Include a normal slot and a wrapped heading. Focus the tab once before the click under test, per CLAUDE's measured Chrome behavior.
- Compare preview and build element trees/styles: direct-child emphasis and flex placement match; only preview has markers. Click text and inline descendants in each segment at actual scaled/scrolled positions; wrapped lines hit correctly, gaps outside segment rectangles do nothing, and the frame/caret have a real box.
- Edit segment 2 with Enter and blur; inspect the request and `deck.md` to prove only that heading changed. After rebuild, check fresh markers/ranges and click-edit again.
- Cancel with Escape, restore with `u`, cancel again, and inspect exact marker/node identity and ordering before reload. Check successful commit retains the inner span and separator spaces until reload. After a successful inline save, the same segment stays closed while another heading can still open. Verify element-child clicks select by DOM position even when rectangles disagree, and direct-text clicks select by geometry. Unchanged close and teardown restore the original nodes. Before any write, confirm plain links edit and modified links navigate; a null-marked heading is never editable.
- Trigger a failed save and a generation change during editing: the draft survives, navigation/reload remains gated, and Escape releases a pending reload once. Check grid/filmstrip behavior, whole-slide `e`, and single-fragment editing still work.
- Build and publish the clean deck successfully; inserting a real marker comment into a slide blocks the publish command, while an escaped example of the same marker does not.
