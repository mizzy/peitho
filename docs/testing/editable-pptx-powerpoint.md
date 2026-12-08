# Editable PPTX export: manual PowerPoint acceptance

`peitho export pptx` is only correct if real PowerPoint opens the file without repairing it and the result can be edited the way the guide promises. No automated check can show that: LibreOffice does not have PowerPoint's repair dialog, and CI has no PowerPoint. This document is the manual checklist and the record of its last run.

## When to run it

Run the whole checklist before merging any change to the exporter sources:

- `crates/peitho-core/src/pptx/**`
- `packages/peitho-present/src/pptx*.ts`
- `crates/peitho-core/src/pptx_measure_bootstrap.js`
- `crates/peitho-core/src/image_orientation.rs`
- `crates/peitho/src/cdp/**` (the whole directory: the pptx capture shares its Chrome lifecycle and errors with the other files there)

`cargo test -p peitho --test pptx_powerpoint_attestation` hashes those files and compares the result with the line below. A change to any of them fails the test until someone reruns this checklist on a Mac with PowerPoint, replaces the record, and only then replaces the hash. Never update the hash without rerunning. Shared files that also affect the export (`render.rs`, `imagesReady.ts`, `labels.rs`) and the checker itself (`scripts/pptx-powerpoint-check.*`) are deliberately outside the hash, because hashing them would demand a PowerPoint session for unrelated changes; use judgement there.

Exporter source hash: `sha256:e6e7d393bfe98008073d51ec892063102c7730974dd6905a360b2ef257bf33da`

(When pasting command output into this file, indent it or leave that line out: the test requires exactly one such line.)

## How to run it

1. Export the packages:

   - the fixture matrix (20 packages):

         PPTX_ARTIFACT_DIR=/private/tmp/peitho-pptx-review \
           cargo test -p peitho --test export_pptx export_pptx_fixture_matrix -- --ignored --exact --test-threads=1

   - the links, page-number and notes decks, in both modes: `peitho export pptx crates/peitho/tests/fixtures/pptx-links-numbers-notes/deck-final.md -o /private/tmp/peitho-pptx-review/links-numbers-notes-final.pptx`, and the same for `deck.md` (the steps deck) into `links-numbers-notes-steps.pptx`;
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

## Record of the last run

