# PPTX background capture: fast PNG probe (Issue #879)

## Problem and measurements

After [shared background raster origins](./2026-12-09-pptx-shared-backgrounds.md),
only 34 of a real 126-page deck's backgrounds have distinct decoded pixels,
but every page still pays for a default-encoder PNG capture. Measured on
2026-12-09 with Chrome on macOS:

| Capture | Time per capture |
|---|---:|
| Default PNG | 349 ms |
| PNG with `optimizeForSpeed: true` | 188 ms |
| JPEG, quality 1 | 70 ms |
| 4×4 clip | 42 ms |

About 80% of the default capture time is PNG compression rather than painting.
A second default capture of the same prepared page returned byte-identical
PNGs on all three pages tested.

Predicting equality before capturing was measured and rejected. CDP
`LayerTree.snapshotCommandLog` is lossy: gradient A and gradient B produced
the same log (the shader is `{}`); visible text A and visible text B also
produced the same log (text blobs carry no glyphs). Transparent text was still
recorded as `drawTextBlob`. A DOM/computed-style key would need a CSS paint
model whose soundness cannot be established by construction.

## Author decision

The author decided on 2026-12-09 to capture every background with the fast,
lossless PNG encoder and compare the existing exact decoded-pixel hash. Take
a default-encoder capture only for pixels not already stored. Prediction is
not planned; never add a paint-state key. The `.pptx` must remain byte-identical
to capturing every background with the default encoder.

## Design

All changes stay in the CLI executor and its wiring. Core capture types,
planning, wire types and bindings stay unchanged.

1. In `crates/peitho/src/cdp.rs`, add a typed fast PNG encoding choice to
   `PngCaptureRequest`. Only fast requests add `optimizeForSpeed: true`;
   existing constructors keep their exact parameters and compile-fail contracts.
2. In `crates/peitho/src/cdp/pptx.rs`, keep background preparation and clip
   validation, then capture and decode the fast PNG with `PngImage::decode`.
3. Each executor owns a map from `PixelHash` to default-encoded `PngImage`.
   A matching probe returns a clone of the stored image with this page's clip
   and diagnostics. Otherwise capture and decode the default PNG, store it
   under its own pixel hash, and return it. Keying by the stored image's hash
   prevents an animation between probe and capture from misidentifying later
   pages. Fast PNG bytes never enter the returned value.
4. Raster captures and font probes keep their existing requests and behavior.

Reuse happens only when a lossless capture of this page has exactly the pixels
of the stored image. The package is then byte-identical to capturing every page
with the default encoder if that encoder gives equal bytes for equal pixels on
different pages. That is measured, not guaranteed by Chrome: the byte
comparison of whole packages under "Measured" is the evidence (a second capture
of one prepared page only shows it for one page). If it ever failed, a reused
page would carry different bytes with exactly the same pixels.

One background operation is now a preparation and up to two screenshots under
the one per-operation deadline.

## Verification switch

Read `PEITHO_PPTX_CAPTURE_EVERY_BACKGROUND` once in the shared CLI export wiring,
outside the executor, and parse it into `BackgroundCaptureMode`. Only `1`
selects `CaptureEvery`: one default screenshot per background, with no probe.
Unset, empty and all other values select `ProbeThenCapture`. The shared capture
API receives the mode explicitly, so another export using this wiring receives
the same choice; this branch has no Keynote CLI export path. This is a
verification aid, with no CLI flag or site documentation.

## Tests

- Scripted CDP: identical pixels reuse the first page's default bytes with
  each page's own clip and diagnostics; new pixels are captured with the
  default encoder; a page whose probe and default capture differ is stored
  under the default capture's pixels only; `CaptureEvery` issues one default
  screenshot per page and no fast request.
- Real Chrome: `export_pptx_background_probe_is_byte_identical_to_capture_every`
  exports a six-slide gradient deck in both modes and compares the files.

## Measured (2026-12-09, release build, Chrome on macOS)

The real 126-page deck, two runs per mode:

| | Capture every background | Fast probe |
|---|---:|---:|
| Export, wall clock | 41.2 s, 40.0 s | 33.5 s, 33.0 s |
| All capture operations (fonts, rasters, backgrounds) | 35.1 s, 34.7 s | 27.6 s, 27.7 s |
| Background screenshots | 32.3 s, 31.9 s (126 default) | 24.8 s, 24.8 s |
| of which fast probes | none | 15.6 s (126, 124 ms each) |
| of which default captures | 32.1 s (126, 255 ms each) | 9.2 s (34, 271 ms each) |

92 default captures are skipped. The gain is smaller than the capture-time
table above suggests because the fast encoder still costs about half of a
default capture.

Byte comparison of the `.pptx` written in the two modes:

- 20 of the 23 `examples/` decks are byte-identical.
- The real deck differs in five entries (four media parts and one slide's
  XML), and the same five differ between two runs of one mode: two raster
  pictures drawn by a layout script that uses `Math.random` (one changes its
  trimmed extent, hence the slide XML), and two backgrounds that move (one
  is an animated gradient; the cause of the other was not looked at). Every
  other entry is byte-identical.
- `examples/video-background` and `examples/vue` differ in entries that also
  differ between two runs of one mode (causes not looked at; the decks hold a
  video and content mounted from a CDN).
- `examples/live-showcase` differs in the cover's background, a canvas
  redrawn on every `requestAnimationFrame`. Six capture-every runs gave three
  different images and five probe runs gave three, so it varies in both modes.

## Moving backgrounds

A background that changes over time (a running animation, a video, a canvas
redrawn per frame) is captured as a still in both modes. In probe mode that
still is taken one screenshot later than in capture-every mode, so it is
another frame of the same motion. The stored image is keyed by its own pixels,
so a moving page never makes a later page reuse pixels it does not have; a
moving page simply pays for both captures.
