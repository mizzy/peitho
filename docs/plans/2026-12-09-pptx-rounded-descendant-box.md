# PPTX export: rounded descendant boxes as native shapes (Issue #886)

## Problem

An untitled code block's box (solid fill, uniform solid border, uniform
corner radius) is exported as a native rounded rectangle because the `pre`
is the fragment root and goes through `box()`. With `title="..."` the root is
the `.code-block` figure and the `pre` is a descendant. Descendant boxes go
through `decorations()`, which transfers a box only when its radius is 0,
and `MeasuredDecoration` has no radius. The rounded box stays
background-owned, so every such slide gets a full-canvas background override
(14 slides, 8.63 MiB in a measured 126-page deck) and the box cannot be
edited in PowerPoint.

## Decision

A descendant box that `box()` already classifies as shape-owned transfers a
positive uniform radius only when its computed display is `block`, `flow-root`,
`list-item`, `flex` or `grid`. All other displays retain the radius-0 rule;
existing inline and table-cell exclusions still apply. The radius rides the
wire and the shape is emitted with the same geometry rules as a root box.

Out of scope (unchanged): inline boxes (run highlights), table cells,
non-uniform radii, and every box `box()` classifies as background-owned.

## Changes

1. Wire (`crates/peitho-core/src/pptx/measure.rs`, `bindings/`):
   `MeasuredDecoration` gains `radiusPx` (finite, nonnegative; validated like
   the box radius). `deny_unknown_fields` stays, the field is required.
2. Page (`packages/peitho-present/src/pptxMeasure.ts`): in `decorations()`
   the condition `box.ownership === "shape" && box.radiusPx === 0` keeps the
   radius test only for displays outside block/flow-root/list-item/flex/grid
   (see "As built"); the pushed descendant box carries `radiusPx: box.radiusPx`.
   Code-line markers and per-side border strips carry `radiusPx: 0`. The
   transfer of `background-color` / border colours is unchanged, so the
   background capture clears exactly what the shape now owns and the
   "radius"/"border" notes disappear for those boxes.
3. Derivation (`crates/peitho-core/src/pptx/layout/derivation.rs`): one
   shared geometry value for a painted rectangle, `ShapeGeometry::{Rect,
   RoundRect(CornerAdjustment)}`, returned by both `BoxInput` and
   `DecorationInput`. `Rect` exactly when the measured radius is 0 (the rule
   `box_shape` uses today). The corner adjustment of a decoration uses the
   centreline radius (`radius - border/2`, floored at 0) on the
   stroke-inset frame, as the root box does. The separate
   `radius()`/`corner_adjustment()` accessors go away if nothing else needs
   them, so no exporter can draw a box and forget its corners.
4. Emission: `pptx/slide.rs` has one rectangle emitter that matches on
   `ShapeGeometry`; `keyx/slide.rs` `fragment_shapes` builds `ShapePath` from
   the same value for boxes and decorations. Existing output bytes for
   radius-0 decorations and for root boxes do not change in either exporter.

## Tests (red first)

- TS: a fragment whose descendant block has a solid fill, uniform border and
  uniform radius reports it as a decoration with `radiusPx`, records the
  paint as shape-owned, and emits no retained-decoration diagnostic; a
  descendant with non-uniform radii, a gradient, or a shadow stays
  background-owned; inline and `td/th` stay excluded.
- Rust validator: negative / non-finite decoration radius is a located error;
  missing `radiusPx` is rejected.
- Derivation: corner adjustment equals the root-box value for the same
  rect/border/radius.
- Emission: pptx `roundRect` with the adjustment for a rounded decoration,
  byte-identical `rect` for radius 0; keyx rounded path for a rounded
  decoration.
- Chrome matrix (`export_pptx`): a titled code block slide has no slide
  background override and has a `roundRect` decoration equal in frame, fill,
  line and adjustment to the untitled block's box shape for the same CSS.

## Gates and follow-up

- Rebuild bundles, regenerate the measurement document fixture, update
  frozen TS cases that contain rounded descendant boxes.
- Goldens: none change. The visual matrix has titled code blocks only in
  `code-emphasis`, whose default theme gives `pre` no corner radius, so that
  box was already a square native decoration. `UPDATE_GOLDEN=1
  scripts/pptx-e2e.sh …` was run and rewrote nothing; the rounded case is
  covered by the host Chrome test
  `export_pptx_titled_code_box_matches_untitled_in_the_chrome_matrix`.
- `pptx_powerpoint_attestation` fails until the PowerPoint acceptance
  checklist is rerun and its record rewritten.
- Keynote: the wire type is shared; `keyx/slide.rs` must draw the rounded
  path, otherwise the box the page no longer leaves in the background would
  come out square.

## As built

- `ShapeGeometry::Rect` is chosen when the radius is 0 after the px→EMU
  conversion (the rule `box_shape` applied), not when the CSS value is 0.
- Rounded descendant boxes transfer only for computed displays `block`,
  `flow-root`, `list-item`, `flex` and `grid`. Every other display keeps the
  radius-0 rule and existing exclusions: its radius does not apply or is not
  measured by this exporter.
- Beyond titled code blocks, rounded `li`, block, flex and grid descendant
  fills are native. Each painted root of a multi-root fragment is handled as
  a decoration and may now be rounded under the same display rule. Transferred
  boxes lose their retained `radius` / `border` notes.
- Shape geometry clamps the radius in px to `radius_px.min(rect.w + rect.h)`
  using the measured box rect before any radius-to-EMU conversion. The bound
  preserves the stroke-centreline clamp and Rect/RoundRect decision while
  allowing huge authored radii to form pills. A root box with a huge radius
  that previously caused a derivation error now becomes a pill. Without a rect,
  validation stays unchanged.
- The frozen `tour-container-code-border` case (peitho-tour's fenced code
  inside a blockquote) now gets a native rounded decoration and loses its
  retained-border note.
- Measured on a real 126-page deck (2026-12-09): 28.70 MiB → 21.77 MiB,
  slide background overrides 28 → 16. Twelve of the fourteen slides with a
  titled code block now share their layout background; the other two keep an
  override for a bordered inline box in the heading (out of scope here).
- PowerPoint for Mac: the file opens without repair, each code box is a
  selectable rounded rectangle that moves independently of its text, and it
  looks the same as an untitled block's box.
