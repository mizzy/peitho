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
- Suspected causes from #151 (never confirmed): empty `<p:defaultTextStyle/>`,
  empty `<p:titleStyle/>` etc. in the master, `<a:ea typeface=""/>` in the
  theme, no `<p:bg>` on the master, and notes slides referencing a
  `ph type="body" idx="1"` the notes master lacked.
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
2. **Reveal steps** follow `public_reveal`, exactly like PDF export: `final`
   (default) emits one fully revealed slide per Peitho slide; `steps` emits one
   pptx slide per step position 0..N. No new frontmatter key.
3. **Geometry source**: every rendered slide is measured; a layout's
   placeholder rect is the most frequent measured rect of that slot across the
   slides using the layout; a slide whose measured rect equals it writes no
   `<a:xfrm>` (pure inheritance), a slide that differs (keyed CSS,
   content-sized slots) keeps the `<p:ph>` reference and overrides
   `<a:xfrm>`. Only layouts actually used by the deck become slide layouts.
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
   └─ peitho_core::pptx::build(&deck, &measurement, images) ──▶ Package ──▶ zip bytes
```

- The audience is `BuildTarget::Public`: present-only slides and drafts never
  reach the exporter, and no edit annotations exist.
- Chrome is driven exactly like PDF export (`--remote-debugging-port=0`,
  readiness attribute polled over CDP, no `--print-to-pdf`, no virtual time).
  `CdpClient` gains `Runtime.evaluate`-returns-JSON and clipped
  `Page.captureScreenshot` at `deviceScaleFactor: 2`. Missing Chrome, a page
  error, or a missing readiness attribute fail the export loudly; there is no
  fallback.

### Fragment identity and the no-silent-drop seam

The measure document renders slots with a closed annotation variant (the same
technique as `EditAnnotations`, a new `MeasureAnnotations::On` that only
`render_pptx_measure_document` can request): every top-level slot fragment
carries `data-peitho-frag="<slot>:<n>"`. `dist/`, PDF, present, and preview
never carry it (publish's annotation check is extended to reject it).

The measurement reports per page, per fragment. The Rust builder walks the
**IR** (`RenderedSlide` slots and fragments), not the DOM, and requires a
measurement for every fragment visible at that page's step. A missing or extra
fragment measurement is a hard export error naming the slide key, slot, and
fragment — the Rust side is the totality authority, the browser only supplies
geometry and computed style. This is the single seam that makes "a code block
silently disappeared" unrepresentable.

### Measurement contract (ts-rs, `bindings/`)

Defined once in peitho-core, generated to `bindings/`, imported by
`packages/peitho-present/src/pptxMeasure.ts` (built to committed
`dist/pptx-measure.js`, drift-checked like `viewer.js`):

```
PptxMeasurement { canvas: {w,h}, pages: Vec<MeasuredPage>, fonts: Vec<UsedFont> }
MeasuredPage    { key, step, slots: Vec<MeasuredSlot>, pageNumber: Option<MeasuredBox> }
MeasuredSlot    { name, rect, fragments: Vec<MeasuredFragment> }
MeasuredFragment{ id, rect, box: BoxStyle, content: MeasuredContent }
MeasuredContent = Text { paragraphs } | Table { columns, rows } | Picture { src } | Raster
MeasuredParagraph { align, level, list: Option<ListMarker>, spaceBefore, lineHeight, runs }
MeasuredRun     { text, font, sizePx, color, bold, italic, underline, strike, href: Option<String>, breakBefore }
UsedFont        { family, source: System | Deck }   // Deck = loaded via @font-face
```

`Raster` carries no data; the CLI captures it by `id` with a clipped screenshot.
Code fragments are `Text` whose runs carry the computed color of each `hl-*`
span (syntax highlighting is reproduced as per-run color, never an image);
stepped/static code emphasis is whatever the computed style is at that page's
step.

## Mapping rules

| Peitho | pptx |
|---|---|
| canvas `aspect_ratio` px | `sldSz` = px × 9525 EMU (16:9 → 12192000×6858000) |
| layout used by the deck | one `slideLayout` under one `slideMaster` |
| slot `title` | `ph type="title"` |
| any other text-bearing slot (`inline`/`blocks`/`text`/`list`/`code`) | `ph type="body" idx=N` (N stable per layout, in slot declaration order) |
| slot accepting `image` | `ph type="pic" idx=N` |
| page number (`page_numbers`) | `ph type="sldNum"` with `<a:fld type="slidenum">` |
| non-text decoration | layout background image (`<p:bg><p:bgPr><a:blipFill>`) |
| speaker notes | notes slide body placeholder (plaintext) |
| link | `a:hlinkClick` with an external relationship |

### Placeholder content

- Text fragments of a slot go into that slot's placeholder as `<a:p>`/`<a:r>`
  with explicit run properties (size `px×75`, color, bold/italic/underline,
  first family of the computed font stack as `latin` and `ea`; never an empty
  typeface). Paragraph spacing comes from measured gaps. Autofit is off
  (`<a:normAutofit/>` is not used; text overflow in PowerPoint mirrors the
  HTML).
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
  solid cell fill and solid borders.

### Background and decoration

For each page Chrome captures the slide twice-separated: the measurement pass,
then a **background pass** in which everything reproduced as a shape is
hidden. The rule for hiding is per element and principled:

- an element that becomes its own shape (table, picture, raster, code block
  box) is hidden entirely **iff** its box decoration is representable as shape
  properties (solid background, solid uniform border, uniform radius); its
  fill/border then ride the shape's `spPr`. Otherwise (gradient, shadow,
  image background) only its content is hidden and the decoration stays in
  the background image;
- text in placeholders is hidden with `color: transparent` (plus
  `text-shadow`/`-webkit-text-stroke`/decoration color), so slot boxes and
  layout ornaments stay.

The layout's background image is the most frequent background capture among
its slides (byte-identical PNG hash); a slide whose capture differs (keyed CSS,
layout scripts) gets its own `<p:bg>`. Same inheritance rule as geometry.
Static text written in layout HTML (outside slots) is part of the background
image and is not editable — documented.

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

- parts are added only through typed methods (`add_slide(layout)`,
  `add_layout(master)`, `add_media(owner, bytes, ext)`, `add_notes(slide)`, …)
  that **require the owning part**; the relationship is created in the same
  call, so an orphan part cannot be constructed;
- `[Content_Types].xml` and every `_rels/*.rels` are **derived** at
  serialization from the part registry; they are never written by hand. Every
  media extension gets a `Default`, every XML part an `Override`;
- relationship ids and slide ids are allocated by the package, never by
  callers; `sldIdLst` order is the insertion order;
- the notes master (with title/body/sldImg/sldNum placeholders including the
  `type="body" idx="1"` notes slides reference), a handout-free minimal set,
  `presProps`, `viewProps`, and `tableStyles` are always emitted and wired;
- part names use `ppt/...` canonical paths with a deterministic order, so the
  same deck produces byte-identical output.

#151's suspected causes become explicit test cases: no empty text-style
elements (master `titleStyle`/`bodyStyle`/`otherStyle` and
`defaultTextStyle` carry real `a:lvl1pPr`), no empty `typeface`, master
always has `<p:bg>`.

## Verification

1. **Unit**: XML fragment assertions per part; a structural checker that reads
   the zip back and asserts every part has a content type, every relationship
   target exists, every part except the root is a relationship target, and no
   empty typeface/text-style elements exist.
2. **Schema**: each generated XML part is validated with `xmllint --schema`
   against the ECMA-376 Transitional XSDs (PresentationML, DrawingML, shared
   types, relationships, content types), vendored under
   `crates/peitho-core/tests/ooxml-xsd/`. Runs in CI for a fixture matrix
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
4. **Manual**: open the fixture decks in PowerPoint (macOS) once per release
   that touches the exporter: no repair dialog, placeholders editable,
   "Reset slide" keeps content in place. LibreOffice does not show repair
   dialogs, so this step is not replaceable.

## Fonts

`UsedFont` with `source: Deck` (a family loaded through `@font-face`, e.g. from
`fonts:`) produces one `warning:` per family at export: recipients without that
font will see substitution and different line breaks. Fonts are not embedded
(v1).

## CLI

```
peitho export pptx <deck.md> [-o out.pptx]   # default: <deck>.pptx next to deck.md
```

`OutputFile` rules from `export pdf`/`export html` apply (an output that
contains an input is refused). Exit codes and error presentation match
`export pdf`.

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
   indent, size) in the master body style and placeholder list styles. v1 only
   needs the levels a deck actually uses; theme export must derive all nine.

## File structure

```
crates/peitho-core/src/pptx/
  mod.rs        build(&Deck<Rendered>, &PptxMeasurement, …) -> Result<Vec<u8>>
  package.rs    typed Package, content types + rels derivation, zip writer
  design.rs     build_design(&DesignInput) -> DesignParts: the slide-independent half
  master.rs     slideMaster, theme, notes master, presentation.xml
  layout.rs     slideLayout + placeholder geometry/background selection
  slide.rs      slide shapes, runs, tables, pictures, notes slides
  measure.rs    PptxMeasurement contract (serde + ts-rs) + totality check
crates/peitho-core/src/render.rs   render_pptx_measure_document, MeasureAnnotations
crates/peitho-core/tests/ooxml-xsd/   vendored ECMA-376 XSDs
crates/peitho/src/main.rs          ExportCommand::Pptx, export_pptx
crates/peitho/src/cdp.rs           Runtime.evaluate JSON, clipped screenshot
crates/peitho/tests/export_pptx.rs Chrome-gated E2E + LibreOffice visual tests
packages/peitho-present/src/pptxMeasure.ts → dist/pptx-measure.js (committed, drift-checked)
```
