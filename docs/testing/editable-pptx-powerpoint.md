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

Exporter source hash: `sha256:91386cd39f1996c1e72ce73249401d444ec4be38d474332df8e7dd4c6fff0ced`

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

- Date: 2026-12-09
- macOS 27.2.1, PowerPoint for Mac 16.115.3 (Japanese UI)
- Exporter sources: branch `issue-879-background-probe` at `3bf4510` (the hash above). One change since the previous record: a background is first captured with Chrome's fast PNG encoder, and the default capture is skipped when a background with the same decoded pixels was already captured in this export (Issue #879). It is not meant to change the output.
- Run by: Claude (Fable 5.2) driving PowerPoint through screen control on the author's Mac; outcomes read from screenshots
- The machine has neither Inter nor JetBrains Mono installed, so every check below was made with PowerPoint substituting the deck's fonts.
- PowerPoint was not running before the run, and every document opened in it was a copy of a package of this run.

### No-repair script

All 24 packages reported `opened` (exit status 0). The output:

    /private/tmp/peitho-pptx-review-879/cards-final.pptx: opened
    /private/tmp/peitho-pptx-review-879/cards-steps.pptx: opened
    /private/tmp/peitho-pptx-review-879/code-emphasis-final.pptx: opened
    /private/tmp/peitho-pptx-review-879/code-emphasis-steps.pptx: opened
    /private/tmp/peitho-pptx-review-879/exif-jpeg.pptx: opened
    /private/tmp/peitho-pptx-review-879/exif-png.pptx: opened
    /private/tmp/peitho-pptx-review-879/footnotes-final.pptx: opened
    /private/tmp/peitho-pptx-review-879/footnotes-steps.pptx: opened
    /private/tmp/peitho-pptx-review-879/image-showcase-final.pptx: opened
    /private/tmp/peitho-pptx-review-879/image-showcase-steps.pptx: opened
    /private/tmp/peitho-pptx-review-879/incremental-reveal-final.pptx: opened
    /private/tmp/peitho-pptx-review-879/incremental-reveal-steps.pptx: opened
    /private/tmp/peitho-pptx-review-879/links-numbers-notes-final.pptx: opened
    /private/tmp/peitho-pptx-review-879/links-numbers-notes-steps.pptx: opened
    /private/tmp/peitho-pptx-review-879/math-final.pptx: opened
    /private/tmp/peitho-pptx-review-879/math-steps.pptx: opened
    /private/tmp/peitho-pptx-review-879/minimal-final.pptx: opened
    /private/tmp/peitho-pptx-review-879/minimal-steps.pptx: opened
    /private/tmp/peitho-pptx-review-879/mixed-final.pptx: opened
    /private/tmp/peitho-pptx-review-879/mixed-steps.pptx: opened
    /private/tmp/peitho-pptx-review-879/notes-final.pptx: opened
    /private/tmp/peitho-pptx-review-879/notes-steps.pptx: opened
    /private/tmp/peitho-pptx-review-879/two-column-final.pptx: opened
    /private/tmp/peitho-pptx-review-879/two-column-steps.pptx: opened

The edited and saved copy of `mixed-final.pptx` also reported `opened`.

### Checks in PowerPoint

