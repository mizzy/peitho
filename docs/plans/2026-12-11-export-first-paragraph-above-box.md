# First paragraph above its fragment box

Issue #905: a first line above its fragment box currently emits a negative paragraph gap and fails export validation. Rasterize that fragment with a note explaining that its text starts above its own box. Inline slots retain their existing whole-slot fallback.

## Implementation

1. Add failing page tests for negative first offsets, exact zero and positive offsets, fragment isolation, and inline-slot fallback. Preserve native negative left-margin coverage separately. Add Rust reason, label, and ignored Chrome regressions for both formats.
2. Let the existing text inspection plan determine the native fragment rectangle once. Compare its first line top with that rectangle and reuse the same rectangle for placement and the wire. Add the closed first-paragraph-above-box reason throughout the contract and diagnostics. Keep cell rounding and Rust's negative-gap rejection unchanged.
3. Rebuild the measurement bundle, regenerate bindings and the document fixture, and update the layout guide, CLI guide, contract comment, and per-fragment fallback rule.

## Validation

Run focused regressions before and after implementation, both Rust package suites, both clippy gates, formatting, binding drift review, the presentation package build/tests/typecheck, and the new ignored Chrome tests for both formats. Existing main measurement cases must remain unchanged. Report the two expected attestation failures without changing their records or hashes. Leave all work uncommitted and do not edit visual goldens.
