# Export: a float owned by a block ancestor (Issue #814)

## The input

```css
[data-slide-key="float"] .slot-body blockquote::before { content: "“"; float: left; font-size: 4em; }
```

beside a blockquote paragraph that wraps to three lines. Chrome displaces
every line to the right of the quote mark.

## Measured (2026-12-13, macOS, Chrome 159.0.8154.58)

Three symptoms were reported for released 1.53.3. They have two independent
roots.

### Root A: the first screenshot after a scroll can show unpainted tiles

Symptom: the quote mark is in no part of the package, and the
`generated content remains in the background` note is then false.

- It is intermittent and build-dependent. Five-slide deck with the float on
  the third page, `export pptx`: released 1.53.3 lost the mark in 3 of 10
  runs; a debug build in 0 of 3. A deck with the float on the first or
  second page never lost it (0 of 12 each for five such decks); a deck with
  it on the third page did (6 of 12).
- `prepareBackground` is correct: right after it, the pseudo-element's
  computed `-webkit-text-fill-color`, `color` and `visibility` are the
  measured values and the keep rule is in the capture sheet. The manual
  `export_background_dump` of that page contains the mark.
- With three consecutive screenshots of the same prepared page, the first
  differs from the second in 14 of 20 runs (optimized build); the second and
  third never differ. The differing first image has the page's flat
  background where the mark should be; nothing else on that page is painted
  in the background, so a missing tile and a missing mark look the same.
