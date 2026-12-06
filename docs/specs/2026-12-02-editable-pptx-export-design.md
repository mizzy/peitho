# Editable PowerPoint export — design

## Goal

`peitho export pptx <deck.md> [-o out.pptx]` produces a `.pptx` that a recipient
can **edit** in PowerPoint: text is real text in placeholders, slides inherit
their geometry from slide layouts, and PowerPoint opens the file without the
"repair" dialog. Pasting one screenshot per slide is explicitly rejected.

The single source of design stays the deck's layout HTML + theme CSS (pillars ①
and ②). No `.potx` template is introduced as a second source; the pptx master,
layouts, and theme are *derived* from what Chrome renders.

## History and what is different this time

- #140 / PR #143 (`docs/plans/2026-07-06-pptx-export.md`) shipped a DOM-walk
  exporter that wrote one absolutely positioned text box per slot on every
  slide, a single blank slide layout, and a solid-color background. #151:
  PowerPoint flagged its files as corrupt. #152 (commit `7b37860`) removed it.
- **#151 root cause (measured 2026-12-02, PowerPoint for Mac 16.115):** the
  notes master and the slide master shared one theme part
  (`notesMaster1.xml.rels` and `slideMaster1.xml.rels` both targeted
  `theme1.xml`). Rebuilding the `7b37860^` exporter reproduces the repair
  dialog on `examples/deck.md`; giving the notes master its own theme part
  (`theme2.xml`) and changing nothing else opens the file with no dialog.
  The earlier suspects are **not** causes: with the shared theme fixed, the
  file opens cleanly while still containing `<p:defaultTextStyle/>`, empty
  `<p:titleStyle/>`/`bodyStyle`/`otherStyle`, `<a:ea typeface=""/>`, and a
  master without `<p:bg>`; fixing each of those alone (and all of them
  together) while keeping the shared theme still shows the dialog. A package
  with zero slides (masters, layouts, themes only) also opens cleanly.
- **Notes-master placeholder repair (measured 2026-12-02, PowerPoint for Mac
  16.115):** both Task 3 fixtures (`minimal.pptx` and `design-only.pptx`)
  trigger the repair dialog when the notes master contains a
  `<p:ph type="title">` placeholder. Removing only that shape makes both
  files open cleanly. Removing `presProps`/`viewProps`/`tableStyles`,
  `defaultTextStyle`, layout shapes, or layout backgrounds does not help.
  Notes masters may contain only `hdr`, `dt`, `sldImg`, `body`, `ftr`, and
  `sldNum` placeholders; this design emits body/sldImg/sldNum only.
- songmu/slidown's repair fixes (CHANGELOG, `pptx/template.go`,
  `pptx/merge.go`, `pptx/template_write.go`) are all **package integrity**
  problems: a part without a `Default`/`Override` content type, orphan parts not
  referenced by any relationship, notes/handout masters not wired in.

This design changes three things: real slide layouts with placeholders
(slides reference `<p:ph type idx>` and inherit geometry, as slidown does);
package integrity enforced by types; and every XML part validated against the
ECMA-376 schemas in CI plus a LibreOffice visual E2E.

## Author decisions (2026-12-02)

