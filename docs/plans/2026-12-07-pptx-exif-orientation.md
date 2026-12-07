# PPTX export: images with an EXIF orientation (Issue #821)

Date: 2026-12-07

## Problem (measured)

Found in the manual PowerPoint acceptance of Issue #788, PowerPoint for Mac 16.115.3, macOS 15.7.9.

- A JPEG stored as 150×300 pixels with EXIF Orientation 6 is drawn upright (300×150) by Chrome, so the slide, the PDF and the measured picture rect are landscape.
- `peitho export pptx` embedded the JPEG bytes at that rect. PowerPoint ignores the orientation tag of an embedded picture and stretched the stored portrait pixels into the landscape frame: rotated by 90° and distorted, with no note.
- Chrome also applies the tag from a PNG `eXIf` chunk that precedes `IDAT` (measured in headless Chrome), so PNG has the same defect. An `eXIf` chunk after `IDAT` is not applied (measured).
- Chrome does not apply Orientation 0 or an Orientation tag of type LONG (measured): those images are drawn as stored and stay native.

## Decision

An image whose stored pixels are not what the browser draws goes through the existing capture path — the same one SVG and WebP use — and becomes a PNG picture of what Chrome drew, with a `note:` naming the reason. Writing the rotation as DrawingML `rot`/`flipH`/`flipV` would keep the original file, but crops and placeholder geometry would have to be mapped through the transform; it is not needed for a correct picture and is not done.

## Shape of the fix

- The orientation is a property of the bytes, and native-versus-capture is decided once (`pptx_kind`, reached only through `measurement_content_kind`, which rendering, capture planning and validation share). So the fact is computed where the bytes are already read: `ResolvedImagePath` is constructed from the bytes, derives the content hash itself, and stores a typed orientation. A resolved image cannot exist in production code without the fact, and the hash and the fact cannot come from different buffers. An empty file is still a valid asset (it has no orientation); rejecting it there broke ordinary builds in review and was removed.
- The classifier's result carries the reason, so "capture without a reason" cannot be built for a PNG or JPEG.
- Two reasons: a real orientation 2–8, and orientation metadata that could not be decided (truncated or malformed EXIF, and shapes not measured: values above 8, count other than 1, an orientation only in the Exif sub-IFD). The second is deliberately conservative: a needless capture costs a PNG picture, a wrong "native" ships a rotated one.
- Nothing outside the pptx measurement document changes: the path a `ResolvedImagePath` yields (`assets/<hash>-<basename>`) is unchanged, so manifest, slide HTML, PDF and `dist/` bytes are identical.

## Verification

- Parser unit tests over hand-built headers (both byte orders, APP1 after other segments, camera-style JFIF + Exif, truncated input, each orientation) and the measured fixture files.
- `export_pptx_exif_images_match_chrome_pixels` (real Chrome): an oriented JPEG and an oriented PNG each yield one PNG media part whose pixels are what Chrome drew, no original bytes, and the note; the images Chrome draws as stored (no tag, Orientation 0, LONG-typed tag, `eXIf` after `IDAT`) stay byte-identical with a portrait frame, so a change in Chrome's behaviour fails the test.
- PowerPoint for Mac, by eye: the fixed export of the Orientation-6 JPEG shows the same picture as Chrome.