- The background probe (#879) makes it visible: the probe is the first
  screenshot, its pixels equal a background already seen, and the page
  reuses that image. With `PEITHO_EXPORT_CAPTURE_EVERY_BACKGROUND=1` the
  single screenshot is also the first one: 3 of 100 backgrounds differed
  from an immediate second screenshot.
- A wait between `prepareBackground` and the capture call does not help when
  it is two animation frames or a forced style and layout flush (11 of 24
  and 10 of 20 stale); 300 ms helps (0 of 20). A wait placed **between the
  scroll and the screenshot inside `capture_in_viewport`** helps in every
  form tried: 100 ms sleep 0 of 20, one animation frame 0 of 20, two
  animation frames 0 of 20, against 14 of 20 without.

So `capture_in_viewport` (#918) scrolls the clip into the viewport and
screenshots before Chrome has produced a frame at the new scroll position;
tiles first exposed by that scroll can be drawn as the layer's background
colour. This is the #917 class reaching through the #918 seam. Chromium's
internal cause is unverified, as for #917.

Only pages with a kept float pseudo beside hidden text showed it in these
measurements (other pages' first and second screenshots never differed), so
what makes that paint late is not established; the seam is where every
capture passes, and waiting there removed it.

Cost of the wait on a 126-page deck (optimized, one run each): 27.8 s
without, 29.7 s with one animation frame, 32.6 s with two.

### Root B: lines displaced by an ancestor's float are not measured

Symptom: the paragraph is written at the column edge, on top of the mark.

Deterministic. The page measures a paragraph's displacement only against
boxes of its own inline formatting context (#810, #904). A float owned by a
block ancestor is outside it, so the wire carries `marginLeftPx` for the
blockquote padding and no displacement, while Chrome starts every line
22 px further right. Recorded as "Not covered" in the #810 and #904 design
records.

## Fix

### A. One frame after the scroll, at the single capture seam

`CdpClient::capture_in_viewport` waits, after the scroll and its validation
and before the screenshot, until the page has run two `requestAnimationFrame`
callbacks (one full frame at the new scroll position has been produced). It
is one awaited page expression under the operation's deadline; no sleep, no
retry, no pixel comparison. Every export screenshot already goes through this
seam, so rasters and backgrounds are both covered and no caller changes.

Two frames, not one: the first callback runs at the start of the frame that
applies the scroll, the second after that frame has been produced. Both
measured 0 of 20; two is the form with a stated meaning.

Regression test: the scripted-peer unit tests pin the order scroll → frame
wait → screenshot → restore, that the restore still runs when the wait
fails, and that a wait that never answers is the operation's own timeout.

There is no real-Chrome regression test, on purpose: none could be made to
fail against the old seam. Measured 2026-12-13 with fix B applied (so the
ancestor-float paragraph is a picture and no longer shows the defect; the
input below keeps native text beside a kept float pseudo):

```css
[data-slide-key="float"] .slot-body blockquote p::before { content: "“"; float: left; font-size: 1em; color: #d33; margin-right: 12px; }
```

| five-slide deck, float on page 3, `export pptx` | wrong packages |
|---|---|
| optimized build, no frame wait | 14 of 20 |
| optimized build, frame wait | 0 of 20 |
| debug build, no frame wait | 0 of 12 |

A real-Chrome test that prepared and captured pages 1–3 in the exporter's
order with a minimal theme passed 20 of 20 sessions without the wait in
both debug and optimized builds (three fixture shapes tried), and the test
suite runs debug builds, where even the full exporter does not show it. A
test that cannot fail was not kept. To re-measure, export the deck above
repeatedly with an optimized build and compare package hashes.

### B. Floats of the paragraph's formatting context join #810's boxes

#810 already measures where every line starts and decides: a displacement
the package can represent is written natively (a one-line paragraph beside
a float gets its first-line indent), and one it cannot represent
rasterizes the fragment with `unrepresentableInlineContent` — but only when
a non-exported box occupies the gap. The only thing wrong for #814 is that
the float was not among the boxes #810 looks at. So the fix adds boxes to
that one collection and changes no decision: no new predicate, wire field,
reason, note or emitter change, and #904's between-glyphs rule is untouched
(these boxes are never between the paragraph's glyphs).

Added boxes, collected in the walk that already collects the paragraph's
own generated boxes (the `ancestors` list #810 uses is built exactly as
before):

- The walk continues above the paragraph's block through its ancestors
  **while they are in the same block formatting context**, ending at the
  slide root. An ancestor is examined only if no element on the path below
  it (the paragraph's block included) establishes an independent
  formatting context: computed `float` other than `none`,
  `position: absolute | fixed`, `overflow-x` or `overflow-y` other than
  `visible` and `clip` (`clip` establishes no formatting context), a
  `display` containing `flow-root`, any `table*` display, `inline-table`,
  `inline-block`, `flex`, `grid` (and inline forms), `contain` with
  `layout`, `paint`, `strict` or `content`, `container-type` other than
  `normal`, `content-visibility` other than `visible`, `column-span: all`,
  or a multi-column container. An element that establishes a context still
  contributes its own floats (they are inside its context) and the walk
  stops after it. A float outside the paragraph's formatting context cannot
  shorten its lines (float-based columns, a media object with
  `overflow: hidden`, table cells).
- The walk stops without examining a `flex`/`grid` ancestor: the path
  below it is a flex or grid item, and its children are not floats.
- A `display: contents` ancestor has no box, so it is never a boundary, and
  its `::before` and children are laid out as children of the next
  box-generating ancestor. Its contributions are therefore held until that
  ancestor is reached, and dropped if it is `flex`/`grid`.
- Pseudo: an examined ancestor's `::before` with computed `float` `left`
  or `inline-start`, under the same rule the paragraph's own `::before`
  float already has in #810 (rect-less, counts by layout as occupying a
  line-start gap; `absolute`, `fixed`, `display: none` and unpainted
  never). `::after` follows the paragraph and never displaces it.
- Element: a `left`/`inline-start` floated element child of an examined
  ancestor, looked for through `display: contents` children as well, that
  is not on the path and not inside this fragment's own roots (a float
  inside the same fragment keeps main's `nonStackedParagraphs`). It is
  judged by #810's existing geometry (it must occupy the measured gap)
  with its layout rects: `display: none` is skipped, but a
  `visibility: hidden` or reveal-hidden float still shortens lines and
  counts, so every step copy gives the same result. (A pseudo has no
  rects, and an unpainted pseudo is never collected — the existing hidden
  spacer limit.) An element that is another exported fragment (a floated
  picture) is included: it is not content of this paragraph.
- `inspect()`'s first/last-segment ownership filter applies only to pseudos
  inside the paragraph's own block; an ancestor's float pseudo stays
  available to every paragraph under it, each judged by its own measured
  gap.

What falls out, with no extra rule: a paragraph below the float or in
another formatting context has no measured displacement and stays native;
a one-line paragraph beside the float is native with its indent; a wrapped
paragraph beside it is a picture placed where Chrome drew it, and the mark
stays in the background as the existing note says.

Frozen cases in `exportMainCases.ts` must not change.

## Not done

- Native representation of a displacement on later lines (neither format
  has a per-line indent).
- Right floats (`right`, `inline-end`), pseudo or element: with
  left-aligned text line starts do not move, so nothing is measured and a
  wrapped paragraph can re-wrap differently in PowerPoint or Keynote; a
  wrapped centred or right-aligned paragraph's lines do move and stay
  native at the unshifted column (a single unwrapped line keeps its
  measured alignment shift). Known uncovered case, as are a float pseudo that is
  not on the paragraph's ancestor path (a previous sibling's tall `::before`
  float reaching down), floats nested inside a box-generating sibling, an
  element float whose top margin keeps its border box below the first line
  (the first line's gap is the one judged), mid-paragraph
  `display: block` pseudos and `visibility: hidden` spacer pseudos.

## Accepted

A pseudo has no rects, so #810 counts it by layout, as it always has for
the paragraph's own `::before`: once an ancestor's left float pseudo is
collected, any first-line gap #810 cannot represent is attributed to it,
also for a paragraph far below the float whose gap comes from exported
content alone (a justified paragraph with `text-indent`, layout text before
a multi-fragment inline slot, a wrapped centred paragraph starting with
padded code). Those were native on main and become pictures only in decks
that also have a painted left-float `::before` on a same-context ancestor.
The result is a correctly placed picture, never misplaced text. A
formatting-context kind missing from the boundary list can only widen this
case; element floats are judged by their rects and are unaffected.

The frame wait also makes one thing regular: two frames always run at the
scrolled position before the screenshot, so a layout script's scroll
listener, `IntersectionObserver` or `requestAnimationFrame` callback now
always runs first, where the screenshot used to win that race most of the
time. Movement is still caught by the geometry guard; a paint-only reaction
is captured as it then looks.

## Measured for B (2026-12-13, optimized build, macOS Chrome 159)

- Five-slide deck with `blockquote::before { float: left; font-size: 4em }`
  on page 3: 20 of 20 `export pptx` runs give identical bytes; the
  blockquote is one picture with the existing note and the mark is in the
  page's background image.
- One slide with float-based columns (`float: left` / `float: right`
  wrappers, a wrapped paragraph in each) and a media object (floated
  thumbnail beside an `overflow: hidden` body): the package is
  byte-identical to released 1.53.3.

## Verification

- Vitest first: ancestor `::before` left float beside a wrapped paragraph
  (picture), beside a one-line paragraph (native, first-line indent), above
  a paragraph that is not displaced (native), outside the formatting
  context for each boundary kind (native), under a flex/grid ancestor
  (native), through a `display: contents` ancestor (picture), ancestor
  `::after` (native), element float occupying / not occupying the gap, a
  floated picture fragment beside a wrapped paragraph (picture), a
  reveal-hidden float (picture on every step copy), a float inside the same
  fragment (main's `nonStackedParagraphs`), a contents ancestor under a
  flex parent (unchanged), a float inside a contents sibling (picture),
  `block flow-root` / `table-row` boundaries, one-axis `overflow: clip`
  (not a boundary).
- Real Chrome, both formats: the float deck exports the blockquote as a
  picture with the note and the mark in the background on every run of an
  optimized build (20 runs, third page), identical package bytes across
  runs; a float-columns deck and a media-object deck export the same bytes
  as main.
- PowerPoint and Keynote acceptance checklists rerun (shared capture and
  measurement sources change), and the float slide looked at in both
  applications.