1. **Non-text fragments** (`Math`, `EmbedCard`, `GenericEmbedCard`) are
   rasterized per element by Chrome and placed as pictures at their measured
   rect. Every rasterization is listed as a `note:` at export time (never
   silent). Tables, footnotes, blockquotes, lists, and code stay editable text.
   Amended 2026-12-05 (Issue #808): a fragment of any kind that the page
   cannot measure as native content is rasterized alone, with a `note:`
   naming the reason, and a fragment the layout's CSS hides exports nothing,
   with a `note:`. Design record:
   `docs/plans/2026-12-05-pptx-fragment-fallback.md`.
2. **Reveal steps** follow `public_reveal`, exactly like PDF export: `final`
   (default) emits one fully revealed slide per Peitho slide; `steps` emits one
   pptx slide per step position 0..N. No new frontmatter key.
3. **Geometry source**: every rendered slide is measured; a layout's
   placeholder rect is the most frequent measured rect of that slot across the
   slides using the layout; a slide whose measured rect equals it writes no
   `<a:xfrm>` (pure inheritance), a slide that differs (keyed CSS,
   content-sized slots) keeps the `<p:ph>` reference and overrides
   `<a:xfrm>`. Only layouts actually used by the deck become slide layouts.
   What "the measured rect" and "equals" mean is defined in "Slot geometry"
   below (design review 2026-12-02: a slot element's own box is content-sized
   in the default layouts, which would make almost every slide an override).
   The same mode-and-override rule applies to text formatting: see
   "Text formatting lives in the layout".
4. **OOXML generation**: hand-written in Rust (`zip` crate only), with package
   integrity made unrepresentable-when-broken by a typed `Package` builder.
5. **Schema correctness** is out of reach of the type system (element order,
   required children), so every generated XML part is validated against the
   ECMA-376 Transitional XSDs in tests.
6. **Visual E2E** is two-tier: pptx-via-LibreOffice vs HTML-via-Chrome
   (fidelity, loose perceptual-hash threshold) and pptx-via-LibreOffice vs
   committed goldens (regression, tight threshold).

Carried over from the 2026-07-06 author decisions (not re-opened): pptx only,
no `.key`; speaker notes go into the pptx notes pane (pptx is a hand-off
source, not an audience distributable); the `resolution` key is not consumed.

Constraints given with the request: font substitution on machines without the
deck's fonts changes line breaks and cannot be avoided — export warns, nothing
more. Slot-contract violations stay build errors; slidown's "code block
silently disappears" and "surplus content piles into the last placeholder"
behaviors are not adopted.

## Pipeline

```
deck.md ──build_artifacts(BuildTarget::Public)──▶ Deck<Rendered>
   │
   ├─ render_pptx_measure_document(&deck) ──▶ pptx-measure.html  (core, Rust)
   │        (same reveal expansion as the PDF document when public_reveal: steps)
   │
   ├─ Chrome over CDP (shared CdpClient, like export pdf)
   │     Runtime.evaluate(pptx_measure.js) ──▶ PptxMeasurement JSON (ts-rs contract)
   │     Page.captureScreenshot(clip) per page ──▶ background PNGs, raster PNGs
   │
   └─ peitho_core::pptx::build(&font_resolved_measurement, images)
          └─▶ PptxOutput { bytes, diagnostics }
```

- The audience is `BuildTarget::Public`: present-only slides and drafts never
  reach the exporter, and no edit annotations exist.
- Chrome is driven exactly like PDF export (`--remote-debugging-port=0`,
  readiness attribute polled over CDP, no `--print-to-pdf`, no virtual time).
  `CdpClient` gains `Runtime.evaluate`-returns-JSON and clipped
  `Page.captureScreenshot` at `deviceScaleFactor: 2`. Missing Chrome, a page
  error, or a missing readiness attribute fail the export loudly; there is no
  fallback.
- `pptx::build(&ImageBytes) -> Result<PptxOutput>` returns package bytes and
  one structured diagnostics stream: planning, capture, derivation and
  emission diagnostics, in that order, through one dedupe definition (the
  planning diagnostics ride the completed capture; no other public accessor
  exposes them). Task 17 renders `output.diagnostics` through `LabelStyle`
  after the build succeeds and before writing the file. Each emission diagnostic names
  page/slot and is reported once per logical slide, keyed by logical slide
  identity, slot, and diagnostic kind/source; step copies do not repeat it.
  Task 16's totality test asserts deterministic bytes and diagnostics and
  covers every emission kind: whole-list numbering fallback, depth clamping,
  and forbidden-character removal in body, code, and notes.

### Fragment identity and the no-silent-drop seam

The measure document renders slots with a closed annotation variant (the same
technique as `EditAnnotations`, a new `MeasureAnnotations::On` that only
`render_pptx_measure_document` can request): every top-level slot fragment
carries `data-peitho-frag="<slot>:<n>"` on its element. A multi-fragment
`inline` slot has no per-fragment element (fragments are joined inside one
slot `<span>`, which is why edit annotations use `<!--peitho-edit …-->`
boundary comments there), so those fragments are delimited by
`<!--peitho-frag <slot>:<n>-->` boundary comments and measured with `Range`
client rects; no wrapper element is added, so selectors and layout are the
same as in the real output. `dist/`, PDF, present, and preview never carry
either form: publish's annotation check rejects the attribute **and** the
marker comment through a closed hit enum like `EditAnnotationHit`, never a
substring scan.

The measurement reports per page, per fragment. The Rust builder walks the
**IR** (`RenderedSlide` slots and fragments), not the DOM, and requires a
measurement for every fragment visible at that page's step. A missing or extra
fragment measurement is a hard export error naming the slide key, slot, and
fragment — the Rust side is the totality authority, the browser only supplies
geometry and computed style. This is the single seam that makes "a code block
silently disappeared" unrepresentable.

The measurement DOM is structurally identical to ordinary output apart from
those attributes and comments (decided 2026-12-03 during Task 7 review). A slot
the ordinary render deletes because it has no fragments has no element here
either: a retained empty `<slot>` would change `:empty`, `:last-child`, and
sibling selector matching, and the measured geometry would differ from every
real surface. Each page record therefore carries the ordered slot list,
`{key, step, slots: [{name, empty}]}`, from the same Rust function the
validator uses; the page script reports a zero frame for an empty slot and
fails if one has an element. A slot whose fragments are only reveal-hidden at
a step is not empty. The slide rule is `transform: scale(1)`, as in lint, so
the slide remains the containing block for absolute descendants. The renderer
audits the fragment ids it emitted for each slot against the shared fragment
walker, so a fragment kind that renders without an annotation is a located
render error before Chrome starts.

Any window error in the measurement document is terminal, uncaught layout
script errors included. One consequence differs from PDF: measurement slides
are parsed, not scope-wrapped (#647), so a top-level `let`/`const` shared by
two slides exports to PDF but fails pptx export with that `SyntaxError`; the
guide's "keep declarations inside a block" rule avoids it. A layout script
that replaces a slot's content with its own rendering (measured 2026-12-03:
`examples/vue`, `examples/live-showcase`) leaves the IR fragment without a
box, and the export fails naming the slide, slot, and fragment.

### Measurement contract (ts-rs, `bindings/`)

Defined once in peitho-core, generated to `bindings/`, imported by
`packages/peitho-present/src/pptxMeasure.ts` (built to committed
`dist/pptx-measure.js`, drift-checked like `viewer.js`):

```
PptxMeasurement { canvas: {w,h}, pages: Vec<MeasuredPage> }
MeasuredPage    { key, step, slots: Vec<MeasuredSlot>, pageNumber: Option<MeasuredPageNumber> }
MeasuredSlot    { name, frame: Rect, fragments: Vec<MeasuredFragment> }
MeasuredFragment{ id, rect, box: BoxStyle, content: MeasuredContent, decorations: Vec<MeasuredDecoration> }
BoxStyle        { fill: Option<MeasuredColor>, border: Option<MeasuredBorder>, radiusPx, ownership: Shape | Background }
MeasuredBorder  { color: MeasuredColor, widthPx }
MeasuredColor   { r, g, b, a }   // sRGB 8-bit channels, alpha 0..=1, normalized by the page script
MeasuredContent = Text { paragraphs, textEndPx } | Table { columns, rows } | Picture { src } | Raster { reason: Option<RasterReason> } | SlotRaster | Hidden
RasterReason    = Table(TableRasterReason) | Fragment(FragmentRasterReason)
MeasuredParagraph { align: Left | Center | Right | Justify, level, list: Option<ListMarker>, marginLeftPx, marginRightPx, softWrapped, spaceBeforePx, linePitchPx, displacement: Option<ParagraphDisplacement>, runs }
ParagraphDisplacement = FirstLineIndent { px } | AlignmentShift { px, lineWidthPx }   // Issue #810; absent within 1/64 px
MeasuredRun     { text, style: MeasuredRunStyle, href: Option<String>, breakBefore }
MeasuredRunStyle{ fontFamily (CSS computed list), sizePx, color, bold, italic, underline, strike,
                  letterSpacingPx, baselineShift: None | Super | Sub, highlight: Option<MeasuredColor> }
MeasuredCell    { rect, padding: {l,t,r,b}, fill, borders, paragraphs }
MeasuredDecoration { rect, fill: Option<MeasuredColor>, border }   // in-content solid boxes: blockquote bar, emphasized code line band
MeasuredPageNumber { rect, text, style: MeasuredRunStyle }   // from the slide root's ::before/::after

Exporter-side Rust values, never on the wire and without bindings:
FontResolution  { cssFamily, latin: ResolvedFont, eastAsian: Option<ResolvedFont> }
ResolvedFont    { family: Typeface, custom: bool }   // what Chrome actually drew with; custom = loaded via @font-face
```

Contract notes (settled in Task 5): the page never reports `fonts` — `FontResolution` is an exporter-side
value built from CDP font probes and attached with `ValidatedMeasurement::with_fonts`, which yields the
`FontResolvedMeasurement` that `pptx::build` takes. `MeasuredColor` on the wire is `{r,g,b,a}` (sRGB 8-bit channels,
alpha 0..=1) normalized by the page script. `align` is `left | center | right | justify`; the page script
resolves CSS `start`/`end` for left-to-right text (right-to-left paragraphs are a named error in v1). A final-mode page reports `step` equal to the
slide's reveal step count.

Contract decisions fixed here because `bindings/` freezes them (design review
2026-12-02):

- **Vertical anchor is not measured.** Every text shape is emitted top-anchored
  (`anchor="t"`) at its measured top, with zero insets and no autofit, so the
  CSS vertical alignment is already in the measured `y`. A vertically centered
  slot therefore shows up as a per-slide `y` difference, never as a silent
  shift.
- **Text origin is on the wire, insets stay zero.** Horizontal extents are measured against the text body's
  box — the slot frame for slot content, the cell rect inset by its padding for a table cell (so a border
  shows up here) — never against the fragment rect, because an inline-slot fragment's rect is the union of
  its glyph rects (ink, not a wrap box; review 2026-12-04). `marginLeftPx` is the distance from the body
  box's left edge to the paragraph's text start (its block container's content-left); `marginRightPx` is the
  distance from the block container's content-right to the body box's right edge. The page reports the
  container as measured, plus one fact per paragraph, `softWrapped`: whether the browser broke at least one
  of its lines at a soft wrap opportunity (more line boxes than its forced breaks account for; `true` when
  undecidable). The page also measures, for every paragraph, where its first exported glyph starts relative
  to that column (Issue #810): a left-aligned offset is `displacement: FirstLineIndent` (written as `indent`),
  the offset of one unwrapped centred or right-aligned line is `AlignmentShift` (moves the column); it is
  measured, never inferred from a cause, absent within the shared tolerance, and a displacement the package
  cannot represent rasterizes the fragment (`unrepresentableInlineContent`) only when a box that is not
  exported occupies the gap (`docs/plans/2026-12-06-pptx-first-line-displacement.md`). Derivation turns that into the paragraph's column without detecting anything (review
  2026-12-04: four rounds each found another box as wide as its ink reported as a wrap column — a range
  rect, an unstretched flex item, a content-sized slot element — and a probe that tried to detect
  content-sized containers displaced centred text): a soft-wrapped or justified paragraph keeps the
  container's edges, because the browser really wrapped there; an unwrapped one never needed the far edge,
  so the column widens to the body box only on the side its alignment does not anchor — left-aligned (and
  an unwrapped justified line, which the browser does not stretch) keeps its left edge, right-aligned its
  right edge, and centred keeps its centre with the larger of its own half-width and the distance to the
  nearer body edge. Export-time position is therefore exact for every alignment whatever the container is,
  and an unwrapped line always reaches a body edge on each side its alignment does not anchor. A native
  list marker exists only on a left-aligned item with an outside marker: the browser keeps an outside
  marker at the item's edge whatever the alignment while PowerPoint draws a bullet next to the text, so the
  page reports any other item as marker style `none` and its glyph stays in the background. Not measured,
  and refused or documented rather than guessed: a non-`auto` `text-align-last` is a located error;
  `text-indent` and horizontal padding on an inline ancestor move the first glyph away from the container's
  content-left and are known limits. Blockquote and list padding
  are therefore paragraph margins (`marL`/`marR`), and a plain title reports zero on both sides whatever its
  alignment. Either value may be negative when a paragraph's column leaves the body box (negative margins, a
  wide `pre`): the text shape is the body box extended left and right to include every paragraph's column,
  and `marL`/`marR` are taken from the extended edges, so nothing is clamped or refused.
  `ListMarker.hangingPx` is the list container's inline-start padding (not a measured marker position): a
  native marker sits at `marginLeftPx − hangingPx` (`indent` = −hangingPx), and a native marker column left of the body box
  (a list whose roots are its own items; footnotes and lists inside a blockquote already carry the padding
  in `marginLeftPx`) is one instance of that left extension. The first
  paragraph's `spaceBeforePx` is the distance from the fragment rect's top (a cell: inset by its padding) to
  the paragraph's start; later paragraphs report the gap after the previous paragraph's end. Vertical positions
  are exact line-box extents, read from the static positions of two temporary out-of-flow probes placed at
  the edges of the paragraph's content in its block container: an absolutely positioned inline span as the
  first child reports the first line box's top, and an absolutely positioned block span as the last child
  reports the last line box's bottom (a paragraph that is only a segment of its container — text before a
  nested list, an inline-slot fragment — gets them at the segment's edges). Out-of-flow boxes add no
  soft-wrap opportunity; measured in Chrome 158 on 21 shapes with zero error and no layout change (blank
  final lines, trailing `<br>`s, pre terminal newlines, an over-long unbreakable token, mixed fonts, resized
  inline code, a middle-aligned cell beside a taller one, a flex-centered fixed-height title, a
  `position: relative` superscript). The container is always the element that directly holds the paragraph's inline content (a block `code`
  inside `pre` is descended into; measured: probing the `pre` leaks the child's padding into the pitch). The
  start edge carries two probes: the inline one reads its line's top `T`; the block one reads `B`, that
  line's bottom when in-flow content precedes the probes on it and otherwise the line's top (`B == T`).
  Either the content's first glyph shares the probes' line (start = `T`) or it sits on the next line, whose
  top is `B` (measured: a second inline-slot fragment that wraps whole leaves its probes at the end of the
  previous line). An inline-slot fragment that really starts mid-line (`B > T`, first glyph on that line) and
  wraps cannot be represented and is a named error; alignment and indentation never trigger it. When such a
  fragment begins with a shifted inline (a superscript, a positioned span), that glyph's midpoint cannot
  decide the line, so the first ordinary glyph must agree with it; disagreement, or no ordinary glyph at
  all, is its own named error rather than a guess. The script fails loudly if a probe is not rendered, would sit directly
  in a flex, grid, or multi-column container, or changes the content's vertical layout (rect count, tops,
  heights, root height), and it removes the probes afterwards. Horizontal shifts are not a failure: a probe
  between two inline-slot fragments splits the shaping run and can move glyphs by about a pixel (measured:
  `A` + space kerning, 12.03 → 13.34 px), and horizontal values are read before the probes are inserted.
  `linePitchPx` is the extent divided by the line count. Earlier drafts failed in real Chrome and must not
  come back: glyph rects as line boxes (lines merge at tight line-height, rects are pixel-snapped, resized
  inline code shifts them), content boxes (stretched or centered boxes), in-flow inline-block probes (they
  add a wrap opportunity next to an unbreakable token), and probes placed next to the last text node (one
  that leads a blank final line reads that line's top; one inside a positioned inline is displaced). A
  paragraph with no text is not probed: it uses its element box, and a zero-run list paragraph directly
  followed by a deeper level occupies no line. A cell's origin subtracts its computed padding, whose string
  is rounded while layout snaps to 1/64 px, so only there an offset in (−1/32 px, 0) is reported as 0. CSS `text-indent` is
  not represented, and right-to-left paragraphs are a named export error in v1.
- **Line spacing uses an absolute distance.** `linePitchPx` is the paragraph's measured
  line-box extent divided by its line count; Task 12's checked conversion rounds
  it half away from zero to hundredths of a point in `a:lnSpc/a:spcPts`.
  CSS `line-height` is a multiple of the font size while `a:spcPct` is a
  multiple of the font's own line height, so copying the ratio drifts per
  font.
- `letterSpacingPx` → `a:rPr/@spc`; `baselineShift` → `@baseline` (footnote
  markers are `vertical-align: super`); `highlight` (an inline element's solid
  background, e.g. inline code) → `a:highlight`; cell padding → `a:tcPr`
  `marL/marT/marR/marB`.
- **Fonts are resolved, not guessed.** See "Fonts".

`Raster` carries only its reason; the CLI captures it by `id` with a clipped
screenshot. `SlotRaster` marks a fragment of an `inline` slot that is exported
as one picture of the whole slot (`MeasuredSlot.raster`); `Hidden` marks a
fragment the layout's CSS does not paint, which exports nothing.
Code fragments are `Text` whose runs carry the computed color of each `hl-*`
span (syntax highlighting is reproduced as per-run color, never an image);
stepped/static code emphasis is whatever the computed style is at that page's
step.

## Mapping rules

| Peitho | pptx |
|---|---|
| canvas `aspect_ratio` px | checked, rounded px × 9525 EMU in `sldSz` (16:9 → 12192000×6858000) |
| layout used by the deck | one `slideLayout` under one `slideMaster` |
| slot `title` | `ph type="title"` with implicit index 0 (omit `idx`) |
| any other text-bearing slot (`inline`/`blocks`/`text`/`list`/`code`) | `ph type="body" idx=N` (N starts at 1 per layout, in slot declaration order, skipping the title) |
| slot accepting `image` | `ph type="pic" idx=N`, sharing the non-title index sequence |
| page number (`page_numbers`) | `ph type="sldNum"`: `<a:fld type="slidenum">` in `final` mode, literal text when the deck has step copies (see "Page numbers") |
| non-text decoration | layout background image (`<p:bg><p:bgPr><a:blipFill>`) |
| speaker notes | notes slide body placeholder (plaintext) |
| link with an absolute URL | `a:hlinkClick` with an external relationship, plus the `hlinkClr` extension so the run keeps its measured color (see "Links") |

The Title placeholder always has internal index zero and omits its XML
`idx` attribute, using the schema default. All non-title placeholders share
one sequence from 1 in HTML declaration order, skipping the title; the
slide-number placeholder takes the next index. Shape order remains HTML
declaration order, including when body appears before title. The minimal
fixture has one slide per layout so both orders exercise placeholder
inheritance through their type/index references.

Measured schema constraints from the adversarial review (2026-12-02,
xmllint 2.9.13 against the unmodified vendored schemas through this gate):
Task 12 introduces ONE typed px-to-unit conversion in `pptx/design.rs`, alongside
Task 3's integer newtypes `FontSize`, `LineSpacing`, `TextSpacing`, and EMU
geometry. Fallible measurement constructors reject non-finite input, scale it
(px × 9525 for EMU, px × 75 for hundredths of a point), round half away from zero
with Rust `f64::round`, and enforce each field's integer range. Tasks 12–14 use
the converted integers for every numeric modal selection and every
slide-versus-layout equality comparison, never px. Bare fractional size/spacing,
offsets/extents, grid widths, cell margins, and alpha are rejected, as are
negative extents and `srgbClr/@val` values other than six hex digits. Size is
100..=400000, spacing points 0..=158400, letter spacing -400000..=400000, and
alpha 0..=100000 in 1/1000-percent units; existing stricter domain bounds remain.
Signed offsets are allowed. Emit only the checked integers and six-digit RGB
values. Fractional fixtures use 24.5px font → `sz="1838"` and a non-tie 30.31px
line pitch → 2273, plus fractional table geometry. Separately pin the tie rule:
30.3px × 75 = 2272.5 → 2273. Font measurements 24.5px and 24.500001px both become
1838, share a modal value, and produce no override. Task 12's named
`font-1px-below-minimum` range-rejection fixture (1px → 75 < 100) reports layout,
slot, and source line. Positive fixture packages use `assert_package_valid`.

### Placeholder content

- Text fragments of a slot go into that slot's placeholder as `<a:p>`/`<a:r>`.
  Run and paragraph properties (checked rounded size, color, bold/italic/underline,
  resolved `latin`/`ea` fonts, alignment, rounded absolute line spacing, letter spacing)
  are written on the slide **only where they differ from the layout
  placeholder's style** (next subsection). Paragraph spacing comes from
  measured gaps. Autofit is off (`<a:normAutofit/>` is not used; text overflow
  in PowerPoint mirrors the HTML).
- A slot holding several code blocks (`accepts="code" arity="1..*"`) follows
  the mixed-slot rule below: each code block is its own measured group with
  its own box decoration, the first stays in the placeholder, later ones are
  text boxes.
- **Mixed slots** (a `blocks` slot with a table or raster fragment between
  text; the slot contract does not admit `Image` in `blocks`, and this export
  does not change any slot contract): a placeholder can only hold text, and a
  separate shape does not push the following text down. So a slot is emitted
  as a sequence of shapes in source order: the first contiguous text group
  stays in the placeholder (with an `<a:xfrm>` override to that group's
  measured rect), each table becomes a `graphicFrame` (`a:tbl`), each raster a
  `p:pic`, and each later text group a plain text box at its measured rect.
  Nothing is merged into "the last placeholder". Markdown images reach pptx
  only through `image` slots (`ph type="pic"`).
- Tables: `a:tbl` with measured column widths, row heights, cell text runs,
  solid cell fill and solid borders. Measured schema order requires `a:tcPr`
  after `a:txBody`; every text body needs an `a:p`, so empty cells emit `<a:p/>`.
  Table dimensions, padding, and opacity reuse the shared typed conversions.

Measured XML 1.0 rules apply to body, code, notes, and attributes through ONE
escaping function: extend the existing `pptx/layout.rs::xml_attribute` and reuse
`pptx/design.rs::is_xml_character`; do not add a second text-escaping seam.
Remove characters outside the XML 1.0 `Char` production, including C0 controls
other than tab/LF/CR and U+FFFE/U+FFFF, before escaping. Return structured `note:`
emission diagnostics naming page/slot (the notes-body identity for notes) in
`PptxOutput`, once per logical slide across step copies. `&#x0B;` is a parser
error, not an escape workaround. Fixtures include U+000B/U+000C/U+FFFE in all
three text contexts. Do not emit
`xml:space="preserve"` on `a:t`: the schema rejects it and `xsd:string` already
preserves whitespace. Never pretty-print slide XML. Roots with `mc:Ignorable`
are rejected, so no Markup Compatibility is emitted under this gate.

### Slot geometry

Design review 2026-12-02, verified against `themes/base.css` and
`layouts/title-body-code.html`: an `inline` slot renders as
`<h1><span class="slot-title">…</span></h1>`, so the slot element's rect is
the width of its text; a `blocks` slot's `div.slot-body` sits in a column
flexbox and is as tall as its content. Measuring the slot element therefore
gives a different rect on almost every slide, and the mode would be "the most
common title length".

- **What is measured (`MeasuredSlot.frame`)**: for an `inline` slot, the
  content box of its nearest block-level ancestor inside the slide (the
  `<h1>`); for every other slot, the slot element's content box (border and
  padding excluded, so a padded slot's text shape wraps where the CSS does).
  For a slot that accepts text, a candidate that is content-sized (an
  unstretched flex item, for instance a body slot inside
  `align-items: center`) is as wide as its ink, so the frame moves to its
  parent, repeatedly, up to the slide root, which is never probed; measured
  2026-12-04, three slides of one layout otherwise produced three frames.
  Content-sized is measured, not inferred from CSS: a temporary zero-height
  block probe as wide as the slide's content box is inserted, and a
  candidate that grows is content-sized. A climbed frame takes the
  ancestor's whole content box, height included. An image slot never climbs:
  a picture placeholder's box sized by its image is the frame wanted. Known
  limits, which only change how much room the placeholder has (rendering
  stays exact because paragraph margins are signed and the shape extends):
  an item of an intrinsic-minimum track (`1fr`, `flex: 1` with
  `min-width: auto`) grows under the probe and climbs to its container; a
  `max-width` on a content-sized candidate is not kept as the frame width;
  and with such a `max-width` the frame can differ between slides of one
  layout, depending on whether the text reaches the maximum (those slides
  carry a per-slide `a:xfrm`).
  The frame's left edge, top edge, and width are layout-determined; only its
  height depends on content.
- **Where a slot's text shape sits (one rule, computed once in derivation and
  used by both the layout vote and the slide)**: `x` and width are the slot
  frame's, extended to include every paragraph's column. `y` is the first text
  fragment's rect top plus its first paragraph's `spaceBeforePx`, and the
  height runs to the slot frame's bottom; a first line at or below that
  bottom is a located error, never a zero-height shape. PowerPoint for Mac
  ignores `a:spcBef` on a text body's first paragraph (measured 2026-12-03),
  so that offset can only live in the shape's `y`: the first paragraph's
  space-before is a real zero, it does not vote in the layout's space-before
  mode, and a slide writes `spcPts val="0"` for it only when the inherited
  level style is nonzero. Paragraph margins come from the wire's
  `marginLeftPx`/`marginRightPx` (see "Text origin is on the wire"); `marR`
  is written only when nonzero. The gap before the first paragraph of a
  later fragment is `(rect.y + spaceBeforePx) − (previous rect.y +
  previous textEndPx)`, where `textEndPx` is the wire's distance from a text
  fragment's rect top to its last line box's bottom; the difference is taken
  in px and converted once, and it is written as that paragraph's
  `a:spcBef`. A frameless fragment has no positions and no extent, so it is
  skipped without breaking the chain. A gap more than one layout unit
  (1/64 px, the same tolerance the validator grants `textEndPx`) below zero means the fragments are not one
  vertical flow (columns, absolute positioning) and cannot share a text
  body: the mixed-slot split below gives the later fragment its own shape.
