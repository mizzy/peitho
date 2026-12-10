# Editable Keynote acceptance checklist

This checklist records observations in real Keynote 16 for the
[Keynote export plan](../plans/2026-12-07-keyx-export.md) and
[approved design](../specs/2026-12-07-keyx-export-design.md).
Package and reference tests do not establish that Keynote opens or renders a
package correctly. Complete Task 1's manual check before starting Task 2.

## Task 1: generate and open the minimal package

Generate the artifact and its equivalent Peitho source without Chrome:

```sh
KEYX_ARTIFACT_DIR=.screenshots/keyx \
  cargo test -p peitho --test export_keyx keyx_minimal_package -- --exact --nocapture
shasum -a 256 .screenshots/keyx/minimal.keyx
```

The matching source is in `.screenshots/keyx/minimal-source/`: `deck.md`,
`layouts/minimal.html`, and `css/minimal.css`. Retain these for the later
PDF comparison; no visual comparison has been performed in Task 1.

On the development Mac, open the package in Keynote 16 by application path.
Keynote 14 may also be installed and cannot open `.keyx`:

```sh
open -a "/Applications/Keynote Creator Studio.app" .screenshots/keyx/minimal.keyx
```

1. Record the actual Keynote version and the generated package's SHA-256.
2. Record whether the document opens and whether any dialog or Warnings panel
   appears. Write down the text of any warning.
3. Inspect the slide layouts: exactly one layout named `minimal`, containing
   exactly one title placeholder.
4. Inspect the slides: exactly one slide based on that layout, displaying
   `Title` in its editable title placeholder.
5. Record the observed layout count, title, slide count, and open outcome below.
   Mark any check that could not be performed as pending; do not infer an
   application outcome from JSON or test results.

## Schema cache

The default schema cache, `.screenshots/keyx/schema-cache`, is per checkout:
a new git worktree is cold. Set `PEITHO_KEYX_SCHEMA_CACHE` to an absolute
path to share one cache across worktrees. A relative value resolves against
the repository root; an empty value is an error. A cold cache requires curl
and network access. To warm it while online:

```sh
cargo test -p peitho --test export_keyx keyx_schema_warm_cache -- --exact --nocapture
```

## Task 3: inspect structure, warnings, and slide comparisons

Run on the development Mac with a visible desktop and Keynote 16 installed.
The wrapper compiles Swift into a temporary directory. It resolves
`com.apple.Keynote`, checks installed alternatives if LaunchServices selects
another major version, and opens a uniquely named scratch copy with the
selected Keynote 16 application. It closes only that copy with `saving no`,
including on failures and handled HUP, INT, and TERM signals. It never quits
Keynote or closes any other open document. Before opening, Swift writes
the unique scratch name and a recovery AppleScript into the wrapper's temp
directory. The wrapper's exit trap attempts an exact-name `saving no` close
even if Swift aborts (trying the name with and without `.keyx`); if that
close fails it prints `could not close scratch document …` and the document
must be closed by hand. After an abort it also says that panel visibility and
the front window were not restored. The scratch copy lives in the wrapper's
temporary directory and is removed on every trapped exit.

The script brings Keynote to the front. At the end it reactivates the
application that was frontmost before the run, but only if Keynote is still
frontmost when cleanup starts (otherwise it does not activate anything); if Keynote was not running it is left running, with a note.
If Keynote is no longer running when an operation starts, the script fails
without launching it again (checked just before each operation, so not a
guarantee; unmeasured).
`compare` uses `PEITHO_BIN` (default `target/debug/peitho`; empty means
unset), which must be a regular executable file.

Generate all five packages and the matching source. The broken probes edit
the valid package's JSON; they are deliberately excluded from the valid
fixture matrix. The test asserts that the independent checker rejects the
missing preset, layout, and resource at their JSON pointers, and that Apple's
schema rejects the invalid underline enum at its leaf pointer.

```sh
KEYX_ARTIFACT_DIR=.screenshots/keyx \
  cargo test -p peitho --test export_keyx keyx_broken_probe_packages -- --exact --nocapture
shasum -a 256 .screenshots/keyx/minimal.keyx .screenshots/keyx/broken-*.keyx
cargo build -p peitho
```

The terminal running the script must already have Accessibility permission.
The script checks `AXIsProcessTrusted()` without requesting permission.
It also sends Apple events to Keynote; the first time a terminal does that,
macOS shows its own Automation consent prompt.
Fallback window PNGs require an existing Screen Recording grant. If that
grant is absent or capture fails, `capture.txt` records why PNGs could not be
saved; no screen capture prompt or full-screen capture is used.

Use the plan's verification commands from the repository root, with new or
empty output directories. Repeated runs need a different directory or the
previous run's artifacts moved aside.

```sh
scripts/keyx-keynote-check.sh open .screenshots/keyx/minimal.keyx .screenshots/keyx/minimal-open
scripts/keyx-keynote-check.sh compare .screenshots/keyx/minimal.keyx .screenshots/keyx/minimal-source/deck.md .screenshots/keyx/minimal-compare
scripts/keyx-keynote-check.sh open .screenshots/keyx/broken-preset.keyx .screenshots/keyx/broken-preset-open
scripts/keyx-keynote-check.sh open .screenshots/keyx/broken-layout.keyx .screenshots/keyx/broken-layout-open
scripts/keyx-keynote-check.sh open .screenshots/keyx/broken-resource.keyx .screenshots/keyx/broken-resource-open
scripts/keyx-keynote-check.sh open .screenshots/keyx/broken-style.keyx .screenshots/keyx/broken-style-open
```

1. Read `structure.txt`: Keynote version, document width/height, layout names,
   slide count, and each slide's base layout, title visibility, text, font,
   font size, geometry, image count, and presenter notes. Include Keynote's
   hidden default body item. For minimal, expect 960 × 540, layout `minimal`,
   one slide, title showing, and `Title` in Helvetica-Bold at 42 pt at
   (54, 48), 852 × 44. In broken-preset, look for the measured silent font
   substitution; an exit status of 0 does not make that package valid.
