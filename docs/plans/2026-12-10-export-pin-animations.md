# Pin export CSS animations (Issue #887)

Author decision: 2026-12-10. Applies to the shared PPTX/Keynote document.

## Timing and mechanism

Start means animation local time zero, before elapsed wall time, with authored
CSS timing intact. A positive delay stays in the before phase: backwards/both
fill shows the direction's first keyframe, none/forwards shows underlying
style. A negative delay advances by its magnitude, potentially past an
iteration boundary; this authored offset is part of the time-zero state.
Normal/alternate start forwards; reverse/alternate-reverse start backwards.
Duration, iteration count, easing, delay and fill mode are not rewritten.

Choose CSS paused from creation, rather than a later Web Animations seek.
Install an important `animation-play-state: paused` rule for all elements and
their pseudo-elements in the first capture cascade layer, in the measurement
document's head after the early error listeners and before theme CSS and
layout scripts. Disable
transitions at this same document seam; keep capture's existing transition
helper for inline important declarations and reversible probes. Never add or
remove a style element per probe or change the capture geometry guard.

Do not set `animation-delay: 0s`: that erases negative-delay offsets and the
positive-delay fill distinction. A one-shot pause/currentTime=0 on existing
CSSAnimation objects preserves those semantics but misses future animations.
The early persistent rule starts later animations paused too: ordinary
script-applied animation styles, later stylesheets, ::before/::after/::marker,
multiple animations and reveal-step copies/attribute selectors are covered.

This follows [CSS animation timing](https://drafts.csswg.org/css-animations-1/#animation-play-state)
and the [Chrome creation path](https://raw.githubusercontent.com/chromium/chromium/main/third_party/blink/renderer/core/animation/css/css_animations.cc)
(new document-timeline animations inherit time zero and initially paused
animations are paused during creation). Chrome's
[CSSAnimation API](https://raw.githubusercontent.com/chromium/chromium/main/third_party/blink/renderer/core/animation/css/css_animation.cc)
can explicitly override CSS play state; no host measurement is claimed here.
Repository references were checked directly; graph tooling is unavailable.

## Limits

Script-created Web Animations (`element.animate()`), explicit script seeking
or playing CSSAnimation objects, video, GIF/APNG and SVG SMIL are not pinned.
The document rule does not enter script-created shadow roots or iframes;
inline important animation-play-state/shorthand can override it. Scroll/view
timelines are not covered. Ordinary CSS animation timing stays owned by Chrome,
including zero-duration/zero-iteration effects and start events. Scripts that
change layout after measurement still fail the existing guard.

## Verification

1. Failing Vitest cases against the Rust document fixture: pin present before
   layout scripts, first-layer priority, preserved delay/fill/direction,
   pseudo selectors, and persistence for late elements and step changes.
   jsdom verifies CSS installation/cascade inputs, not animation sampling.
2. Ignored Chrome tests in both export suites: build a temporary base-theme
   deck with two slides and a root `glow 12s ease-in-out infinite alternate`
   radial-gradient position animation. Require one shared background resource,
   no per-slide background override, and identical bytes across two exports.
3. Rebuild bundles and regenerate the Rust fixture; run frozen main cases and
   all requested unit/type/Rust/clippy/format gates. Update both guide sections
   and CLAUDE. Real Chrome/app acceptance and Docker visuals require the host;
   leave attestation hashes, testing records and visual goldens untouched.
