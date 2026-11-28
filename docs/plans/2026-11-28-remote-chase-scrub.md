# Remote chase-bar scrubbing

Date: 2026-11-28

## Goal

On the phone remote (`/remote`), the presenter can drag a finger along the
tortoise-and-hare chase bar to jump to another slide.

## Author decisions (2026-11-28)

- **Commit on release.** While the finger is down nothing is posted to
  `/sync`; the slides window and presenter do not move. Only the remote itself
  shows the candidate: the preview pane, title, counter, and the rabbit follow
  the finger. Lifting the finger posts the target once. `pointercancel`
  (for example an OS gesture taking over) restores the current slide and posts
  nothing.
- **Land at step 0**, like every other direct jump.
- **Skipped slides are never a target.** The rabbit's position already excludes
  skipped slides (`skipnav.ts` `slideProgress`), so the drag maps through the
  exact inverse of that function.

## Design

- `skipnav.ts` gains `indexAtProgress(slides, ratio)`, the inverse of
  `slideProgress`: round `ratio * (presentedCount - 1)` and return that
  non-skipped slide's index (`null` only when every slide is skipped). It lives
  beside `slideProgress` so the marker and the drag cannot drift apart; a
  property test pins `indexAtProgress(slideProgress(i)) === i` for every
  non-skipped `i`.
- Event contract (§16): `installRemoteControls` handles pointer events on the
  chase row and only emits `peitho:scrub` with
  `{ phase: "move" | "commit" | "cancel", ratio }` (`ratio` in `[0, 1]` from
  the row's bounding box). The controller owns the transition: on `move` it
  stores a scrub position and re-renders; on `commit` it dispatches
  `peitho:navigate` with an absolute `{ to: { index, step: 0 } }`; on `cancel`
  it clears the scrub position.
- `installRemoteSyncBridge`'s `peitho:navigate` handler accepts an absolute
  `{ index, step }` target in addition to `"next"` / `"prev"`, clamps it with
  the existing `clampRemotePosition`, and posts it like any other target.
- A release on the current slide posts nothing, so it never resets that
  slide's reveal step.
- Scrubbing is ignored unless the remote is active (synced and not ended).
- Rendering: the "displayed" position (scrub position when present, otherwise
  the synced position) drives the preview, title, counter, and rabbit; notes,
  section line, pace delta, and buttons keep the synced position. The
  container carries `data-peitho-scrubbing="true"` while dragging so the
  counter is highlighted and the rabbit's transition is disabled (it tracks
  the finger without lag).
- Touch target: the chase row gets `touch-action: none` (no scroll or
  browser gesture steals the drag) and a transparent `::before` that extends
  the hit area 12px above and below the row (the column gap), so the 6px
  slide-only track is still reachable with a finger.

## Tests

- `skipnav.test.ts`: `indexAtProgress` edge cases and the inverse property.
- `remote.test.ts`: move updates preview/title/counter without posting;
  commit posts `{index, step: 0}` once; cancel posts nothing and restores;
  release on the current slide posts nothing; skipped slides are skipped;
  scrubbing is ignored before sync and after end.
- `render.rs`: CSS assertions for the new rules.
- E2E: Playwright with a mobile viewport against `peitho present --no-open`
  style server, dragging on the chase bar and checking `/sync` state.
