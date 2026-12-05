# PPTX export: per-fragment raster fallback (Issue #808)

Date: 2026-12-05. Follow-up to `docs/plans/2026-12-02-editable-pptx-export.md`.

## Problem

`peitho export pptx` treated every fragment the page could not measure as
native text as a terminal error. One such fragment anywhere failed the whole
deck: `examples/live-showcase` (a layout hides a code block and draws a chart
in its place) and any layout whose script injects an element into a paragraph
could not be exported at all.

## Author decisions (2026-12-05)

1. A fragment that cannot be native is exported as a picture of that fragment
   alone, with a `note:` naming the reason. The rest of the slide stays
   editable.
2. A fragment the layout's CSS hides exports nothing, with a `note:`.
3. Decks that export on main keep identical package bytes and terminal
   output.

## Design

- **One inspection plan.** `TextMeasurement.inspect` walks a fragment once.
  The classification (`native`, `raster` with a reason, `hidden`) and the
  native measurement read the same plan, so the two can never disagree. Native
  measurement keeps its assertions as invariant throws.
- **Wire.** `MeasuredContent` gains `Hidden` and `SlotRaster`.
  `Raster.reason: Option<RasterReason>`, with
  `RasterReason::{Table(TableRasterReason), Fragment(FragmentRasterReason)}`:
  a raster has exactly one explanation. The validator restricts each reason to
  the IR kinds it can apply to: math and embed cards carry none; a rasterized
  table or native-extension picture must carry one; the two render-time reasons
  (raw HTML or a thematic break inside list or blockquote IR) must equal
  `measurement_content_kind`'s classification.
- **Hidden.** Decided by paint, not by the root box: `display: none`,
  `visibility: hidden`, `content-visibility: hidden`, `opacity: 0`,
  `font-size: 0` text, a picture with a zero content box, and content inside a
  clipper that shows nothing (an ancestor with an empty clip rect on a clipped
  axis, the "zero size" case). Retained text whose DOM a layout script emptied
  is also `Hidden` (validator). The clipper must really clip the content: it
  generates a box, `overflow` applies to it, and it lies on the content's
  containing-block chain; `overflow-clip-margin` is honoured, an element's own
  clip does not hide its own box decoration, and anything undecidable counts
  as visible. Content merely positioned outside a non-empty clipper (a body
  that overflows, a scrolled box) is NOT hidden: it exports as on main. A
  false "hidden" loses editability behind a false note; a false "visible"
  costs a transparent picture. The same ancestor helper serves the
  picture/table clip walk, whose policy is main's. `Hidden` has no rect, box,
  or decorations (validator), and nothing of a hidden fragment is removed from
  the background image. A slot whose fragments are all hidden takes the
  absent-frame path, and the `UnfilledSlot` note is suppressed for it.
- **Inline slots.** An `inline` slot shares one line box, so a fragment in it
  cannot be cut out alone. The whole slot becomes one picture:
  `MeasuredSlot.raster = { rect, reasons: [{ fragment, reason }] }`, its
  fragments are `SlotRaster` (or `Hidden`), and the slot owns no native box,
  run transfer, or text decorator. One capture, one picture, one
  `RasterizedSlot` note; a slide whose title is rasterized has no title
  placeholder.
- **List markers.** A rasterized list item owns its marker: the background
  hides it and the picture draws it. A marker whose ink the page cannot bound
  is captured with a conservative clip flagged `trim`; core trims flagged
  pixels to their alpha bounds before placement. `RasterPng` is built only
  from the preparation and the bytes together, so a flagged capture cannot be
  placed untrimmed. Unflagged PNG bytes are untouched.
- **Alt text.** A picture with a `Fragment` reason carries the fragment's
  source text as `descr`; hidden fragments contribute none. Math, cards, and
  table rasters keep `descr=""` as on main.
- **Table cells.** Three shapes main rejected in Rust (text leaving its cell,
  several paragraphs in a cell, a native marker on a non-left item) are now
  refused by the page with a reason and rasterized. The cell-edge boundary has
  one definition: constants generated into `bindings/PptxTextGeometry.ts` and
  one gap-clamping helper shared with `position_text`.
- **Still errors.** Capture ownership conflicts, a root style the master
  cannot carry, a slide the theme does not size to the canvas, and any layout
  shift between measurement and capture.

## Verification

- Frozen main measurements (`packages/peitho-present/test/pptxMainCases.ts`,
  `test/fixtures/pptx-main-measurements.json`) pin the classification of the
  shapes main exports, without Chrome.
- Real Chrome: every example that exports on main is byte-identical;
  `examples/live-showcase` exports; `crates/peitho/tests/export_pptx.rs`
  covers each fallback, the hidden cases, the inline slot, and marker ink.

## Known limits

- `examples/vue` still fails: its layout mounts asynchronously, so the page
  moves between measurement and capture (Issue #809).
- Content at `opacity: 0` when measured (an entrance animation sampled early)
  is reported as hidden.
- A rasterized picture is not editable and shows the fonts of the exporting
  machine.
