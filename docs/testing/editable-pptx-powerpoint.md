# Editable PPTX export: manual PowerPoint acceptance

`peitho export pptx` is only correct if real PowerPoint opens the file without repairing it and the result can be edited the way the guide promises. No automated check can show that: LibreOffice does not have PowerPoint's repair dialog, and CI has no PowerPoint. This document is the manual checklist and the record of its last run.

## When to run it

Run the whole checklist before merging any change to the exporter sources:

- `crates/peitho-core/src/pptx/**` (PowerPoint emission)
- `crates/peitho-core/src/export/measured/**` (shared values, capture, derivation and script classification)
- `crates/peitho/src/cdp/**` (shared Chrome lifecycle and capture)
- `packages/peitho-present/src/exportMeasure.ts`, `exportCapture.ts`, and `exportLineBoxes.ts` in that directory
- `crates/peitho-core/src/export_measure_bootstrap.js`
- `crates/peitho-core/src/image_orientation.rs`

The shared sources also belong to the Keynote set. Browser sources are an explicit inventory; a test rejects a new `export*.ts` file until the inventory is reviewed.

`cargo test -p peitho --test pptx_powerpoint_attestation` hashes those files and compares the result with the line below. A change to any of them fails the test until someone reruns this checklist on a Mac with PowerPoint, replaces the record, and only then replaces the hash. Never update the hash without rerunning. Shared files that also affect the export (`render.rs`, `imagesReady.ts`, `labels.rs`) and the checker itself (`scripts/pptx-powerpoint-check.*`) are deliberately outside the hash, because hashing them would demand a PowerPoint session for unrelated changes; use judgement there.

Exporter source hash: `sha256:8238f72b9f1bfea5d1f0c7b1f12870cc91e74c96afa3f621ca746cfdb55b4237`

(When pasting command output into this file, indent it or leave that line out: the test requires exactly one such line.)

## How to run it

1. Export the packages:

   - the fixture matrix (20 packages):

         PPTX_ARTIFACT_DIR=/private/tmp/peitho-pptx-review \
           cargo test -p peitho --test export_pptx export_pptx_fixture_matrix -- --ignored --exact --test-threads=1

   - the links, page-number and notes decks, in both modes: `peitho export pptx crates/peitho/tests/fixtures/export-links-numbers-notes/deck-final.md -o /private/tmp/peitho-pptx-review/links-numbers-notes-final.pptx`, and the same for `deck.md` (the steps deck) into `links-numbers-notes-steps.pptx`;
   - the two orientation decks: a one-slide deck holding `crates/peitho-core/tests/fixtures/exif-jpeg/rot.jpg`, and one holding `rot.png`, with a layout that has an image slot (`examples/image-showcase/layouts` and `css`). Give the two decks different titles so the packages differ, and export them into the same directory as `exif-jpeg.pptx` and `exif-png.pptx`. These two decks are written by hand for the run, so their hashes identify the files that were looked at but cannot be reproduced exactly.

   Keep the terminal output of every export: the `note:` and `warning:` lines are compared with what PowerPoint shows.