- **Equality is "renders the same", not "same four numbers"**: because shapes
  are top-anchored with no autofit, two frames with equal `x`, `y`, and `w`
  render identically whatever their heights. The layout placeholder takes the
  modal converted EMU `(x, y, w)` (ties: first deck occurrence) and the
  **maximum** converted height among the slides that share that mode. A slide
  writes `<a:xfrm>` only when its converted integer `(x, y, w)` differs (keyed
  CSS, a vertically centered slot, a layout script); no comparison uses px.
- Consequence checked by the Task 21 manual list: "Reset Slide" keeps a title
  on one line, and a new slide created from the layout has full-width
  placeholders.
- **A frame is always layout-determined, and absence is never a rectangle**
  (review 2026-12-03). When a slot element generates no box
  (`display: contents`, as `.slot-shot` in the peitho-tour theme), its frame
  is the content box of its nearest box-generating ancestor inside the
  slide, the same idea as the inline rule (that box can still move with
  preceding content, as a `blocks` slot does: peitho-tour's `shot` frame has
  one `x` and `w` but four `y` values); for an inline slot the question
  "has a box?" is asked of the block ancestor only. A slot with no retained
  fragments has no DOM element and its frame is absent (`null` on the wire),
  never a zero rectangle: it does not vote for the layout's geometry and
  gets no transform override. A box with zero width or height is not a
  usable frame either and falls through to the same ancestor rule (a slot
  whose only content is absolutely positioned is W×0), so every frame on the
  wire is strictly positive. Fragments follow the same principle: a fragment
  hidden by reveal on a page is not reported for that page at all, and a
  fragment that is present but has no box or is unpainted by CSS
  (`display: none`, `visibility: hidden`, `opacity: 0`) has a `null`
  rectangle and no box paint; only a fragment with no text may be in that
  state, and hidden text is a located export error. Known limit: a slot
  hidden with `display: none` still reports its ancestor's content box as
  its frame. History:
  a zero frame voted twice in review (slots with no fragments made the
  `code` placeholder of `title-body-code` 0×0 at the origin; then the
  box-less filled slot, because the first fix asked "has fragments?"
  instead of "has a box?"), and a first box-less rule used the union of the
  fragments, which made the frame content-dependent (measured: six
  different frames for the six `shot` slides of peitho-tour).