2. Read `warnings.txt` and compare it with Measurement 6 below. The document
   window must exist and be AX main before the ten-second follow wait starts.
   Use the enabled Warnings item's logical state: Show means hidden, Hide
   means shown. Show if hidden, then wait for the scratch-titled floating
   panel. If still missing or stale after about three seconds, force one
   enabled hide/show cycle and continue within the same bound. Re-raise
   scratch while another title is present; failure records the observed
   title. Skip disabled items and unreadable separator titles. Read the
   panel's static texts in order, excluding the title.
   Exactly one content line confirms no warnings only if it matches the
   measured no-warnings text. Three or more lines confirm warnings only if
   the first two match the measured warning introduction. All other shapes,
   unreadable states, or unmeasured languages require manual inspection.
   English `Show Warnings` / `Hide Warnings` titles are included but unmeasured;
   English warning text is not assumed.
3. Confirm panel visibility returns to its pre-import state. Check both
   initially hidden and initially visible panels, and leave an unrelated
   document open to verify that it remains open and unchanged. After activating
   Keynote and settling, record visibility before import: prefer the enabled
   item's title; otherwise use floating-panel presence, including bare `警告`
   / `Warnings`, which is trusted only while Keynote is the active
   application (an inactive Keynote hides the panel, so that reading requires
   manual inspection). After closing scratch and raising the saved original window,
   restore through the enabled item and verify its title while a document
   remains. With no documents, hide any panel through AXCloseButton; a shown
   target gets the existing cannot-reopen note in `warnings.txt` and stderr
   without changing classification. Other failed or unreadable restoration
   requires manual inspection. All verification is bounded.
4. In `compare` mode, inspect every `compare-NN.png`: Peitho PDF on the left,
   Keynote on the right, with a thin divider and no font-dependent labels.
   `keynote/` retains every Keynote slide PNG and `reference.pdf` retains the
   Peitho export. Slide counts must agree. Document/PNG/PDF aspect ratios
   must agree within 0.5%; that is a geometry check only. There are no pixel
   metrics or visual acceptance thresholds. Record what a human actually
   saw, including the known Task 1 black background.
5. A Keynote operation or export is bounded by 60 seconds. Retain artifacts
   on failures. For manual warning inspection, inspect `document-window.png`
   and, if present, `warnings-window.png` (only the scratch document's
   Keynote windows, selected by PID and window ID, captured with
   `/usr/sbin/screencapture -x -l WINDOW_ID OUT.png`). If PNGs are unavailable,
   use `capture.txt` and record a direct on-screen inspection. Do not record
   an unread warning state or an unviewed comparison as passed.

| Exit status | Meaning |
|---|---|
| 0 | Measured no-warnings state; human structure and image checks still required. |
| 1 | Other failure, including export/count/aspect/timeout or scratch-close failure. |
| 2 | Usage or environment error: arguments, inputs, output directory, Peitho binary, or no Keynote 16. |
| 3 | Warnings present; texts printed and retained. Comparison still runs when requested. |
| 4 | `manual warnings inspection required`; artifacts retained. Comparison still runs when requested. |

Handled signals return the conventional 128 + signal number after cleanup.
An export failure takes precedence over warning status; failed panel
restoration requires manual inspection. A clean Warnings panel cannot detect
the measured missing-preset fallback, and opening alone cannot prove that
content survived.

### Measurement 6: what Keynote reports for dropped content

Measured by hand on 2026-12-08 (Keynote 16.0, macOS 27.2.1, Japanese UI), before the detector was written.

Method: hand-edited copies of the Task 1 minimal package, opened with `open -a "/Applications/Keynote Creator Studio.app" FILE`, document brought frontmost, Warnings panel read through Accessibility (System Events; the terminal process was already trusted, `AXIsProcessTrusted()` = true).

| Package | What was broken | Keynote's behaviour | Warnings panel text (static texts, in order) |
|---|---|---|---|
| minimal.keyx | nothing | opens; title font Helvetica-Bold | `このプレゼンテーションの警告はありません。` |
| broken-preset | slide textbox `preset_identifier` names a missing preset | opens; NO warning; the title silently falls back to font `HiraKakuProN-W3` | `このプレゼンテーションの警告はありません。` |
| broken-layout | slide `layout` names a missing layout | opens; slide uses the default (first) layout | `このプレゼンテーションは外観が変わることがあります。` / `Keynoteで開いたときに変更された内容のリストです。` / `1つ以上のスライドレイアウトが見つからなかったため、代わりにデフォルトレイアウトが使用されました。` |
| broken-resource | slide background image resource `missing.png` not in Data/ | opens | first two lines as above, then `一部のコンテンツは、サポートされていないか読み取り不可能だったため削除されました。` |
| broken-style | run style `underline: "wavy-bogus"` (invalid enum) | opens; title still drawn | same three lines as broken-resource |

Other facts:

- The panel is a floating window of the Keynote process (AX subrole `AXFloatingWindow`) titled `警告 - <document name>`; it follows the frontmost document. Its AXStaticText values are readable; the window title also appears as one AXStaticText (ignore it).
- When a package with warnings is opened the panel appears by itself. For a package without warnings no panel appears unless it is already showing; it can be shown with the View menu item `警告を表示` (the item reads `警告を非表示` while the panel is showing). When shown for a clean document it contains the single "no warnings" line.
- Only the Japanese UI was measured. English strings were NOT measured.
- A missing preset produces no warning at all, so the Warnings panel cannot detect it; the structural read (font) and the package checker are what catch it.
- Keynote's scripting interface reports an extra empty 0×0 text item per slide (its hidden default body item).

The measurement scripts and transcripts are in `.screenshots/keyx/m6/` on
the development Mac (not committed). The probes were hand-edited copies of the
minimal package; the generated probes recorded under Task 3 below apply the
same edits.

## Task 4: layouts and placeholders follow

Generate and open the layout-binding package:

```sh
KEYX_ARTIFACT_DIR=.screenshots/keyx \
  cargo test -p peitho --test export_keyx keyx_layout_binding -- --exact --nocapture
scripts/keyx-keynote-check.sh open .screenshots/keyx/layouts.keyx .screenshots/keyx/layouts-open
```

