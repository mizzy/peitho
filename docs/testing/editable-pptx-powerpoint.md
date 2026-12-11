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

Exporter source hash: `sha256:3f3c7f6b0bcaf806e1e1820a0f1b1029ea520fe7a0a92dfd8433357858282415`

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

3. Work on copies. In PowerPoint, do every item of "Required checks" and write down what actually happened, including anything unexpected. Give every record row the number of the required check it answers. Do not copy the previous results. An item that could not be done is written as not done, with the reason.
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

## Record of the last run

- Date: 2026-12-11 (a second run on that day, for Issue #910)
- macOS 27.2.1, PowerPoint for Mac 16.115.3 (Japanese UI)
- Exporter sources: branch `issue-910-font-family-name` at commit `61aeab1` (the hash above). One change since the previous record. Issue #910: a variable webfont is written under the family name of its `name` table instead of the instance name Chrome reports ("Noto Sans JP", not "Noto Sans JP Thin"); static webfonts and installed fonts keep Chrome's name.
- Run by: Claude (Fable 5.2) driving PowerPoint through screen control on the author's Mac; outcomes read from screenshots
- The machine has neither Inter nor JetBrains Mono installed, so every check below except R25 was made with PowerPoint substituting the deck's fonts. Google's variable Noto Sans JP (`NotoSansJP[wght].ttf`) was installed for R25, before the checks; no checklist deck uses it.
- PowerPoint was not running before the run, and every document opened in it was a copy of a package of this run.
- A terminal window came to the front once in the middle of a check; PowerPoint was brought back and the check continued. Nothing else interrupted the run. PowerPoint's "Design ideas" pane opened by itself once (R9, `footnotes`) and narrowed the slide; nothing was chosen in it.

### No-repair script

All 27 packages reported `opened` (exit status 0). The output:

    /private/tmp/peitho-pptx-review-910/cards-final.pptx: opened
    /private/tmp/peitho-pptx-review-910/cards-steps.pptx: opened
    /private/tmp/peitho-pptx-review-910/code-box.pptx: opened
    /private/tmp/peitho-pptx-review-910/code-emphasis-final.pptx: opened
    /private/tmp/peitho-pptx-review-910/code-emphasis-steps.pptx: opened
    /private/tmp/peitho-pptx-review-910/exif-jpeg.pptx: opened
    /private/tmp/peitho-pptx-review-910/exif-png.pptx: opened
    /private/tmp/peitho-pptx-review-910/footnotes-final.pptx: opened
    /private/tmp/peitho-pptx-review-910/footnotes-steps.pptx: opened
    /private/tmp/peitho-pptx-review-910/hidden-heading.pptx: opened
    /private/tmp/peitho-pptx-review-910/image-showcase-final.pptx: opened
    /private/tmp/peitho-pptx-review-910/image-showcase-steps.pptx: opened
    /private/tmp/peitho-pptx-review-910/incremental-reveal-final.pptx: opened
    /private/tmp/peitho-pptx-review-910/incremental-reveal-steps.pptx: opened
    /private/tmp/peitho-pptx-review-910/links-numbers-notes-final.pptx: opened
    /private/tmp/peitho-pptx-review-910/links-numbers-notes-steps.pptx: opened
    /private/tmp/peitho-pptx-review-910/math-final.pptx: opened
    /private/tmp/peitho-pptx-review-910/math-steps.pptx: opened
    /private/tmp/peitho-pptx-review-910/minimal-final.pptx: opened
    /private/tmp/peitho-pptx-review-910/minimal-steps.pptx: opened
    /private/tmp/peitho-pptx-review-910/mixed-final.pptx: opened
    /private/tmp/peitho-pptx-review-910/mixed-steps.pptx: opened
    /private/tmp/peitho-pptx-review-910/notes-final.pptx: opened
    /private/tmp/peitho-pptx-review-910/notes-steps.pptx: opened
    /private/tmp/peitho-pptx-review-910/side-by-side.pptx: opened
    /private/tmp/peitho-pptx-review-910/two-column-final.pptx: opened
    /private/tmp/peitho-pptx-review-910/two-column-steps.pptx: opened

The edited and saved copy of `mixed-final.pptx` also reported `opened`.

### Checks in PowerPoint

| Row | Required check | Check | Package | What happened |
|---|---|---|---|---|
| R1 | 3 | Title placeholder is editable | `mixed-final` | Typed " edited" at the end of the title and applied italic to the title: it read "Mixed slot edited" in italic. |
| R2 | 3 | Table cell is editable | `mixed-final` | Typed " edit" into a body cell of the native table: "Matrix cell edit"; the table kept its borders. |
| R3 | 3 | New list paragraph takes the layout style | `mixed-final` | Return at the end of the nested list item and "Added item" gave an item with the same hollow bullet. The list box grew downward and the links line below it then overlapped the top edge of the code box. |
| R4 | 3 | Body paragraph is editable | `mixed-final` | Typed " More" at the end of the paragraph above the table; it was added in the paragraph's plain style. |
| R5 | 4 | Picture can be replaced | `mixed-final` | Change Picture → From File, chose `rot.jpg` (the EXIF-oriented test JPEG, wider than tall as stored): the new picture appeared in the old picture's place, in the old small square box, drawn as stored (black bar above the red area). |
| R6 | 5 | External link is a hyperlink with the measured colour | `mixed-final` | The Edit Hyperlink dialog shows `https://example.com/matrix`. The link keeps its colour and underline. **The link was not clicked in this run** (see "Not done"). |
| R7 | 6 | Reset Slide on a slide that matches its layout | `mixed-final`, slide 1 | The title kept its text and position and lost the italic of R1. Inside the body paragraph the bold highlighted word, the underlined italic word and the struck word became plain text. The table, the math picture, the list with its added item, the links and the code box were unchanged. The picture replaced in R5 changed: after the reset it was drawn turned (a tall red bar with the black mark to its right) at the same place. The picture exported by peitho was not reset in this run, because R5 had replaced it. The page number "1" stayed where it was. |
| R8 | 7 | Reset Slide on a keyed-override slide | `mixed-final`, "Modal override" | The title and the body moved to the layout's position and took the layout's size and colour; the slide's own light-blue background stayed; the layout's code and picture placeholders appeared empty. The page number stayed in place. |
| R9 | 8 | New Slide from a layout | `mixed-final` (1 layout), `footnotes-final` (2 layouts) | `mixed`: title, body and code text placeholders and a small picture placeholder; no slide number. `footnotes`: the gallery lists `title-body-code` and `literal-flow`; the first gave a title, a bulleted body prompt and a numbered footnotes prompt, the second a title, three text placeholders and a numbered footnotes prompt. |
| R10 | 9 | Slide-number field follows position (final mode) | `mixed-final`, `notes-final` | `mixed`: after a slide was inserted at position 2, the two slides after it showed "3" and "4". `notes`: the third slide moved up one position (⌘↑) showed "2". |
| R11 | 9, 15 | Slide number added to a new slide; text typed into it | `mixed-final` | On the inserted slide: Insert → Slide Number, ticked "Slide number", Apply. "2" appeared at the layout's number position, on one line. Typing "000 wide" into it gave "2000 wide" on one line; the text grew to the left. |
| R12 | 13 | Edit, save, reopen | `mixed-final` copy | Saved with ⌘S, quit PowerPoint; the script reported `opened`. Reopened (4 slides): slide 1, looked at at full size, had the edits of R2 to R5 and the title of R1 in the plain style R7 left; the inserted slide and the two after it were seen as thumbnails only. |
| R13 | 10 | Literal numbers do not renumber (steps mode) | `notes-steps` | The slide carrying logical number 3 was moved from position 4 to position 2 (⌘↑ twice) and still showed "3". Both step copies of slide 1 show "1"; the skipped slide shows "2". |
| R14 | 12 | Notes | `notes-final`, `notes-steps` | `-final` (3 slides): the notes pane of slide 1 starts "Matrix speaker paragraph one.", the skipped slide's reads "Matrix skipped speaker notes.", the slide without notes has an empty pane. `-steps` (4 slides): both step copies of slide 1 start with the same text; the slide without notes has an empty pane. Neither package has any other slide, so the `present_only` slide is absent. |
| R15 | 2, 8 | New Slide from the layout of each remaining matrix package | `code-emphasis`, `two-column`, `math`, `cards`, `incremental-reveal`, `minimal`, `image-showcase`, `notes` (`-final`), `notes-steps` (one layout each) | Each package was opened, its first slide looked at at full size, a slide inserted from its only layout, and the rest looked at in the slide sorter (8, 3, 3, 2, 3, 3, 1 and 4 slides; both `cards` slides at full size). `code-emphasis`, `incremental-reveal`: title, body, and a code placeholder with a blue prompt. `two-column`: title with the two-colour rule under it and a text placeholder with a coloured bullet inside each card; the `slot=left` / `slot=right` badges are in the background. `math`: title and body. `cards`: title only. `minimal`: title, body and a code placeholder directly under the body. `image-showcase`: a title placeholder with a serif prompt and the bordered frame; the deck's image is a 1 × 1 pixel PNG, so the frame looks empty on the exported slide too. `notes-final`, `notes-steps`: title and body. |
| R16 | 5 | Encoded, plain and mail link addresses | `links-numbers-notes-final` | Edit Hyperlink showed `https://example.com/body` (External), `speaker@example.com` under the e-mail tab (Mail), `https://example.com/a%5B1%5D?q=%5Bx%5D` (Brackets), `https://example.com/%25zz` (Percent), `https://example.com/#a%23b` (Hashes) and `https://example.com/cell` (the table's Cell link). The links are red and underlined. The export printed plain-text notes for `../deck`, `#local`, `custom:target`, `../table`, `#table`, `../list` and `#list`. |
| R17 | 9, 10, 11, 15 | Decorated and hidden page numbers | `links-numbers-notes-final`, `-steps` | Slide 1 shows "Day 1 · 1" on one line, right-aligned in its bordered box, and its notes pane starts with "Speaker line one.". "Hidden" shows no number; its notes pane reads "Hidden notes.". "Closing" shows "Day 3 · 3" on one line, centred in a narrower box. After a slide was inserted at position 2 of the final package, "Closing" showed "Day 3 · 4": the number is a field, the prefix is the slide's own text. In the steps package (4 slides, slide sorter) both step copies of slide 1 show "Day 1 · 1" and the second adds "Later."; "Closing", physically slide 4, shows "Day 3 · 3". |
| R18 | 8 | New Slide from the layout of the links and orientation decks | `links-numbers-notes-final`, `-steps`, `exif-jpeg`, `exif-png` | Links decks (both): title and body placeholders in the deck's dark blue, and the page-number box from the background, empty. Orientation decks: a title placeholder (serif prompt) and a picture placeholder with an "insert picture" button inside the layout's frame. |
| R19 | 14 | EXIF-oriented JPEG and PNG | `exif-jpeg`, `exif-png` | Both show the same picture inside the layout's frame: a red square and a short black bar to its upper right. Both exports printed the note that the content was exported as an image because of its EXIF orientation. |
| R20 | 2, 10 | Step copies of the decks with reveal steps | `incremental-reveal-steps` (11 slides), `code-emphasis-steps` (18 slides) | Looked at in the slide sorter only. Reveal: each copy adds the next list item. Emphasis: the highlighted band is at a different line or range from copy to copy. |
| R21 | 2 | Export diagnostics against the window | the ten `-final` matrix packages, `links-numbers-notes-final` | Read from the logs written next to each package. Font warnings ("Inter", and "JetBrains Mono" where there is code): the text is drawn in substitutes. "content is rasterized as a picture" (`math` 3, `mixed` 3, `cards` 2): the formulas, the pictures of the `mixed` "PNG conversions" slide (looked at at full size) and the cards are visibly pictures. "generated content remains in the background" (`two-column`, 4): the badges are in the background. "page-number decoration remains in the background" (links deck): the number boxes are in the background (R18). "no slide fills this slot": the new slides of R9 and R15 have no placeholder for those slots. The plain-text link notes are listed in R6 and R16. Nothing was missing that no note mentions. |
| R22 | 16 | Code box with and without a title | `code-box` (hand-written: slide 1 an untitled Rust block, slide 2 the same with `title="titled.rs"`; the default theme plus `.slot-code { border: 2px solid #7a8aa0; border-radius: 14px; }`) | Opened without repair. Both slides show the same rounded, bordered box around the code; on slide 2 the caption "titled.rs" sits above the box. On slide 1 the box was selected by clicking its border: PowerPoint showed the handles of a shape with the yellow corner-radius handle of a rounded rectangle. Twenty presses of ↓ moved the box and left the code text where it was; undone. Reset Slide on slide 2: the box stayed; the caption and the code lost their per-run colours and took the layout's blue. A new slide from the layout has title, body and a code placeholder, and no box. |
| R23 | 2, 17 | A heading hidden with an empty `clip-path` | `hidden-heading` (hand-written, two slides: the default theme plus `.slot-title { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); white-space: nowrap; }`) | The export printed "content is hidden by the layout's CSS and was not exported" for both titles. Opened without repair. Slide 1 shows only its paragraph and slide 2 only its two list items, at the top of the body area; there is no title and no column of single letters. A new slide from the layout has a body placeholder and no title placeholder. |
| R24 | 2, 18 | Paragraphs side by side | `side-by-side` (hand-written, one slide: the default theme plus `.slot-body li { display: flex; gap: 2em; }` and two paragraphs in each of two list items) | The export, which failed before this change, printed "content was exported as an image because its paragraphs are not vertically stacked in source order". Opened without repair. The slide shows the title as text and the list as one picture (clicking it shows the Picture Format tab): two rows, each with its left and right paragraph side by side. A new slide from the layout has a title placeholder only. |
| R25 | 2 | A variable webfont's family name (Issue #910) | a 126-slide Japanese deck that is not in this repository, whose theme loads Google's variable Noto Sans JP as a webfont; exported with the released 1.53.1 and from these sources | 1.53.1 wrote the typeface "Noto Sans JP Thin"; from these sources all 130 typeface attributes of the package read "Noto Sans JP". With the font installed, the slides looked at in the package from these sources show headings in the bold and body text in the regular weight of Noto Sans JP. The 1.53.1 package shows all text, headings included, in the thin weight: the defect of Issue #910. |

### Not done in this run

- **Clicking a hyperlink** (required check 5; R6, R16). The screen-control automation is not allowed to follow web links. The author clicked a link by hand on 2026-12-07 in `links-numbers-notes-final.pptx` of an earlier run and reported that it opened; the package of this run has the same hash as that one. By the author's instruction for this run (2026-12-11) the hash above was written with this item open; Issue #908 tracks the click check.
- The `-steps` packages of the decks without reveal steps are byte-identical to their `-final` packages (see the hashes) and were not looked at separately.
- **Required check 2 is only partly done.** Slides after the first of `code-emphasis`, `two-column`, `math`, `incremental-reveal`, `minimal` and `footnotes`, and all step copies of R20, were looked at in the slide sorter, not at full size. Of the 126 slides of the deck of R25 only some were looked at.

### Findings

Every row gave the same result as in the previous record. With the font installed, the package from these sources shows Noto Sans JP in the right weights, and the released version's package shows the defect (R25). The findings of the previous runs were seen again, including that a JPEG with an EXIF orientation put in through Change Picture is drawn as stored at first and turned after Reset Slide (R5, R7):

1. **Reset Slide drops inline formatting** (R7, and the syntax colours and caption colour of R22). Accepted by the author on 2026-12-07 as PowerPoint's behaviour; the guide says so.
2. **Editing can make boxes overlap** (R3). Each slot's text is an independent box at its measured position; adding lines does not move what is below.
3. **A new slide has no page number** (R9, R15, R18) until Insert → Slide Number adds it (R11). It has no code box either (R22): the box belongs to the slide that has the code.
4. **A replaced picture keeps the old box** (R5).
5. **A page number longer than its box runs past the box instead of wrapping** (R11); a right-aligned number grows to the left.

A layout whose title is hidden by CSS on every slide has no title placeholder (R23); that follows from the hidden title having no box.

### Package hashes

| Package | SHA-256 |
|---|---|
| `cards-final.pptx` | `baaf9a3e23b9a8e83fe8588ec6acc47bb343801136ba60eb1bf72be2bd1081a6` |
| `cards-steps.pptx` | `baaf9a3e23b9a8e83fe8588ec6acc47bb343801136ba60eb1bf72be2bd1081a6` |
| `code-box.pptx` | `d20320f3e5a92554cba8ab6eded26df9a66ea94bb66a611c014a3986bee49705` |
| `code-emphasis-final.pptx` | `4cb61cef36221a614a5833b60424ca579535ef109dc719f1fe64a8860a61ef45` |
| `code-emphasis-steps.pptx` | `8765a310b8b5d14d077a72ce7ce003812c6057a22f1658d7f6a1d8a45db12b58` |
| `exif-jpeg.pptx` | `0f3a35ac459e80c566a084f40df459fdfae6db597be3fa1eec4a99c73bc9c218` |
| `exif-png.pptx` | `f44e166ad6fe0328a2f2118ef14e0692523c3875d86d2d42abb44bb6ebdbc946` |
| `footnotes-final.pptx` | `3b0a106ef9e2e5e2788de80633f32b963a60f3de62554ab9de5b4a4cc50639eb` |
| `footnotes-steps.pptx` | `3b0a106ef9e2e5e2788de80633f32b963a60f3de62554ab9de5b4a4cc50639eb` |
| `hidden-heading.pptx` | `f13acea61c936a60a9f64dd20e5de11104efcc8fda3f3e4d66ff0d87aeedb613` |
| `image-showcase-final.pptx` | `6656798e29f27d8332090e22eb2165ef555fae08e12a081a49f33cd7705f2a50` |
| `image-showcase-steps.pptx` | `6656798e29f27d8332090e22eb2165ef555fae08e12a081a49f33cd7705f2a50` |
| `incremental-reveal-final.pptx` | `cc2750405a383b8c88eda1680aa70bcdcc23efef229e8c2ef1bc3a29361aaa58` |
| `incremental-reveal-steps.pptx` | `5e6f3d1c7c2d1bd9ece8830de802a5e86df236a861ec7643748a5c1a965b488f` |
| `links-numbers-notes-final.pptx` | `122a43ec11044ac665dcb79b36c8c6661508624186cd85d768ac781bef4d052a` |
| `links-numbers-notes-steps.pptx` | `ada2dc6029c1728267477130b97ba70579e147eda599b03ae693e2ae26f122d8` |
| `math-final.pptx` | `4383380e001380619bc9e9d50c4c193642431bf966f965409f6ce20584e8cd7a` |
| `math-steps.pptx` | `4383380e001380619bc9e9d50c4c193642431bf966f965409f6ce20584e8cd7a` |
| `minimal-final.pptx` | `a45ff3d34df4fdddcefb8fc204525297702d92ee7f20ec9c4f444d1779a8cd42` |
| `minimal-steps.pptx` | `a45ff3d34df4fdddcefb8fc204525297702d92ee7f20ec9c4f444d1779a8cd42` |
| `mixed-final.pptx` | `56010426e854d251887748a10708d8b88a19ec60c32a5483dacc094452ca59a1` |
| `mixed-steps.pptx` | `56010426e854d251887748a10708d8b88a19ec60c32a5483dacc094452ca59a1` |
| `notes-final.pptx` | `efde60cc8c3cba1d0ef5b7506dd8bae802a5f8efdedc0f5fb82f4035a556581f` |
| `notes-steps.pptx` | `b0978f73985cb40f68e33ca4154432493ff57e899d173e7959e2f94a7fa00a97` |
| `side-by-side.pptx` | `a751da2a9a777991c769318aed5768e69ce60b01f613135a98950152f03501e7` |
| `two-column-final.pptx` | `ccd1dd0bbb389065e798d1b6876a948846f508d187d358d4a7c6232434356355` |
| `two-column-steps.pptx` | `ccd1dd0bbb389065e798d1b6876a948846f508d187d358d4a7c6232434356355` |

All 27 hashes are the same as in the previous record: the change of this run does not reach these decks, which use no variable webfont. The export logs are the same as the previous run's apart from the output path. The five hand-written decks were exported from the deck files kept from the previous runs.
