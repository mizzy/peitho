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

Exporter source hash: `sha256:02ec419048748101cf37015e2dcb3954de5b0c089e15760875c6b90cb1774aec`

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

## Record of the last run

- Date: 2026-12-07
- macOS 15.7.9, PowerPoint for Mac 16.115.3 (Japanese UI)
- Exporter sources: main at `a33a626` (the hash above)
- Run by: Claude (Fable 5.2) driving PowerPoint through screen control on the author's Mac; outcomes read from screenshots
- The machine has neither Inter nor JetBrains Mono installed, so every check below was made with PowerPoint substituting the deck's fonts — the "recipient without the fonts" case.

### No-repair script

All 24 packages reported `opened` (exit status 0). The output:

    /private/tmp/claude-501/-Users-mizzy-src-github-com-mizzy-peitho/f45e316c-92b1-462e-8e91-2862af856abb/scratchpad/pptx-review2/cards-final.pptx: opened
    /private/tmp/claude-501/-Users-mizzy-src-github-com-mizzy-peitho/f45e316c-92b1-462e-8e91-2862af856abb/scratchpad/pptx-review2/cards-steps.pptx: opened
    /private/tmp/claude-501/-Users-mizzy-src-github-com-mizzy-peitho/f45e316c-92b1-462e-8e91-2862af856abb/scratchpad/pptx-review2/code-emphasis-final.pptx: opened
    /private/tmp/claude-501/-Users-mizzy-src-github-com-mizzy-peitho/f45e316c-92b1-462e-8e91-2862af856abb/scratchpad/pptx-review2/code-emphasis-steps.pptx: opened
    /private/tmp/claude-501/-Users-mizzy-src-github-com-mizzy-peitho/f45e316c-92b1-462e-8e91-2862af856abb/scratchpad/pptx-review2/exif-jpeg.pptx: opened
    /private/tmp/claude-501/-Users-mizzy-src-github-com-mizzy-peitho/f45e316c-92b1-462e-8e91-2862af856abb/scratchpad/pptx-review2/exif-png.pptx: opened
    /private/tmp/claude-501/-Users-mizzy-src-github-com-mizzy-peitho/f45e316c-92b1-462e-8e91-2862af856abb/scratchpad/pptx-review2/footnotes-final.pptx: opened
    /private/tmp/claude-501/-Users-mizzy-src-github-com-mizzy-peitho/f45e316c-92b1-462e-8e91-2862af856abb/scratchpad/pptx-review2/footnotes-steps.pptx: opened
    /private/tmp/claude-501/-Users-mizzy-src-github-com-mizzy-peitho/f45e316c-92b1-462e-8e91-2862af856abb/scratchpad/pptx-review2/image-showcase-final.pptx: opened
    /private/tmp/claude-501/-Users-mizzy-src-github-com-mizzy-peitho/f45e316c-92b1-462e-8e91-2862af856abb/scratchpad/pptx-review2/image-showcase-steps.pptx: opened
    /private/tmp/claude-501/-Users-mizzy-src-github-com-mizzy-peitho/f45e316c-92b1-462e-8e91-2862af856abb/scratchpad/pptx-review2/incremental-reveal-final.pptx: opened
    /private/tmp/claude-501/-Users-mizzy-src-github-com-mizzy-peitho/f45e316c-92b1-462e-8e91-2862af856abb/scratchpad/pptx-review2/incremental-reveal-steps.pptx: opened
    /private/tmp/claude-501/-Users-mizzy-src-github-com-mizzy-peitho/f45e316c-92b1-462e-8e91-2862af856abb/scratchpad/pptx-review2/links-numbers-notes-final.pptx: opened
    /private/tmp/claude-501/-Users-mizzy-src-github-com-mizzy-peitho/f45e316c-92b1-462e-8e91-2862af856abb/scratchpad/pptx-review2/links-numbers-notes-steps.pptx: opened
    /private/tmp/claude-501/-Users-mizzy-src-github-com-mizzy-peitho/f45e316c-92b1-462e-8e91-2862af856abb/scratchpad/pptx-review2/math-final.pptx: opened
    /private/tmp/claude-501/-Users-mizzy-src-github-com-mizzy-peitho/f45e316c-92b1-462e-8e91-2862af856abb/scratchpad/pptx-review2/math-steps.pptx: opened
    /private/tmp/claude-501/-Users-mizzy-src-github-com-mizzy-peitho/f45e316c-92b1-462e-8e91-2862af856abb/scratchpad/pptx-review2/minimal-final.pptx: opened
    /private/tmp/claude-501/-Users-mizzy-src-github-com-mizzy-peitho/f45e316c-92b1-462e-8e91-2862af856abb/scratchpad/pptx-review2/minimal-steps.pptx: opened
    /private/tmp/claude-501/-Users-mizzy-src-github-com-mizzy-peitho/f45e316c-92b1-462e-8e91-2862af856abb/scratchpad/pptx-review2/mixed-final.pptx: opened
    /private/tmp/claude-501/-Users-mizzy-src-github-com-mizzy-peitho/f45e316c-92b1-462e-8e91-2862af856abb/scratchpad/pptx-review2/mixed-steps.pptx: opened
    /private/tmp/claude-501/-Users-mizzy-src-github-com-mizzy-peitho/f45e316c-92b1-462e-8e91-2862af856abb/scratchpad/pptx-review2/notes-final.pptx: opened
    /private/tmp/claude-501/-Users-mizzy-src-github-com-mizzy-peitho/f45e316c-92b1-462e-8e91-2862af856abb/scratchpad/pptx-review2/notes-steps.pptx: opened
    /private/tmp/claude-501/-Users-mizzy-src-github-com-mizzy-peitho/f45e316c-92b1-462e-8e91-2862af856abb/scratchpad/pptx-review2/two-column-final.pptx: opened
    /private/tmp/claude-501/-Users-mizzy-src-github-com-mizzy-peitho/f45e316c-92b1-462e-8e91-2862af856abb/scratchpad/pptx-review2/two-column-steps.pptx: opened