- Date: 2026-12-08
- macOS 27.2.1, PowerPoint for Mac 16.115.3 (Japanese UI)
- Exporter sources: branch `issue-862-page-number-wrap` at `3b46e9d` (the hash above). Two changes since the previous record were checked in this one run: the page number is written `wrap="none"` when the browser drew it on one line (Issue #862), and the derivation is exposed to the Keynote exporter through a sealed view (Issue #838, branch `issue-838-keyx-layout-binding` at `028fd0e`, merged into this branch before the run).
- Run by: Claude (Fable 5.2) driving PowerPoint through screen control on the author's Mac; outcomes read from screenshots
- The machine has neither Inter nor JetBrains Mono installed, so every check below was made with PowerPoint substituting the deck's fonts — the "recipient without the fonts" case, which is also the case in which Issue #862 was reported.

### No-repair script

All 24 packages reported `opened` (exit status 0). The output:

    /private/tmp/peitho-pptx-review-862-with838/cards-final.pptx: opened
    /private/tmp/peitho-pptx-review-862-with838/cards-steps.pptx: opened
    /private/tmp/peitho-pptx-review-862-with838/code-emphasis-final.pptx: opened
    /private/tmp/peitho-pptx-review-862-with838/code-emphasis-steps.pptx: opened
    /private/tmp/peitho-pptx-review-862-with838/exif-jpeg.pptx: opened
    /private/tmp/peitho-pptx-review-862-with838/exif-png.pptx: opened
    /private/tmp/peitho-pptx-review-862-with838/footnotes-final.pptx: opened
    /private/tmp/peitho-pptx-review-862-with838/footnotes-steps.pptx: opened
    /private/tmp/peitho-pptx-review-862-with838/image-showcase-final.pptx: opened
    /private/tmp/peitho-pptx-review-862-with838/image-showcase-steps.pptx: opened
    /private/tmp/peitho-pptx-review-862-with838/incremental-reveal-final.pptx: opened
    /private/tmp/peitho-pptx-review-862-with838/incremental-reveal-steps.pptx: opened
    /private/tmp/peitho-pptx-review-862-with838/links-numbers-notes-final.pptx: opened
    /private/tmp/peitho-pptx-review-862-with838/links-numbers-notes-steps.pptx: opened
    /private/tmp/peitho-pptx-review-862-with838/math-final.pptx: opened
    /private/tmp/peitho-pptx-review-862-with838/math-steps.pptx: opened
    /private/tmp/peitho-pptx-review-862-with838/minimal-final.pptx: opened
    /private/tmp/peitho-pptx-review-862-with838/minimal-steps.pptx: opened
    /private/tmp/peitho-pptx-review-862-with838/mixed-final.pptx: opened
    /private/tmp/peitho-pptx-review-862-with838/mixed-steps.pptx: opened
    /private/tmp/peitho-pptx-review-862-with838/notes-final.pptx: opened
    /private/tmp/peitho-pptx-review-862-with838/notes-steps.pptx: opened
    /private/tmp/peitho-pptx-review-862-with838/two-column-final.pptx: opened
    /private/tmp/peitho-pptx-review-862-with838/two-column-steps.pptx: opened

The edited and saved copy of `mixed-final.pptx` also reported `opened`.

### Checks in PowerPoint

| Row | Required check | Check | Package | What happened |
|---|---|---|---|---|
| R1 | 3 | Title placeholder is editable | `mixed-final` | Clicked into the title, typed " edited", applied italic: text and formatting changed. The font box showed "Inter", 24 pt, although the font is not installed. A first attempt to select the title with Shift+Home did not apply the italic; selecting it with a triple click did. |
| R2 | 3 | Table cell is editable | `mixed-final` | Typed " edit" into a body cell of the native table; the text changed and the table kept its borders. |
| R3 | 3 | New list paragraph takes the layout style | `mixed-final` | Return at the end of the nested list item and "Added item" gave an item with the same hollow bullet. The text box grew downward and the links line below it then overlapped the top edge of the code box: boxes do not push each other. |
| R4 | 4 | Picture can be replaced | `mixed-final` | Context menu → Change Picture → From File, chose a 300×150 JPEG (a red square and a black bar on pale yellow): the new picture appeared in the old picture's place. It took the old box (a small square), so the 2:1 image was drawn squeezed. |
| R5 | 5 | External link is a hyperlink with the measured colour | `mixed-final` | The context menu offers "Open Hyperlink" and "Edit Hyperlink"; the edit dialog shows `https://example.com/matrix`. The link keeps its dark colour and underline. The relative, fragment and unsupported-scheme links are styled text. **The link was not clicked in this run** (see "Not done"). |
| R6 | 6 | Reset Slide on a slide that matches its layout | `mixed-final`, slide 1 | Title text kept, italic removed, position unchanged, still one line. Inline formatting inside the body paragraph was removed: the bold highlighted word, the underlined italic word and the struck word became plain text. The table, the math picture, the list (with the added item), the links (colour and underline kept) and the code box were unchanged. The page number "1" stayed where it was, on one line. |
| R7 | 7 | Reset Slide on a keyed-override slide | `mixed-final`, "Modal override" | The title and the body moved to the layout's position and took the layout's style; the slide's own background stayed; the layout's unused code and picture placeholders appeared empty. The page number stayed in place, on one line. |
| R8 | 8 | New Slide from a layout | `mixed-final` (1 layout), `footnotes-final` (2 layouts) | `mixed`: title, body and code text placeholders and a small picture placeholder where the image slot is. `footnotes`: the gallery lists `title-body-code` and `literal-flow` under their HTML layout names; the first gave a title, a bulleted body prompt and a numbered footnotes prompt, the second a title, three text placeholders and the numbered footnotes prompt. No slide number appeared on a new slide. |
| R9 | 9 | Slide-number field follows position (final mode) | `mixed-final` | After inserting a slide at position 2, the former slide 2 showed "3" and the former slide 3 showed "4". |
| R10 | 10 | Literal numbers do not renumber (steps mode) | `notes-steps` | The slide carrying logical number 3 was dragged from position 4 to position 2 and still showed "3". Both step copies of slide 1 show "1". |
| R11 | 12 | Notes | `notes-steps` | The notes pane shows "Matrix speaker paragraph one." on both step copies and "Matrix skipped speaker notes." on the skipped slide; the slide without notes has an empty notes pane. The `present_only` slide is absent (4 slides). |
| R12 | 13 | Edit, save, reopen | `mixed-final` copy | Saved with ⌘S, closed, quit PowerPoint; the script reported `opened`. Reopened: the edited title (plain again after R6), the table cell, the added list item, the extended paragraph, the replaced picture, the inserted slide with its number "2" (R22), and the reset override slide were all there, and the page numbers read 1, 2, 3, 4. |
| R13 | 14 | EXIF-oriented JPEG | `exif-jpeg` | The picture is upright inside the layout's frame: a red square on the left and a short black bar to its upper right. |
| R14 | 14 | EXIF-oriented PNG | `exif-png` | Same picture, upright. This package was exported with its own title, so its hash differs from `exif-jpeg`. |
| R15 | 2, 8 | New Slide from the layout of each remaining package | `code-emphasis`, `two-column`, `math`, `cards`, `incremental-reveal`, `minimal`, `image-showcase`, `notes` (one layout each, `-final`) | Each package was opened, its first slide looked at at full size and the rest in the slide sorter (8, 3, 3, 2, 3, 3, 1 and 3 slides), then a slide was inserted from its only layout. `code-emphasis`, `incremental-reveal`: title, body, and a code placeholder whose prompt is in the code colour. `two-column`: title with the two-colour rule under it, and a text placeholder inside each of the two cards (badges are in the background). `math`, `notes`: title and body. `cards`: a title placeholder only. `minimal`: title, body, and a code placeholder directly under the body box, their edges touching. `image-showcase`: title and a very small picture placeholder in the layout's frame; the existing slide shows the empty frame. |
| R16 | 5 | Encoded and mail link addresses | `links-numbers-notes-final` | Edit Hyperlink showed `https://example.com/a%5B1%5D?q=%5Bx%5D` (Brackets), `https://example.com/%25zz` (Percent), `https://example.com/#a%23b` (Hashes), and `speaker@example.com` under the e-mail tab (Mail). The links are red and underlined. The export printed plain-text notes for `../deck`, `#local`, `custom:target`, `../table`, `#table`, `../list` and `#list`. |
| R17 | 10, 11, 15 | Decorated and hidden page numbers | `links-numbers-notes-final`, `-steps` | Slide 1 shows "Day 1 · 1" on one line, right-aligned inside its bordered box. The slide "Hidden" shows no number and its notes pane reads "Hidden notes.". "Closing" shows "Day 3 · 3" on one line, centred in its narrower box. In the steps package the two step copies of slide 1 both show "Day 1 · 1" (the second adds "Later."), and "Closing", physically slide 4, shows "Day 3 · 3". |
| R18 | 3 | Body paragraph is editable | `mixed-final` copy | Clicked into the paragraph above the table and typed " More" at its end: the text was added in the paragraph's plain style (font box "Inter", 13.5 pt). |
| R19 | 8 | New Slide from the layout of the links and orientation decks | `links-numbers-notes-final`, `exif-jpeg`, `exif-png` | Links deck: title and body placeholders in the deck's dark blue, and the page-number box from the background, empty. Orientation decks: a title placeholder (serif prompt) and a picture placeholder with an "insert picture" button inside the layout's frame. `links-numbers-notes-steps` has the same layout and was not tried separately. |
| R20 | 2, 10 | Step copies of the decks with reveal steps | `incremental-reveal-steps` (11 slides), `code-emphasis-steps` (18 slides) | Looked at in the slide sorter. Reveal: each copy adds the next list item and the code block appears at its step. Emphasis: the highlighted line or range moves from copy to copy. Not opened one by one at full size. |
| R21 | 2 | Export diagnostics against the window | the ten `-final` matrix packages | Read from the logs `export_pptx_fixture_matrix` writes next to each package; the logs are identical to those of an export without the two changes. Font warnings ("Inter", and "JetBrains Mono" where there is code): the text is drawn in substitutes. "content is rasterized as a picture": the formulas of `math` and `mixed`, the images of the `mixed` "PNG conversions" slide and the two cards of `cards` are visibly pictures. "generated content remains in the background" (`two-column`): the badges and bullets drawn by CSS are in the background. "no slide fills this slot; no placeholder is created": the new slides of R15 lack exactly those placeholders. Plain-text link notes: see R5 and R16. |
| R22 | 9, 15 | Slide number added to a new slide | `mixed-final` copy | On the slide inserted in R9: Insert → Slide Number, ticked "Slide number", Apply. "2" appeared at the layout's number position, on one line. This is the layout's `sldNum` placeholder, which now carries `wrap="none"`. |
| R23 | 15 | A one-line page number stays one line | `issue-862-repro` (the CSS of Issue #862: `current_of_total`, no `width` on the number, 15 slides), `incremental-reveal-final`, `notes-final`, `mixed-final` | Repro deck: "9 / 15" and "11 / 15" are on one line (the released exporter gives `1 /` over `15` in the same PowerPoint, measured before the fix). Typing "000 wide" into the number kept it on one line; the text ran past the right edge of its box and off the slide. The slide and the layout carry `wrap="none"` (read from the package). Matrix decks: every number looked at ("1" to "4") is on one line at the same place as in the previous run. |

### Not done in this run

- **Clicking a hyperlink** (required check 5; R5, R16). The screen-control automation is not allowed to follow web links. The author clicked a link by hand on 2026-12-07 in `links-numbers-notes-final.pptx` of an earlier run and reported that it opened. That package's hash has changed since (its page numbers now carry `wrap="none"`); the hyperlink parts are not touched by either change.
- The `-steps` packages of the decks without reveal steps are byte-identical to their `-final` packages (see the hashes) and were not looked at separately.
- **Required check 2 is only partly done.** Slides after the first of `code-emphasis`, `two-column`, `math`, `cards`, `incremental-reveal`, `minimal`, `notes` and `footnotes` were compared with their diagnostics in the slide sorter, not at full size (R15, R20, R21).
- New Slide from the layout of `links-numbers-notes-steps` (same layout as `-final`, R19).
- A page number that the browser wrapped (it stays `wrap="square"`); no deck in the run has one. The Chrome test `export_pptx_page_numbers_preserve_chrome_wrapping` covers what is written.
- Keynote, PowerPoint for Windows, PowerPoint for the web.

### Findings

One new observation, expected from the change: **a page number longer than its box runs past the box instead of wrapping** (R23). It grows away from the edge its alignment anchors: to the right for left-aligned text, to the left for right-aligned text, to both sides for centred text. The guide says so.

The findings of the previous runs were seen again:

1. **Reset Slide drops inline formatting** (R6). Bold, italic, underline, strike and highlight inside a placeholder are direct run formatting, which Reset Slide removes by design; position and layout-level style survive. Accepted by the author on 2026-12-07 as PowerPoint's behaviour; the exporter is not changed and the guide says so.
2. **Editing can make boxes overlap** (R3). Each slot's text is an independent box at its measured position; adding lines does not move what is below.
3. **A new slide has no page number** (R8, R15, R19). PowerPoint adds the slide-number placeholder to a new slide only through Insert → Slide Number (R22), also when the layout carries one.
4. **A replaced picture keeps the old box** (R4), so an image of another aspect ratio is squeezed until the user resets or resizes it.

### Package hashes

| Package | SHA-256 |
|---|---|
| `cards-final.pptx` | `c8433f7b001f45ad307444f8477cf976ea8d17d02bd1a7d1524a87ca46d60efd` |
| `cards-steps.pptx` | `c8433f7b001f45ad307444f8477cf976ea8d17d02bd1a7d1524a87ca46d60efd` |
| `code-emphasis-final.pptx` | `4cb61cef36221a614a5833b60424ca579535ef109dc719f1fe64a8860a61ef45` |
| `code-emphasis-steps.pptx` | `8765a310b8b5d14d077a72ce7ce003812c6057a22f1658d7f6a1d8a45db12b58` |
| `exif-jpeg.pptx` | `e60e607250db83a3f28e8a562cc63d878b1bd288c2ec55a8f5086fac840eef90` |
| `exif-png.pptx` | `6f6f2cbb5036e681e53e79c42bf4de6b074780a027fba52a0900a7a8318fbad8` |
| `footnotes-final.pptx` | `3b0a106ef9e2e5e2788de80633f32b963a60f3de62554ab9de5b4a4cc50639eb` |
| `footnotes-steps.pptx` | `3b0a106ef9e2e5e2788de80633f32b963a60f3de62554ab9de5b4a4cc50639eb` |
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
| `mixed-final.pptx` | `a2b1dcd22e7965d15b73304af2c157991ecea9c642604c1e4a793ae2ebe98149` |
| `mixed-steps.pptx` | `a2b1dcd22e7965d15b73304af2c157991ecea9c642604c1e4a793ae2ebe98149` |
| `notes-final.pptx` | `efde60cc8c3cba1d0ef5b7506dd8bae802a5f8efdedc0f5fb82f4035a556581f` |
| `notes-steps.pptx` | `b0978f73985cb40f68e33ca4154432493ff57e899d173e7959e2f94a7fa00a97` |
| `two-column-final.pptx` | `032c57d3c76374f04a0cc1442e9156946410cb1360070d4077c112f765989988` |
| `two-column-steps.pptx` | `032c57d3c76374f04a0cc1442e9156946410cb1360070d4077c112f765989988` |
| `issue-862-repro.pptx` | `e00da524637ce19da860ea76e1de58650b167b8c525d4f385323d2d1f4d47f63` |

The twenty matrix packages and the two links decks were exported from this branch at `3b46e9d`. Exported from the same branch before the merge of Issue #838 (`dbe4158`) on the same machine, all 24 packages and their export logs are byte-identical (`cmp`), so Issue #838 changes nothing in the output. Compared with the previous record, the hashes of `incremental-reveal`, `links-numbers-notes`, `mixed` and `notes` (both modes) differ: these are the decks with page numbers, whose number shapes changed from `wrap="square"` to `wrap="none"`. Those of the two orientation decks differ because they are written by hand for each run, as is `issue-862-repro` (the deck of the issue, one heading per slide). The other fourteen are the same.