| Row | Required check | Check | Package | What happened |
|---|---|---|---|---|
| R1 | 3 | Title placeholder is editable | `mixed-final` | Typed " edited" at the end of the title and applied italic to the title: text and formatting changed. |
| R2 | 3 | Table cell is editable | `mixed-final` | Typed " edit" into a body cell of the native table; the text changed and the table kept its borders. |
| R3 | 3 | New list paragraph takes the layout style | `mixed-final` | Return at the end of the nested list item and "Added item" gave an item with the same hollow bullet. The list box grew downward and the links line below it then overlapped the top edge of the code box. |
| R4 | 3 | Body paragraph is editable | `mixed-final` | Typed " More" at the end of the paragraph above the table: the text was added in the paragraph's plain style (font box "Inter", 13.5 pt, although the font is not installed). |
| R5 | 4 | Picture can be replaced | `mixed-final` | Change Picture → From File, chose a JPEG of another aspect ratio: the new picture appeared in the old picture's place, squeezed into the old small square box. |
| R6 | 5 | External link is a hyperlink with the measured colour | `mixed-final` | The Edit Hyperlink dialog shows `https://example.com/matrix`. The link keeps its colour and underline. **The link was not clicked in this run** (see "Not done"). |
| R7 | 6 | Reset Slide on a slide that matches its layout | `mixed-final`, slide 1 | The title kept its text and position and lost the italic of R1. Inside the body paragraph the bold highlighted word, the underlined italic word and the struck word became plain text. The table, the math picture, the list, the links and the code box were unchanged. The page number "1" stayed where it was. |
| R8 | 7 | Reset Slide on a keyed-override slide | `mixed-final`, "Modal override" | The title and the body moved to the layout's position and took the layout's style; the slide's own light-blue background stayed; the layout's code and picture placeholders appeared empty. The page number stayed in place. |
| R9 | 8 | New Slide from a layout | `mixed-final` (1 layout), `footnotes-final` (2 layouts) | `mixed`: title, body and code text placeholders and a small picture placeholder; no slide number. `footnotes`: the gallery lists `title-body-code` and `literal-flow`; the first gave a title, a bulleted body prompt and a numbered footnotes prompt, the second a title, three text placeholders and a numbered footnotes prompt. |
| R10 | 9 | Slide-number field follows position (final mode) | `mixed-final` | After a slide was inserted at position 2, the two slides after it showed "3" and "4". |
| R11 | 9, 15 | Slide number added to a new slide; text typed into it | `mixed-final` | On the inserted slide: Insert → Slide Number, ticked "Slide number", Apply. "2" appeared at the layout's number position, on one line. Typing "000 wide" into it gave "2000 wide" on one line; the text grew to the left. |
| R12 | 13 | Edit, save, reopen | `mixed-final` copy | Saved with ⌘S, quit PowerPoint; the script reported `opened`. Reopened: the edits of R1 to R4 (the title plain again after R7), the inserted slide with "2000 wide" and the numbers 3 and 4 after it were there. Slide 1 was looked at at full size, the "PNG conversions" slide at full size, the other two as thumbnails; the replaced picture of R5 was seen only as a thumbnail after reopening. |
| R13 | 10 | Literal numbers do not renumber (steps mode) | `notes-steps` | The slide carrying logical number 3 was dragged from position 4 to position 2 and still showed "3". Both step copies of slide 1 show "1". |
| R14 | 12 | Notes | `notes-final`, `notes-steps` | `-final` (3 slides): the notes pane of slide 1 reads "Matrix speaker paragraph one.". `-steps`: the same text on both step copies, "Matrix skipped speaker notes." on the skipped slide (number 2), an empty notes pane on the slide without notes (number 3). The `present_only` slide is absent (4 slides). |
| R15 | 2, 8 | New Slide from the layout of each remaining matrix package | `code-emphasis`, `two-column`, `math`, `cards`, `incremental-reveal`, `minimal`, `image-showcase`, `notes` (one layout each, `-final`) | Each package was opened, its first slide looked at at full size and the rest in the slide list (8, 3, 3, 2, 3, 3, 1 and 3 slides), then a slide was inserted from its only layout. `code-emphasis`, `incremental-reveal`: title, body, and a code placeholder with a blue prompt. `two-column`: title with the two-colour rule under it and a text placeholder with a coloured bullet inside each card; the `slot=left` / `slot=right` badges are in the background. `math`, `notes`: title and body. `cards`: a title placeholder only; both existing slides show their card as a picture. `minimal`: title, body, and a code placeholder directly under the body. `image-showcase`: a title (serif prompt) and a very small picture placeholder inside the layout's frame; the existing slide shows the frame empty, and its export printed no diagnostics. |
| R16 | 5 | Encoded, plain and mail link addresses | `links-numbers-notes-final` | Edit Hyperlink showed `https://example.com/a%5B1%5D?q=%5Bx%5D` (Brackets), `https://example.com/%25zz` (Percent), `https://example.com/#a%23b` (Hashes), `https://example.com/body` (External), and `speaker@example.com` under the e-mail tab (Mail). The links are red and underlined. The export printed plain-text notes for `../deck`, `#local`, `custom:target`, `../table`, `#table`, `../list` and `#list`. |
| R17 | 10, 11, 15 | Decorated and hidden page numbers | `links-numbers-notes-final`, `-steps` | Slide 1 shows "Day 1 · 1" on one line, right-aligned in its bordered box, and its notes pane starts with "Speaker line one.". "Hidden" shows no number; its notes pane reads "Hidden notes.". "Closing" shows "Day 3 · 3" on one line, centred in a narrower box. In the steps package (4 slides) both step copies of slide 1 show "Day 1 · 1" and the second adds "Later."; "Closing", physically slide 4, shows "Day 3 · 3". |
| R18 | 8 | New Slide from the layout of the links and orientation decks | `links-numbers-notes-final`, `exif-jpeg`, `exif-png` | Links deck: title and body placeholders in the deck's dark blue, and the page-number box from the background, empty. Orientation decks: a title placeholder (serif prompt) and a picture placeholder with an "insert picture" button inside the layout's frame. |
| R19 | 14 | EXIF-oriented JPEG and PNG | `exif-jpeg`, `exif-png` | Both show the same picture inside the layout's frame: a red square and a short black bar to its upper right. Both exports printed the note that the content was exported as an image because of its EXIF orientation. |
| R20 | 2, 10 | Step copies of the decks with reveal steps | `incremental-reveal-steps` (11 slides), `code-emphasis-steps` (18 slides) | Looked at in the slide list only. Reveal: each copy adds the next list item. Emphasis: the highlighted band is at a different line or range from copy to copy. |
| R21 | 2 | Export diagnostics against the window | the ten `-final` matrix packages | Read from the logs `export_pptx_fixture_matrix` writes next to each package. Font warnings ("Inter", and "JetBrains Mono" where there is code): the text is drawn in substitutes. "content is rasterized as a picture" (`math` 3, `mixed` 3, `cards` 2): the formulas, the pictures of the `mixed` "PNG conversions" slide and the cards are visibly pictures. "generated content remains in the background" (`two-column`, 4): the badges are in the background. "no slide fills this slot": the new slides of R9 and R15 lack those placeholders. Plain-text link notes of `mixed`: `../matrix`, `#matrix`, `custom:matrix`. |

