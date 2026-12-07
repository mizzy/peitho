# Keynote Interchange Format export (`peitho export keyx`) — design

**Status: DRAFT, not approved.** First written 2026-12-07 on macOS 15 with
Keynote 14.3; the Keynote 16 measurements below were taken the same day
after the author's Mac was updated (macOS 27.2.1, Keynote Creator Studio
16.0). Statements about Keynote's behaviour are measurements unless they say
otherwise. No implementation plan exists yet and no implementation may start
until the author approves this document.

## Goal

"チャレンジするのはいいんじゃないかな" (author, 2026-12-07): try a Keynote
export, as a technical challenge, on the officially documented Keynote
Interchange Format. The trigger is a reply to the PowerPoint-export
announcement asking "Keynote はどうですか" with a link to Apple's
`creator-studio-doc-format` repository.

What is blocked today: a Peitho deck reaches Keynote only as a `.pptx` that
Keynote converts on open (measured to work in Keynote 14.3, see "Measured
facts"). There is no output that Keynote reads as its own documented format.

## Author decisions (2026-12-07)

1. **Real-Keynote verification**: the author's Mac was updated (macOS
   27.2.1) and Keynote 16 installed, so it runs on the development machine. Acceptance in
   real Keynote is part of the design (see "Verification").
2. **Guide note for today's route**: a separate, docs-only PR documents that
   the existing `.pptx` opens in Keynote and can be saved as `.key`. It ships
   before, and independently of, this feature.
3. **Purpose**: a technical challenge first; there is no named recipient yet.
4. **v1 content scope**: "pptxと同じ対応で" — the same support as
   `peitho export pptx`: the same content is native, the same content is a
   picture of itself, and the export is total with every departure reported.
5. The format being beta (`1.0 beta`) is understood and accepted.

## The format (facts, with sources)

- A `.keyx` file is a ZIP archive: `main.json` (a `Presentation`),
  `manifest.json` (`{"package_version":"1.0"}`), `presets.json`, and a flat
  `Data/` directory of media. Plain UTF-8 JSON; no protobuf.
- Apple publishes the documentation
  (<https://developer.apple.com/documentation/keynoteinterchangeformat>) and a
  JSON Schema archive (draft 2020-12, 242 files, downloadable without login).
  The documentation states that the schemas are authoritative.
- Apple's Python library `creator-studio-doc-format` (Apache-2.0, v0.1.0, one
  public commit, no outside contributions accepted) reads, writes, and
  validates `.keyx` without Keynote. `validate_document` checks rules the
  schema cannot state (references, resources, presets).
- Keynote 16.0 (2026-11-18, macOS 26.0 or later) imports and exports `.keyx`
  for every user (beta). Keynote 14.3 does not open it (measured: no document
  opens and no error is shown).
- `.keyx` is an interchange format, not Keynote's native `.key`. A user gets
  a `.key` by opening the `.keyx` in Keynote 16 and saving.
- The format can express: custom slide layouts that replace the theme's
  (`theme.slide_layouts`, each with a background fill, which may be an
  image), predefined placeholders (`title`, `body`, `object`, `slide_number`)
  and tagged placeholders, text as paragraphs of styled runs, list styles
  with levels and numbering, tables, images, presenter notes (`Slide.note`),
  and links on text.
- The format (1.0) cannot express: builds and transitions, Skip Slide, slide
  numbers inserted in text, links on objects, and "the body text styles a
  slide layout sets for each indent level".

## Measured facts (2026-12-07, this machine: macOS 15.7.9, Keynote 14.3)

Artifacts: `/Users/mizzy/tmp/peitho-keynote-exp/` (see its `NOTES.md`).

- A hand-written `main.json` (plain dictionaries, no Apple library) with one
  custom layout, `title` and `body` placeholders, nested and numbered lists,
  bold and italic runs, a text link, presenter notes, an image, and an image
  background passes both `validate_document` and a generic JSON Schema
  validator. Both reject a deliberately broken file with a located message.
- The existing `.pptx` export opens in Keynote 14.3 with one warning (missing
  fonts). Layouts, title/body placeholders, native tables, and notes survive;
  saved as `.key`, slides follow edits to their slide layout.

## Measured facts (2026-12-07, macOS 27.2.1, Keynote Creator Studio 16.0)

Keynote 16 is a separate App Store app (`com.apple.Keynote`,
`/Applications/Keynote Creator Studio.app`); Keynote 14.3
(`com.apple.iWork.Keynote`) stays installed beside it, so scripts address
the app by bundle id. Artifacts: `/Users/mizzy/tmp/peitho-keynote-exp/k16/`.

Opening the hand-written `hand.keyx`:

- It opens without a dialog. The custom layout appears under its name, the
  `title` and `body` placeholders are Keynote's own title and body (the
  Appearance checkboxes follow `is_visible`), geometry is exact, presenter
  notes are present, bold, italic, the link, bullets, numbering and Japanese
  text render, and the document saves as `.key` by script.
