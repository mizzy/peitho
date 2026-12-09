# PPTX export: backgrounds of one layout share one image (Issue #871)

## Problem

A real 126-page deck exported to a 92 MB `.pptx`: every page carried its own
background PNG (about 750 KB each), although most slides of a layout show the
same CSS gradient. Background identity is a hash of decoded pixels, so any
pixel difference prevents sharing, and derivation's modal background never
reaches more than one slide.

## Cause (measured 2026-12-09, Chrome on macOS, `--headless=new --disable-gpu`)

- With every slide's content hidden, two slides of one layout still differed in
  30–50% of their pixels, by at most 2 levels per channel. So the difference is
  not content.
- A page of 40 identical 1280×720 boxes with one gradient reproduced it: no two
  positions had the same pixels. A horizontal gradient (whose colour does not
  depend on `y`) differed too, so it is not the gradient's geometry.
- In one capture of the horizontal gradient the rows repeat with period 8,
  except at breaks every 254 device rows. The breaks sit at other rows in the
  capture of the next box (offset by 1440 mod 254). Chrome's software raster
  dithers a gradient with an 8×8 pattern in raster-tile coordinates, and tiles
  repeat at a 254 device-pixel pitch from the origin of the composited layer
  they belong to. All slides were in one document-wide layer, and a slide's
  1440 device rows are not a multiple of 254, so every page met the tile grid
  at another phase.
- Scrolling to the slide before the capture changed nothing; the phase follows
  the document position, not the viewport.
- With `will-change: transform` on each box, all 40 positions were
  pixel-identical. The same held in the real deck's measurement document.

## Fix

`render_pptx_measure_document` adds `.peitho-slide-wrap { will-change:
transform; }`. Every slide wrap becomes its own composited layer, so its tiles
start at the slide's origin and the same paint gives the same pixels on every
page. Nothing compares pixels approximately.

The rule sits on the wrap, not on the slide: the wrap is exactly the canvas and
clips (`overflow: hidden`), so content that overflows a slide cannot move the
layer's origin. Measured with twelve boxes where every other one has a child at
`top: -37px; left: -13px` (transparent text) and every third one a
`visibility: hidden` child at the same place: with the rule on the wrap all
twelve are pixel-identical; with the rule on the slide the boxes with the
transparent-text child differ from the others. The slide already has
`transform: scale(1)`, so the wrap's new stacking context and containing block
change nothing for slide content.

It is in the document's CSS rather than a per-capture style change because it
is a property of how the document is rastered: raster captures and background
captures both get position-independent pixels, and no capture step has to
remember it.

## What changes in the output

- Background pixels change by dither phase (at most 2 levels per channel on
  macOS).
- The layout's background is the modal background of its slides. Before, every
  background of a gradient layout had one vote and the first slide won the tie;
  now the shared image wins. A layout whose first slide carries its own
  decoration therefore gets the plain background, and that slide gets an
  override: layout and slide XML change, not only media.
- Theme colours are derived from the modal background's most frequent pixel,
  which can move by a level with the dither phase or with the modal page.
- Pinned renderer: three goldens changed (`cards-final-2` 28 pixels by at most
  12 levels, `mixed-final-2` 14 by 2, `two-column-final-2` 7 by 1); every other
  golden is byte-identical, including pages with layout text in the background.
  The changed pixels are not gradient dither: they sit on the rounded corners
  and edges of boxes (the two left corners of the embed card, a shape outline,
  two short vertical edges), so edge antialiasing of a few shapes also changes
  with the per-slide layer. Cause not isolated; `outside_ink_delta` is
  unchanged for all three pages.
- Not measured: Chrome may refuse LCD text antialiasing in a layer with
  `will-change: transform`. Where the opaque page draws LCD text (GitHub's
  Linux runner, see the fragment-fallback record), text that stays in a
  background image may now be greyscale, as text in raster pictures already
  is. The pinned renderer shows no such change.

The XML shapes are not new: themes with a flat background already shared the
layout's background. Only `crates/peitho-core/src/render.rs` changes, which the
PowerPoint acceptance hash does not cover; the full checklist was deliberately
not rerun. The 126-page result was opened in PowerPoint for Mac (no repair
dialog, slides looked at in the window), and the pinned-renderer goldens are
regenerated.

## Tests

- `export_pptx_shares_one_gradient_background_between_slides_of_one_layout`
  (real Chrome): six slides of one gradient layout export exactly one PNG.
  Without the rule it exports six.
- The measurement-document unit test asserts the rule; the document fixture is
  regenerated.

## Measured on the 126-page deck

| | before | after |
|---|---|---|
| `.pptx` size | 92.6 MB | 30.1 MB |
| distinct background images (PNG bytes before zip compression) | 126 (94.1 MB) | 34 (27.9 MB) |
| PNG/JPEG media parts | 156 | 64 |
| export time | 45.1 s | 40.7 s |

The backgrounds that still differ show real per-slide decoration (code boxes,
figures) that stays in the background image.

## Other captures and memory (126-page deck, before versus after)

- Chrome's peak resident memory (sum over its processes, sampled every 0.5 s):
  1578 MiB before, 1579 MiB after.
- Slide, layout, master, notes and theme XML are identical apart from the
  background references, so no measured text or geometry value changed. One
  slide's raster extent differs, and it also differs between two runs of the
  same build (see below).
- Raster pictures: 23 of 31 differ in pixels, each in at most 0.1% of its
  pixels, at antialiased edges; 6 are identical. Two runs of one build give
  identical pixels for these 29, so the difference is the per-slide layer, not
  noise. This matches the pinned renderer's three changed goldens.
- Two rasters (on two slides) differ between two runs of the same build, before
  and after alike, one of them by a pixel of trimmed extent. Not caused by
  this change; cause not looked at.

## Not done

Skipping the screenshot of a background that will turn out identical: equality
is only known from the pixels, so the capture cannot be skipped without a
second, predictive notion of identity. Tracked in Issue #879.
