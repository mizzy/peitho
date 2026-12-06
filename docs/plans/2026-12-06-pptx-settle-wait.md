# PPTX export: wait for the page to settle before measuring (Issue #809)

Date: 2026-12-06. Follow-up to `docs/plans/2026-12-05-pptx-fragment-fallback.md`.

## Problem

`peitho export pptx` measured the page as soon as the document had loaded and
fonts and images were ready. A layout script that changes the slide later
moved content after measurement, and the capture guard failed the export.
`examples/vue` could not be exported: its layouts import libraries from a CDN
and mount when a promise resolves.

## Author decisions

1. (2026-12-05) Before measuring, wait until the document has settled: no DOM
   change for a quiet period of 0.5 s. Layout authors do nothing. If the page
   still moves afterwards the capture guard fails the export, as before.
   Rejected: a readiness signal that layout scripts must send; keeping the
   error and documenting it.
2. (2026-12-06) Also wait for the network to go idle first. Measured: DOM
   quiet alone could not export `examples/vue` — the `types` layout fetches
   type definitions from a CDN for seconds and only then writes the DOM, so
   the DOM is quiet while the page is still working. Cost: about one second
   per export. A network that does not go idle within 20 s is a `note:` and
   the export proceeds.

## Design

- **Network idle (CLI, pptx path only).** The CDP `Network` domain is enabled
  before navigation. The client feeds `requestWillBeSent`, `loadingFinished`
  and `loadingFailed` into one in-flight tracker; `WebSocket`, `EventSource`
  and `Media` requests and `data:`/`blob:` URLs are ignored (a video
  background keeps loading). Idle means nothing in flight and no request event
  for the quiet period. Enabling returns the handle the wait needs, and the
  wait returns the token (`SettledPptx`) the measurement call consumes, so
  measuring an unsettled page does not compile. Other exports never enable tracking and behave as before.
- **Not idle is not an error.** After 20 s the export continues and reports a
  typed diagnostic through `PptxOutput.diagnostics` (the single stream), as
  core's `PreMeasurementDiagnostic` (the only value the CLI can add), with
  up to three in-flight URLs stripped of userinfo, query and fragment; if the
  export fails later the same fact is one help line. A page may poll forever;
  the capture guard is the authority on movement.
- **DOM quiet (page, measurement entry point).** After document load, one loop
  waits for fonts and images, then for a quiet period observed by a
  document-wide `MutationObserver`, then rechecks resources; new work means
  another quiet period. Images found late are made eager without counting as a
  change. Resources keep their full budget and their own errors; only observed
  mutations can produce `PptxPageUnsettledError`, which reports how many
  changes were seen, over how long, and the last changed element. The quiet period is extra time after readiness. The observer and
  timers are released on every path.
- **One constant.** Rust owns the quiet period and passes `quietPeriodMs` to
  the page next to `timeoutMs`.
- **Typed error.** `PptxPageUnsettledError` is an Error subclass; the pptx
  path maps CDP's `exception.className` to the help for a page that was still changing when its budget ended.
- **Deadlines.** Network wait: 20 s under a fresh operation deadline. Page:
  20 s document load + 20 s resources and changes + 0.5 s quiet = 40.5 s,
  below the 60 s CDP deadline (compile-time assertion).
- **Error reporting waits for Chrome's stderr with a bound.** A failed export
  used to drain stderr for 0.5 s and then join the reader without a bound
  (the join fixed #430: under load the drain alone lost Chrome's stderr).
  Processes Chrome leaves behind keep that pipe open, so the join cost a
  never-settling page about 21 s (measured: 46 s to fail, 25 s without the
  join). Both are replaced by one wait for the reader's EOF bounded at 3 s:
  it returns at once when EOF arrives and gives up at the bound. This applies
  to PDF and OG errors too.
- **Empty framed slot.** A page whose slot has a frame and nothing to place no
  longer needs a layout placeholder (`slot_geometry`). `examples/vue` reached
  it with a slot that is a picture on every filled step and empty at step 0;
  main fails the same way for a math-only slot inside a reveal in steps mode.

## Verification

- vitest with fake timers for the page loop, including interval,
  animation-frame and promise-driven layouts that never settle; Rust unit
  tests for the tracker and the wait with injected time.
- Real Chrome (`crates/peitho/tests/export_pptx.rs`): a delayed dynamic
  import; a local HTTP response delayed by 2 s followed by a DOM write (fails
  without the network wait); a request that is never answered (one note,
  stripped URL); an interval layout that never settles (located error with
  help, bounded time); the last two combined (both help lines once).
- `examples/vue` exports and opens in PowerPoint.

## Known limits

- A layout that mutates the document at least every 0.5 s (a clock, an
  animation loop writing `style`) cannot be exported.
- Requests of workers or cross-origin frames are not tracked.
- Decks whose background animates (`live-showcase`, `video-background`) are
  captured about a second later than before, so their background image
  differs from an earlier export.