Then, on a copy with a name of its own:

1. Record every layout item and slide item (position, size, text, font, size,
   colour).
2. In layout `ordered`, move every placeholder and change its text font, size
   and colour. In `clash`, move the defined body and the tagged `body`
   placeholder to different places.
3. Check existing slides: placeholders without their own geometry follow the
   move; placeholders with their own geometry keep it; text style follows;
   user objects and slides on other layouts do not change.
4. Add a slide from each edited layout and record its items.
5. Replace the tagged image on the new slide and record its frame.

Editing a document Keynote imported makes Keynote autosave it as a `.key` in
its own documents folder (iCloud when that is on). Close the copy without
saving and remove that file afterwards.

## Task 5: text presets and geometry

```sh
KEYX_ARTIFACT_DIR=.screenshots/keyx \
  cargo test -p peitho --test export_keyx keyx_presets_and_text_geometry -- --exact --nocapture
scripts/keyx-keynote-check.sh open .screenshots/keyx/text-geometry.keyx .screenshots/keyx/text-geometry-open
```

The same test writes `text-probe.keyx`: one object per slide, each changing
one property, labelled with its own name. On a copy:

1. Read every object's position, size and font, export the slides as images,
   and compare each probe with `baseline` (first line top, line pitch, left
   edge, wrap points). The plan's Task 5 **Measured** table lists the
   expected values.
2. Check the fonts Keynote chose for the family and bold/italic grid.
3. Check that every line of `small-height-invalid*` is drawn and that
   `too-small-shrink-off` loses lines: that difference is why text boxes are
   written with `height_valid` false.
4. In `text-geometry.keyx`, change the layout's text font and size and check
   that inheriting slide text follows and a keyed override keeps its own.
5. `open` on `text-probe.keyx` must report one warning only: the missing
   font of `family-missing`.

## Task 6: runs, code and paint shapes

```sh
KEYX_ARTIFACT_DIR=.screenshots/keyx \
  cargo test -p peitho --test export_keyx keyx_text_differences -- --exact --nocapture
KEYX_ARTIFACT_DIR=.screenshots/keyx \
  cargo test -p peitho --test export_keyx keyx_task6_text_property_probes -- --exact --nocapture
scripts/keyx-keynote-check.sh open .screenshots/keyx/text.keyx .screenshots/keyx/text-open
```

On copies of `text.keyx` and `text-probe.keyx`, export the slide images and
check by eye:

1. `text.keyx` slide 1: bold off, italic, strike, underline, superscript,
   subscript and the inline-code highlight each affect only their own word.
   Slide 2: the code box and its marker bar are behind the code, the keyword
   is coloured, indentation and the empty line are kept.
2. Probe slides 55–69 match the plan's Task 6 **Measured** table. Slides 65
   and 66 (border only, with and without an explicit transparent fill) must
   look the same.

## Task 7: lists

```sh
KEYX_ARTIFACT_DIR=.screenshots/keyx \
  cargo test -p peitho --test export_keyx keyx_lists -- --exact --nocapture
KEYX_ARTIFACT_DIR=.screenshots/keyx \
  cargo test -p peitho --test export_keyx keyx_presets_and_text_geometry -- --exact --nocapture
scripts/keyx-keynote-check.sh open .screenshots/keyx/lists.keyx .screenshots/keyx/lists-open
```

On copies of `lists.keyx` and `text-probe.keyx`, export the slide images:

1. `lists.keyx`: read every slide. Numbers must be the ones the slide's text
   names (`sequence` shows 3, 4, 5, 7, 8; `adjacent` shows 1, 2 twice), nested
   items step right, the red label sits beside black text, and the item with a
   small first run starts at the same x as its siblings. The `containers`
   and free-text slides overlap two boxes on purpose; the slide that returns
   from clamped levels must end with two items numbered 2.
2. Probe slides 70–83: read the label and text columns from the pixels and
   compare them with the plan's Task 7 **Measured** table.

## Task 8: hyperlinks

```sh
KEYX_ARTIFACT_DIR=.screenshots/keyx \
  cargo test -p peitho --test export_keyx keyx_links -- --exact --nocapture
KEYX_ARTIFACT_DIR=.screenshots/keyx \
  cargo test -p peitho --test export_keyx keyx_task8_link_probes -- --exact --nocapture
scripts/keyx-keynote-check.sh open .screenshots/keyx/links.keyx .screenshots/keyx/links-open
```

On copies of `links.keyx` and `text-probe.keyx`:

1. Export each document from Keynote as PDF and list the link annotations
   per page. They must equal the `hyperlink` targets in the package's
   `main.json`, string for string, on the same slides.
2. Export the slide images. Probe slide 84 is blue and underlined, slide 85
   looks like its surrounding text, slide 89 shows two differently styled
   links.
3. Click an HTTP(S), a `mailto:` and a `tel:` link in Keynote and check what
   opens. If this cannot be done, record it as not done.

## Task 9: tables (Measurement 2)

```sh
KEYX_ARTIFACT_DIR=.screenshots/keyx \
  cargo test -p peitho --test export_keyx keyx_tables -- --exact --nocapture
KEYX_ARTIFACT_DIR=.screenshots/keyx \
  cargo test -p peitho --test export_keyx keyx_task9_table_rich_and_resize_probes -- --exact --nocapture
scripts/keyx-keynote-check.sh open .screenshots/keyx/tables.keyx .screenshots/keyx/tables-open
```

On copies of `tables.keyx` and `text-probe.keyx`:

1. Read each probe table's size, row heights and column widths through the
   scripting interface (slides 91–128). With `auto_resize` false they must
   equal the written values.
2. Export the slide images and read edges, ink boxes and colours from the
   pixels. Compare with the plan's Task 9 **Measured** table: stroke
   centring and precedence, fills, the padding series, the stroke inset, the
   plain and styled cell rule, wrapping.
3. In `tables.keyx`, read every cell's value class (text for "1",
   "2026-01-01" and "=x") and export a PDF to check the cell link's target.
4. Edit a cell, add a row, save, reopen. If not done, record that.

## Task 10: pictures and raster fallbacks (Measurement 3)

