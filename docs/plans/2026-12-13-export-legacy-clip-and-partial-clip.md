# Export legacy and partial empty clips (Issue #906)

Extends the shared PPTX/Keynote
[empty clip-path decision](./2026-12-10-export-clip-path-hidden.md) and
[fragment fallback](./2026-12-05-pptx-fragment-fallback.md#design).

## Measurements and behavior changes

Real Chrome on 2026-12-13 against main 811e15f hid a section heading with
`position: absolute; clip: rect(0 0 0 0)`, with or without a 1x1
`overflow: hidden` box. Absolute/fixed slot descendants were hidden too.
Static positioning made legacy `clip` ineffective; a nonempty rect left
part of the heading visible. Both hidden headings exported as native text.

An inline strong run with `clip-path: inset(50%)` left a gap between visible
runs, and a clipped list item left an empty row, including its marker.
Exports retained all their text natively. An absolutely positioned,
legacy-clipped run inside a paragraph, which main rasterized with the
"not vertically stacked" note, now reports "CSS hides part of its content".

## Contract and implementation

Resolve computed legacy `clip` only on absolute/fixed single HTML boxes.
Chrome serializes rect edges as comma-separated px lengths or `auto`,
regardless of the authored rect grammar. Edges are offsets from the border
box's top-left; `auto` uses the matching border edge. Intersect it with the
same box's clip path and overflow on the existing visibility ancestor walk.
Legacy clips apply to own paint and every descendant regardless of containing
blocks; retain top-layer breaks. The picture/table eligibility policy stays
unchanged. Unsupported serialization stays undecidable.

Use two named predicates in classification and native measurement, both backed
by private CSS visibility checks. The content-paint predicate checks text,
embedded content and generated pseudos, including the box's own overflow.
The box-paint predicate serves box-existence and own-decoration checks,
ignoring own overflow; `clip` and `clip-path` still apply. This keeps
absolute/fixed text native when it escapes a nested block's empty overflow.
Keep main's visibility-before-default-ignorable ordering.

Root existence uses box paint: a transparent `<hr>` with UA `overflow:hidden`,
1px borders and a zero-height padding box stays framed. Under a real empty
clip, a root with no content or decoration becomes frameless; decoration notes,
generated-content notes and cell border lines under that clip are dropped.
The generated-content diagnostic requires both content paint for the pseudo
and the existing pseudo-paint check.

Decide empty-clip survival per content node. All content hidden keeps the
existing Hidden result and note, even when its own decoration paints. Mixed
hidden/painting content becomes a picture with `partiallyHidden` (the note
says "content was exported as an image because CSS hides part of its content").
An empty, contentless block under an empty clip inside a fragment also makes
it a picture with that note, just as an empty `display:none` block does on main.
Inline slots use one whole-slot picture, raster list items own their markers,
and tables use their partial-paint path. Decoration-only fragments retain the
own-overflow exception; clip paths and legacy clips also clip decoration.
An overflow clipper with an empty padding box on a clipped axis is an empty
clip: a text-bearing run hidden by
`display:inline-block; width:0; overflow:hidden` makes its paragraph a picture.
A 1x1 overflow-only box without border or padding has a nonempty clip and
stays visible.

Measurement records each isolation element's content-paint and box-paint
decisions alongside its CSS visibility. Capture consumes those recorded
decisions to include descendant element boxes and text ranges in the raster
clip; it does not resolve CSS clips again. Thus a legacy-clipped run at
`left:0; top:0` relative to the slide, or an sr-only nowrap run whose text
overflows its 1px box, cannot enlarge the picture over neighboring native
text. Raster capture stays identical to main unless a raster fragment contains
descendants that paint nothing — clip-hidden, `opacity: 0`, or
`content-visibility: hidden` — whose boxes used to enlarge the picture.
Element/glyph union and capture-rounding rules are otherwise unchanged.

KaTeX's own CSS hides its `.katex-mathml` subtree with `position: absolute;
clip: rect(1px, 1px, 1px, 1px)`. Excluding that subtree removes the transparent
area it used to add to every math picture. The host measured `examples/math`
slide 1 changing from 1136x113 px to 1136x105 px at the same offset; math decks'
PPTX and Keynote packages therefore differ from main. Both `examples/peitho-tour`
packages stay byte-identical to main. The author accepted these changes on
2026-12-14 based on the host's 2026-12-13/14 measurements.

As for every raster fragment, the picture's description keeps the full source
text, including words hidden by the clip. The paragraph has no native text
runs in PPTX slide/layout parts or Keynote text storage/runs in `main.json`.
There are no wire changes, consumer filters, glyph-versus-clip tests or idiom
matching.

## Frozen-main provenance

The `transparent-hr-with-empty-own-overflow` entry in
`packages/peitho-present/test/fixtures/export-main-measurements.json` was
recorded from main **811e15f2b5e37c5c70fe2d5f73ef1d06e981d081** on 2026-12-13.
The measurement source, its source dependencies and bindings were extracted
with `git show HEAD:<path>` into a temporary directory outside the repository.
The recorder used that directory's `exportMeasure.ts` through
`EXPORT_MAIN_MEASURE_SOURCE`, with the current measurement protocol and a
temporary output file. Its entry exactly equals the working-tree entry;
all 59 other entries and the complete fixture's bytes are unchanged.

The fixture has one global `revision` field. It remains
`80eb2118e61fc8d60184e31d78142997ffce1013`, identifying the original recorded
cohort, as with the file's existing documented schema/decoration adjustments.
Replacing that field with 811e15f would incorrectly relabel the 59 frozen
entries. This section and the case/recorder comments identify the new entry's
source revision separately.

## Known limits

- A clip is undecidable and content stays visible in the export if any box
  from the content up to the slide has a non-identity transform (for example,
  a wrapper centered with `transform: translateY(-50%)`), perspective, zoom or
  multi-column layout, or if the clipped box itself is fragmented (an inline
  wrapping onto two lines). This applies even to shapes empty for every box,
  such as `clip: rect(0 0 0 0)` or `clip-path: inset(50%)`.
- Unsupported syntax/units and non-HTML or boxless references stay visible.
- A nonempty legacy `clip` is not applied: editable text, tables and pictures
  export unclipped. A nonempty `clip-path` rasterizes pictures and tables.
- A page-number pseudo hidden by its own `clip` or `clip-path` still exports
  as a native number.
- As with `visibility:hidden`, whitespace-only text under an empty clip is
  omitted from native runs, although Chrome keeps its advance.
- As with `visibility:hidden`, an in-flow, contentless box under an empty
  `clip-path` before or inside a line does not count as retained content when
  deciding the first-line gap.
- An element with `content-visibility: hidden` that overflows its raster root
  no longer extends the picture, although Chrome paints that element's own
  background/border. This is a rare limit of the recorded paint decisions.
- Opacity recorded as 0 at measurement excludes a box from the raster clip
  even if a finite animation later raises its opacity.

## Verification

Measurement regressions cover legacy rect syntax/positioning, intersections,
positioned descendants, undecidable geometry, partial and whole-fragment
hiding, capture/restore, own decoration, generated-note gating, escaped text,
hidden default-ignorable controls and the frozen-main `<hr>` case. Capture
regressions compare both slide-corner and sr-only nowrap clips with their
`visibility:hidden` equivalents and pin unchanged unclipped capture JSON for
fragments without nonpainting descendants, including overhanging glyph bounds.
A required-raster root with visible content and a KaTeX-shaped, legacy-clipped
sibling subtree stays raster without a `partiallyHidden` reason; its clip equals
the visible part's box even when the hidden descendants have larger boxes.

Real-Chrome tests in `crates/peitho/tests/export_pptx.rs` and `export_keyx.rs`
cover a legacy-clipped heading with computed-serialization assertions,
a clipped strong run, a legacy-clipped run and a clipped list item. The PPTX
suite also includes a text-bearing run under its own empty overflow, using
the shared body-rule deck helper. The PNG gap check is bounded by the first
and last ink columns and requires the longest transparent gap to be at least
three times the second-longest gap. Package checks require the hidden
title/placeholder and rasterized native runs to be absent, while the raster
description keeps the full source text.

The legacy-run PPTX deck positions the strong at the slide's `left:0; top:0`.
Its picture's `a:off/@y` must exceed 150px in EMU and `a:ext/@cy` must be below
80px in EMU (9525 EMU per CSS px). The base theme has 64px top padding, a
56px title at 1.05 line-height and a 32px flex gap: the body's first row starts
at 154.8px. Its 30px font at 1.35 line-height has a 40.5px pitch, so these
bounds allow capture rounding while excluding a picture reaching the slide
corner or spanning the title.

Host results on **2026-12-13**:

- Workspace tests ran three times; only the two attestation tests failed
  until acceptance is recorded.
- Both clippy configurations and Rust formatting passed.
- The npm suite passed all 2,513 tests.
- The host Chrome matrix passed: `export_pptx` 55 and `export_keyx` 13 tests.

Host visual/package results on **2026-12-13/14**, accepted by the author on
**2026-12-14**:

- The pinned-renderer visual test needed regenerated goldens for
  `math-final-1`, `math-final-2`, `math-final-3` and `mixed-final-1`, plus an
  updated `visual-thresholds.json`; the update passed with no new waiver.
- Math decks' PPTX and Keynote packages differ from main because their pictures
  lose the transparent area previously added by hidden MathML.
- The peitho-tour PPTX and Keynote packages stayed byte-identical to main.

PowerPoint and Keynote acceptance: recorded in docs/testing