The edited and saved copy of `mixed-final.pptx` also reported `opened`.

### Checks in PowerPoint

| Row | Required check | Check | Package | What happened |
|---|---|---|---|---|
| R1 | 3 | Title placeholder is editable | `mixed-final` | Clicked into the title, typed, applied italic: text and formatting changed. The font box showed "Inter" (the written family) although the font is not installed. |
| R2 | 3 | Table cell is editable | `mixed-final` | Typed into a body cell of the native table; the text changed and the table kept its borders. |
| R3 | 3 | New list paragraph takes the layout style | `mixed-final` | Return at the end of a list item added an item with the same bullet. The text box grew downward and its last paragraph (the links line) then overlapped the code box below: boxes do not push each other. |
| R4 | 4 | Picture can be replaced | `mixed-final` | Context menu → Change Picture → From File, chose a 300×150 JPEG: the new picture appeared in the old picture's place. It took the old box (a small square), so the 2:1 image was drawn squeezed; PowerPoint does not refit a replaced picture. |
| R5 | 5 | External link is a hyperlink with the measured colour | `mixed-final` | The context menu offers "Open Hyperlink" and "Edit Hyperlink"; the edit dialog shows `https://example.com/matrix`. The link keeps its dark colour and underline, not PowerPoint's default link blue. The relative, fragment and unsupported-scheme links are styled text. **The link was not clicked**: the automation used for this run does not follow web links. |
| R6 | 6 | Reset Slide on a slide that matches its layout | `mixed-final`, slide 1 | Title text kept, italic removed, position unchanged, still one line. **Inline formatting inside the body paragraph was removed**: the bold highlighted word, the underlined italic word and the struck word all became plain text. The table, the math picture, the list, the links (colour and underline kept) and the code box were unchanged. |
| R7 | 7 | Reset Slide on a keyed-override slide | `mixed-final`, "Modal override" | The title moved to the layout's position and took the layout's size and colour; the body moved to the layout's position; the slide's own background stayed; the layout's unused code and picture placeholders appeared empty. The title stayed on one line. This is the behaviour the guide describes. |
| R8 | 8 | New Slide from a layout | `mixed-final` (1 layout), `footnotes-final` (2 layouts) | Each layout is listed under its HTML layout name. Every new slide had a full-width title placeholder in the title style and full-width body placeholders; `title-body-code` showed a bulleted body prompt and a numbered footnotes prompt, `literal-flow` its extra text placeholders, and the mixed layout a small picture placeholder where the image slot is. No slide number appeared on a new slide (PowerPoint adds it only through Header & Footer). PowerPoint's Designer pane opened by itself after the second insert. |
| R9 | 9 | Slide-number field follows position (final mode) | `mixed-final` | After inserting a slide at position 2, the former slide 3 showed "4". |
| R10 | 10 | Literal numbers do not renumber (steps mode) | `notes-steps` | The slide carrying logical number 3 was moved from position 4 to position 2 and still showed "3". Both step copies of slide 1 show "1". |
| R11 | 12 | Notes | `notes-steps` | The notes pane shows the speaker note on both step copies; the slide without notes has an empty notes pane. The `present_only` slide is absent (4 slides). |
| R12 | 13 | Edit, save, reopen | `mixed-final` copy | Saved with ⌘S, closed, reopened: the edited title, table cell, added list item, inserted slide and the reset override slide were all there; the script reported `opened`. |
| R13 | 14 | EXIF-oriented JPEG | `exif-jpeg` | The picture is upright and matches Chrome (red square on the left, black bar at the upper right). Before the fix of Issue #821 the same deck showed the stored pixels rotated and stretched. |
| R14 | 14 | EXIF-oriented PNG | `exif-png` | The picture is upright inside the layout's frame: a red square on the left and a short black bar to its upper right. This package was exported with its own title, so its hash differs from `exif-jpeg`. |
| R15 | 2, 8 | New Slide from the layout of each remaining package | `code-emphasis`, `two-column`, `math`, `cards`, `incremental-reveal`, `minimal`, `image-showcase`, `notes` (one layout each, `-final`) | Each package was opened and looked at, then a slide was inserted from its only layout. `code-emphasis`, `incremental-reveal`: title, body, and a code placeholder whose prompt is in the code colour. `two-column`: title with the layout's two-colour rule under it, and a text placeholder inside each of the two cards (card frames and the `slot=left`/`slot=right` badges are in the background). `math`: title and body only; the math slot, always a picture, has no placeholder. `cards`: title only; the embed card has no placeholder. `minimal`: title, body, and code placeholders, the last two touching. `image-showcase`: title and a picture placeholder inside the layout's frame; the title prompt was drawn in a serif face at regular weight (PowerPoint's substitute for the Japanese prompt text; the Latin title on slide 1 is bold sans-serif). `notes`: title and body. No new slide showed a page number, also where the existing slides have one. |
| R16 | 5 | Encoded and mail link addresses | `links-numbers-notes-final` | Edit Hyperlink showed `https://example.com/a%5B1%5D?q=%5Bx%5D` (Brackets), `https://example.com/%25zz` (Percent), `https://example.com/#a%23b` (Hashes), and `speaker@example.com` under the e-mail tab (Mail). All links, in the paragraph, the table cells and the list, are red and underlined as measured. The export printed plain-text notes for `../deck`, `#local`, `custom:target`, `../table`, `#table`, `../list` and `#list`; those seven look like links but have no hyperlink. **No link was clicked** (see R5). |
| R17 | 10, 11 | Decorated and hidden page numbers | `links-numbers-notes-final`, `-steps` | Slide 1 shows "Day 1 · 1" inside its bordered box (the export noted that the number's decoration stays in the background). The slide "Hidden" shows no number and its notes pane reads "Hidden notes.". In the steps package the two step copies of slide 1 both show "Day 1 · 1", and "Closing", physically slide 4, shows "Day 3 · 3". |
| R18 | 3 | Body paragraph is editable | `mixed-final` copy | Clicked into the paragraph above the table and typed at its end: the text was added in the paragraph's plain style (font box "Inter", 13.5 pt); the bold, underlined and struck words before it kept their formatting. |
| R19 | 8 | New Slide from the layout of the links and orientation decks | `links-numbers-notes-final`, `exif-jpeg`, `exif-png` | Links deck: title and body placeholders in the deck's dark blue, and the page-number box from the background, empty (no number, as in R8). Orientation decks: a title placeholder and a picture placeholder with an "insert picture" button, placed where the existing slide's picture is, inside the layout's frame; the title prompt was drawn in a serif face as in R15. `links-numbers-notes-steps` has the same layout and was not tried separately. |
| R20 | 2, 10 | Step copies of the decks with reveal steps | `incremental-reveal-steps` (11 slides), `code-emphasis-steps` (18 slides) | Looked at in the slide sorter. Reveal: each copy adds the next list item; a paragraph hidden at an early step leaves its space empty and appears at its step; the code block appears at its step. Emphasis: the highlighted line or range moves from copy to copy, other lines are dimmed, and the partial-line ranges are highlighted inside their lines. Not opened one by one at full size. |
| R21 | 2 | Export diagnostics against the window | the ten `-final` matrix packages | The diagnostics of `notes`, `mixed` and `cards` are the ones `export_pptx_fixture_matrix` pins; those of the seven example decks were printed by exporting the examples again. **Font warnings** (every deck except `image-showcase`: "Inter", and "JetBrains Mono" where there is code): this machine has neither font and the text is drawn in substitutes. **"content is rasterized as a picture"**: the three formulas of `math`, the formula in `mixed`, the two pictures of the `mixed` "PNG conversions" slide, and the two cards of `cards` are all drawn in their places (the formula of `math` slide 1, the `mixed` slides and the first card were seen at full size, the rest as thumbnails; only the `mixed` picture of R4 was selected as a picture). **"no slide fills this slot; no placeholder is created"** (`footnotes` slot in `minimal`, `code-emphasis`, `incremental-reveal`; `code` and `footnotes` in `math`; `code` in `footnotes`; `code` and `image` in `notes` and `cards`): the new slides of R8, R15 and R19 have exactly the remaining placeholders. `cards` prints no note for its `body` slot, which only ever holds a card picture, and its new slide has no body placeholder either. **Plain-text link notes** of `mixed` (`../matrix`, `#matrix`, `custom:matrix`): styled text without a hyperlink (R5). **"generated content remains in the background"** (`two-column`, slides 2 and 3, both columns): those two slides were seen only as thumbnails, where the columns' headings and markers are present; whether the generated marker stays put when the text is edited was not tried. `image-showcase` printed nothing and shows a title and a picture (the example's image is a 1×1 placeholder, so the frame looks empty). Nothing was seen missing on the slides looked at at full size (slide 1 of every package, all of `mixed`, `notes-steps`, `footnotes` and the links decks); slides after the first of the other packages were compared only as thumbnails. |

### Not done in this run

- **Clicking a hyperlink** (required check 5; R5, R16). The screen-control automation used for this run is not allowed to follow web links. The addresses were read in the Edit Hyperlink dialog instead. A person should click one link.
- The `-steps` packages of the decks without reveal steps are byte-identical to their `-final` packages (see the hashes) and were not looked at separately.
- **Required check 2 is only partly done.** Slides after the first of `code-emphasis`, `two-column`, `math`, `cards`, `incremental-reveal` and `minimal` were compared with their diagnostics as thumbnails, not at full size (R15, R20, R21).
- New Slide from the layout of `links-numbers-notes-steps` (same layout as `-final`, R19).
- Keynote, PowerPoint for Windows, PowerPoint for the web.

### Findings

1. **Fixed before this record:** an image with an EXIF orientation was embedded rotated and stretched (Issue #821).
2. **Reset Slide drops inline formatting** (R6). Bold, italic, underline, strike and highlight inside a placeholder are direct run formatting, which Reset Slide removes by design. Slot text therefore loses its inline emphasis on reset, while position and layout-level style survive. Issue #788 asked that Reset Slide keep position and formatting; position holds, inline emphasis does not. The guide now says so. Whether that is acceptable or the exporter should change (for example by not using placeholders for text with inline emphasis) is the maintainer's decision and is not decided by this record.
3. **Editing can make boxes overlap** (R3). Each slot's text is an independent box at its measured position; adding lines does not move what is below.
4. **A new slide has no page number** (R8, R15, R19). PowerPoint adds the slide-number placeholder to a new slide only through Insert → Header & Footer, also when the layout carries one.
5. **A replaced picture keeps the old box** (R4), so an image of another aspect ratio is squeezed until the user resets or resizes it.

### Package hashes

| Package | SHA-256 |
|---|---|
| `cards-final.pptx` | `16608f8eb875a766f6e5c33ffc37ac01d59aad4e9f0826d9cec1b34bcd526374` |
| `cards-steps.pptx` | `16608f8eb875a766f6e5c33ffc37ac01d59aad4e9f0826d9cec1b34bcd526374` |
| `code-emphasis-final.pptx` | `4cb61cef36221a614a5833b60424ca579535ef109dc719f1fe64a8860a61ef45` |
| `code-emphasis-steps.pptx` | `8765a310b8b5d14d077a72ce7ce003812c6057a22f1658d7f6a1d8a45db12b58` |
| `exif-jpeg.pptx` | `76260bc1a5fc64c1fd32f07a335620b4d8f85a301b2279384df47db0f84dadcc` |
| `exif-png.pptx` | `8727fb5d57e3fdd8ff70ba6f89ec81379dfcb27167b5445afc0c0f83aa47b136` |
| `footnotes-final.pptx` | `3b0a106ef9e2e5e2788de80633f32b963a60f3de62554ab9de5b4a4cc50639eb` |
| `footnotes-steps.pptx` | `3b0a106ef9e2e5e2788de80633f32b963a60f3de62554ab9de5b4a4cc50639eb` |
| `image-showcase-final.pptx` | `6656798e29f27d8332090e22eb2165ef555fae08e12a081a49f33cd7705f2a50` |
| `image-showcase-steps.pptx` | `6656798e29f27d8332090e22eb2165ef555fae08e12a081a49f33cd7705f2a50` |
| `incremental-reveal-final.pptx` | `147a2c8e767f33d27abf3b1ff19f1a463c6e0c094146b33dea652965a81d7324` |
| `incremental-reveal-steps.pptx` | `0b827cbcf92e2d5d7db7b2503564d0da2dfd6fbf6553895f486561084b274c24` |
| `links-numbers-notes-final.pptx` | `10f63e6c12f578bc96ccaddc7d917e45bf52e3f365ba51af90b4a4bf68ac6b5a` |
| `links-numbers-notes-steps.pptx` | `d713a40527b42b763fe6e62752e525a3aa3c8138ee0253eb63720b9ab143b03c` |
| `math-final.pptx` | `8843441b6d43ae83fba17cf94fee964f172aedf221a94e1660ece6f3404d5355` |
| `math-steps.pptx` | `8843441b6d43ae83fba17cf94fee964f172aedf221a94e1660ece6f3404d5355` |
| `minimal-final.pptx` | `a45ff3d34df4fdddcefb8fc204525297702d92ee7f20ec9c4f444d1779a8cd42` |
| `minimal-steps.pptx` | `a45ff3d34df4fdddcefb8fc204525297702d92ee7f20ec9c4f444d1779a8cd42` |
| `mixed-final.pptx` | `95f8a581b4692deaabb29c0af5516847be43e9045fd0fb0b6c08a4749b66914d` |
| `mixed-steps.pptx` | `95f8a581b4692deaabb29c0af5516847be43e9045fd0fb0b6c08a4749b66914d` |
| `notes-final.pptx` | `e53053f7f39cc202dc9759f8c3103ceb3a7b1440e10e06daded9349a9cf31276` |
| `notes-steps.pptx` | `4bea9e532dbe85ef04c6f817caed3c38102958f19047ebd4c4785ae0cd544714` |
| `two-column-final.pptx` | `6510605bf6d3978497aa0aa8e8d1d0c55fc2817b7c5fda17e81ac99e4c2999f6` |
| `two-column-steps.pptx` | `6510605bf6d3978497aa0aa8e8d1d0c55fc2817b7c5fda17e81ac99e4c2999f6` |

The twenty matrix packages exported before and after the fix of Issue #821 were compared with `cmp` and are byte-identical, so rows R1–R3 and R5–R12, made on the packages exported just before that fix, apply to the packages hashed here. Rows R4 and R13–R21 and the no-repair script were run on the packages hashed here. The hashed exporter sources are identical to main at `a33a626`, from which these packages were exported (`git diff a33a626` over the hashed paths is empty).