- A slot that no slide of the deck fills has no measurement at all. v1 writes
  no placeholder for it in that layout and says so with a `note:` naming the
  layout and slot (measuring empty layouts is the open theme-export question
  below; no geometry is invented).
- **One vote per logical slide.** With `public_reveal: steps` a slide is
  measured once per step page; geometry, background and text-style modes
  count only its fully revealed page, so a slide with nine steps does not
  outvote nine slides. A step page that differs from the layout still gets
  its own override.
- **Root style.** Each page reports the computed text style of the slide
  root (`rootStyle`: family, size, colour, weight, style, line pitch,
  alignment). Its CSS family is a used family and is probed like any other.
  The modal root style supplies the theme's minor font and the default text
  style of a placeholder level no slide uses, so a deck with no text (or no
  body text) exports without an invented 24pt default. The master's body and
  other text styles come from the same root style and its title style from
  the modal title text (the root style when no slide has a title); only the
  notes master keeps PowerPoint's notes default, which is not slide content.
- **Theme colours are derived, never invented** (the 12 slots are required by
  the format): `dk1` is the modal text colour, `lt1` the most frequent pixel
  of the modal background of the most used layout, `dk2`/`lt2` repeat them,
  `accent1`–`accent6` are the other run colours in descending character
  weight (first deck occurrence on ties, `dk1` repeated when the deck has
  fewer), `hlink` is the modal colour of link runs (`dk1` when the deck has
  no link) and `folHlink` repeats `hlink`. Scheme colours are opaque: a
  translucent measured colour is composited over `lt1` first. A restylable
  palette with named roles is the theme-export convention below, not v1.
- A bullet colour is written (`a:buClr`) only when the marker colour differs
  from the paragraph's text colour, so bullets keep following text
  recolouring in PowerPoint.

### Text formatting lives in the layout

Design review 2026-12-02: with formatting only on slide runs, PowerPoint's
"Reset Slide" (which restores placeholder formatting as well as position) and
"New Slide" from a layout fall back to the master's defaults, so the layouts
would be usable for positioning only — against the goal that the result is
editable.

- For each placeholder, the layout carries the modal paragraph and run style
  for levels One through the highest supported used level, at most Nine (`a:lstStyle/a:lvlNpPr`
  with `a:defRPr`:
  size, color, bold, italic, resolved `latin`/`ea`, alignment, rounded absolute line
  spacing, space-before, left margin, first-line indent, bullet). Mode is
  taken per property over the runs of
  that slot and level across the slides using the layout, weighted by
  character count, ties broken by first deck occurrence. Task 12 converts
  numeric properties to checked integers before selecting modes or comparing
  slide and layout styles. It classifies logical IR lists for fallback before
  selecting modes and carries those decisions to Task 13; paragraphs clamped
  to level nine are excluded from both character-weighted style and bullet
  modes.
- Letter spacing is a level-style property like the others (`spc` on the
  level's `a:defRPr`), so a theme's heading tracking is inherited and a run
  writes `spc` only when it differs, including `spc="0"` against a nonzero
  level style.
- Known limit: every text body is `wrap="square"`. A `pre` with
  `white-space: pre` whose line overflows its box is not wrapped by the
  browser but is by PowerPoint; the built-in theme uses `pre-wrap`.
- Slides write a property only when it differs from that layout style — the
  same inherit-or-override rule as geometry. Syntax-highlight colors, bold
  spans, links, and footnote markers are therefore explicit; ordinary body
  text carries no run properties at all.
- `DesignInput` carries these per-placeholder styles, so they are part of the
  slide-independent design half (and what a future `.potx` needs).
  `TextStyles::new(first: TextStyle, deeper: Vec<TextStyle>)` requires level
  One and caps deeper styles at eight. Private fields and read-only accessors
  keep the levels contiguous. Master/default styles explicitly cover One
  through the maximum used across all layouts. `TextStyle.line_spacing`
  uses `LineSpacing`, bounded to 100..=158400 hundredths of a point (at least
  1 pt); paragraph `space_before` uses `TextSpacing` and permits zero.
  `BulletCharacter` rejects whitespace and control characters.
- Measured list bounds are `a:buAutoNum/@startAt` 1..=32767 and `lvl` 0..=8.
  The page is the only authority on an item the package cannot number: the
  measurer reports it as marker style `none` and its glyph stays in the
  background image (see "List markers"), so no number text is ever
  synthesised and the Rust validator rejects an out-of-range native ordinal
  on the wire. Such an item is emitted with `a:buNone`, keeping its level and
  indent. Every natively numbered item of a list carries the same `startAt`,
  the ordinal of the first item of its consecutive native run (the form
  PowerPoint itself writes; a differing `startAt` starts a new sequence),
  inherited when it equals the layout's level style. Any same-level
  paragraph that is not natively numbered with the same scheme (a
  continuation paragraph, a plain paragraph between two lists, a `none`
  item) ends the run, and the next item starts a run at its own ordinal, so
  `1., 2., continuation, 3.` writes `startAt` 1, 1, none, 3. Measured in
  PowerPoint for Mac (2026-12-04, ten outlined text boxes): paragraphs with
  the same `startAt` count on (3, 4, 5); a differing or omitted `startAt`
  starts a new sequence at that value; a same-level `a:buNone` paragraph
  interrupts the count (1, 2, plain, then 1 again), while a deeper-level
  paragraph (bullet, number, or plain) does not; a scheme change starts a
  new sequence. So a new list after a plain paragraph restarts by itself,
  and the item after a continuation needs its own ordinal. Two same-scheme, same-start ordered lists with nothing
  between them merge into one sequence in PowerPoint; that is a `warning:`
  naming the slide and slot, never silent.
  Deeper-than-nine nesting is emitted at level nine (`lvl="8"`) with a
  structured page/slot emission `note:` in `PptxOutput`, once per logical
  slide with no repeats from step copies.
  Fixtures cover start 0, start 32768, start 32767 with two items crossing the
  upper bound, and depth ten, including exclusion from style/bullet modes.
- Measured Transitional run order supports `a:highlight` after fill/effect
  properties and before `a:latin`, `a:ea`, and `a:hlinkClick`. Use that order
  for body, code, table, and notes runs; do not assume highlight needs an extension.

### Background and decoration

For each page Chrome captures the slide twice-separated: the measurement pass,
then a **background pass** in which everything reproduced as a shape is
hidden. The rule for hiding is per element and principled:

- an element that becomes its own shape (table, picture, raster; a code
  block's box becomes a separate rectangle below its text shape, Task 13
  review decision) is hidden entirely **iff** its box decoration is representable as shape
  properties (solid background, solid uniform border, uniform radius); its
  fill/border then ride the shape's `spPr`. Otherwise (gradient, shadow,
  image background) only its content is hidden and the decoration stays in
  the background image;
