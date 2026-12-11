# Pin never-ending export CSS animations (Issue #887)

## Decision

Author decision, 2026-12-11, option 2: in the shared PowerPoint/Keynote
measurement document, pin only CSS animations whose resolved iteration count is
infinite. Finite animations keep their existing behavior, including entrance
animations that finish during the settle wait. This supersedes the unmerged
2026-12-10 export-pin-animations plan; that file is not added here.

## Timing and mechanism

Use the document's browser-resolved animations, including pseudo-elements and
reveal-step copies. Select only CSSAnimation instances on the document's default
timeline (`animation.timeline === doc.timeline`), with resolved current time,
whose effect's computed timing has `iterations === Infinity`; never parse CSS.
Pause and seek each selected animation to `currentTime = 0`, without rewriting CSS timing.
Skip an already paused, non-pending animation at zero; re-pin a restarted or
script-resumed animation on the next check. Transitions and script-created Web
Animations are excluded by their animation class.

Leave scroll/view timelines, every other non-default timeline and null timelines
untouched. Missing effects and unresolved current times are also skipped; the
[pause algorithm](https://www.w3.org/TR/web-animations-1/#pausing-an-animation-section)
can throw for an unresolved, reverse-playing infinite effect. Select these
states out explicitly rather than catching and hiding animation API failures.

The [Web Animations current-time setter](https://www.w3.org/TR/web-animations-1/#setting-the-current-time-of-an-animation)
synchronously completes a pending pause at the requested time. Effect local
time is the animation's current time, and
[active time](https://www.w3.org/TR/web-animations-1/#calculating-the-active-time)
subtracts the authored start delay. Thus pause then seek to zero gives the
sampled state of CSS paused from creation: positive delays remain before the
active interval (fill decides whether a frame paints); negative delays advance
into the animation by their magnitude. Direction, easing, fill and delay stay
authored. This equivalence concerns sampled paint, not prior animation events.

## Shared seam

<!-- constrained-by ../../CLAUDE.md -->

Extend the adopted capture-document guard in
[exportCapture.ts](../../packages/peitho-present/src/exportCapture.ts).
The same guard validates the static sheet and pins infinite animations before
measurement geometry, after asynchronous readiness, around synchronous probes,
and at capture entry and geometry checks. Enumeration refreshes pending CSS, so
class changes and capture mutations that create new animation objects are
covered without tracking individual elements. Future capture entries must use
the existing capture geometry guard and inherit pinning; consumers never pin
animations themselves. No new CSS or style elements are needed, and the static
sheet's identity/text/rule guards remain intact.

## Limits

Slot content whose pinned state has zero opacity exports nothing and gets the
existing hidden-content note. Layout decoration (logos, glow elements and
pseudo-elements) is captured in the background as it appears, even if invisible
or displaced, without a hidden-content note. Moving slot content with `transform`
or cutting it with `clip-path` does not trigger the zero-opacity rule; the usual
geometry and clipping checks still apply. To choose the exported state, make the
animation's first keyframe the state wanted for export, or use a negative
`animation-delay`. Finite animations, including visibility and diagnostics, are
unchanged.

The [document scan](https://drafts.csswg.org/web-animations/#dom-documentorshadowroot-getanimations)
covers only the document's own tree. Animations inside shadow roots, including
roots created by custom elements or layout scripts with `attachShadow()`, are
not pinned; the guard does not walk shadow trees on each
check. Scroll/view, other non-default and null timelines are also excluded.
This policy does not freeze video, animated images, SVG SMIL, script-created Web
Animations or direct script-driven paint updates. Layout movement still fails
the existing guard.

Seeking may dispatch [CSS animation events](https://drafts.csswg.org/css-animations-2/#event-dispatch);
a layout listener's DOM mutations extend the settle wait before measurement
(subject to its existing timeout) and
trip the existing capture guard afterward. Earlier animation events cannot be
undone.

## Verification

1. Add failing Vitest cases at the shared seam: infinite versus finite, mixed
   animations on one element, pseudo-elements, delay preservation, late creation
   during readiness and restarted/resumed animations during capture. Exclude
   scroll/view, other-document and null timelines, missing effects and unresolved
   current times without throwing. Keep the frozen export main cases untouched.
2. Add ignored Chrome tests in both export suites: two animated-background
   slides share one layout resource, have no slide override and export identical
   bytes twice. Its unanimated `background-position` matches the `from` keyframe:
   removing the animation declaration must yield identical background media
   bytes. With `animation-delay: -6s`, the background must differ from zero delay
   and two exports must still be byte-identical. A finite opacity entrance retains
   editable body text and the unanimated deck's diagnostics.
3. Rebuild bundles and regenerate the embedded document fixture as needed. Run
   both crate suites, both clippy gates, formatting, build/Vitest/typecheck,
   drift checks and all four new Chrome tests. Report the expected two
   attestation failures without changing records, hashes or visual goldens.

Repository references were checked directly; dagayn tooling is unavailable.
