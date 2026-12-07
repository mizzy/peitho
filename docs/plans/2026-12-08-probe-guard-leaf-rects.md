# Layout guards compare leaf rects, not a range's rect list (Issue #819)

## Symptom

`peitho export pptx` of `examples/peitho-tour` intermittently failed on the Linux runners:

```
MeasurementError: PPTX page markdown step 0 slot code: measurement probe changed layout
```

The same commit passed on rerun. First seen in CI run 47674080372, again on PR #855 (run
47847937618), both in `pptx_tour_collapsed_header_rule_stays_native_on_both_facing_sides`.
This is a defect of the exporter, not of the test: any export of a deck with highlighted code
can hit it.

## Measurement

Not reproduced in a 2-CPU Linux container with Debian's arm64 `chromium` (40 runs).
Reproduced on GitHub's `ubuntu-latest` runners with Google Chrome 158.0.8127.88 by a
throwaway workflow that looped the tour test and printed, when the guard fired, both readings
of every guarded value: 9 failures in 1,421 runs (run 47839558749) and 14 in 1,440 (run
47848395935), about 0.8 %. Failures hit the `code` and `code-2` slots of seven different
slides.

In all 23 failures:

- every guard element's `[top, height]` and the slide's `scrollHeight` were identical before
  and after the probe;
- the set of distinct line `[top, height]` pairs of the guarded range was identical;
- only the *number* of rects returned by `range.getClientRects()` differed (for example 103
  before, 196 after).

The second run also printed the full rects and the rects of every node inside the range. In
all 14 of its failures the rects of every text node were the same multiset in both readings.
The difference came only from the element the range selects, the `<code>` inside
`pre.slot-code` that wraps the highlight `<span>`s: before the probe's relayout Chrome
reported it as one box per line on some lines (`[115, 10436.9, 342.08, 25]`), afterwards as
one rect per descendant text box. One range: 98 text rects in both readings; element rects 5
before, 98 after.

## Root cause

`Range.getClientRects()` returns the border boxes of the elements the range selects plus the
rects of its text nodes. How many rects Chrome reports for a selected inline *container*
depends on its internal inline-box representation (one box fragment per line, or none and one
rect per descendant), and a relayout can change that representation without moving anything.
`guardMeasurementProbes` compared the two rect lists positionally, so a change of
representation looked like a change of layout.

What makes Chrome build box fragments for some lines of the first layout was not determined.
It was never seen with Debian's `chromium`, and the fix does not depend on it.

## Fix

One helper, `rangeContentRects(range)` in `pptxLineBoxes.ts`, returns the client rects of the
leaf nodes a range selects, in document order: the selected part of each text node, and each
element without child nodes (`<br>`, `<img>`, the probes). An element with children
contributes nothing itself; its geometry is its descendants'.

Both before/after comparisons of a range read through it:

- `guardMeasurementProbes` (the slot-frame probe and the line-box probes), still vertical-only
  and exact;
- `recordCaptureGuard` in `pptxCapture.ts`, still both axes and exact. It reads the same
  unstable list across the capture's own relayouts, so it is the same defect even though it
  was not seen failing. Its element guards keep their own `getBoundingClientRect()`.

No comparison was loosened: no tolerance, retry, or catch. A moved, resized, added, or removed
text box still fails, including a re-wrap that keeps the same line tops. What the guards no
longer see is the border box of an element that has children, when that box changes while
none of its text or childless descendants do; the guard elements passed to
`guardMeasurementProbes` and the capture guards' own element rects cover the boxes those
guards are about.

The other `getClientRects()` readers in the exporter take unions, extremes, or per-text-node
rects of a single reading and are unchanged. The exported bytes are unchanged (the guards
only decide between proceeding and failing).

## Tests

`packages/peitho-present/test/pptxContentRects.test.ts`: a container's changing rect count
alone passes both guards; a text rect that moves, resizes, or changes count still fails; a
childless element's rects are still guarded. Two existing tests in `pptxMeasure.test.ts`
needed their rect stubs to answer per-text-node ranges; their assertions are unchanged.