- text is hidden with `-webkit-text-fill-color: transparent` (plus
  `text-shadow`, `-webkit-text-stroke`, decoration and emphasis color), so slot
  boxes and layout ornaments stay. `color` itself is never changed (decided
  2026-12-03, Task 10): a border, gradient, or pseudo-element that uses
  `currentColor` would vanish with it, while its diagnostic said it was kept.
  Transitions on restyled elements are disabled in the same mutation; a
  running `transition: color` outranks the hide and the text would still be
  painted when the capture is taken.
- **the hide pass has no classifier of its own.** Ownership is recorded
  against the DOM nodes while the page is measured, and hiding only consumes
  those records, so what disappears from the background is exactly what the
  measurement reports as a shape, a decoration rectangle, or a highlight. A
  guard fails the export when hiding moves any measured rect on either axis.
- **generated content stays in the background** (measured 2026-12-03,
  `examples/peitho-tour`: the title's `::after` gradient bar disappeared with
  the hidden title and was reported nowhere). `::before`/`::after` boxes of a
  hidden element are not re-created by any shape, so they remain painted and
  are listed as a `generated` diagnostic: accent bars, `content: "// "`
  prefixes, and `li::before` custom bullets are background pixels, like
  static layout text. An outline is kept the same way; a `filter`, blend
  mode, or `list-style-image` cannot be carried to a shape and is reported.
- a highlight owner is inside the fragment or is the inline slot's own
  element. A layout element that wraps the slot and has a background is
  layout decoration: it is not a run highlight and is never hidden.
- **a run's colour is its text fill** (decided 2026-12-03, Task 10): the
  measured run colour is the computed `-webkit-text-fill-color`, which
  defaults to `color`. Reading `color` drew white text over gradient text
  for `color: #fff; -webkit-text-fill-color: transparent`.
- **gradient text stays in the background** (`background-clip: text`,
  measured on `examples/peitho-tour`'s closing title): v1 has no gradient
  text fill, so the clipped background keeps painting the glyphs in the
  background image, the editable run keeps its measured (transparent) fill —
  selectable and searchable, but its ink is the background's — and a
  `clip-text` diagnostic names the fragment. Editing that text in PowerPoint
  does not change what is seen; the note says so. A gradient text fill
  (`a:gradFill`) is a possible later extension.
- **who draws a list marker is on the wire.** The list marker carries a
  closed style: bullets `disc`, `circle`, `square`, numbering `decimal`,
  `lower-alpha`, `upper-alpha`, `lower-roman`, `upper-roman`, each with the
  marker's own colour (`li::marker { color }` is common in the examples), or
  `none`. A styled marker is re-created by the shape and its `::marker` is
  hidden; `none` means the marker is absent or is something the shape cannot
  re-create (an image, authored `::marker` content, another counter style,
  `li::before` generated content): it stays in the background, the paragraph
  keeps its level and indent, and the emitter writes no bullet. Both sides
  read one decision, so a marker is never drawn twice or zero times.
  Measured 2026-12-03 (Chrome 158): the first version knew only disc and
  decimal, and a nested bullet list on the default theme (`ul ul` is `circle`)
  lost its bullets, because Chrome does not apply `-webkit-text-fill-color`
  to `::marker` and the rule meant to keep the marker painted had no effect.
  Alphabetic and Roman names can be redefined by an author `@counter-style`,
  so they are re-created only when every stylesheet is readable and none
  redefines the name. Measured the same day: a `file://` page cannot read
  `cssRules` of a linked or `@import`ed `file://` stylesheet (`SecurityError`),
  only of an inline `<style>`, so with `<link href="peitho.css">` every
  alphabetic or Roman list became `none`. The measurement document therefore
  embeds the theme CSS inline (`</style` escaped as `<\/style`); a deck whose
  CSS `@import`s another sheet keeps those markers in the background.
  The rule behind every case: a marker is re-created only when the page can
  prove the shape reproduces it, otherwise the glyph stays in the background.
  So a style is reported only for an `li` in `ol`/`ul` (another
  `display: list-item` element keeps its marker as pixels); the colour is the
  marker's text fill, not `color` (measured: an inherited
  `-webkit-text-fill-color` paints the bullet); a marker whose font family,
  size, weight or style differs from its item stays; a numbered item whose
  list or items set `counter-reset`, `counter-increment` or `counter-set` on
  `list-item` stays (measured: Chrome computes `none` for all three on plain
  lists); decimal numbers outside 1..=32767 (OOXML `startAt`), Roman outside
  1..=3999 and alphabetic outside 1..=26 stay (beyond `z` CSS continues `aa`,
  `ab`; PowerPoint for Mac draws `aa.`, `bb.`, `cc.` there, measured
  2026-12-03, so the cap is final); a
  `reversed` list or one with `li[value]` stays (native numbering cannot
  count down or jump); `lower-latin`/`upper-latin` are the
  alphabetic styles. A retained item hides `::first-letter`/`::first-line`
  only when that pseudo has text paint of its own: measured, adding a
  `::first-letter` rule to an item that had none splits shaping at the first
  letter and shifts the line by sub-pixels, which the layout guard rejects.
  A retained glyph marker is therefore kept by a mechanism that works for
  `::marker` (its `color`), and the Chrome pixel test covers every marker
  class.
- a `border-image` is background-owned like a background image; a box that
  has one never transfers its border to the shape.
- a raster keeps its compositing effects (`filter`, blend mode): isolation
  clears only the root's box paint.
- a `::first-letter`/`::first-line` that paints its own text (colour, fill,
  shadow, stroke, decoration, emphasis) is hidden with the same text-paint
  set as its element, by one helper for list and non-list text; inline
  declarations on the element cannot override an authored pseudo rule
  (measured). Known limit: a background on those pseudos is not recorded and
  stays in the background unreported.

- **decoration inside slot content never rides the background when it is
  representable** (design review 2026-12-02: `blockquote { border-left }`,
  inline-code backgrounds, and emphasized code-line bands would otherwise be
  baked in, stay behind when the text is edited, and give every such slide
  its own 2560×1440 background). An inline element's solid background becomes
  `a:highlight` on its runs; a solid box that belongs to a fragment but is not
  the fragment's own shape box (the blockquote bar, an emphasized line band)
  is reported as a `MeasuredDecoration` and emitted as a plain rectangle
  shape under the text, and is hidden in the background pass. DrawingML has
  no paragraph border, so the bar is a shape, not a paragraph property.
  In-content decoration that is not a solid box (gradient, shadow, image)
  stays in that slide's background and is listed in a `note:`.
- **a measured page number is never in the background**: it is drawn by the
  slide root's pseudo-element from `data-peitho-page-number`
  (`themes/base.css`), so the background pass hides that pseudo-element's
  text. Otherwise every slide's background would differ and the number would
  be drawn twice. The attributes are not removed (decided 2026-12-03, Task
  10, replacing the earlier rule): removing them reflows a theme that draws
  the number in flow, and when the number could not be measured (no shape is
  emitted and the export warns) removal would draw it zero times. An
  unmeasured page number therefore stays in the background as pixels, and a
  measured number's own box decoration stays with a diagnostic.
- **a raster capture covers the fragment's ink, not its box** (measured
  2026-12-03, `examples/math`: KaTeX's large delimiters extend 6.6 px above
  and 4 px below the display block, and a clip equal to the block cut them).
  The capture clip is the union of the fragment root and its descendants,
  inside the slide; the capture result reports both that clip and the
  measured fragment rect, and the picture is placed at the clip. The clip is
  snapped outward to whole CSS pixels (measured: Chrome rounds a 64.25 px
  clip up to a 129 px PNG at scale 2), so the PNG is exactly clip × scale
  and the picture is not resampled. Raster captures have a transparent
  background (measured: alpha 0 at the corners).