```sh
KEYX_ARTIFACT_DIR=.screenshots/keyx \
  cargo test -p peitho --test export_keyx keyx_pictures_and_fallbacks -- --exact --nocapture
KEYX_ARTIFACT_DIR=.screenshots/keyx \
  cargo test -p peitho --test export_keyx keyx_task10_picture_probes -- --exact --nocapture
scripts/keyx-keynote-check.sh open .screenshots/keyx/pictures.keyx .screenshots/keyx/pictures-open
```

On copies of `pictures.keyx` and `text-probe.keyx`:

1. Read the image and movie counts, positions and sizes of the probe slides
   (129–159) and of every `pictures.keyx` slide through the scripting
   interface.
2. Export the slide images and read the edges and grid-cell colours from the
   pixels. Compare with the plan's Task 10 **Measured** table: stretching
   without a mask, the crop formula, the mask forms, corner radii, opacity,
   alpha, JPEG and GIF, the tagged placeholder at its inherited and
   overridden frame.
3. Confirm the animated GIF and the animated PNG are movies: one movie at
   the written frame, its repetition method, opacity and volume, and no
   warning on open. The slides that write them as images (141, 158) must
   lose the object. Slides 156 and 157 use a layout whose sample is a movie.
4. Replace a tagged picture in Keynote, edit a layout's image frame, and
   play the movie in a slideshow. If not done, record that.

## Task 11: backgrounds

```sh
KEYX_ARTIFACT_DIR=.screenshots/keyx \
  cargo test -p peitho --test export_keyx keyx_backgrounds -- --exact --nocapture
KEYX_ARTIFACT_DIR=.screenshots/keyx \
  cargo test -p peitho --test export_keyx keyx_task11_background_probes -- --exact --nocapture
scripts/keyx-keynote-check.sh open .screenshots/keyx/backgrounds.keyx .screenshots/keyx/backgrounds-open
```

On copies of `backgrounds.keyx` and `text-probe.keyx`:

1. Export the slide images. Convert them to sRGB before reading colours
   (`sips -m "/System/Library/ColorSync/Profiles/sRGB Profile.icc"`):
   Keynote writes them in Display P3.
2. Probe slides 160–169: inherited layout image, slide override, solid
   fills, the techniques, and `stretch` with other pixel sizes. Compare
   with the plan's Task 11 **Measured** table.
3. In `backgrounds.keyx`, add a new slide from each layout through the
   scripting interface and check it shows that layout's background; check
   the override page shows its own.
4. Edit a layout's background in Keynote and check that inheriting slides
   follow. If not done, record that.

## Task 12: speaker notes

```sh
KEYX_ARTIFACT_DIR=.screenshots/keyx \
  cargo test -p peitho --test export_keyx keyx_notes -- --exact --nocapture
scripts/keyx-keynote-check.sh open .screenshots/keyx/notes.keyx .screenshots/keyx/notes-open
```

On copies of `notes.keyx` and `text-probe.keyx`:

1. Read every slide's presenter notes, their font and their size through
   the scripting interface. The text must equal the authored note line for
   line; slides without notes are empty.
