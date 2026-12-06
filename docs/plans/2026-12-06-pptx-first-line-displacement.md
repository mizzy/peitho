# PPTX export: text that starts after content kept in the background (Issue #810)

Date: 2026-12-06. Follow-up to `docs/plans/2026-12-05-pptx-fragment-fallback.md`.

## Problem

The export wrote every paragraph at the left edge of its column. When the
first line starts after something that is not exported as text, the text
landed on top of it. `examples/code-walkthrough` has
`.walkthrough h1 .slot-title::before { content: "// " }`: the `//` stays in
the background image and the title was drawn over it.

## Design

The page measures; it does not look for causes.

- For every paragraph the page reports where the first exported glyph (in DOM
  order) starts relative to the paragraph's column. For one unwrapped centred
  or right-aligned line it measures the line's ink centre or right edge
  against the column's instead. Whether the offset comes
  from a `::before`, `text-indent`, the padding of a leading inline `<code>`,
  layout text before an inline slot, or a marker kept in the background makes
  no difference.
- Wire: one optional tagged field, `MeasuredParagraph.displacement`:
  `{kind: "firstLineIndent", px}` for left-aligned text, or
  `{kind: "alignmentShift", px, lineWidthPx}` for one unwrapped centred or
  right-aligned line. An offset within the shared 1/64 px tolerance emits no
  field, so a deck without displacement keeps identical bytes.
- Rust validates once, with the column, into newtypes whose only constructor
  is that validation (finite, non-zero beyond the tolerance, inside the
  column, variant matches the alignment, not with a native list marker, not
  on a frameless fragment, not on a multi-fragment inline slot). Derivation
  applies the value in the single text-geometry definition: a first-line
  indent is the layout's `a:lvlNpPr/@indent` by the usual vote and a slide's
  `a:pPr/@indent` override; an alignment shift moves the column before the
  existing widening.
- When the package cannot represent the displacement (a wrapped centred or
  right-aligned paragraph, justified text, a multi-fragment inline slot, an
  item with a native marker, a left-aligned paragraph with a later line that
  does not return to the column, a negative indent, or an indent as wide as
  the column) the fragment is rasterized with the new reason
  `unrepresentableInlineContent` — an inline slot becomes one slot picture —
  but only if a box that is not exported occupies the gap. Displacement made
  only by the exported content's own spacing keeps main's native output.
- "Occupies the gap" is geometric for boxes that have rects (elements,
  replaced elements, text): positive area between the column edge and the
  first exported glyph on its line, unless hidden by the #808 paint decision.
  A pseudo-element has no rects, so it follows a layout rule: `::before` of
  the paragraph element, of an ancestor inside the paragraph's block
  container, or of an exported inline element that holds the first glyph
  (`a::before`), before the first exported glyph, generating a box that takes
  part in the line (in-flow inline-level, `display: contents`, or a float).
  `position: absolute|fixed` and static block-level pseudos never count.
  `::after` is the mirror image and matters only for the end of the last
  line of right- or centre-aligned text.
- The first and last line are the ordinary lines that contain the DOM-first
  and DOM-last exported glyph. A raised or lowered glyph (ruby annotation,
  displaced superscript) is never a line start.
- Reasons main already gave (`inlineMidLineWrap`, `ambiguousInlineStart`,
  `inlineProbeRewrap`) are decided first, so their notes do not change. One
  exception, on purpose: see "What changes for existing decks".
- Content between two exported fragments of one slot paragraph (the joining
  space, the sibling fragments) is never retained content; later fragments
  have no start gap of their own.

## What changes for existing decks

Measured with real Chrome over every example, against main 80eb211:

- `code-walkthrough`: titles start after `//` (layout `indent`).
- `peitho-tour` slides 20 and 22, `two-column` slides 1–3: text that begins
  with a padded inline `<code>` or follows `h2::before` moves right by the
  measured 7–8 px; it was left of its background before.
- Every other example is byte-identical (decks with video or animation vary
  between runs on main too).

Also changed on purpose: layout text before a singleton inline slot whose
range wraps (main rasterized it as `inlineMidLineWrap` when the second line
returned to the column) is now native with a first-line indent.

## Not covered

- Retained content between two exported glyphs on one line (an inline icon
  element, `a::after { content: "↗" }` mid-paragraph) keeps main's behaviour:
  the following text is not moved. Tracked separately.
- A float owned by a block ancestor outside the paragraph's own inline
  formatting context (`blockquote::before { float: left }` beside a
  multi-line paragraph) keeps main's behaviour.

## Review history

Seven Codex rounds. Round 1 detected causes and rasterized titles with a
block `::after` underline; round 2 switched to unconditional measurement;
round 3 replaced three loose numbers with the tagged field and the paint
lists with geometry; real Chrome then showed every two-heading inline slot
rasterized (the joining space counted as retained content), fixed in round
4; rounds 5–7 fixed which line is "first", kept main's line-boundary rule,
dropped mid-line decisions and removed what the rework left behind.

The frozen main cases (`packages/peitho-present/test/pptxMainCases.ts`) were
re-recorded from main 80eb211 (was d76c2e8): the two shims that upgraded the
older wire shape are gone, and new cases pin the shapes found in review.