- **regression net:** `pptx_capture_pixels` runs in the CI `e2e` job against
  real Chrome and asserts decoded pixels (hidden text equals the background
  colour, generated bar and `currentColor` underline unchanged, raster
  corners transparent, PNG size). jsdom cannot evaluate the cascade or paint.

The background pass is the **last** thing done to the page, and the page is
thrown away afterwards, so nothing has to be restored.

The layout's background image is the most frequent background capture among
its slides; a slide whose capture differs (keyed CSS, layout scripts,
non-representable in-content decoration) gets its own `<p:bg>`. Same
inheritance rule as geometry. Captures are compared by a hash of their
**decoded pixels** (the `png` crate is already in the dependency tree), not of
the PNG file bytes, so equality never depends on encoder details. Emitting and
testing the per-slide `<p:bg>` override belongs to the slide-emission task
(Task 13), not only to its derivation. Static text written in layout HTML
(outside slots) is part of the background image and is not editable —
documented.

### Page numbers

Measured 2026-12-02 in PowerPoint for Mac 16.115: an
`<a:fld type="slidenum">` whose cached text is `99` on the first slide is
drawn as `1` — PowerPoint recomputes the field from the slide's actual
position on open.

- Measured schema rule: every `a:fld/@id` is a braced uppercase GUID. Keep
  deterministic IDs and field children in `a:rPr`, `a:pPr`, `a:t` order.
- `final` mode (one pptx slide per Peitho slide): position equals the logical
  number, so the number is a real `slidenum` field in the layout's `sldNum`
  placeholder. A total suffix (`current_of_total`) is literal text after the
  field.
- When the export contains step copies (`public_reveal: steps` and at least
  one slide with steps), positions no longer equal logical numbers, so every
  page number in that file is **literal text** in the same placeholder,
  carrying the logical number. It no longer renumbers if the recipient
  reorders slides; that is stated in the guide.
- Geometry and style come from the pseudo-element's computed style
  (`MeasuredPageNumber`): the content-box rectangle (the shape has zero
  insets, so padding must not offset the text), the run style, the text
  alignment and the line pitch. None of these has a default; the first
  implementation wrote a fixed left alignment and 30pt line spacing for the
  base theme's 18px number. A pseudo-element is measured only when
  it is a block-flow box, where `text-align` says where the text is; a flex
  or grid pseudo (`justify-content: center`) or an unsupported direction is
  "not measured" and takes the warning path below. Its transform override
  follows the slot rule: `(x, y, w)` compared, height the maximum. A theme that draws the number some other way gives
  no measurement; export then emits no page number and says so with a
  `warning:` (never silently).
- A slide with `page_number: false` has no `sldNum` shape.

### Links

Measured 2026-12-02 in PowerPoint for Mac 16.115: a hyperlink run with an
explicit `FF0000` fill is drawn in the theme's `hlink` color with an
underline; adding the `hlinkClr` extension
(`a:hlinkClick/a:extLst/a:ext/ahyp:hlinkClr val="tx"`) keeps the run's own
color (the underline stays).

- Absolute URLs with the scheme `http`, `https`, `mailto` or `tel` become
  external relationships with `hlinkClr val="tx"` so link text keeps its
  measured color. The list is closed (review 2026-12-03): any other absolute
  scheme (`javascript:`, `file:`, `data:`, a Windows path parsed as scheme
  `c`, a custom scheme) is kept as plain text with a `note:` naming the
  scheme reason, so a deck cannot plant a script or local-file link in the
  file it hands to other people. The decision is made once, where runs are
  validated, and the writer can read a link only as that classified target:
  an external target cannot be constructed anywhere else.
- A fragment-only (`#…`) or relative href has no meaning inside a pptx. Its
  text is kept as ordinary text with its measured style, no hyperlink is
  written, and each such link is listed in a `note:` — never dropped
  silently, never turned into a broken link.

Measured with xmllint 2.9.13, `url::Url` can serialize targets that
`opc-relationships.xsd` rejects as `xs:anyURI`. Task 15 adds ONE typed
relationship-target conversion after URL parsing: percent-encode raw `[`/`]`,
a `%` not followed by two hex digits, and every `#` after the first fragment
separator ONLY within path, query, and fragment, preserving valid escapes.
Never change the scheme or authority (userinfo, host, and port). Measured
authority control: `https://[::1]:8080/a` validates, while
`https://%5B::1%5D:8080/a` fails. The fixtures and Task 15 PowerPoint check cover
these four exact pairs:

| Parsed URL serialization | Relationship target |
| --- | --- |
| `https://example.com/a[1]?q=[x]` | `https://example.com/a%5B1%5D?q=%5Bx%5D` |
| `https://example.com/%zz` | `https://example.com/%25zz` |
| `https://example.com/#a#b` | `https://example.com/#a%23b` |
| `https://[::1]:8080/a[1]` | `https://[::1]:8080/a%5B1%5D` |

The hyperlink-colour extension is inside the measured lax `a:ext` wildcard:
wrong namespaces, element names, and values still validate. Task 15 therefore
byte-asserts its URI `{A12FA001-AC4F-418D-AE19-62706E023703}`, namespace
`http://schemas.microsoft.com/office/drawing/2018/hyperlinkcolor`, and `val="tx"`,
with mutation controls. XSD also permits `a:hlinkClick` without `r:id`; Task 15
adds the structural requirement that every such element has a non-empty `r:id`
resolving to a hyperlink relationship. Notes reuse the shared text-escaping seam
and retain at least one `a:p`, including when empty.

### Reveal steps

`public_reveal: steps` reuses the PDF steps expansion in the measure document
(the shared `viewer.js` expander and `stepState.ts`), so page `k` is measured
in its step-`k` DOM state. Fragments hidden at step `k` are not expected by the
totality check for that page. Each step page is a separate pptx slide with the
same layout; edits must be repeated per copy (same tradeoff as PDF).

This adds a third typed consumer path for `public_reveal`
(`DeckSettings` → `render_pptx_measure_document`); CLAUDE.md's "no other
renderer reads `public_reveal`" sentence is updated in the same PR.

## Package integrity by construction

`peitho_core::pptx::package::Package` is the only way to produce the zip:

- parts are added only through typed methods (`add_layout(master, …)`,
  `add_slide(layout, …)`, `add_notes(slide, …)`, and, on the writer of the
  part being created, `add_media(bytes, kind)` / `add_external_hyperlink(&RelationshipTarget)`)
  that **require the owning part**; the relationship is created in the same
  call, so an orphan part cannot be constructed;
- `[Content_Types].xml` and every `_rels/*.rels` are **derived** at
  serialization from the part registry; they are never written by hand. Every
  media extension gets a `Default`, every XML part an `Override`;
- relationship ids and slide ids are allocated by the package, never by
  callers; `sldIdLst` order is the insertion order;
- the notes master (with body/sldImg/sldNum placeholders including the
  `type="body" idx="1"` reference returned by `DesignParts::notes_body_reference_xml()`,
  derived from the master's placeholder-type enum and shared index constant),
  a handout-free minimal set,
  `presProps`, `viewProps`, and `tableStyles` are always emitted and wired;
- part names use `ppt/...` canonical paths with a deterministic order, so the
  same deck produces byte-identical output.

- relationship ids are unique across the whole package, not per part. Part
  bodies are caller-written XML strings, so an id used in a body is not
  type-checked; with package-wide ids, an id used in a part that did not
  allocate it is always absent from that part's `.rels`, which the structural
  checker detects (together with the relationship Type each `r:*` attribute
  and id-list entry requires);
- handles share a fresh, invariant lifetime brand per package, and a package
  has exactly one slide master and at least one layout by construction.
  `DesignBodies::new(xml, slide_master_body, first_layout_body, notes_master_body)`
  requires writers for both masters and the first layout; `xml` supplies the
  presentation and the two independent themes. `Package::build(design,
  |package, master, first_layout| …)` registers those parts before handing
  the package and branded master/layout handles to its closure. A package
  without a master or layout, or two masters sharing a theme, cannot be
  written through this API. `add_layout(master, …)` adds further layouts.
  The design half is therefore
  `pptx::design::build(&DesignInput, |package, parts: DesignParts<'p>| …)`
  (crate-private since Task 16; the public pipeline is plan → execute →
  `ImageBytes::load` → `pptx::build`):
  `DesignInput::new(slide_size, theme, first_layout, remaining_layouts)`
  requires a first layout and rejects duplicate layout names with
  `InvalidDesignValue`. Private fields and read-only accessors preserve
  these invariants.
  The design builder derives all bodies, including the first layout's writer,
  from that input, opens the package scope, adds the remaining layouts, and
  includes the supplied first layout handle in the branded `DesignParts`.
  It passes the package and
  `DesignParts` to the caller's closure, which adds slides (or nothing, for a
  design-only package) before `finish()`. A function returning a package
  together with handles cannot be expressed with a lifetime brand, and
  supplying the bodies separately from `pptx::design::build` would let two different
  `DesignInput`s meet in one package.

Each `LayoutInput` is constructed through
`LayoutInput::new(name, background_png: Option<PngBytes>, placeholders, page_number)`.
The constructor rejects duplicate placeholder names and multiple Title
placeholders with `InvalidDesignValue`. When a page number is present,
its synthesized `Slide number` name participates in the same uniqueness
check. Private fields and read-only accessors preserve those invariants.
`PngBytes::new(bytes)` checks the full
eight-byte PNG signature and exposes immutable bytes. The bytes are
signature-checked; decodability is not guaranteed. Each `LayoutParts`
keeps its branded handle and ordered placeholder definitions together;
slide emission takes `&LayoutParts` and obtains each `<p:ph .../>` reference
from `Placeholder::reference_xml()`, sharing the layout emitter's type/index
pairing and omitted title index.