- **Geometry follows the layout.** Moving the layout's title by (+100, +50)
  moved the slide's title from (54, 48) to (154, 98); the body followed its
  layout placeholder the same way. The geometry a slide repeats in `.keyx`
  does not detach it.
- **Text style follows only where the slide does not state it.** The test
  file wrote an explicit run style on the slide, and changing the layout
  title's size from 42 to 60 left that slide at 42, while a new slide made
  from the layout got 60. A slide must therefore carry only its differences
  from the layout, as the pptx export does.
- `ListLevelType.text_indent` is not points: a value of `18` produced an
  indent of roughly a third of the slide. Keynote's own export writes values
  such as `1.159` (see below). List labels did not take the run's colour.

How Keynote 16 writes a Peitho deck (the existing `.pptx`, opened and
exported with File > Export To; files `mini.keyx`, `tour.keyx`):

- `theme` carries `locale` and `slide_layouts` (no `name`); each layout has
  an `identifier` (UUID), `name`, an image `background`
  (`technique: "stretch"`, resource in `Data/`), and `contents`.
- A layout placeholder is a `textbox` with `source_kind: "placeholder"`,
  `placeholder_info.defined.kind` `title` or `body`, prompt text, and a
  `preset_identifier` naming a text-box style preset. That preset holds
  `paragraph_properties.preset_identifier` (a paragraph style preset with the
  full `character_properties`: font, size, colour, bold) and
  `layout_properties` (padding, `vertical_alignment`, `shrink_to_fit`).
  The pptx `code` placeholder became a `shape` with
  `placeholder_info.tagged`.
- A slide placeholder repeats the geometry and the same `preset_identifier`
  and writes runs **without** a style; only differing runs name a character
  preset (bold, italic, inline code), and a link is a `hyperlink` constituent
  whose run uses `character-style-hyperlink`.
- Lists: each paragraph names a list-style preset and its `list_level`; the
  preset's levels hold `label`, `label_indent` (points) and `text_indent`
  (a ratio).
- The file holds 222 presets (380 KB) and a `stylesheet` of named styles for
  a five-slide deck. A generated file needs far fewer; which are required is
  not measured.
- Notes are `Slide.note` paragraphs with a `note-0-liststyle` preset.
- `.keyx` export is a menu command only: Keynote's scripting dictionary has
  no export format for it, and `save ... in "x.keyx"` by script hung behind
  an autosave error dialog.

A deliberately broken file (missing image resource, unknown layout name, an
invalid `underline` value) still opened: the image object was dropped, the
slide fell back to the first layout, and Keynote opened a separate
"警告" (Warnings) panel. The panel's text was not read (it shows its content
only while the document window is frontmost). So Keynote drops content it
cannot read without stopping; the exporter cannot rely on Keynote to refuse a
bad file.

## Supported uses

The list is closed. A form that is not listed is not supported.

```sh
peitho export keyx                      # deck.md in the current directory → deck.keyx
peitho export keyx slides.md            # → slides.keyx next to the deck
peitho export keyx slides.md -o out.keyx
```

The deck is built as `BuildTarget::Public`, like `export pptx`. For that
deck, each of the following is native, editable Keynote content. This is the
content `export pptx` makes native today; every entry is an existing Peitho
form, not a new one.

```markdown
# Title                          <!-- inline slot text → layout placeholder -->

Body paragraph with **bold**, *italic*, ~~strike~~, `code`, and a
[link](https://example.com/).

- Bullet
  - Nested bullet
1. Numbered item

| Name | Value |
|------|-------|
| a    | 1     |

![](img/photo.png)

<!-- A speaker note. -->
```

````markdown
```rust
fn main() {}
```
````

- Layout decoration is the slide layout's background image, as in pptx.
- Page numbers (`page_numbers` frontmatter) are exported as in pptx.
  Not yet measured: whether the `slide_number` placeholder can carry the
  measured position and style, or the number stays a literal.
- `public_reveal: steps` produces one slide per reveal position, as in pptx
  (the format has no builds).
- A fragment that pptx export rasterizes, hides with a `note:`, or turns
  into a whole-slot picture gets the same treatment here, for the same
  reasons, reported in the same diagnostics stream.

## Not supported

| Form a reader might expect | What happens instead |
|---|---|
| Writing a native `.key` | Not produced. The user opens the `.keyx` in Keynote 16 and saves. |
| Opening the output in Keynote 15 or earlier | Keynote does not open it. The guide points those users to `export pptx`. |
| Keynote builds or transitions for reveal steps | Not produced (the format has none). Steps are separate slides under `public_reveal: steps`, otherwise slides are fully revealed. |
| `skip` slides marked as skipped in Keynote | Left as today for public outputs: the slide is exported as a normal slide (the format has no Skip Slide). |
| A Keynote theme file or theme input | Not produced and not read. Layout HTML and CSS stay the only design source. |
| Font embedding | Not done, as in pptx; `@font-face` fonts get the same warning. |
| Math as native equations, video, layout-static text as editable text | Same as pptx: rasterized or left in the background, with the same `note:`. |
| Converting `.keyx` to `.key` through Apple's web API | Not done (needs developer keys and uploads the deck to Apple). |
| Reading or importing `.keyx` | Not supported; export only. |
| A `.keyx`-specific frontmatter key or CLI option beyond `-o` | Rejected by the existing unknown-key / unknown-option errors. |

