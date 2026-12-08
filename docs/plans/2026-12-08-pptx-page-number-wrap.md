# PPTX page number: do not let PowerPoint re-wrap a one-line number (Issue #862)

## Symptom

A deck exported with `peitho export pptx` shows its page number on two lines
in PowerPoint (`12 /` above `15`) although Chrome draws it on one line.
Reported by @tokuhirom with a theme whose page-number pseudo-element has no
`width`. The built-in `themes/base.css` has the same shape (`right: 24px`,
no `width`), so the default theme is affected too.

## Measured

Deck: 15 slides, `page_numbers: current_of_total`, the built-in theme rule.

- The page reports the pseudo-element's content box. Without a `width` an
  absolutely positioned box is shrink-to-fit, so the box is exactly as wide
  as the text Chrome drew: slide 12 is written as
  `<a:ext cx="598587" cy="200025"/>` (62.8 px for `12 / 15` at 18 px).
- Every page-number shape, on slides and on the layout placeholder, is
  written with `<a:bodyPr wrap="square" ...>`.
- PowerPoint for Mac 16.115.3, same package with the number box narrowed to
  300000 EMU and a visible outline (2026-12-08):
  - `wrap="square"`: the number breaks into `1 /` and `15`.
  - `wrap="none"`, `algn="l"`: one line, starts at the box's left edge and
    runs past its right edge.
  - `wrap="none"`, `algn="r"`: one line, ends at the box's right edge and
    runs past its left edge.
  - `wrap="none"`, `algn="ctr"`: one line, centred on the box.

## Root cause

Whether the page number wraps is decided twice. Chrome decided it at
measurement (one line), but that fact is not on the wire. The package then
asks PowerPoint to wrap the text again inside a box that has no room to
spare, so any difference in glyph advances (a substituted font, a missing
bold face, different shaping; see also #817) moves the last word to a second
line. The slide text path met the same class of problem and solved it by
carrying `softWrapped`; the page number never got that field.

The reporter's four proposals, against this cause:

1. Always `wrap="none"`: right for a one-line number, but it would also
   unwrap a number that Chrome did wrap, silently. Not taken as stated.
2. Mirror `white-space: nowrap`: looks for a cause in CSS instead of
   measuring the result; a number without that declaration is still one line.
3. Add a margin to the width: a guess, and it moves right-aligned text.
4. A `note:` when the room is small: reports the defect instead of removing
   it.

## Fix

Measure whether the page number is soft-wrapped and write what was measured.

- **Page** (`pptxMeasure.ts`, `pageNumber()`): `softWrapped` is true when the
  text, laid out without soft wraps, is wider than the content box by more
  than the shared 1/64 px tolerance. That width is read from the same
  pseudo-element under a temporary rule in capture's first cascade layer
  (`text-wrap-mode: nowrap`, `width: max-content`, no min/max width), inside
  the existing transition-suppressed synchronous probe, and compared after
  the same border-box correction the content width uses. `text-wrap-mode`
  changes wrapping only; `white-space: nowrap` would also collapse spaces and
  under-measure a `pre-wrap` number. A shrink-to-fit box that did not wrap
  has exactly its max-content width; a box that wrapped is narrower than it.
  When the theme's own computed wrap mode forbids soft wraps
  (`white-space: nowrap` or `pre`), the number cannot be soft-wrapped: the
  value is false and no probe runs.
- **Wire**: `MeasuredPageNumber.softWrapped: bool` (required; bindings
  regenerated).
- **Derivation**: each page's number carries a `BodyWrap::{Square, NoWrap}`
  (`NoWrap` when not soft-wrapped). The layout's `sldNum` placeholder takes the
  mode over its voting pages through the existing generic mode function, so
  a slide added in PowerPoint from that layout behaves like the deck's.
- **Emission**: `page_number_xml` (slide) and the `sldNum` placeholder
  (layout) write `wrap="none"` or `wrap="square"` from that value. The slide
  always writes its own `a:bodyPr`, so no override comparison is needed.
  Geometry, alignment and style are unchanged.

A number that Chrome wrapped keeps `wrap="square"` and today's behaviour.

## Not changed, and known limits

- The box is not widened and the alignment is still the measured
  `text-align`. With `wrap="none"` the text starts at the edge its alignment
  anchors (measured above), so a left-aligned number in a box that CSS
  anchors on the right (`right: 24px`, the built-in theme) grows to the
  right by PowerPoint's advance difference, as left-aligned slide text
  already does. Following the CSS anchor edge is not part of this change.
- Body text can also overflow when PowerPoint breaks lines elsewhere than
  Chrome. That is a different input (wrapped paragraphs), not covered here.
- One unbreakable line that overflows its box in a theme that allows
  wrapping (`12/15` without spaces in a 20 px box) is also reported as
  soft-wrapped and keeps `wrap="square"`, which is today's output. Not
  measured in PowerPoint.
- Inference, not measured: an author `!important` rule in an earlier cascade
  layer than capture's cannot exist (capture's layer is prepended), so the
  probe rule is expected to win; no theme with layered `!important` width on
  the page number was tested.

## Tests

- `pptxMeasure.test.ts`: `softWrapped` false for a box as wide as the
  unwrapped text (content-box and border-box), true when the unwrapped width
  is larger, tolerance boundary, the probe rule is removed and the attribute
  and computed styles are restored.
- Rust unit tests: wire deserialisation requires the field; derivation maps
  it to `BodyWrap` and votes the layout value; slide and layout XML carry the
  attribute; XSD package tests still pass.
- `export_pptx.rs` (real Chrome, `export_pptx_page_numbers_preserve_chrome_wrapping`;
  all rows pass on macOS Chrome, 2026-12-08): the built-in theme with
  `current_of_total` exports `wrap="none"` on every slide's `sldNum` shape
  and on the layout placeholder, in final mode and with `public_reveal:
  steps`; `width: 20px` (also with `!important`) exports `wrap="square"`;
  `width: 96px; text-align: right; white-space: nowrap` and
  `width: 20px; white-space: nowrap` export `wrap="none"`; a `pre-wrap`
  number with runs of spaces that wraps in 60 px exports `wrap="square"`.
- Gates for exporter sources: host Chrome matrix, pinned-renderer visual
  test (passes with the existing goldens: LibreOffice draws the unwrapped
  number on the same pixels),
  `scripts/pptx-powerpoint-check.sh`, and the manual PowerPoint checklist
  with a new attestation hash. The checklist was run once on 2026-12-08 for
  this change and Issue #838 together (the #838 branch merged in first;
  packages byte-identical with and without it); required check 15 was
  added for the one-line page number.
