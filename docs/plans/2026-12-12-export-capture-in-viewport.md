# Export screenshots inside the viewport

## Problem and measurements

[Issue #917](https://github.com/mizzy/peitho/issues/917) records white, unpainted
Chrome raster tiles in editable PowerPoint and Keynote backgrounds. The export
viewport is one canvas; later pages were captured outside it with
`captureBeyondViewport`. Measurements used Chrome 159.0.8154.58 on macOS and a
four-page pictures deck. Every damaged package had an incorrect background.
The tables below report the issue's measurements, not results from this change's
regression test.

| Binary or capture mode | Exports | Damaged |
| --- | ---: | ---: |
| Debug build of main (44082b1) | 8 | 7 |
| Optimized build of the same sources | 12 | 0 |
| Released 1.53.1 | 20 | 0 |
| Released 1.53.1, eight parallel exports | 32 | 0 |
| Debug, one default capture per background | 8 | 4 |

Throwaway instrumentation in the optimized build isolated the timing:

| Delay | Position | Exports | Damaged |
| --- | --- | ---: | ---: |
| 1500 ms | Before background preparation | 6 | 0 |
| 1500 ms | After preparation, before probe | 6 | 0 |
| 5 ms | Between probe and default screenshot | 10 | 0 |
| 10 ms | Between probe and default screenshot | 10 | 4 |
| 30 ms | Between probe and default screenshot | 10 | 5 |
| 100 ms | Between probe and default screenshot | 10 | 7 |
| 300 ms | Between probe and default screenshot | 8 | 5 |
| 4000 ms | Between probe and default screenshot | 8 | 2 |

Issue #917 also reports a throwaway experiment that scrolled into the viewport,
captured without that parameter, and restored scroll:

| Binary | Exports | Damaged |
| --- | ---: | ---: |
| Optimized, 300 ms between probe and default | 12 | 0 |
| Optimized, no added delay | 6 | 0 |
| Debug | 12 | 0 |
| Same debug build without scrolling | 8 | 8 |

In that experiment, the 30 exports with scrolling produced the same correct
package hash. Leaving scroll changed caused the next geometry guard to reject
the document with
"capture changed measured layout".

## Decision and capture seam

`CdpClient::capture_in_viewport` in [the CDP export executor](../../crates/peitho/src/cdp/export_measure.rs)
captures a clip inside the viewport. Its scroll evaluation saves the previous
offsets, scrolls to the floored clip origins, and returns the actual scroll
offsets and the root element's `clientWidth`/`clientHeight`, excluding scrollbar
space. Both the scroll and restore use
`window.scrollTo({left, top, behavior: 'instant'})` so a document's smooth-scroll
CSS cannot defer the readback or restoration. Rust checks that the whole
document-coordinate clip fits the returned viewport before requesting a PNG.
Clamping at the document end is allowed only when the clip still fits. Failure is
loud and receives the capture operation's existing location; there is no fallback
or partial capture.

Raster, fast background probe, and default background screenshots all use this
method, as do export-document test helpers. The request type loses the
beyond-viewport option; the raw screenshot method becomes private. OG request
parameters stay byte-identical. Scroll is restored on success and failure before
the next page-side operation, under the existing cleanup/deadline convention.
Measurement, planning, page-side runtime, composited layers, scrollbar CSS, and
probe-then-capture logic stay unchanged.

## Limits and known consequence

The timing dependence and tile-shaped damage are measured. Chromium's internal
tile eviction, prioritization, and screenshot synchronization behavior have not
been established. Scrolling is the selected fix, not evidence of a particular
internal cause.

Measurement happens at scroll zero. During a screenshot the document is now
scrolled, so scroll/view-timeline animations and layout-script scroll listeners
can observe a different state; the same holds for `background-attachment: fixed`, `position: sticky` and `IntersectionObserver`-driven scripts. This change does not handle those reactions. The
existing capture geometry guard still catches movement.

A slide whose rect is displaced inside its wrap no longer fits the scrolled
viewport and fails with the containment error, where the old request captured
shifted pixels. Measured with the pictures fixture and one added rule:
`.peitho-slide { margin-left: 10px }` fails on the first page; `.peitho-slide
{ position: relative; top: 10px }` fails only on the last page (scroll clamps
at the document end); released 1.53.2 exported both. `html { overflow: clip }`
still exports with both binaries, because `scrollTo` still moves the document.
No theme, layout or example in the repository displaces a slide. Author
decision 2026-12-12: a clip that does not fit stays an error, with theme help
about slide placement, document scrolling and root scrollbars; there is no
fallback.

## Test strategy

Write failing fake-CDP tests before implementation. Pin scroll, viewport
containment, unchanged document-coordinate clip, screenshot without
`captureBeyondViewport`, and restoration, including screenshot failure and
containment rejection without any screenshot. Preserve OG parameter tests and
update executor command sequences.

The ignored host-Chrome regression uses the four-page pictures fixture and its
local image, layout, and theme dependencies. Each session asserts that at least
two measured pages contain raster content, then captures every raster in the
capture plan's order before preparing any background. The shared inspection
helper runs the executor's sequence: raster isolation, transparent background
override, capture through the viewport seam, raster restoration, and background
override reset. Each page's background is then prepared once, captured with the
fast encoder, left unchanged for a test-owned 300 ms delay, and captured with the
default encoder through the same seam.

Repeat the entire sequence in five fresh Chrome sessions and measurement
documents because background preparation is terminal. Collect decoded-pixel
hash mismatches across all twenty pairs, print the pair and mismatch counts,
and assert there are none. The plain-slide variant did not distinguish the old
and new capture in review runs; raster capture must precede the background test.

Measured 2026-12-12 on macOS with Chrome 159.0.8154.58, 20 capture pairs per
run (5 sessions of 4 pages):

| Capture | Runs | Mismatching pairs per run |
|---|---|---|
| this seam | 1 | 0 |
| old beyond-viewport request, no scroll (temporary edit, not committed) | 2 | 3 and 4 |

Every mismatch was on a page with a raster fragment (`exif-jpeg`, `exif-png`).
An earlier version of the test used 12 plain slides without raster fragments:
it showed no mismatch in 3 runs of 12 pairs with the old request, so it could
not detect the defect and was replaced. In one old-request session the first
capture of a pair also differed from the first capture of the same page in
other sessions, so pair equality alone can miss a pair that is damaged twice;
the whole-export measurements in Issue #917 cover that (30 of 30 packages had
the known-good hash with the scroll method). Whether the defect reproduces in
Linux Chrome was not measured; there the test guards the seam's behaviour.

