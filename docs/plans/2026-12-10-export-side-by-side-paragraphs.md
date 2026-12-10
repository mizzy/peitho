# Export side-by-side paragraphs (Issue #870)

## Measurement and decision

`TextMeasurement.finish` computes each paragraph's space before from its line
top minus the previous paragraph's line bottom. List items in wrapping flex
rows can therefore produce a negative gap, which `validate_measurement`
correctly rejects. The existing line inspection checks individual paragraphs,
not their order. The same gap can occur in blockquotes and list continuations.
Controlled page tests reproduce `-30px` for two `30px` lines at the same top,
and a negative gap even for a `1/64px` overlap.

Classify any negative inter-paragraph gap in `TextMeasurement.inspect`, using
its existing inspected line boxes. Rasterize only that fragment with the new
closed `nonStackedParagraphs` reason, restricted to text IR. Keep zero gaps
native, preserve existing reasons (CSS columns and multi-paragraph table cells), and do not
compare paragraphs from separate table cells. Keep validation strict.

Three frozen synthetic cases (`ordinary-list`, `emphasized-code-flex`, and
`emphasized-code-grid`) have `-30px` gaps and could never pass validation.
Preserve their recorded input/output, but explicitly assert the new raster
classification for that invalid geometry; all other frozen cases must still
match exactly.

## Files and tests

- `packages/peitho-present/src/pptxMeasure.ts` and its Vitest tests: fail first
  for side-by-side/reversed/overlapping paragraphs; cover stacked boundaries,
  independent fragments/cells and existing reasons. Rebuild the bundle and
  regenerate the measurement-document fixture.
- `crates/peitho-core/src/pptx/measure.rs`, `bindings/FragmentRasterReason.ts`,
  and `crates/peitho/src/labels.rs`: add the closed reason, test its validation
  and both diagnostic labels, and regenerate through ts-rs.
- `crates/peitho/tests/export_{pptx,keyx}.rs`: ignored host-Chrome regressions
  sharing a minimal temporary deck built at test time. A deck-adjacent `css/`
  replaces the built-in theme, so copy `themes/base.css` at runtime and add
  only the two-rule `columns.css`. Assert export success, the list fragment's
  fallback note, its picture with the list text as its description, and no
  native list paragraphs. Update `site/content/guide/{cli,layouts}.md`.
- Run core/export tests, host matrices, formatting, Clippy, Vitest, typecheck
  and the pinned visual gate. Export the reported deck with the real binary
  and Chrome in both formats. Leave visual goldens, application attestation
  hashes and acceptance records unchanged for the human checklist.
