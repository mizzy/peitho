# Static export capture sheet (Issue #859)

## Measured cause

Linux Chromium CDP replays on 2026-12-11 showed stale system-font glyph data
in KaTeX's hidden MathML copy: an `mi` height was 14 instead of 16. The first
dynamic insertion of a style element containing a cascade layer re-resolved
fonts and moved a fraction by one pixel. Lazy capture-sheet creation could
therefore invalidate geometry recorded before the first raster isolation.
Inserting rules into an existing sheet did not trigger this change. Creating
the layered sheet before measurement passed all 25 replays.

## Design

<!-- constrained-by ../../CLAUDE.md -->
<!-- supersedes ./2026-12-08-pptx-capture-persistent-sheet.md#Design -->

Follow the private measurement contract in [CLAUDE.md](../../CLAUDE.md) and
the [animation pin design](2026-12-10-export-pin-animations.md). This replaces
the lazy creation and empty layer exceptions in the
[persistent-sheet design](2026-12-08-pptx-capture-persistent-sheet.md).

- Rust marks its existing animation/transition style with
  `data-peitho-pptx-capture`. It remains the first cascade layer, before theme
  CSS and layout scripts. Only private measurement HTML changes.
- Measurement state owns the adopted sheet from measurement start. Missing,
  duplicate or malformed elements fail with a specific error before any
  geometry read. Capture has no style element creation or removal path and
  no lazy sheet accessor.
- Permanent rules participate in node, text, attribute, layer and ordered
  rule identity/cssText guards. Record the next sibling at adoption and guard
  it continuously: the permanent rules mean the layer is never empty.
- Insert transient groups at index zero, preserving newer groups first and
  each group's internal order. Permanent rules remain last. Animation pause
  has no competing transient declaration; permanent and transient transition
  suppression both specify `none !important`. Rollback/removal affects only
  the transient group's rules and never removes the static element or pin.

## Implementation and verification

1. Add failing Vitest adoption and startup validation cases, and assert that
   head style elements stay identical. Use one helper to copy the static element from the
   Rust-generated document fixture. Adapt persistence, rollback and tampering
   cases, including permanent-rule and next-sibling guards.
2. Adopt the static sheet in shared measurement state and remove lazy creation.
   Test transient order, cleanup and the permanent rule's cascade relation.
3. Add a Rust test for exactly one attributed static element, its first-layer
   placement and preserved pin. Rebuild the bundle, regenerate the fixture
   with its gate command and update CLAUDE's Issue #869 rule.
4. Run both crate suites, both clippy gates, formatting, Vitest and TypeScript.
   Leave attestation records, hashes and goldens unchanged. Package emission,
   measured values and wire types remain unchanged; the host verifies Linux
   Chromium and identical package bytes. Do not launch Chrome or Docker here.

## Verification results

- TDD confirmed failures before implementation for startup adoption, missing
  or malformed markup, late creation, edits to permanent rules and Rust emission.
- Vitest: 2,297 passed across 41 files. TypeScript and both clippy gates passed;
  formatting, fixture regeneration and diff checks passed.
- Core: 1,985 passed, 1 ignored, including all 49 doctests.
- CLI crate, non-ignored run: 1,037 passed, 108 failed, 105 ignored. Failures
  comprise 102 binds denied by the sandbox, four server startup disconnects and
  the two expected attestation hash mismatches. Host reruns are needed.
- Package emitters, frozen measurements, bindings, acceptance records and
  goldens are unchanged. Linux Chromium replay and comparison of package bytes for
  real decks remain host checks; no Chrome or Docker was started here.

Repository references were checked directly; dagayn is unavailable.