2. The font and size must be the ones a slide without notes reports
   (Keynote's own note style), not Helvetica 12 pt. Probe slides 174–181
   show what each style form does; slides 182–185 show separator and
   control characters.
3. Look at the notes pane and the presenter display, and edit a note. If
   not done, record that.

## Task 13: page numbers (Measurement 5)

```sh
KEYX_ARTIFACT_DIR=.screenshots/keyx \
  cargo test -p peitho --test export_keyx keyx_page_numbers -- --exact --nocapture
KEYX_ARTIFACT_DIR=.screenshots/keyx \
  cargo test -p peitho --test export_keyx keyx_task13_number_probes -- --exact --nocapture
scripts/keyx-keynote-check.sh open .screenshots/keyx/numbers.keyx .screenshots/keyx/numbers-open
```

On copies of `numbers.keyx` and `text-probe.keyx`:

1. Read every text item's text, position, size, font and font size on
   probe slides 186–230 through the scripting interface. An automatic
   number reads as U+FFFC. Export the slide images and read what is drawn.
   Compare with the plan's Task 13 **Measured** table.
2. In `numbers.keyx`, check each slide's number, then move the last slide
   to the front through the scripting interface and export again: the
   current numbers must follow the new order, the total stays as written.
3. Insert and delete slides by hand and toggle the slide-number checkbox.
   If not done, record that.

## Task 14: reveal pages

```sh
KEYX_ARTIFACT_DIR=.screenshots/keyx \
  cargo test -p peitho --test export_keyx keyx_reveal_pages -- --exact --nocapture
scripts/keyx-keynote-check.sh open .screenshots/keyx/reveal-final.keyx .screenshots/keyx/reveal-final-open
scripts/keyx-keynote-check.sh open .screenshots/keyx/reveal-steps.keyx .screenshots/keyx/reveal-steps-open
```

On copies of both packages:

1. Read every slide's text items, presenter notes and skipped flag through
   the scripting interface: slide counts 2 and 6, the text of each step,
   the numbers, the repeated note, no skipped slide.
2. Export the slide images and look at every reveal position: content
   appears step by step, and the code emphasis moves with the step.

## Task 15: the total emitter

1. `scripts/keyx-keynote-check.sh open .screenshots/keyx/totality.keyx <new dir>`
   returns 0 with the no-warnings line.
2. `structure.txt` lists three slides: slide 1 with nine text items and
   slide 2 with ten, each with nine images and the note `Speaker note.`;
   slide 3 with three text items and one image.

## Task 16: the command

1. Run the matrix with `KEYX_ARTIFACT_DIR` set:
   `cargo test -p peitho --test export_keyx keyx_schema_export_fixture_matrix -- --ignored --exact --test-threads=1 --nocapture`.
2. `scripts/keyx-keynote-check.sh open <package> <new dir>` for every
   package it wrote. Each opens; the only warnings allowed are missing fonts
   that the export's own `warning:` lines named.
3. `peitho export keyx examples/peitho-tour/deck.md -o <scratch>.keyx`, and
   the same for `examples/code-emphasis` and `examples/incremental-reveal`.
   Export the slide images of each: backgrounds, tables, code boxes and
   pictures are drawn, and the two step decks have one slide per step.

## East Asian typeface (Issue #867)

Slides 231–241 of `text-probe.keyx` pair Helvetica with Hiragino Mincho ProN.

1. Export the slide images of a scratch copy and close it without saving.
2. On slides 231–237 and 239 the characters `日本語` (and `頁` in the page
   number) are drawn in a Mincho face and the Latin text in Helvetica. Slide
   238, whose pair is equal, shows Keynote's gothic fallback for `日本語`.
3. On slide 233 the link underline is continuous across the three stretches;
   on slide 236 the code highlight is continuous.
4. Slide 240 (`葛` + U+E0100) is Mincho throughout with no stray glyph or gap;
   slide 241 is the same text with an equal pair, in the gothic fallback.
5. Slide 242: the inner box of the titled code block has rounded corners, a
   pale fill and a 2 px border, and sits behind the code text.

## Run record

### Task 1: minimal package

- Package: `.screenshots/keyx/minimal.keyx`
- Matching source: `.screenshots/keyx/minimal-source/`
- Date: 2026-12-08, macOS 27.2.1
- Keynote version: 16.0 (`Keynote Creator Studio.app`, bundle ID `com.apple.Keynote`)
- Package SHA-256: `980d208722def42eea3cc154b41de5ad2e30cb0e05165cf952fe98b24d3098b9`
- Open outcome: the document opened as `minimal` with no dialog. The Warnings
  panel said the presentation has no warnings.
- Observed through Keynote's scripting interface: document size 960 × 540;
  one slide layout, named `minimal`; one slide, based on `minimal`, title
  showing; the default title item at (54, 48), 852 × 44, font
  `Helvetica-Bold`, size 42, text `Title`.
- Keynote also reports a second text item on the slide: an empty 0 × 0 item at
  (0, 0) with `body showing` false. The package contains no body placeholder,
  so this is Keynote's own hidden default body item.
- The package sets no background, and Keynote drew the slide black. The
  fixture's title colour is near black, so the title is hard to see on the
  slide. Backgrounds belong to Task 11; no visual comparison was made here.
- Not checked in this run: editing the layout and watching the slide follow
  (Task 4), and the layout's placeholder list in Keynote's layout editor (the
  count above comes from the slide's default title item).

### Task 3: script runs and human comparisons

2026-12-08, macOS 27.2.1, Keynote 16.0, Japanese UI. The terminal already had
Accessibility trust and Screen Recording permission; no permission was
requested.

**Status: the matrix below passed on the script revision named there; the
items under "Not done" are still open.** Earlier runs were made while the
script was being fixed and cover several working-tree revisions. Someone else
was using the same Mac during part of them; another application coming to the
front hides Keynote's floating Warnings panel, so the unexplained status-4
runs on earlier revisions may have been that collision and not a script
defect. The script now names that cause in its manual-inspection reason.

Packages (`keyx_broken_probe_packages` passed: the reference checker rejects
the missing preset, layout and resource, and the schema rejects the invalid
enum):

| Package | SHA-256 |
|---|---|
| `minimal.keyx` | `980d208722def42eea3cc154b41de5ad2e30cb0e05165cf952fe98b24d3098b9` |
| `broken-preset.keyx` | `b33743cfa4ce366b6f049528cf861ea11ef9a20a9a48e8a81f2cdc14570cbc94` |
| `broken-layout.keyx` | `bf8e0a55d25402ef3193e9f672c5004823b9c62c30d1e97598dbc8a149e751ab` |
| `broken-resource.keyx` | `ea119e1ba88be1fd2149dc473720a96b2c060f854a4572ee3ab6892cd376e817` |
| `broken-style.keyx` | `e1db244cf1f18ae436af57e99cbed1f8cf5c8f1311d5c5946415203b3b11fdff` |

What was observed:

- First run of the first version: `structure.txt` was correct, then the menu
  search failed (`Accessibility AXTitle: -25200`), the window capture aborted
  the process (`CGS_REQUIRE_INIT`, status 134), and the scratch document was
  left open. Fixed: unreadable menu titles are skipped, captures use
  `screencapture -l`, and the wrapper closes the scratch document by its
  unique name even after an abort.
- No other document open, panel hidden before the run (repeated on three
  revisions): `minimal` → 0 with the no-warnings line; `broken-preset` → 0
  with the no-warnings line and `structure.txt` showing the title in
  `HiraKakuProN-W3` at 12 pt, the silent fallback; `broken-layout`,
  `broken-resource` and `broken-style` → 3 with exactly the three measured
  lines each. Afterwards no document and no panel remained.
- `compare` on `minimal` → 0: one Keynote PNG (960 × 540), `reference.pdf`,
  and `compare-01.png`. Looking at the image: the title is drawn in the same
  face and size on both sides; Keynote's title sits about 1 px to the right
  and 4 px lower than the PDF's. Keynote's exported image has a white
  background although the editor showed the slide black (Task 1 record). Text
  position is Task 5's measurement and backgrounds are Task 11; neither was
  judged here.
- Another document open, panel hidden before: `broken-style` and
  `broken-layout` → 3, `minimal` → 0; the panel was hidden again afterwards
  and the other document stayed open and unchanged in every run.
- Another document open, panel showing before: `broken-style` and
  `broken-layout` → 3 with the panel still showing afterwards. `minimal` was
  unstable on the revision before the last one: of four runs, two returned 0
  and two returned 4 (`Warnings panel did not follow the scratch document`),
  and the panel's visibility was not restored in two of them. The last
  revision changes how visibility is decided (the enabled View menu item's
  title when a document is open, the panel window only when none is) and is
  unverified.
- SIGTERM during a run → status 143, scratch document closed, other document
  untouched.
- Facts measured along the way: with no document open the Warnings menu item
  is disabled and cannot hide the panel; the panel's own close button hides
  it in every state; an already visible panel retitles to a newly opened
  document within about 1.5 s when that document becomes the main window.

Runs on the committed script (the two files' SHA-256 values are in the pull
request description). Another application was frontmost before every run,
and each run was checked for exit status, the View menu item afterwards, the
list of open documents, and the frontmost application afterwards:

| State before the run | Runs | Result |
|---|---|---|
| No other document | `broken-style` | 3; no document left open |
| Another clean document open, panel hidden | `minimal`, `broken-layout` | 0, 3; item still `警告を表示`; other document still open |
| Same, with Finder activated 2 s and 5 s into the run | `minimal` ×2 | 0, 0; state restored as above |

After every run the application that had been frontmost before it was
frontmost again. In the two Finder runs the script had activated Keynote again
before cleanup, so they did not exercise the path where Keynote is not
frontmost at cleanup.

Three earlier revisions differ from the committed one only outside the panel
state machine (messages, restoring the frontmost application, input checks,
not relaunching Keynote, removed duplication). On them, twenty-five runs returned
the expected status and restored the state every time: panel showing with
another clean document (`minimal` ×4, `broken-style` ×3, `broken-layout` ×2),
panel hidden with another document (`minimal` ×4, `broken-style` ×3,
`broken-layout`), and no other document (`broken-style` ×3, `minimal` ×3,
`broken-preset`, `broken-resource`), plus `compare` on `minimal` twice
(0 both times); `PEITHO_BIN` naming a directory returned 2 before Keynote
was touched. With the panel showing another clean document, a broken probe
never returned 0, so the panel did not show the other document's stale
no-warnings line under the scratch title (five runs; not a proof). The
"panel showing" state was not repeated on the committed revision.

The forced hide/show cycle after three seconds was present in every passing
run; whether it is needed was not isolated.

Not done:

- A run in which Keynote is not frontmost when the panel is read or at
  cleanup (the reason text and the no-activation path have not been seen).
- A start with Keynote not running, and Keynote quitting during a run. Both
  need the person's Keynote to be quit, which this script and these runs
  never do.
- The manual-inspection path's window PNGs (`document-window.png` was written
  in one status-4 run; `warnings-window.png` has not been seen).
- An operation timeout or export failure, and cleanup after it.
- The English UI.

### Task 4: layout binding (Measurement 4)

2026-12-08, macOS 27.2.1, Keynote 16.0, Japanese UI. Package `layouts.keyx`,
SHA-256 `8ffffa726a9b899918e705a52d5f77024a088237a986c27aed1f63ecf04ada80`.

- `open` returned 0: five slides, four layouts (`ordered`, `untitled`, `twin`,
  `clash`), the no-warnings line.
- Steps 1–5 above were done through Keynote's scripting interface, not by
  hand in the layout editor. The observed values are in the plan's Task 4
  **Measured** table. In short: defined title, defined body, tagged text and
  tagged image all followed their layout on the existing slide and on a new
  slide; per-slide geometry was kept; user objects and other layouts did not
  move; a tagged placeholder named `body` stayed distinct from the defined
  body; a replaced tagged image kept the placeholder's frame.
- On a new slide the tagged text placeholder holds the layout's text as real
  text.
- Keynote autosaved the edited import into its iCloud documents folder; the
  file was moved out and the copy closed without saving.
- Not done: the same edits by hand in the layout editor; slot names equal to
  Keynote's other predefined placeholder kinds.

### Task 5: text presets and geometry (Measurement 1)

2026-12-08, macOS 27.2.1, Keynote 16.0, Japanese UI. `text-probe.keyx`
SHA-256 `87d093df43c33c18c61bf282a23f5ecda8e888efb1633f23275386f95ebc8ec0`,
`text-geometry.keyx`
`49bac4e1fddc0f90f6941a0f4f046fed285aa9945105d1ae7bdacde47ed6bd13`.

- `open` on `text-geometry.keyx` returned 0: four slides, the no-warnings
  line.
- Steps 1–4 were done through Keynote's scripting interface and by measuring
  the exported slide images; the values are in the plan's Task 5 **Measured**
  table. Keynote chose the right Helvetica and Hiragino Sans faces from the
  family name and the bold/italic flags.
- Found on the way and fixed before this record: a paragraph override written
  without its preset lost the whole paragraph style; a text box with a valid
  height too small for its text lost every line after the first; a slide
  placeholder without geometry was placed at (0, 0).
- Step 4: after setting the layout's text to Courier 30 pt, the three
  inheriting slides showed Courier 30 pt in the title, body and tagged text,
  and the keyed-override title kept Hiragino Sans.
- Step 4 was run on the earlier `text-geometry.keyx` (`6cc61f51…`), before
  its list paragraphs were replaced; `open` was repeated on the final one.
- `open` on `text-probe.keyx` returned 3 with exactly one warning, the
  missing font of the `family-missing` probe. That is the expected result
  for the probe package.
- A review asked for more probes (slides 36–54): tracking is a fraction of
  the font size, the right indent and the three non-left alignments behave
  as written; family names whose
  PostScript names differ resolved to the right faces; a run style with one
  property changed only that property; `\n` in a run string was a paragraph
  break and U+2028 a line break, so line breaks are now written as U+2028;
  Japanese text in a Latin-font run is drawn in Keynote's fallback face
  (Issue #867).
- Not done: the vertical position against Chrome's PDF (no real deck can be
  exported yet); the same edits by hand in the layout editor; weights other
  than regular and bold.

### Task 6: runs, code and paint shapes

2026-12-08, macOS 27.2.1, Keynote 16.0, Japanese UI. `text.keyx` SHA-256
`8ab2880a00a96b8e2706cea94c63013e1212fc3ef5f360434486aea413a7c386`,
`text-probe.keyx`
`f89af46d5d5dc12309df2883293c5325018c4ff16d87319df3ce435d55cd8669`.

- `open` on `text.keyx` returned 0: two slides, the no-warnings line.
- Steps 1 and 2 passed by eye on exported slide images; the details are in
  the plan's Task 6 **Measured** table. A border-only shape without a fill
  was unfilled and had no shadow.
- The first fixture used text almost the colour of the slide, so nothing
  could be read; the fixtures now use a white slide.
- Not done: comparison with Chrome's PDF (synthetic fixture geometry);
  editing a character preset in Keynote's UI.

### Task 7: lists

2026-12-08, macOS 27.2.1, Keynote 16.0, Japanese UI. `lists.keyx` SHA-256
`fbb5adef4d5efb88b5c058d1bfe15279d1d76d2e5bf097e53015f16cc483ebf7`,
`text-probe.keyx`
`25a20e407af1e59faa6c321654f577e70e5b2a21fb8f6fbe89195b55b4534625`.

- `open` on `lists.keyx` returned 0: sixteen slides, the no-warnings line.
- Steps 1 and 2 passed; the columns are in the plan's Task 7 **Measured**
  table.
- The first run found a defect: the item whose first run is smaller than its
  paragraph started 8 pt right of its siblings, because the indent ratio was
  divided by the run's size. Slides 80–82 were added to settle which size
  Keynote uses (the paragraph style's), the exporter was changed, and the
  rerun put the item on its siblings' column.
- Review added slide 83 (`1)` labels) and four fixture slides (a return from
  clamped levels, a list in a free text box, sibling nested lists, a slot
  with an unrepresentable unused level default); the hashes above are of the
  final files, measured again in full.
- Not done: comparison with Chrome's PDF (synthetic fixture geometry);
  editing a list in Keynote's UI.

Issue #898, 2026-12-10, macOS 27.2.1, Keynote 16.0, Japanese UI. `lists.keyx`
SHA-256 `90073ac020059c21645dc7376f44948f0319c41fc1c6232f6d22fc92487519fc`
(25 slides).

- The acceptance run of Task 17 edited a numbered list for the first time and
  found that every item kept its exported number: an item added after
  `3. Three` gave 3, 4, 4. The exporter wrote a start number on every item.
- A hand-edited package with a start only on the first item of each run
  opened with the same numbers and renumbered after edits, so the exporter
  was changed to write a start only where Keynote's own count would differ
  or is not measured.
- `lists.keyx` was exported before and after the change and both were
  exported from Keynote as slide images: each of the 16 earlier slides has a
  pixel-identical slide in the new file. The nine slides the change added
  show the numbers their source names. Three of them were added after review
  asked whether Keynote also counts on across plain paragraphs (one written
  with a `none` label, one with no list formatting), across deeper bullets,
  and at a nested level across an unlabelled paragraph and deeper items: it
  does (1, 2, two paragraphs, 3, 4; 1, two bullets, 2, 3; and nested 1, a
  second paragraph, 2, 3, deeper 1, 2, then 4).
  This was measured at the first two list levels; the exporter applies the
  same rule at deeper levels without a separate measurement.
- A deck exported with the CLI (`1. 2.` with a nested `1. 2.`, then `3.`;
  `3. 4.`, a paragraph, `7. 8.`) was edited through Keynote's scripting
  interface (a paragraph's text replaced by two lines). Before the change:
  1, 2, 3 (new), nested 1, 2, 3 (new), 3, 4 (new); and 3, 4 (new), 4, 7, 8,
  9 (new). After it: 1, 2, 3 (new), nested 1, 2, 3 (new), 4, 5 (new); and
  3, 4 (new), 5, 7, 8, 9 (new).
- An item whose list style differs from its predecessor's keeps an explicit
  start (the label colour falls back to the first run's colour, so this
  includes an item after one that starts with differently coloured text);
  such an item still keeps its number when the list is edited.
- Not done: the same edits typed in Keynote's window; what Keynote does to a
  deeper level's count after a shallower paragraph, and to a level's count
  after a bullet or a numbered paragraph with another list style at that
  level (all of these keep an explicit start).

### Task 8: hyperlinks

2026-12-09, macOS 27.2.1, Keynote 16.0, Japanese UI. `links.keyx` SHA-256
`bd641b8de8a90655d81e7fbcd5e794d8ae6d5f3f4754afea8595a6e7efef2e50`,
`text-probe.keyx`
`fe72a1f28be07534ce6277fd2a3a8904dc0ac88aecd0bbfe7bc90cabd87ddb5e`.

- `open` on `links.keyx` returned 0: eleven slides, the no-warnings line.
- Step 1 passed: 26 of 26 targets in `links.keyx` and 7 of 7 in the probe
  slides came back unchanged in Keynote's PDF export.
- Step 2 passed by eye. An unstyled link got no link colour or underline
  from Keynote.
- Step 3 was not done: clicking needs UI scripting, which needs an
  accessibility permission. The targets were inspected through step 1 only.
- The first slide of `links.keyx` overlaps some lines; its geometry is the
  synthetic pptx links fixture and was not compared with Chrome.

### Task 9: tables (Measurement 2)

2026-12-09, macOS 27.2.1, Keynote 16.0, Japanese UI. `tables.keyx` SHA-256
`4222e253d66d03de6e2d9011544db40621e43c4df4c75ca473d34b55b9a41e7f`,
`text-probe.keyx`
`a600730d8e643759aa83b69e322c6105387f8543df6227c027222e818a8ad64b`.

- `open` on `tables.keyx` returned 0: one slide, the no-warnings line.
- Steps 1–3 passed; every observation is in the plan's Task 9 **Measured**
  table. The probes were built in five batches because each answer raised
  the next question (the 2 pt minimum padding, then the stroke inset, then
  the cells that ignore inline paragraph styles, then automatic resizing).
- The first emitter wrote the derived padding as is and paragraph styles
  inline only. Measured against it: text 1–4 pt too far in, and alignment
  lost in cells with one unstyled paragraph. Both were changed and
  `tables.keyx` was opened again.
- Step 4 was not done.
- Not done: comparison with Chrome's PDF (synthetic fixture geometry).

### Task 10: pictures and raster fallbacks (Measurement 3)

2026-12-09, macOS 27.2.1, Keynote 16.0, Japanese UI. `pictures.keyx` SHA-256
`2f6ed3e50532df39ecfeaa2783b6f401491bbfc64092526d512cdc1a54b43084`,
`text-probe.keyx`
`254b229454cd1336abfe3e0a95f971104c70c936d2095d2f89fcb70f631fff0f`.

- `open` on `pictures.keyx` returned 0: five slides, the no-warnings line.
- Steps 1–3 passed; every observation is in the plan's Task 10 **Measured**
  table. The crop and corner mapping was written only after its probes
  (slides 129–151) were measured.
- The animated GIF written as an image was dropped with Keynote's
  "some objects could not be read and were removed" warning. By author
  decision it is written as a movie; slides 152–157 and `pictures.keyx`
  slide 4 were then measured: kept, placed, looping, no warning.
- A review asked about animated PNGs. Measured: dropped as an image (slide
  158), kept as a movie (slide 159). They now take the same path
  (`pictures.keyx` slide 5).
- Step 4 was not done (it needs Keynote's UI).
- Not done: comparison with Chrome's PDF (synthetic fixture geometry).


### Task 11: backgrounds

2026-12-09, macOS 27.2.1, Keynote 16.0, Japanese UI. `backgrounds.keyx`
SHA-256 `bf38674c458bbc62b5e9c00ef6aefb7b81e810827319fbd0abe9f42cc53ddba6`,
`text-probe.keyx`
`4b49d1e70cf9a90cf2e12aae82994008e481846fba6032d404a5b8475c6f8a75`.

- `open` on `backgrounds.keyx` returned 0: four slides, the no-warnings
  line.
- Steps 1–3 passed; the observations are in the plan's Task 11 **Measured**
  table. The solid colours first looked wrong: the exported images are
  Display P3. After conversion to sRGB they match the written values.
- Slides 1–159 of `text-probe.keyx` are byte-identical to the previous
  package after main's #869 and #871 changes to the pptx capture.
- Step 4 was not done (it needs Keynote's UI).

### Task 12: speaker notes

2026-12-09, macOS 27.2.1, Keynote 16.0, Japanese UI. `notes.keyx` SHA-256
`b7cf6d00501930e29f04c6e80129ab7a00a3f20f9fdf90c8970ee461bab542ce`,
`text-probe.keyx`
`c7cd1a8c2d17dbfe9968a6e1eb354dab5f3b6902a611969eccf2136265475261`.

- `open` on `notes.keyx` returned 0: ten slides, the no-warnings line.
- Steps 1 and 2 passed; the observations are in the plan's Task 12
  **Measured** table.
- The first emitter gave note paragraphs a style preset with empty
  properties. Measured: Helvetica 12 pt, unlike a note typed in Keynote.
  Probes showed that a paragraph without a style takes Keynote's own note
  style; the emitter was changed and `notes.keyx` measured again.
- A review found that a note containing U+2028 failed the export. The
  note emitter now splits at those characters; slide 185 and `notes.keyx`
  slide 10 read as two paragraphs.
- Step 3 was not done (it needs Keynote's UI).

### Task 13: page numbers (Measurement 5)

2026-12-09, macOS 27.2.1, Keynote 16.0, Japanese UI. `numbers.keyx` SHA-256
`d94587640fccc3d07e813a3745f7f95444c1c2124de3b54aef055be4b1b4d5aa`,
`text-probe.keyx`
`196b878789f37a25e984e8cc0c4320c672f646223d5b05962c3a00ede851a4d3`.

- `open` on `numbers.keyx` returned 0: three slides, the no-warnings line.
- Steps 1 and 2 passed; the observations are in the plan's Task 13
  **Measured** table. The field-versus-literal rule was written only after
  the first probes (slides 186–222) were read; slides 223–228 then
  confirmed that a slide's own text box preset styles the number, so a
  style override stays automatic. Slides 229 and 230, added after a
  review, showed that a no-wrap number stays anchored by its alignment.
- Step 3 was not done (it needs Keynote's UI).

### Task 14: reveal pages

2026-12-09, macOS 27.2.1, Keynote 16.0, Japanese UI. `reveal-final.keyx`
SHA-256 `016ccdf6f7b79b7db1bb0c3a7ba62be329f304feacdcd9a6ea6002582c4bb64c`,
`reveal-steps.keyx`
`b99f38fbb78e0dc36fd26d5e1c4b8dad9eaf40a7ceb17c9af6cf83ef7caab521`.

- `open` returned 0 for both: two and six slides, the no-warnings line.
- Steps 1 and 2 passed; the observations are in the plan's Task 14
  **Measured** table.

### East Asian typeface (Issue #867)

2026-12-09, macOS 27.2.1, Keynote 16.0, Japanese UI. `text-probe.keyx`
SHA-256 `3095e36b2067134b3d06c40c409452bbb80d687f94f604b73f0069dfe2e1ad0a`
(242 slides). Slides 231–239 were first read from an earlier build
(`48f67ac1…`, 239 slides) and slides 240–242 from a second one
(`0d51fb46…`, in which a test helper had renamed a preset on slide 240).
This build is what the emitter writes; its exported images of slides 231,
235 and 239–242 are byte-identical to the earlier readings.

- The scratch copy opened with 242 slides; images were exported and the
  document closed without saving.
- Steps 2–5 passed as written. In the bold italic run of slide 232 the
  Mincho stretch is bold and upright. On slide 240 the variant selected by
  U+E0100 could not be told from the plain glyph at 1 px per point.
- Reading `font of character` through the scripting interface fails, so the
  faces were judged from the images only.

### Task 15: the total emitter

2026-12-10, macOS 27.2.1, Keynote 16.0, Japanese UI. `totality.keyx` SHA-256
`7b5b4c255aa20cd11857778e8293cbd62f30bddc73cd0e95c15f4612068767d4`
(a first build, `9d30a0b7…`, was opened before the fixture grew in review).

- Steps 1 and 2 passed as written. Slide images of a scratch copy were also
  exported: every object is drawn; the fixture is synthetic, so nothing was
  judged about appearance.

### Task 16: the command

2026-12-10, macOS 27.2.1, Keynote 16.0, Japanese UI.

- Step 1: 20 of 20 passed, twice, with byte-identical packages.
- Step 2: all 20 opened. Two showed the no-warnings line; 18 listed only
  `Inter` (18) and `JetBrains Mono` (12) as missing fonts, both absent from
  this machine and both named by the export.
- Step 3 passed as written: 26, 18 and 11 slides. Fonts were substitutes.