## Approach (proposed; not yet reviewed against alternatives with the author)

Generate `.keyx` in Rust from the same pipeline that feeds `pptx::build`.
Rejected without further study: building a `.key` through AppleScript (no
links, list control, or placeholder creation in the scripting dictionary;
macOS-only) and writing the native IWA `.key` (undocumented, version-bound).

### Shared with `export pptx` (reuse, do not copy)

- The private measurement document, the measurement wire types, settling,
  capture planning and execution (`CapturePlan`, `CaptureExecutor`,
  `ImageBytes`), and the CDP lifecycle.
- Layout derivation: the weighted-mode vote for slot geometry and text
  styles, group partitioning (`position_slot`), text geometry
  (`position_text`), backgrounds by pixel hash.
- The page-side classification of what can be native, the per-fragment
  raster fallback, hidden-by-CSS, and the single diagnostics stream.
- `OutputFile` rules and error presentation.

Open design question: derivation today yields OOXML-shaped integers (EMU,
hundredths of a point). `.keyx` uses points as JSON numbers. Whether the
derivation output is made unit-neutral or `.keyx` converts from the existing
integers is decided in the plan, after reading `pptx::layout::derivation`.

### Specific to `.keyx`

- A typed emitter for `main.json`/`presets.json`/`manifest.json` and the ZIP
  container (types, not string building, as in the pptx package).
- Mapping the derived layout to a `SlideLayout` with placeholders and
  presets, and slides to placeholder/user `SlideObject`s.
- Which Peitho slots become `title`/`body` (one each per layout) and which
  become tagged placeholders or plain text boxes.
- Text mapping: runs, paragraph properties, list styles and numbering
  (`list_start` does not continue on its own), links as `HyperlinkField`.
- Table mapping to `Table` (rows, cells, strokes, padding).
- Diagnostics wording that says "Keynote" where pptx says "PowerPoint".

### Questions that decide the mapping

Answered by the measurements above:

1. A slide placeholder follows its layout's geometry; it follows text style
   only for properties the slide does not write.
2. Keynote's own export is the reference shape: text-box preset → paragraph
   preset → character properties, slide runs unstyled unless they differ.
3. List levels are written per paragraph (`list_level` plus a list-style
   preset), in the layout prompt and on slides.

Still to measure in Keynote 16, before the mapping is fixed:

4. How a text box's `layout_properties` padding, `vertical_alignment`,
   `shrink_to_fit`, and the first line's position map to the measured CSS
   geometry (pptx needed a measured rule for each).
5. Which character properties render as inline-code background, highlight
   and strikethrough (`background_color` and `strikethrough` exist).
6. The minimal set of presets and stylesheet entries a generated file needs,
   and the unit of `text_indent`.
7. The text of the Warnings panel for each kind of dropped content, and
   whether it can be read by script, so a test can assert "no warnings".
8. Native tables: not yet opened from a generated `.keyx`.

## Verification

- **Structure, every platform, CI**: the generated `main.json`,
  `manifest.json`, and `presets.json` are validated in tests. Open decision
  (author): validate with Apple's Python library in CI, or with the JSON
  Schema files from Rust. The schema files are marked "All rights reserved",
  so vendoring them needs a rights check first; the Python library is
  Apache-2.0 but needs Python 3.13+ in CI.
- **Real Keynote, the acceptance gate**: structural validity is not evidence
  that Keynote shows the deck correctly (the pptx work found a package that
  every validator passed and PowerPoint repaired). Therefore:
  - before the mapping is designed in detail, the open questions above are
    answered in Keynote 16 and recorded in this document;
  - each implementation task that adds a content kind ends with opening its
    output in Keynote 16 (scripted where the dictionary allows, looked at on
    screen otherwise) before the PR is reported as done;
  - a manual acceptance checklist with a source-hash attestation, modelled on
    `docs/testing/editable-pptx-powerpoint.md`, gates changes to the
    exporter.
- Visual regression against a pinned renderer is not available: nothing but
  Keynote on macOS 26 renders `.keyx`. CI cannot run Keynote.

## Open questions for the author (ask one at a time, in this order)

1. Validator in CI: Apple's Python library, or JSON Schema from Rust (after
   a rights check on the schema files)?
2. After the Keynote 16 measurements: approve the placeholder mapping
   (which slots become `title`/`body`).
3. Approve the approach section once alternatives have been presented.

## File structure

To be written with the plan. Expected shape: `crates/peitho-core/src/keyx/`
beside `pptx/`, with shared derivation moved or exposed rather than copied,
and `peitho export keyx` wired like `export pptx`.