Layout and notes-master `sldNum` placeholders hold a real field:
`<a:fld id="{7D01B867-1873-4EE1-85C6-786748B35920}" type="slidenum">`,
inside `a:p`, with cached text `‹#›`. Its GUID is a fixed valid constant for
deterministic output. Field children are emitted in schema order:
`a:rPr` (resolved run defaults), `a:pPr`, then `a:t`.

#151's measured cause is the regression test: the notes master owns its own
theme part and the presentation relates to the slide master's theme — pinned
by the structural checker, which requires exactly one theme relationship per
master and rejects a theme part targeted by both a slide master and the notes
master. The earlier suspects are kept as hygiene, not as #151 evidence: text
styles carry real level properties because the layouts inherit from them, and
typefaces are never empty because fonts are resolved. `Typeface::new` also
rejects a leading `+`, which DrawingML interprets as a theme-font reference,
and includes the rejected value in its diagnostic.

The notes-master title-placeholder measurement above is also pinned by the
structural checker: every `p:ph` in a notes-master part must explicitly use
one of `hdr`, `dt`, `sldImg`, `body`, `ftr`, or `sldNum`. An omitted type
defaults to `obj` and is rejected. The emitted notes master contains exactly
body/sldImg/sldNum, with the body at `idx="1"`.

The independent structural checker also requires every slide/notes master
part to be targeted by the presentation's matching relationship, and every
notes slide to use that presentation's notes master. Every `.rels` part must
have content type `application/vnd.openxmlformats-package.relationships+xml`;
invalid relationship sources return errors, including `[Content_Types].xml`.
Namespace-qualified `cNvPr` elements must have distinct numeric `id` values
within each part, including non-visual properties in DrawingML pictures.

## Verification

Positive packages use the combined test-only `assert_package_valid(bytes)`, or
`assert_package_valid_with(bytes, schema_root)` from CLI tests with an explicit
absolute vendor root. Both the structural and XSD check run: PresentationML's
schema accepts any of its global elements as a root, while the structural
checker pins the root to each part's content type. Keep both halves callable
for mutation tests. XML bytes and any declared encoding must be UTF-8
(the encoding name is case-insensitive); a legacy declaration over UTF-8 bytes
is rejected.

1. **Unit**: XML fragment assertions per part; a structural checker that reads
   the zip back and asserts every part has a content type, every relationship
   target exists, every part except the root is a relationship target, every
   `r:*` attribute and id-list entry resolves in its own part's relationships
   with the required Type, the required relationships of each part kind exist
   exactly once, and no theme is shared between a slide master and the notes
   master.
2. **Schema**: each generated XML part is validated with `xmllint --schema`
   against the ECMA-376 Transitional XSDs (PresentationML, DrawingML, shared
   types, relationships, content types), vendored under
   `crates/peitho-core/tests/ooxml-xsd/` as test data. peitho-core is not
   published; the schemas and Ecma's license remain separate from Peitho's MIT
   license.
   PresentationML and DrawingML main roots use `transitional/pml.xsd` directly:
   its import closure needs no location-less import, so no validation driver
   is used. Validation stays offline because of `--nonet` plus local relative
   schemaLocations in hash-pinned files. `XML_CATALOG_FILES` points at an empty
   local OASIS catalog, which only displaces the system catalog so a missing
   local file can never be resolved from the machine. A part passes only if
   xmllint exits 0 and stderr is exactly `<extracted path> validates\n`; any
   warning or other stderr is a failure reported with the full stderr. Unknown
   root namespaces, including WordprocessingML, fail. Parse, namespace, and
   schema diagnostics are collected across parts. `docProps/core.xml` is the
   one exception: its schema imports Dublin Core XSDs outside ECMA-376, so the
   independent checker accepts it only when all its bytes match a checker-owned
   literal. Any difference records a failure naming the ZIP path. A literal
   regression test covers the minimal and zero-slide fixtures and a one-character
   mutation; no Dublin Core schemas are vendored. Per-file checksums cover only
   the upstream schema trees, ignoring local documentation and OS/editor metadata.
   Whether Microsoft's
   Open XML SDK validator adds signal is measured, not assumed: Task 19 runs
   it once against the reproduced #151 package (shared theme); it joins CI
   only if it flags that package, because the XSDs do not. Runs in CI for a fixture matrix
   (minimal, two-column, code-emphasis, math, image-showcase, footnotes,
   incremental-reveal in both modes, notes).
3. **Visual E2E (Linux CI job)**: LibreOffice (`soffice --convert-to pdf`) +
   `pdftoppm`, Noto fonts incl. CJK installed so Chrome and LibreOffice render
   with the same fonts.
   - fidelity: each pptx page vs the Chrome render of the same page (from
     `export pdf`), perceptual hash, loose threshold;
   - regression: each pptx page vs committed golden PNG, tight threshold,
     `UPDATE_GOLDEN=1` to regenerate.
   Missing `soffice` under CI is a failure, not a skip (same stance as
   `PEITHO_CHROME_PATH`).
   Both tiers render inside one container image pinned by digest (LibreOffice
   and Noto versions fixed), in CI and for `UPDATE_GOLDEN=1` on a developer
   machine, so a runner image update cannot move the goldens and a Mac can
   regenerate them. A whole-page perceptual hash is too coarse for small text,
   so the fidelity tier additionally checks, for every measured fragment rect,
   that the pptx render has ink there and that its ink bounding box matches
   the Chrome render's within a tolerance (a missing line or a re-wrapped
   paragraph fails even when the page hash passes).
