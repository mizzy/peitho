# Persistent PPTX capture stylesheet

> **Superseded for sheet creation:** follow the
> [static capture-sheet design](2026-12-11-export-static-capture-sheet.md)
> (Issue #859). The `insertRule`/`deleteRule` decision below still stands.

## Problem

[Issue #869](https://github.com/mizzy/peitho/issues/869) reports that
[pptxCapture.ts](../../packages/peitho-present/src/pptxCapture.ts) creates and
removes a layered style element for each transition probe and raster capture,
and creates another for each background preparation.

In a measured 126-page deck with 383 `@font-face` rules, each forced layout
after style insertion/removal took 116.6 ms, versus 5.9 ms when adding/removing
the same universal rule inside an existing layer with CSSOM. Export took 119 s with the released binary (117 s in a build with timing logs);
about 75 s was attributed to these layouts. A connection between the cost and
`@font-face` processing is an unverified inference, not an established cause.

## Design

Follow the private measurement and PPTX invariants in [CLAUDE.md](../../CLAUDE.md).

1. Lazily create one document-owned capture sheet at the existing first-use seam.
   Prepend a style element with exactly `data-peitho-pptx-capture=""` and constant
   text `@layer peitho-pptx-capture {\n}`. Never remove or recreate that element after its first successful
   insert (a failed first insert removes it and registers nothing);
   retain its ownership across subsequent successful measurements.
2. One small class exclusively owns the node and layer. Its insert operation
   returns a group of inserted rule objects; remove finds those objects by
   identity; check validates the persistent sheet against its expected state.
3. Insert each new group at layer indices 0 through n-1, preserving its own
   order. Previously, prepending newer style nodes put their rules before older
   groups in document order; retaining this order preserves the cascade.
4. Missing sheets/layers, insertion exceptions, and incorrect rule-count growth
   retain the existing located `PptxCaptureDomError` rule-count message. Roll
   back every rule inserted by the failing call without removing older rules.
5. Every geometry check, and every insert into an existing sheet before it
   adds rules, validates connectedness, the original parent, constant text,
   exact attributes, enabled sheet, and exactly the original top-level layer
   object, and compares the layer's ordered rules by both identity and recorded
   cssText. The next sibling is recorded when a group enters an empty layer and
   compared while the layer holds rules (see "Known difference"). Retain the
   existing stylesheet-changed error. Before first use, there is no sheet to
   validate.
6. Remove page-level styleNodes bookkeeping from capture and measurement.
   Probe groups leave in their existing finally blocks, raster groups leave in
   restore, and background groups remain for the document's terminal phase.

## Identical behavior

Keep rule strings, measured values, wire types, flush calls and their ordering,
inline-style handling, transition/animation behavior, capture ordering, and
existing errors unchanged except for the required sheet mechanism. Exported
PPTX bytes must remain identical. No selector scoping, screenshot changes,
caching, measurement changes, or unrelated refactoring belongs in this change.

## Tests and implementation order

First add failing Vitest cases in
[pptxMeasure.test.ts](../../packages/peitho-present/test/pptxMeasure.test.ts),
reusing its fixture, capture API, geometry, and CSSOM helpers; then implement.

- Observe head mutations across measurement, raster isolation/restore, and
  background preparation: exactly one capture style added, none removed.
- Measure successfully twice on one document and retain the identical node.
- Verify group ordering, each group's internal order, and identity-based
  removal with intervening groups.
- Cover every node, attribute, sheet, layer, and rule tampering check, including
  CSSOM declaration edits, identical-text rule replacement, and restored rules.
- Cover insertion exceptions, missing sheet/layer, and incorrect count growth;
  failed insertion leaves none of its rules behind and preserves older rules.
- Adapt existing textContent/per-probe node assertions to inspect CSSOM rules
  and verify equivalent cleanup and transition behavior.
- Verify native jsdom layer insertRule/deleteRule support. Report any missing
  capability; do not weaken production code or introduce a new CSSOM shim.

## Gates

The gates in CLAUDE.md apply. The change touches sources hashed by
`pptx_powerpoint_attestation`, so that test fails until the PowerPoint
acceptance checklist has been rerun and its record rewritten.

## Known difference

The capture element stays in head from its first use to the end of the
document's life, also while its layer holds no rules. Its position is checked
as before: the next sibling is recorded when a group enters an empty layer and
compared while the layer holds rules. While the layer is empty the sibling is
not compared, because no capture element existed in that state before. The
element itself (connected, parent, text, attribute, enabled sheet, one layer
block) is checked on every geometry check and before every insert.

Three differences remain for a page whose script edits head or style sheets
while the export runs. None was seen in a deck; all were found by review.

- Layer order is set once. Before, every group arrived in a freshly prepended
  element. A script that prepends its own layered `!important` rules to head
  after the capture element exists now declares its layer first, and those rules
  outrank capture rules added later. The check does not look at what precedes
  the element.
- After the first background preparation the layer is never empty again, so the
  recorded sibling stays fixed for all later pages. Before, each page checked
  only its own elements. A script that replaces the node after the capture element between two
  background preparations now fails the export with the stylesheet-changed
  error.
- The empty element is in head between the first probe and the first capture,
  where no capture element existed before. A script that writes to
  `document.styleSheets[0]` or to the first `style` element in that window now
  hits it, and the export fails with the stylesheet-changed error.

## As built (measured 2026-12-08)

Same machine and Chrome, release builds with timing logs, one run each. The
real deck has 126 pages.

| Stage | Before | After |
|---|---|---|
| Measurement call | 48.4 s | 2.7 s |
| `prepareBackground` (126) | 18.4 s | 0.46 s |
| Capture in total (probes, 26 rasters, 126 backgrounds) | 64.7 s | 37.0 s |
| Background screenshots (126) | 31.9 s | 30.6 s |
| Whole export | 117 s | 44 s |

What remains is mostly the screenshots (0.25 s per page), which this change
does not touch.

Output comparison, before against after:

- Eleven matrix decks from `examples/` and `peitho-tour`: every `.pptx` is
  byte-identical.
- The real deck: 482 of 487 package entries are byte-identical. The other five
  (two cover backgrounds, two raster pictures and the XML of the slide that
  holds one of them) differ between any two runs of the unchanged exporter too
  (five baseline runs, five different results). The cover runs an infinite CSS
  animation, and the two pictures are drawn by a layout script that uses random
  strokes. The values after the change lie inside the range the baseline runs
  show.
- `examples/live-showcase` also differs between two baseline runs in one image
  (CSS animation); the run after the change happened to match the first one.
