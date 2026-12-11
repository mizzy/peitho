# Export content between native glyphs (Issue #904)

## Measured cause

Chrome draws adjacent footnote references as `1,2` using a generated comma.
The export keeps the comma in the background but emits the native run `12`;
the second mark covers the comma. Sized empty link-icon pseudos have the same
problem after the first link in a row. The first icon alone is handled by
the [first-line displacement rule](./2026-12-06-pptx-first-line-displacement.md).

## Decision and implementation

Author decision, 2026-12-11: reuse the fragment raster reason
`unrepresentableInlineContent` and its existing note. No wire or emitter change.
Extend the existing paragraph inspection, using its collected retained boxes
and exported glyphs. A retained box strictly between the DOM-first and DOM-last
exported glyph makes the fragment a picture only if a rect shares a line with
exported ink: use #810's existing strict positive vertical overlap with a
positive-size glyph rect from the same paragraph. A sized blank code-line box
on its own line does not count; a box at the inked end of a wrapped line does.
Rect-less pseudos keep the DOM-position rule even across wraps or beside raised
glyphs, because their line cannot be known. Existing raster reasons are decided
first. A multi-fragment inline slot becomes one whole-slot picture.

Out-of-flow boxes (`position: absolute|fixed`) never count mid-paragraph.
Sibling embedded elements belonging to an exported fragment and joining
whitespace do not count for #904 either. Keep the retained-box collection and
#810's line-edge decisions unchanged, including its sibling embedded boxes;
apply these exclusions only in the #904 predicate. No second DOM walk or new
line model.

For an empty pseudo, prove the exception from computed style: content must be
exactly an empty quoted string; display must be `inline`, or `inline-block`
with zero width, height, min-width and min-height. All four margins, paddings
and border widths must be zero; background color must be transparent;
background image, border image, box shadow, filter and backdrop-filter must
be `none`; outline-style must be `none` or `hidden`. Zero lengths must compute
to `0px`. Other values, including unresolved sizes, count as retained content.
Inline width and height do not apply to an empty non-replaced inline box.
Keep the existing visibility and inline-flow checks and the #810 boundary
rules, including first-line indentation.

The frozen `mid-line-empty-sized-span` case recorded main's uncovered #814
behavior. Issue #904 intentionally changes only that recorded entry to a
fragment raster with this reason, by the author decision of 2026-12-11.
Exported padded code and its empty, unpainted inline pseudo remain native.
Any other frozen-case change stops this work for review.

## Coverage and verification

The retained-content-between-glyphs part of #814 is covered subject to the
existing inline-flow and visibility rules. Known uncovered cases are:

- Floats owned by a block ancestor outside the paragraph's inline context.
- Mid-paragraph `display: block` pseudos that force a line break.
- `visibility: hidden` spacer pseudos that take space but fail the paint check.

Add failing Vitest cases before implementation, then test both real-Chrome
export formats for footnotes and three link icons, including capture ownership
and native title/footnote content. Both formats also test mid-paragraph inline
code with `code::before { content: ""; }` and a zero-width, zero-height
`inline-block` variant. These tests leave minimum sizes at Chrome's defaults
and require native text with no image note. Rebuild the bundle and measurement document
fixture, update the guides, and run the requested Rust and TypeScript gates.
Leave attestation hashes, testing records and visual goldens untouched.