### Not done in this run

- **Clicking a hyperlink** (required check 5; R6, R16). The screen-control automation is not allowed to follow web links. The author clicked a link by hand on 2026-12-07 in `links-numbers-notes-final.pptx` of an earlier run and reported that it opened; the package of this run has the same hash as that one.
- The `-steps` packages of the decks without reveal steps are byte-identical to their `-final` packages (see the hashes) and were not looked at separately.
- **Required check 2 is only partly done.** Slides after the first of `code-emphasis`, `two-column`, `math`, `cards`, `incremental-reveal`, `minimal`, `notes` and `footnotes`, and all step copies of R20, were looked at in the slide list, not at full size.
- New Slide from the layout of `links-numbers-notes-steps` (same layout as `links-numbers-notes-final`, R18).
- A page number that the browser wrapped, and the reproduction deck of Issue #862; no deck in this run has either.
- Keynote, PowerPoint for Windows, PowerPoint for the web.

### Findings

Nothing new. The findings of the previous runs were seen again:

1. **Reset Slide drops inline formatting** (R7). Accepted by the author on 2026-12-07 as PowerPoint's behaviour; the guide says so.
2. **Editing can make boxes overlap** (R3). Each slot's text is an independent box at its measured position; adding lines does not move what is below.
3. **A new slide has no page number** (R9, R15, R18) until Insert → Slide Number adds it (R11).
4. **A replaced picture keeps the old box** (R5), so an image of another aspect ratio is squeezed.
5. **A page number longer than its box runs past the box instead of wrapping** (R11); a right-aligned number grows to the left.

### Package hashes

| Package | SHA-256 |
|---|---|
| `cards-final.pptx` | `baaf9a3e23b9a8e83fe8588ec6acc47bb343801136ba60eb1bf72be2bd1081a6` |
| `cards-steps.pptx` | `baaf9a3e23b9a8e83fe8588ec6acc47bb343801136ba60eb1bf72be2bd1081a6` |
| `code-emphasis-final.pptx` | `4cb61cef36221a614a5833b60424ca579535ef109dc719f1fe64a8860a61ef45` |
| `code-emphasis-steps.pptx` | `8765a310b8b5d14d077a72ce7ce003812c6057a22f1658d7f6a1d8a45db12b58` |
| `exif-jpeg.pptx` | `dd0329004b495ca7ae1a91370414c5c0643d460e97225da5f22e0a0555f0cdba` |
| `exif-png.pptx` | `e896a80c012efd5c5e8d6d71c2a08bc7f3367878e0b513ae8ace57e1014e6c3a` |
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
| `mixed-final.pptx` | `56010426e854d251887748a10708d8b88a19ec60c32a5483dacc094452ca59a1` |
| `mixed-steps.pptx` | `56010426e854d251887748a10708d8b88a19ec60c32a5483dacc094452ca59a1` |
| `notes-final.pptx` | `efde60cc8c3cba1d0ef5b7506dd8bae802a5f8efdedc0f5fb82f4035a556581f` |
| `notes-steps.pptx` | `b0978f73985cb40f68e33ca4154432493ff57e899d173e7959e2f94a7fa00a97` |
| `two-column-final.pptx` | `ccd1dd0bbb389065e798d1b6876a948846f508d187d358d4a7c6232434356355` |
| `two-column-steps.pptx` | `ccd1dd0bbb389065e798d1b6876a948846f508d187d358d4a7c6232434356355` |

The twenty matrix packages and the two links decks were exported from this branch at `3bf4510`. Sixteen of those 22 hashes are the same as in the previous record. The six that differ are `cards`, `mixed` and `two-column` (both modes): their background pictures changed with Issue #871 (each slide wrap became its own composited layer), which merged after the previous record and is outside the attested sources. The change of this run is not the cause: the same matrix exported from this branch with `PEITHO_PPTX_CAPTURE_EVERY_BACKGROUND=1` (every background captured with the default encoder, as before) gives the same twenty hashes. The two orientation decks are written by hand for each run and differ.
