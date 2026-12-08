# Persistent PPTX capture stylesheet

## Problem

[Issue #869](https://github.com/mizzy/peitho/issues/869) reports that
[pptxCapture.ts](../../packages/peitho-present/src/pptxCapture.ts) creates and
removes a layered style element for each transition probe and raster capture,
and creates another for each background preparation.

In a measured 126-page deck with 383 `@font-face` rules, each forced layout
after style insertion/removal took 116.6 ms, versus 5.9 ms when adding/removing
the same universal rule inside an existing layer with CSSOM. Export took 119 s;
about 75 s was attributed to these layouts. A connection between the cost and
`@font-face` processing is an unverified inference, not an established cause.

## Design

Follow the private measurement and PPTX invariants in [CLAUDE.md](../../CLAUDE.md).

1. Lazily create one document-owned capture sheet at the existing first-use seam.
   Prepend a style element with exactly `data-peitho-pptx-capture=""` and constant
   text `@layer peitho-pptx-capture {\n}`. Never remove or recreate that element;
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
5. Every geometry check validates connectedness, original parent/next sibling,
   constant text, exact attributes, enabled sheet, and exactly the original
   top-level layer object. Compare the layer's ordered rules by both identity
   and recorded cssText. Retain the existing stylesheet-changed error. Before
   first use, there is no sheet to validate.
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

## Gates for this run

Run in packages/peitho-present: `npm run build && npm test && npm run typecheck`.
Then regenerate the committed measurement fixture from the repository root:

```sh
UPDATE_PPTX_MEASURE_FIXTURE=1 CARGO_TARGET_DIR=/private/tmp/peitho-issue-869-target cargo test -p peitho-core --lib render::tests::pptx_measure_document_fixture_matches_rust_output -- --exact
```

Inspect generated bundle/fixture diffs and confirm unrelated bundles and wire
bindings remain unchanged. Every Cargo command uses that one target directory.
Do not commit or copy the repository. The full repository pre-commit gates
remain in CLAUDE.md; this run does not claim those broader gates passed.
Chrome/export E2E, ignored browser tests, and scripts/pptx-e2e.sh are explicitly
excluded. Do not edit docs/testing/editable-pptx-powerpoint.md or update its hash:
PowerPoint attestation is expected to fail until a human reruns its checklist.

## Known difference

The capture element now stays in head after measurement, including after probe
cleanup and raster restore. Its nextSibling is recorded once at creation rather
than once per style insertion. Temporary rules still leave at the same points.