Run the workspace, clippy, formatting, and both host export matrices. Leave both
acceptance source hashes unchanged for the separate PowerPoint and Keynote
checklist reruns.

## Measured after the change (2026-12-12, macOS, Chrome 159.0.8154.58)

Optimized builds: released 1.53.2 ("before") against this branch ("after").

The released build is affected too. `examples/peitho-tour` exported to pptx:

| Binary | Exports | Packages with another hash |
|---|---:|---:|
| released 1.53.2 | 15 | 2 |
| this branch | 15 | 0 |

In one damaged 1.53.2 package the odd background belonged to the `pillars`
slide, which has no raster fragment, and differed from the shared background
in an 812 × 169 device-pixel area starting at device row 1271 (five tiles of
254 plus one). So the earlier reading "only pages that went through the raster
path" describes the pictures deck, not a rule.

Output bytes: for `image-showcase`, `code-emphasis`, `math`, `footnotes`,
`incremental-reveal` (pptx and keyx) and `peitho-tour` (keyx, and pptx apart
from the damaged 1.53.2 runs above), the packages of both binaries have the
same SHA-256 in every run. A 126-page real deck differs from run to run in
both binaries in the same three parts (one slide and two raster pictures whose
trimmed size varies by a few pixels); that variation is older than this change
and is not addressed here. Its other 381 parts are identical between the two
binaries.

Export time, two alternating runs each (seconds, pptx / keyx):

| Deck | before | after |
|---|---|---|
| 126-page real deck | 27.9, 27.4 / 27.4, 27.0 | 27.2, 26.6 / 26.7, 26.4 |
| peitho-tour | 6.1, 6.1 / 6.1, 6.0 | 5.9, 6.1 / 5.9, 5.9 |
| image-showcase | 2.0, 1.9 / 1.9, 1.9 | 2.0, 2.0 / 2.0, 1.9 |
| code-emphasis | 3.3, 3.3 / 3.3, 3.3 | 3.4, 3.3 / 3.4, 3.3 |

No slowdown was measured.