2. With PowerPoint closed and the screen unlocked, run the no-repair script on every package:

       scripts/pptx-powerpoint-check.sh /private/tmp/peitho-pptx-review/*.pptx

3. Work on copies. In PowerPoint, do every item of "Required checks" and write down what actually happened, including anything unexpected. Give every record row the number of the required check it answers. Do not copy the previous results. An item that could not be done is written as not done, with the reason. One item may be carried over instead (author decision 2026-12-12): the link click of check 5 needs a person, so when `links-numbers-notes-final.pptx` has the same SHA-256 as a package in which a person clicked the link by hand, that click counts for this run. The record then says that no link was clicked in this run and gives the date of the click and that SHA-256. When the hash differs, a person clicks the link again.
4. Record the versions (`sw_vers -productVersion`; `defaults read "/Applications/Microsoft PowerPoint.app/Contents/Info" CFBundleShortVersionString`), the package hashes (`shasum -a 256 *.pptx`), and the hash the attestation test prints when it fails (it prints one only after a source change).

## Required checks

This list is the checklist itself. It stays when the record below is rewritten; add to it when the exporter gains something a recipient can see.

1. Every package opens without the repair dialog (the script), including a copy saved by PowerPoint after editing.
2. Every package is looked at in the window, slide by slide, against its export diagnostics: each `note:` names something that is visibly a picture, plain text, or background, and nothing is missing that no note mentions.
3. Title, body, list and table-cell text can be edited; a new list paragraph takes the layout's bullet and style.
4. A native picture is replaced through Change Picture → From File, and the result is looked at.
5. An external link is clicked and opens its target. The Edit Hyperlink dialog shows the expected address for the plain link, the mail link, and the three percent-encoded targets of the links deck. Links keep the measured colour.
6. Reset Slide on a slide that matches its layout: position and line breaks are unchanged; note what formatting is lost.
7. Reset Slide on a keyed-override slide: it takes the layout's geometry and style.
8. New Slide from **every layout of every package**: placeholders have the layout's position and text style, and the background decoration is there.
9. Final mode: the slide-number field follows the slide's position after inserting or moving a slide.
10. Steps mode: literal numbers stay logical on step copies and after a move.
11. A slide whose page number is hidden shows none; a decorated number (`prefix · N`) shows its text and its box.
12. Notes: present where authored, repeated on step copies, absent elsewhere; a `present_only` slide is absent.
13. Edit, save, close, reopen: the edits are there and the script still reports `opened`.
14. An image with an EXIF orientation (JPEG and PNG) is upright.
15. A page number the browser drew on one line is on one line, on existing slides and when it is added to a new slide; text typed into it runs past its box instead of wrapping.
16. A code block's bordered or filled box is a shape of its own, with and without a `title`: it can be selected, it moves without the code text, the two look the same, and a rounded CSS box has rounded corners. Use a hand-written two-slide deck whose theme gives `pre` a border and a `border-radius` (exported as `code-box.pptx`).
17. Content the layout hides with an empty `clip-path` (a visually hidden heading) is absent from the slide, and the export says so. Use a hand-written deck (exported as `hidden-heading.pptx`).
18. A fragment whose paragraphs sit side by side is a picture that looks like the browser's, and the export says so. Use a hand-written deck whose list items are `display: flex` with two paragraphs each (exported as `side-by-side.pptx`).
19. A fragment whose first paragraph starts above the fragment's own box is a picture that looks like the browser's, and the export says so; other content of the slide stays editable. Use a hand-written deck whose theme gives a blockquote's first paragraph a negative top margin (exported as `above-box.pptx`).
20. A fragment with content the export does not write as text in the middle of a line (a generated separator between two footnote references, generated icons before links) is a picture that looks like the browser's, and the export says so. Use a hand-written deck (exported as `mid-line.pptx`).
21. A never-ending CSS animation is exported at its start: every slide of the layout has the same background and no note is printed for it. An animation that ends (a fade-in) leaves its text native and visible. Use two hand-written decks (exported as `glow.pptx` and `entrance.pptx`).
22. A paragraph whose lines are shifted by a left float that an ancestor owns (a blockquote's floated quote mark) is a picture that looks like the browser's, with the mark beside the text and not under it, and the export says so. Use a hand-written deck (exported as `float-beside.pptx`).

## Record of the last run

- Date: 2026-12-13 (for Issue #814)
- macOS 27.2.1, PowerPoint for Mac 16.115.3 (Japanese UI)
- Exporter sources: branch `issue-814-ancestor-float` at commit `27da09b` (the hash above), which has two changes since the previous record, both for Issue #814. Every export screenshot waits for two animation frames at the scrolled position before it is taken. A left float that an ancestor of a paragraph owns in the paragraph's block formatting context (a `::before` float, or a floated element child) now counts as a box in the gap before the paragraph's first glyph, so a paragraph it shifts in a way the package cannot write becomes a picture.
- Run by: Claude (Fable 5.2) driving PowerPoint through screen control on the author's Mac, with nobody at the machine; outcomes read from screenshots
- The machine has neither Inter nor JetBrains Mono installed, so every check below was made with PowerPoint substituting the deck's fonts.
- PowerPoint was not running before the run, and every document opened in it was a copy of a package of this run. The copies were closed without saving, except the one of R12.
- The packages were exported with an optimized build of these sources.
- The variable-webfont check of an earlier record (Issue #910) was not repeated: no source of that change is touched, and no checklist deck uses a variable webfont.

### No-repair script

All 32 packages reported `opened` (exit status 0). The output (the directory name is shortened here):

    /private/tmp/peitho-pptx-review/above-box.pptx: opened
    /private/tmp/peitho-pptx-review/cards-final.pptx: opened
    /private/tmp/peitho-pptx-review/cards-steps.pptx: opened
    /private/tmp/peitho-pptx-review/code-box.pptx: opened
    /private/tmp/peitho-pptx-review/code-emphasis-final.pptx: opened
    /private/tmp/peitho-pptx-review/code-emphasis-steps.pptx: opened
    /private/tmp/peitho-pptx-review/entrance.pptx: opened
    /private/tmp/peitho-pptx-review/exif-jpeg.pptx: opened
    /private/tmp/peitho-pptx-review/exif-png.pptx: opened
    /private/tmp/peitho-pptx-review/float-beside.pptx: opened
    /private/tmp/peitho-pptx-review/footnotes-final.pptx: opened
    /private/tmp/peitho-pptx-review/footnotes-steps.pptx: opened
    /private/tmp/peitho-pptx-review/glow.pptx: opened
    /private/tmp/peitho-pptx-review/hidden-heading.pptx: opened
    /private/tmp/peitho-pptx-review/image-showcase-final.pptx: opened
    /private/tmp/peitho-pptx-review/image-showcase-steps.pptx: opened
    /private/tmp/peitho-pptx-review/incremental-reveal-final.pptx: opened
    /private/tmp/peitho-pptx-review/incremental-reveal-steps.pptx: opened
    /private/tmp/peitho-pptx-review/links-numbers-notes-final.pptx: opened
    /private/tmp/peitho-pptx-review/links-numbers-notes-steps.pptx: opened
    /private/tmp/peitho-pptx-review/math-final.pptx: opened
    /private/tmp/peitho-pptx-review/math-steps.pptx: opened
    /private/tmp/peitho-pptx-review/mid-line.pptx: opened
    /private/tmp/peitho-pptx-review/minimal-final.pptx: opened
    /private/tmp/peitho-pptx-review/minimal-steps.pptx: opened
    /private/tmp/peitho-pptx-review/mixed-final.pptx: opened
    /private/tmp/peitho-pptx-review/mixed-steps.pptx: opened
    /private/tmp/peitho-pptx-review/notes-final.pptx: opened
    /private/tmp/peitho-pptx-review/notes-steps.pptx: opened
    /private/tmp/peitho-pptx-review/side-by-side.pptx: opened
    /private/tmp/peitho-pptx-review/two-column-final.pptx: opened
    /private/tmp/peitho-pptx-review/two-column-steps.pptx: opened

The edited and saved copy of `mixed-final.pptx` also reported `opened`.

### Checks in PowerPoint

| Row | Required check | Check | Package | What happened |
|---|---|---|---|---|
| R1 | 3 | Title placeholder is editable | `mixed-final` | Typed " edited" at the end of the title and applied italic to the title: it read "Mixed slot edited" in italic. |
| R2 | 3 | Table cell is editable | `mixed-final` | Typed " edit" into a body cell of the native table: "Matrix cell edit"; the table kept its borders. |
| R3 | 3 | New list paragraph takes the layout style | `mixed-final` | Return at the end of the nested list item and "Added item" gave an item with the same hollow bullet. The list box grew downward and the links line below it then overlapped the top edge of the code box. |
| R4 | 3 | Body paragraph is editable | `mixed-final` | Typed " More" at the end of the paragraph above the table; it was added in the paragraph's plain style. |
| R5 | 4 | Picture can be replaced | `mixed-final` | Change Picture → From File, chose `rot.jpg` (the EXIF-oriented test JPEG): the new picture appeared in the old picture's place, in the old small box, drawn as stored (black bar above the red area). |
| R6 | 5 | External link is a hyperlink with the measured colour | `mixed-final` | The Edit Hyperlink dialog shows `https://example.com/matrix`. The link keeps its colour and underline. The link was not clicked in this run (see "Carried over"). |
| R7 | 6 | Reset Slide on a slide that matches its layout | `mixed-final`, slide 1 | The title kept its text and position and lost the italic of R1. Inside the body paragraph the inline formatting (bold highlight, underlined italic, strike) became plain text. The table, the math picture, the list with its added item, the links and the code box were unchanged. The picture replaced in R5 changed: after the reset it was drawn turned (a tall red bar with the black mark to its right) at the same place. The picture exported by peitho was not reset in this run, because R5 had replaced it. The page number "1" stayed where it was. |
| R8 | 7 | Reset Slide on a keyed-override slide | `mixed-final`, "Modal override" | The title and the body moved to the layout's position and took the layout's style; the slide's own light-blue background stayed; the layout's code and picture placeholders appeared empty. The page number stayed in place. |
| R9 | 8 | New Slide from a layout | `mixed-final` (1 layout), `footnotes-final` (2 layouts) | `mixed`: title, body and code text placeholders and a picture placeholder; no slide number. `footnotes`: the gallery lists `title-body-code` and `literal-flow`; the first gave a title, a bulleted body prompt and a numbered footnotes prompt, the second a title, three text placeholders and a numbered footnotes prompt. The slides of `footnotes` were looked at in the slide sorter. |
| R10 | 9 | Slide-number field follows position (final mode) | `mixed-final`, `notes-final` | `mixed`: after a slide was inserted at position 2, the two slides after it showed "3" and "4". `notes`: the third slide moved up one position showed "2". |
| R11 | 9, 15 | Slide number added to a new slide; text typed into it | `mixed-final` | On the inserted slide: Insert → Slide Number. "2" appeared at the layout's number position, on one line. Typing "000 wide" into it gave "2000 wide" on one line; the text grew to the left. |
| R12 | 13 | Edit, save, reopen | `mixed-final` copy | Saved with ⌘S, quit PowerPoint; the script reported `opened`. Reopened (4 slides): slide 1, looked at at full size, had the edits of R2 to R5 and the title of R1 in the plain style R7 left, and the turned picture of R7; the inserted slide and the two after it were seen as thumbnails only. |
| R13 | 10 | Literal numbers do not renumber (steps mode) | `notes-steps` | The slide carrying logical number 3 was moved from position 4 to position 2 and still showed "3". Both step copies of slide 1 show "1". |
| R14 | 12 | Notes | `notes-final`, `notes-steps` | Read in the Notes Page view. `-final`: the notes of slide 1 are "Matrix speaker paragraph one." and "Matrix speaker paragraph three.", the skipped slide's read "Matrix skipped speaker notes.", the slide without notes has none. `-steps`: both step copies of slide 1 carry the same two paragraphs. Neither package has any other slide, so the `present_only` slide is absent. |
| R15 | 2, 8 | New Slide from the layout of each remaining matrix package | `code-emphasis`, `two-column`, `math`, `cards`, `incremental-reveal`, `minimal`, `image-showcase`, `notes` (`-final`), `notes-steps` (one layout each) | Each package was opened, its first slide looked at at full size, a slide inserted from its only layout, and the rest looked at in the slide sorter (8, 3, 3, 2, 3, 3 and 1 slides; both `cards` slides at full size). `code-emphasis`, `incremental-reveal`: title, body, and a code placeholder with a blue prompt. `two-column`: title with the rule under it and a text placeholder with a coloured bullet inside each card; the badges are in the background. `math`: title and a text placeholder. `cards`: title only. `minimal`: title and two text placeholders. `image-showcase`: a title placeholder with a serif prompt and the bordered frame; the deck's image is a 1 × 1 pixel PNG, so the frame looks empty on the exported slide too. `notes-final`, `notes-steps`: title and body. |
| R16 | 5 | Encoded, plain and mail link addresses | `links-numbers-notes-final` | Edit Hyperlink showed `https://example.com/body` (External), `speaker@example.com` under the e-mail tab (Mail), `https://example.com/a%5B1%5D?q=%5Bx%5D` (Brackets), `https://example.com/%25zz` (Percent), `https://example.com/#a%23b` (Hashes) and `https://example.com/cell` (the table's Cell link). The links are red and underlined. |
| R17 | 9, 10, 11, 15 | Decorated and hidden page numbers | `links-numbers-notes-final`, `-steps` | Slide 1 shows "Day 1 · 1" on one line, right-aligned in its box, and its notes pane starts with "Speaker line one.". "Hidden" shows no number; its notes pane reads "Hidden notes.". "Closing" shows "Day 3 · 3". After slides were inserted at the end and at position 2 of the final package, "Closing", then at position 4, showed "Day 3 · 4": the number is a field, the prefix is the slide's own text. In the steps package both step copies of slide 1 show "Day 1 · 1" and the second adds "Later."; "Closing" still showed "Day 3 · 3" at physical position 5, after a slide was inserted. |
| R18 | 8 | New Slide from the layout of the links and orientation decks | `links-numbers-notes-final`, `-steps`, `exif-jpeg`, `exif-png` | Links decks (both): title and body placeholders and the page-number box from the background, empty. Orientation decks: a title placeholder (serif prompt) and a picture placeholder with an "insert picture" button inside the layout's frame. |
| R19 | 14 | EXIF-oriented JPEG and PNG | `exif-jpeg`, `exif-png` | Both show the same picture inside the layout's frame: a red square and a short black bar to its upper right. Both exports printed the note that the content was exported as an image because of its EXIF orientation. |
| R20 | 2, 10 | Step copies of the decks with reveal steps | `incremental-reveal-steps` (11 slides), `code-emphasis-steps` (18 slides) | Looked at in the slide sorter only: 11 and 18 slides, each copy differing from the one before it. |
| R21 | 2 | Export diagnostics against the window | all 32 packages | The export logs of the 31 packages of the previous run are the same as that run's apart from the output path, and those packages have the same hashes (see below); the log of the new `float-beside` package was read against its slides (R29). What their notes name was seen again where the rows above looked at it at full size: the math picture and the pictures of `mixed`, the cards, the badges of `two-column` in the background, the number boxes of the links deck in the background, and no placeholder on new slides for slots no slide fills. The logs were not read line by line against the window again. |
| R22 | 16 | Code box with and without a title | `code-box` (hand-written: slide 1 an untitled Rust block, slide 2 the same with `title="titled.rs"`; the default theme plus `.slot-code { border: 2px solid #7a8aa0; border-radius: 14px; }`) | Both slides show the same rounded, bordered box around the code; on slide 2 the caption "titled.rs" sits above the box. The box was selected as a shape with the yellow corner-radius handle of a rounded rectangle. Twenty presses of ↓ moved the box and left the code text where it was; undone. Reset Slide on slide 2: the box stayed; the caption and the code lost their per-run colours and took the layout's blue. A new slide from the layout has title, body and a code placeholder with a blue prompt, and no box. |
| R23 | 2, 17 | A heading hidden with an empty `clip-path` | `hidden-heading` (hand-written, two slides: the default theme plus `.slot-title { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); white-space: nowrap; }`) | The export printed "content is hidden by the layout's CSS and was not exported" for both titles. Slide 1 shows only its paragraph and slide 2 only its two list items; there is no title. A new slide from the layout has a body placeholder and no title placeholder. |
| R24 | 2, 18 | Paragraphs side by side | `side-by-side` (hand-written, one slide: the default theme plus `.slot-body li { display: flex; gap: 2em; }` and two paragraphs in each of two list items) | The export printed "content was exported as an image because its paragraphs are not vertically stacked in source order". The list is one picture (selecting it shows the Picture Format tab): two rows, each with its left and right paragraph side by side. A new slide from the layout has a title placeholder only. |
| R25 | 2, 19 | A first paragraph above its fragment's box (Issue #905) | `above-box` (hand-written, one slide: a blockquote of two paragraphs and a paragraph "Editable body."; the default theme plus `blockquote { padding-top: 1px; } blockquote p:first-child { margin-top: -10px; }`) | The export printed "content was exported as an image because its text starts above its own box" and "in-content border remains in the background" for the blockquote. The blockquote's two paragraphs are one picture (selecting it shows the Picture Format tab) beside the quote bar, which is in the background. "Editable body." is text: " X" was typed at its end. A new slide from the layout has a title and a text placeholder, and the quote bar of the background at the place it has on the exported slide. |
| R26 | 2, 20 | Content in the middle of a line that is not exported as text (Issue #904) | `mid-line` (hand-written, two slides; the default theme plus a generated "," between adjacent footnote references and a generated 26 px icon before every body link) | The export printed "content was exported as an image because in-flow content cannot share its native text geometry" once per slide. Slide 1: the paragraph "A claim with two sources." with its two reference marks and the comma between them is one picture (selecting it shows the Picture Format tab), and the comma is there; the two footnotes below are a native numbered list (selecting it shows the Shape Format tab). Slide 2: the row of three links with a teal circle before each is one picture; "Editable paragraph." below it was seen but not edited in this run. Being a picture, the three links are not hyperlinks in PowerPoint. A new slide from the layout has a title, a text placeholder and a numbered footnotes prompt. |
| R27 | 2, 21 | A never-ending background animation (Issue #887) | `glow` (hand-written, two slides: the default theme plus a radial gradient on `.peitho-slide` whose position is animated with `animation: glow 12s ease-in-out infinite alternate`) | The export printed no note about the animation, and the package holds one background image. Both slides show the same blue radial background with their title and body as text. A new slide from the layout has title and body placeholders on the same background. |
| R28 | 2, 21 | An animation that ends | `entrance` (hand-written, one slide: the default theme plus `.slot-body > * { animation: fade .4s both; }` fading in from `opacity: 0`) | The export printed only the font warning and the unfilled-slot notes. The body paragraph is visible and is text: " X" was typed at its end. A new slide from the layout has a title and a text placeholder. |
| R29 | 2, 22 | A paragraph beside a float its ancestor owns (Issue #814) | `float-beside` (hand-written, five slides; the default theme plus one rule per slide: a generated inline-block icon before an `em`, a generated "↗" after a link, `blockquote::before { content: "“"; float: left; font-size: 4em; }`, `strong::after { content: "BLOCK"; display: block; }`, and `em::before { content: "WWWW"; visibility: hidden; }`) | Slide 3, the shape of this change: the export printed "content was exported as an image because in-flow content cannot share its native text geometry", "in-content border remains in the background" and "generated content remains in the background" for the blockquote. The slide shows the quote bar, the large quote mark, and the three-line paragraph to the right of the mark, none of it over the mark. Selecting the paragraph shows the Picture Format tab; PowerPoint's scripting interface reports the slide's two shapes as the title placeholder and a picture. The mark and the bar are in the slide's background image, as the two notes say (seen in the package). Slides 1 and 2 (the cases of R26's rule): one picture each, with the red icon between "Text before" and "and", and the red arrow after "the guide"; the export printed the image note for both. Slides 4 and 5 are two of the uncovered cases the guide lists, kept in the deck to see what they do: on slide 4 the text is native on one line and the red "BLOCK" of the background sits under its start (the export printed "generated content remains in the background"; in the browser "BLOCK" has a line of its own in the middle of the paragraph); on slide 5 the text is native without the gap the hidden "WWWW" takes in the browser, and the export printed nothing for it. A new slide from the layout has a title and a text placeholder. |

### Carried over from an earlier run

- **Clicking a hyperlink** (required check 5; R6, R16). No link was clicked in this run: the screen-control automation is not allowed to follow web links. The author clicked a link by hand on 2026-12-07 in `links-numbers-notes-final.pptx` of an earlier run and reported that it opened, and the package of this run has the same SHA-256 as that one (`122a43ec11044ac665dcb79b36c8c6661508624186cd85d768ac781bef4d052a`). By the rule in step 3 of "How to run it" (author decision 2026-12-12) that click counts for this run.

### Not done in this run

- The `-steps` packages of the decks without reveal steps are byte-identical to their `-final` packages (see the hashes) and were not looked at separately.
- **Required check 2 is only partly done.** Slides after the first of `code-emphasis`, `two-column`, `math`, `incremental-reveal`, `minimal` and `footnotes`, and all step copies of R20, were looked at in the slide sorter, not at full size; the logs of the 31 older packages were compared with the previous run's instead of being read against the window (R21).
- A deck in which pinned slot content is invisible at the start of a never-ending animation (it exports nothing, with the hidden-content note) was not opened in PowerPoint; that path is covered by automated tests only.

### Findings

Rows R1 to R28 gave the same results as in the previous record: the 31 packages of that record are byte-identical in this run, so PowerPoint was given the same files, and the checks were done again in PowerPoint. R29 is new. The findings of the previous runs were seen again, including that a JPEG with an EXIF orientation put in through Change Picture is drawn as stored at first and turned after Reset Slide (R5, R7):

1. **Reset Slide drops inline formatting** (R7, and the syntax colours and caption colour of R22). Accepted by the author on 2026-12-07 as PowerPoint's behaviour; the guide says so.
2. **Editing can make boxes overlap** (R3). Each slot's text is an independent box at its measured position; adding lines does not move what is below.
3. **A new slide has no page number** (R9, R15, R18) until Insert → Slide Number adds it (R11). It has no code box either (R22): the box belongs to the slide that has the code.
4. **A replaced picture keeps the old box** (R5).
5. **A page number longer than its box runs past the box instead of wrapping** (R11); a right-aligned number grows to the left.
6. **Links inside a fragment that becomes a picture are lost** (R26). This follows from the picture; the export's note names the fragment.

A layout whose title is hidden by CSS on every slide has no title placeholder (R23); that follows from the hidden title having no box.

Issue #814 had two causes, and R29 shows only the second fixed:

- The screenshot of a page could be taken before Chrome had painted the page it had just scrolled to. An optimized build exporting a five-slide deck whose third page keeps a float pseudo-element in the background beside native text wrote a background without that pseudo-element in 14 of 20 runs, and with the frame wait of this change in 0 of 20. Debug builds did not show it (0 of 12 without the wait). Like Issue #917, the damage is in an image only, so a damaged package opens without repair and nothing in this checklist detects it except looking at every slide. No package of this record is affected: the 31 older ones have the hashes of the previous record, and `float-beside.pptx` was exported 20 times with identical bytes.
- The text beside an ancestor's float stayed native at the column it would have without the float, so it lay over the mark. It is now a picture (R29).

A paragraph that is a picture is no longer editable text; that is the cost of R29, and the export's note names the fragment. Slides 4 and 5 of R29 show two shapes that still differ from the browser without a note that says so; the guide lists them as known limits.

### Package hashes

| Package | SHA-256 |
|---|---|
| `above-box.pptx` | `d7ce083bd588fb2c354f08e4d0c6a19e03153802047476aab5d2b8bec6480c19` |
| `cards-final.pptx` | `baaf9a3e23b9a8e83fe8588ec6acc47bb343801136ba60eb1bf72be2bd1081a6` |
| `cards-steps.pptx` | `baaf9a3e23b9a8e83fe8588ec6acc47bb343801136ba60eb1bf72be2bd1081a6` |
| `code-box.pptx` | `d20320f3e5a92554cba8ab6eded26df9a66ea94bb66a611c014a3986bee49705` |
| `code-emphasis-final.pptx` | `4cb61cef36221a614a5833b60424ca579535ef109dc719f1fe64a8860a61ef45` |
| `code-emphasis-steps.pptx` | `8765a310b8b5d14d077a72ce7ce003812c6057a22f1658d7f6a1d8a45db12b58` |
| `entrance.pptx` | `01ef3e479e292c29e17b21cac99103474ebed69f8386f72d30e52751c93e8077` |
| `exif-jpeg.pptx` | `0f3a35ac459e80c566a084f40df459fdfae6db597be3fa1eec4a99c73bc9c218` |
| `exif-png.pptx` | `f44e166ad6fe0328a2f2118ef14e0692523c3875d86d2d42abb44bb6ebdbc946` |
| `float-beside.pptx` | `8871bed080ccfe7382eb7c28b3d2d36cf7368167b2a512af12a354d13bcdb81e` |
| `footnotes-final.pptx` | `3b0a106ef9e2e5e2788de80633f32b963a60f3de62554ab9de5b4a4cc50639eb` |
| `footnotes-steps.pptx` | `3b0a106ef9e2e5e2788de80633f32b963a60f3de62554ab9de5b4a4cc50639eb` |
| `glow.pptx` | `58847d141830d634d54ba757d66df6f1b8860ae9172197a0b94a1b7bff8cb120` |
| `hidden-heading.pptx` | `f13acea61c936a60a9f64dd20e5de11104efcc8fda3f3e4d66ff0d87aeedb613` |
| `image-showcase-final.pptx` | `6656798e29f27d8332090e22eb2165ef555fae08e12a081a49f33cd7705f2a50` |
| `image-showcase-steps.pptx` | `6656798e29f27d8332090e22eb2165ef555fae08e12a081a49f33cd7705f2a50` |
| `incremental-reveal-final.pptx` | `cc2750405a383b8c88eda1680aa70bcdcc23efef229e8c2ef1bc3a29361aaa58` |
| `incremental-reveal-steps.pptx` | `5e6f3d1c7c2d1bd9ece8830de802a5e86df236a861ec7643748a5c1a965b488f` |
| `links-numbers-notes-final.pptx` | `122a43ec11044ac665dcb79b36c8c6661508624186cd85d768ac781bef4d052a` |
| `links-numbers-notes-steps.pptx` | `ada2dc6029c1728267477130b97ba70579e147eda599b03ae693e2ae26f122d8` |
| `math-final.pptx` | `4383380e001380619bc9e9d50c4c193642431bf966f965409f6ce20584e8cd7a` |
| `math-steps.pptx` | `4383380e001380619bc9e9d50c4c193642431bf966f965409f6ce20584e8cd7a` |
| `mid-line.pptx` | `3d80ca2ce8b8918f9207856f160e74065d47e123cb55725346621ee7abface53` |
| `minimal-final.pptx` | `a45ff3d34df4fdddcefb8fc204525297702d92ee7f20ec9c4f444d1779a8cd42` |
| `minimal-steps.pptx` | `a45ff3d34df4fdddcefb8fc204525297702d92ee7f20ec9c4f444d1779a8cd42` |
| `mixed-final.pptx` | `56010426e854d251887748a10708d8b88a19ec60c32a5483dacc094452ca59a1` |
| `mixed-steps.pptx` | `56010426e854d251887748a10708d8b88a19ec60c32a5483dacc094452ca59a1` |
| `notes-final.pptx` | `efde60cc8c3cba1d0ef5b7506dd8bae802a5f8efdedc0f5fb82f4035a556581f` |
| `notes-steps.pptx` | `b0978f73985cb40f68e33ca4154432493ff57e899d173e7959e2f94a7fa00a97` |
| `side-by-side.pptx` | `a751da2a9a777991c769318aed5768e69ce60b01f613135a98950152f03501e7` |
| `two-column-final.pptx` | `ccd1dd0bbb389065e798d1b6876a948846f508d187d358d4a7c6232434356355` |
| `two-column-steps.pptx` | `ccd1dd0bbb389065e798d1b6876a948846f508d187d358d4a7c6232434356355` |

The 31 hashes of the previous record are unchanged: the change does not alter the output for these decks. `float-beside.pptx` is new. The nine older hand-written decks were exported from the deck files kept from the previous runs.
