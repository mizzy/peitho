# Export empty clip paths (Issue #889)

Author decision: 2026-12-10. Applies to the shared PPTX/Keynote measurement page.

## Contract and implementation

Extend the single paint-based hidden decision described in
[fragment fallback](./2026-12-05-pptx-fragment-fallback.md#design).
Resolve each element's clip path on the existing ancestor walk, intersecting
it with that element's effective overflow clip. Clip paths apply to the box's
own decoration and all descendants, including absolute/fixed descendants;
they do not require overflow or membership in the containing-block chain.
Keep the existing top-layer boundary and conservative transform/fragmentation
checks; treat CSS zoom as undecidable too because client rectangles are scaled
while computed offsets are not. Do not intersect unrelated ancestors' nonempty overflow rectangles
or test whether glyphs lie outside a nonempty clipper.

Supported computed shapes on a single HTML box:

- `inset()` with one to four px/percentage offsets, including linear
  `calc()` sums of those units; ignore `round` radii for emptiness.
- `rect()` with four px/percentage/linear-calc edges or `auto`, and `xywh()`
  with four such numeric coordinates/extents; ignore `round` radii.
- `circle()` with a resolved zero radius and `ellipse()` with either
  resolved radius zero. Nonzero curved shapes remain undecidable.
- Default border-box and explicit border/padding/content/margin reference
  boxes, using computed px borders, padding and margins. SVG reference boxes,
  fragmented boxes, unsupported math/units, radius keywords, `polygon()`,
  `path()`, `url()` and all other shapes remain undecidable: visible.

An empty axis means hidden; no tolerance or visually-hidden idiom matching.
Nonempty clip paths retain existing native/raster decisions. Use existing
Hidden wire values and hidden notes, including inline slots. Hidden fragments
have null rectangles; the page retains its usual slot frame and derivation
omits hidden content and its placeholder. No type or emitter changes.
A 1x1 `overflow:hidden` box without a clip path
has a nonempty clip rectangle and remains visible by the existing rule.

Geometry follows [CSS Shapes](https://drafts.csswg.org/css-shapes-1/#supported-basic-shapes)
and [CSS Masking](https://drafts.csswg.org/css-masking-1/#the-clip-path).
Repository references were checked directly; graph tooling is unavailable.

## Verification

1. Add failing Vitest cases for empty/nonempty insets, one-axis emptiness,
   references, undecidable shapes, ancestors and positioned descendants;
   also pin the visible 1x1 overflow-only rule and own-decoration behavior.
2. Add ignored host-Chrome tests for both formats. Build temporary decks
   from the base theme and a copy of title-body-code with a section-title
   heading; require its located hidden note and no title text/placeholder.
3. Implement, rebuild the bundle, regenerate the Rust measurement fixture,
   run unit/type/build/Rust/clippy/format gates, and update both guide rules
   and the binding CLAUDE hidden list. Host Chrome, app acceptance and pinned
   Docker visual checks are left to the host; do not change attestations.
