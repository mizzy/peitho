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

Follow the private measurement contract in [CLAUDE.md](../../CLAUDE.md).
This replaces the lazy creation and empty layer exceptions in the
[persistent-sheet design](2026-12-08-pptx-capture-persistent-sheet.md).

- Rust emits an empty `@layer peitho-export-capture` in a static style element
  marked `data-peitho-export-capture`, before theme CSS and layout scripts.
  Only private measurement HTML changes.
- Measurement state owns the adopted sheet from measurement start. Missing,
  duplicate or malformed elements fail with a specific error before any
  geometry read. Capture has no style element creation or removal path and
  no lazy sheet accessor.
- Guard the node, text, attributes, layer and ordered active rules by identity
  and recorded `cssText`. Record the next sibling at adoption and guard it
  continuously, including when the layer is empty.
- Insert transient groups at index zero, preserving newer groups first and
  each group's internal order. Rollback/removal affects only the transient
  group's rules and never removes the static element.

Issue #887's document-wide animation pin is removed pending an author decision:
pinning an entrance animation at zero opacity hid text that v1.53.0 exported.
Transitions also return to their behavior before that change: suppression is
scoped to synchronous probes and capture paint mutations, including restore,
through the existing transient rules and inline styles. The static layer has no
permanent declarations, and authored animations remain unchanged.

## Implementation and verification

1. Add failing Vitest adoption and startup validation cases, and assert that
   head style elements stay identical. Use one helper to copy the static element from the
   Rust-generated document fixture. Adapt persistence, rollback and tampering
   cases, including empty-layer and next-sibling guards.
2. Adopt the static sheet in shared measurement state and remove lazy creation.
   Test transient order, cleanup and guards against foreign rules.
3. Add a Rust test for exactly one attributed static element, its first-layer
   placement and initially empty layer. Rebuild the bundle, regenerate the fixture
   with its gate command and update CLAUDE's Issue #869 rule.
4. Run both crate suites, both clippy gates, formatting, Vitest and TypeScript.
   Leave attestation records, hashes and goldens unchanged. Package emitters
   and wire types remain unchanged; animation-dependent measurements return to
   the behavior before #887. The host verifies Linux Chromium and the resulting
   packages. Do not launch Chrome or Docker here.

## Verification results

These results record the original #859 implementation, before #887 was removed.

- TDD confirmed failures before implementation for startup adoption, missing
  or malformed markup, late creation, foreign-rule edits and Rust emission.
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