4. **PowerPoint, from the first package onward** (design review 2026-12-02:
   LibreOffice never shows a repair dialog and XSD validity does not imply
   "no repair", so finding this out at the last task would repeat #151).
   `scripts/pptx-powerpoint-check.sh <file.pptx>…` opens each file in
   PowerPoint for Mac and decides from the on-screen window list
   (`CGWindowListCopyWindowInfo`; a document window named after the file vs
   the nameless repair dialog). It requires Screen Recording permission for
   the terminal app, checked at startup with `CGPreflightScreenCaptureAccess()`;
   missing permission exits 2 with guidance. Neither Accessibility nor
   AppleScript automation permission is needed. `opened` must remain stable
   for three seconds; `repair` needs one second. Unreadable files report
   `unreadable`. Once further launches are refused because an external
   PowerPoint appeared, quitting failed, or a launch failed or timed out,
   remaining files report `skipped`.
   Every state other than `opened` fails. `repair` versus
   `timeout` is best-effort labelling, and a launch timeout warns that a
   PowerPoint instance may still be running. It is a required step of every task
   that adds XML vocabulary: Task 3 (minimal package and zero-slide design
   package), Tasks 13–15 (text, tables/pictures, links/numbers/notes), and
   Task 16 (full fixtures). The implementer runs it on a Mac with PowerPoint
   and pastes the result into the PR; Codex's sandbox and CI cannot.
5. **Attested manual checklist** (Task 21): placeholders editable, "Reset
   Slide" keeps position and formatting, "New Slide" from each layout looks
   right. The checklist file records a hash of the exporter sources
   (`crates/peitho-core/src/pptx/**`, `pptxMeasure.ts`); a test fails when the
   recorded hash is stale, so an exporter change cannot merge, and therefore
   cannot be released, without someone re-running the PowerPoint check.

## Fonts

Design review 2026-12-02, verified against `themes/base.css`: the slide font
stack is `"Inter", system-ui, …`. Inter has no Japanese glyphs, so Chrome
draws Japanese text with a later family, and when the web font cannot load,
code falls back from its first family to `ui-monospace`, which is not a real
font name. Writing "the first family of the computed stack" as `latin` and
`ea` would make PowerPoint substitute its own default and change widths and
line breaks.

- The fonts written to the pptx are the fonts Chrome **actually used**. For
  each distinct computed `font-family` list, the CLI asks Chrome over CDP
  (`CSS.getPlatformFontsForNode`) which platform font drew a probe of that
  family's Latin characters and which drew a probe of its CJK characters,
  using the characters the deck really contains for that family. The result
  is one `FontResolution` per CSS family: `latin` and, when the deck has CJK
  text in that family, `eastAsian`.
- `a:latin` and `a:ea` are written separately from that resolution (in the
  layout style, and on a run only when it differs).
- A resolved font with `custom: true` (loaded through `@font-face`, e.g. from
  `fonts:`) produces one `warning:` per family at export: recipients without
  that font will see substitution and different line breaks. Because the
  warning is driven by what was actually drawn, a declared but unused web font
  does not warn, and a web font used only through fallback does.
- Fonts are not embedded (v1).
- `CSS.getPlatformFontsForNode` is an experimental CDP method. Task 9 first
  measures that it reports the expected family for a Latin probe, a Japanese
  probe, and a web-font probe on macOS and Linux Chrome; if it does not, the
  task stops and reports instead of falling back to the first family.
- **Measured 2026-12-03, Chrome 158.0.8127.107, macOS (aarch64):** a Latin
  probe in `system-ui, sans-serif` reports `.SF NS` (`.SFNS-Regular`,
  `isCustomFont: false`); a Japanese probe whose first declared family does not
  exist reports `Hiragino Kaku Gothic ProN` (`HiraKakuProN-W3`), never the
  missing family; an `@font-face` probe reports `Playfair Display` with
  `isCustomFont: true`.
- **Measured 2026-12-03, Chrome 158.0.8127.36, Linux (x86_64, the CI `e2e`
  job, which installs `fonts-noto-cjk` so the Japanese probe is a real gate):**
  the same three probes report `DejaVu Sans`, `Noto Sans CJK JP`
  (`NotoSansCJKjp-Regular`, all 9 glyphs), and `Playfair Display` with
  `isCustomFont: true`. The gate holds on both platforms.
- **A report covers the node's whole subtree** (both platforms): querying
  `<p>plain <code>mono</code> <strong>Custom</strong></p>` returns three
  platform fonts with 7, 4, and 6 glyphs, aggregated per font and not in
  document order, while `<code>` and `<strong>` alone return their own font.
  A probe must therefore be a node whose subtree is exactly the text being
  asked about; asking an ancestor and taking one entry would guess.
- **A reported family is not always a name PowerPoint can use.** `system-ui`
  resolves to `.SF NS` on macOS, a private system font name.
  **Measured 2026-12-03, PowerPoint for Mac (same machine):** a slide with the
  same 24pt line in seven `a:latin` typefaces showed `.SF NS`, `SF Pro Text`,
  `.AppleSystemUIFont` and `system-ui` drawn exactly like the nonexistent
  `NoSuchFontXyz` (PowerPoint's substitute, about 9.5% narrower than Arial,
  where Chrome's `system-ui` is 1.9% narrower), while `Helvetica Neue` and
  `Arial` were honoured. So a private system font cannot be reproduced.
  Rule: the exporter writes the family Chrome reported, unchanged (it invents
  no replacement), and a resolved family whose name starts with `.` produces
  one `warning:` per family saying PowerPoint cannot use the system UI font,
  will substitute it with different widths and line breaks, and that naming a
  real font in the theme's `font-family` avoids it. It is the same class of
  warning as a custom font and is never silent.
- When one probe reports more than one platform font (some characters fell
  back), the font that drew the most glyphs is the resolution and a `note:`
  names the others; a tie is broken by the reported order being unusable
  (not document order), so by family name, and the note still lists all.
- **A probe is drawn exactly as the text it stands for.** Measured
  2026-12-03 (Chrome 158, `<html lang="zh-CN">`): a probe styled
  `all: initial` computes `-webkit-locale: auto` while the paragraph beside it
  computes `"zh-CN"`, even with a `lang` attribute on the probe itself, and
  Chrome picks the Han fallback and the generic families by locale. The probe
  therefore sits under `<body>`, inherits the deck language, and sets only
  the `font` shorthand (style, weight, size, family list) and its own
  positioning. Its identity is (CSS family, script class, bold, italic) for
  every combination the deck uses; one `FontResolution` per CSS family is the
  actual family that covers the most deck characters (occurrences summed
  over the variants that resolved to it; ties by family name), and one
  `note:` per variant names a variant that resolved to a different actual
  family. Custom-font and private-font warnings are issued only for families
  the pptx names; a font that was drawn but is not written is a note. Inside
  one probe only Chrome's per-font glyph counts over the distinct probed
  characters are available. The probe pins `display`, `visibility`,
  `content-visibility` and `opacity` so deck CSS cannot hide it (measured:
  `body > span { display: none }` made Chrome report no fonts).
- Measured the same day: `document.fonts.load()` rejects (`NetworkError`)
  when a matching `@font-face` cannot load, while the page simply draws the
  fallback and the measurement document's terminal error listener is not
  tripped. The probe ignores that rejection; the platform-font report is the
  only authority, so an unloadable web font resolves to the fallback Chrome
  drew.
- Script classes: CJK, kana, Hangul and the halfwidth/fullwidth forms
  (including U+FF61–FF64) are East Asian; everything else is probed as Latin.
  Variation selectors and joiners are not probed. `latin` is always measured:
  a family variant with no Latin-class deck characters (East Asian text only,
  or only empty runs) is probed with the single character `A`, with weight 0,
  so it never outvotes real text and is never a copy of the East Asian
  answer.
- Planning diagnostics are reported once per logical slide and fragment, not
  once per reveal-step page.
- With `lang: ja`, Chrome draws the generic `monospace` with `Osaka`
  (Osaka-Mono's family name) on macOS. PowerPoint for Mac draws typefaces
  named `Osaka` and `Osaka-Mono` with the real fonts (measured 2026-12-03
  against a nonexistent face on the same slide), so the name is written
  unchanged with no warning.

- The measurement document lays out without scrollbars
  (`html { scrollbar-width: none }`). A `captureBeyondViewport` screenshot
  makes Chromium hide scrollbars; with Linux's classic 15px scrollbar the
  `<html>` box was 1265px wide when measured and 1280px after the first
  background capture, so the capture layout guard failed every multi-page
  deck from its second page (measured in a Linux container, 2026-12-04).

## CLI

```
peitho export pptx <deck.md> [-o out.pptx]   # default: <deck>.pptx next to deck.md
```

`OutputFile` rules from `export pdf`/`export html` apply (an output that
contains an input is refused). Exit codes and error presentation match
`export pdf`, except that a failure of a Rust-side stage after capture (image
loading, package build, writing) is headlined `PPTX export failed` rather than
`Chrome PPTX export failed`. Deadlines bound lack of progress, not total time:
start-to-readiness, the measurement call, capture setup, each capture
operation and the final discard each get a fresh Chrome one-shot timeout. Before the
measurement call the export waits for the page to settle (Issue #809): network
idle over CDP, then a DOM-quiet period on the page; see
`docs/plans/2026-12-06-pptx-settle-wait.md`. After `pptx::build(&ImageBytes) -> Result<PptxOutput>` succeeds,
Task 17 renders `output.diagnostics` (the single stream, which already
contains Task 11's planning diagnostics) through `peitho::labels::LabelStyle` before writing
`output.bytes`; every `note:` and `warning:` uses that formatter, never a literal
prefix. Emission diagnostics name page/slot and appear once per logical slide;
step copies repeat speaker-note content but do not repeat emission diagnostics.

## Non-goals (v1)

- PowerPoint animations for reveal (decision 2 chose step slides).
- OMML math; math is rasterized (decision 1).
- Font embedding; `.potx` input; `.key` output.
- Editable layout-static text outside slots (it is background).
- `.potx` theme output (see the next section).

## Future extension: theme export (.potx)

Author request (2026-12-02): v1 does not implement it, but the pptx design must
let theme export be added on top later without restructuring. The seam v1
commits to: **master and layout generation is separate from slide generation
and callable on its own.** The design half (presentation size, theme, slide
master, notes master, the used slide layouts with their placeholders and
backgrounds) is produced from the measured layouts alone and registers its
parts in the typed `Package` without needing any slide. Slide emission takes
that design half as input and only adds slides, notes slides, and their media.
A `.potx` writer then reuses the design half unchanged and differs only in the
main content type (`…presentationml.template.main+xml`) and an empty slide list.

What theme export still needs, recorded so it is not rediscovered:

1. **Output shape**: a `.potx` containing the master and layouts only, with no
   slides.
2. **CSS variable → theme slot convention**: the theme's 12 color slots
   (`dk1`, `lt1`, `dk2`, `lt2`, `accent1`–`accent6`, `hlink`, `folHlink`) and
   the major/minor (heading/body) fonts need a stated mapping from theme CSS
   custom properties, e.g. `--peitho-accent` → `accent1`. v1 derives theme
   colors and fonts from measurements; a template that PowerPoint users restyle
   needs a named, documented convention instead.
3. **What to measure**: a template has no content. Whether layouts are measured
   empty or with built-in sample content per slot is undecided (author
   decision pending); v1 measures real slides, so the measurement contract must
   not assume content exists for every slot when this is added.
4. **List levels 1–9**: a template must define `a:lvl1pPr`–`a:lvl9pPr` (bullet,
   indent, size) in the master body style and placeholder list styles. v1
   needs levels One through the highest level a deck uses; theme export
   must derive all nine.

## File structure

```
crates/peitho-core/src/pptx/
  mod.rs        build(&FontResolvedMeasurement, …) -> Result<PptxOutput>
                PptxOutput { bytes: Vec<u8>, diagnostics: Vec<PptxDiagnostic> }
  package.rs    typed Package, content types + rels derivation, zip writer
  design.rs     slide-independent build(&DesignInput, |package, DesignParts| …); checked conversions
  master.rs     slideMaster, theme, notes master, presentation.xml
  layout.rs     slideLayout + placeholder geometry/background selection
  slide.rs      slide shapes, runs, tables, pictures, notes slides
  measure.rs    PptxMeasurement contract (serde + ts-rs) + totality check
crates/peitho-core/src/render.rs   render_pptx_measure_document, MeasureAnnotations
crates/peitho-core/tests/support/pptx_package.rs   independent checker; literal contracts only
crates/peitho-core/tests/support/pptx_fixtures.rs  shared emitter-based fixtures
crates/peitho-core/tests/ooxml-xsd/   vendored ECMA-376 XSDs
crates/peitho/src/main.rs          ExportCommand::Pptx, export_pptx
crates/peitho/src/cdp.rs           Runtime.evaluate JSON, clipped screenshot
crates/peitho/tests/export_pptx.rs Chrome-gated E2E + LibreOffice visual tests
packages/peitho-present/src/pptxMeasure.ts → dist/pptx-measure.js (committed, drift-checked)
```
