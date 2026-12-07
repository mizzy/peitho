# Layout guards skip only an inline container's own box (Issue #819)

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

One helper, `rangeContentRects(range, isInlineContainer)` in `pptxLineBoxes.ts`, returns the
list `range.getClientRects()` returns — the border boxes of the selected elements whose
parent is not selected, plus the selected part of every text node, in document order — minus
the own boxes of selected *inline containers*: HTML elements with computed `display: inline`
and at least one child node that are not replaced or atomic (`<svg>`, `<video>`, `<canvas>`,
`<object>`, form controls and the rest of the exporter's existing `NON_TEXT` list keep their
box). Nothing is added to the list: elements below a skipped container contribute no box,
exactly as elements below any other selected element never did.

That such a container is the unstable part is measured for one case only, the `<code>` inside
`pre.slot-code`. Extending it to every non-replaced inline element with children is an
inference from how inline boxes are reported, not a measurement.

Both before/after comparisons of a range read through the helper:

- `guardMeasurementProbes` (the slot-frame probe and the line-box probes), still vertical-only
  and exact;
- `recordCaptureGuard` in `pptxCapture.ts`, still both axes and exact. It reads the same
  unstable list across the capture's own relayouts, so it is the same defect even though it
  was not seen failing. It decides which elements are inline containers once, when the guard
  is recorded, and the later check reuses that set, so a capture reads no computed style it
  did not read before. Element guards keep their own `getBoundingClientRect()`.

No comparison was loosened: no tolerance, retry, or catch. A moved, resized, added, or removed
text box still fails, including a re-wrap that keeps the same line tops.

What the guards no longer compare is the own box of a selected inline container: the `<code>`
in a `<pre>`, an inline `<em>`, `<a>` or `<code>` that a range selects whole. A change of such
a box is still caught when it moves any text, any other selected element, the guard elements'
own rects, the slide's `scrollHeight`, a table's native frame, or the element source's own
`getBoundingClientRect()`. What is no longer caught is a change of such a box that moves none
of those: its padding or border changing, a `<br>`, `<img>` or inline-block inside it moving
without moving any text, or a container whose only children are comments. The guards are not
stricter anywhere: every rect they compare was in the old list.

Two earlier versions of this fix were dropped in review because they were stricter than the
old list. The first compared every childless element, the second the element children of a
skipped container; either would newly reject a deck with a moving decorative leaf (the
animated bars under the inline `<svg>` of `examples/live-showcase`, a pulsing dot inside an
inline badge).

Not measured, and unchanged by this fix: the guards also compare `getBoundingClientRect()` of
their guard elements, and for an inline slot that element is an inline `<span>`. A bounding
rect is the union of the element's rects, which is the same for both representations as long
as the line's own box and its descendants' boxes share their extent (vertical for the
measurement guard, both axes for the capture guard). All 23 measured
failures had a block `<pre>` as the slot element, so they say nothing about inline guard
elements.

The other `getClientRects()` readers in the exporter take unions, extremes, or per-text-node
rects of a single reading and are unchanged.

Effect on output: for a block slot the guard only decides between proceeding and failing. For
an inline slot a mismatch is not an error: `inspectLineBoxes` turns it into
`inlineProbeRewrap` and the slot is exported as a picture. So the same false positive could,
in principle, have rasterized an inline slot that had not moved; with the fix it stays
native. This was not observed (every measured failure was a block slot), and every package
compared below is byte-identical with and without the fix.

## After the fix

First version (leaf rects only), kept here because these runs were made with it:

- The tour loop on the runners (runs 47861747882 and 47864004418): 0 failures in 2,880 runs.
  At the measured rate about 23 were expected.
- A copy of the tour deck with two more slides (a heading that is only inline code, a heading
  that is only emphasis) and a layout paragraph holding empty `<span>` and `<b>` elements,
  exported 480 times on the runners (run 47872182475): 0 failures, and the same package bytes
  every time.
- Median time per run of the tour test on the runners: 19.2 s before, 14.5 s after (about
  1,400 runs each).

Final version (this record's "Fix"):

- The tour loop on the runners (run 47893631053, Google Chrome 158.0.8127.88): 0 failures in
  1,440 runs. At the measured rate about 12 were expected.
- `examples/live-showcase` (an inline `<svg>` with animated bars in a layout) exported 120
  times each with and without the fix in the same run: 0 failures on both sides. Its package
  bytes vary from run to run on both sides, so they were not compared.
- The 20 packages of `export_pptx_fixture_matrix` exported with and without the fix on one
  machine are byte-identical (`cmp`).
- Host Chrome: all 50 ignored pptx tests pass (12 in the binary, 38 in `export_pptx`). Pinned
  renderer: `pptx_visual_fidelity_and_regression` passes with no golden change.
- Time per run of the tour test: on one Mac, six runs each, 13.8–14.2 s without the fix and
  13.7–14.1 s with it. On the runners the median with the final version was 21.5 s (run
  47893631053), against 19.2 s without the fix and 14.5 s with the first version in earlier
  runs; the first version did more work per node than the final one, so those medians
  mostly show differences between runs, not the cost of the helper.
- Not measured: any deck in which an inline slot hit the false positive; whether a `<ruby>`
  (not `display: inline` in current Chrome), MathML or SVG box can flip representation the
  same way (they keep their own box in the list, as before the fix); and, in real Chrome,
  that the helper with no inline container equals `range.getClientRects()` rect for rect
  (the unit tests compare against a model of that list written in the test).

## Tests

`packages/peitho-present/test/pptxContentRects.test.ts`, against a model of the Range list
written in the test (jsdom has no layout): the helper equals the old list for content without
inline containers (blocks, images, `<br>`, comments, nested blocks, a table, partially
selected blocks, text offsets); an inline container's changing rect count alone passes both
guards and cannot produce `inlineProbeRewrap`; a text rect that moves, resizes, or changes
count still fails; a selected block child's own box is still guarded; elements below a
skipped container or a selected block are not read; `<svg>`, `<video>` and `<canvas>` keep
their box; capture checks read no computed style and keep the recorded decision when
`display` later changes. Two existing tests in `pptxMeasure.test.ts` were adapted: one rect
stub, and the count in "uses one native rect collector" now excludes the guards' own reads.
