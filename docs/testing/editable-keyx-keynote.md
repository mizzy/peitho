# Editable Keynote export: manual Keynote acceptance

`peitho export keyx` is only correct if real Keynote 16 opens the file and the
result can be edited the way the guide promises. No automated check can show
that: Apple's schema and the package checker pass files Keynote changes or
rejects, and CI has no Keynote. This document is the manual checklist, the
record of its last run, and (below those) the measurements made while the
exporter was built.

## When to run it

Run the whole checklist before merging any change to the exporter sources:

- `crates/peitho-core/src/keyx/**` (Keynote emission)
- `crates/peitho/src/export_keyx.rs`
- `scripts/keyx-keynote-check.sh` and `scripts/keyx-keynote-check.swift`
- the shared source set: `crates/peitho-core/src/export/measured/**`,
  `crates/peitho/src/cdp/**`, `packages/peitho-present/src/exportMeasure.ts`,
  `exportCapture.ts` and `exportLineBoxes.ts` in that directory,
  `crates/peitho-core/src/export_measure_bootstrap.js`, and
  `crates/peitho-core/src/image_orientation.rs`

The Keynote and PowerPoint sets are independent positive unions of their own emitter and the shared sources. A change to the shared sources needs both checklists. Browser sources are an explicit inventory; a test rejects a new `export*.ts` file until the inventory is reviewed.

`cargo test -p peitho --test keyx_keynote_attestation` hashes those files and
compares the result with the line below. A change to any of them fails the
test until someone reruns this checklist on a Mac with Keynote 16, replaces
the record, and only then replaces the hash. Never update the hash without
rerunning. The acceptance tooling (`scripts/keyx-acceptance/`) and shared
files that also affect the export (`render.rs`, `labels.rs`) are deliberately
outside the hash; use judgement there.

Exporter source hash: `sha256:bbc075c8cc3de2a3554bc322ee283d59019bf03fe504917833538c3c626892ec`

(When pasting command output into this file, indent it or leave that line out:
the test requires exactly one such line.)

## How to run it

The run is scripted; `scripts/keyx-acceptance/README.md` describes every
stage. It needs macOS with a visible, unlocked desktop, Keynote 16, Chrome,
and a terminal that is already allowed to control Keynote and has the
Accessibility permission `scripts/keyx-keynote-check.sh` needs. The scripts
bring Keynote to the front, open only scratch copies whose names start with
`peitho-acc`, close them without saving, and never quit Keynote. Do not work
in Keynote while they run.

1. Build the binary from the sources under test and export the 25 packages
   (the 20 of the fixture matrix, the links/page-number/notes deck in both
   modes, and three hand-written decks for pictures, lists and code boxes):

       cargo build -p peitho
       scripts/keyx-acceptance/build.py /private/tmp/peitho-keyx-acceptance "$PWD/target/debug/peitho"

   Every export must exit 0. Keep the `.log` files: their `note:` and
   `warning:` lines are compared with what Keynote shows.

2. Run the stages:

       scripts/keyx-acceptance/keynote.sh /private/tmp/peitho-keyx-acceptance "$PWD/target/debug/peitho" \
         compare c1 c5 mixed pictures lists codebox numbers links

   The command exits 1 when any stage reports a non-zero status. A `compare`
   status of 3 (Keynote showed warnings) counts, so on a machine without the
   decks' fonts it exits 1 and `compare-status.txt` says which packages.

3. Look at the results. The scripts operate Keynote and write down what it
   reports. Every stage fails when Keynote reports an error or a document or package
   is missing. Two stages also check their own results: `c1` fails when an edited title or a
   slide count does not read back, `links` fails when the PDF's targets differ from
   the package's. Every other check is decided by a person:

   - `compare-status.txt` and `check-<name>.txt`: the open result and
     Keynote's own warnings for every package (status 0, or 3 with only
     missing-font warnings on a machine without the deck's fonts);
   - every `check/<name>/compare-NN.png` (browser left, Keynote right) at
     full size, against that package's `.log`;
   - the stage logs (`stage-c1.log`, `stage-c5.log`, `stage-mixed.log`,
     `stage-pictures.log`, `stage-lists.log`, `stage-codebox.log`,
     `stage-numbers.log`, `stage-links.log`) and the slide images each stage
     exported under `run/`.

4. Click one HTTP(S) link, one `mailto:` link and the `tel:` link of
   `links-numbers-notes-final` in Keynote by hand and note what opens. This is
   the one step the scripts do not do. It may be carried over instead
   (author decision 2026-12-12): when `links-numbers-notes-final.keyx` has
   the same SHA-256 as a package in which a person did these clicks, they
   count for this run. The record then says that no link was clicked in
   this run and gives the date of the clicks and that SHA-256. When the
   hash differs, a person clicks again.
5. Write the record: do every item of "Required checks", give every record
   row the number of the check it answers, and write what actually happened,
   including anything unexpected. Do not copy the previous results. An item
   that could not be done is written as not done, with the reason, and leaves
   the acceptance incomplete: the hash is then written only if the author
   decides so, and the record says that and names the issue that tracks the
   item.
6. Record the versions (`sw_vers -productVersion`; `defaults read
   "/Applications/Keynote Creator Studio.app/Contents/Info"
   CFBundleShortVersionString`), the package hashes (`shasum -a 256 *.keyx`),
   and the hash the attestation test prints when it fails. PDFs are not
   hashed: Chrome's reference PDF and Keynote's exported PDF both differ from
   run to run for the same package.

## Required checks

This list is the checklist itself. It stays when the record below is
rewritten; add to it when the exporter gains something a recipient can see.

1. Every package opens, is edited, is saved as a `.key`, closes and reopens
   with the edit in place.
2. Keynote's warnings and every export diagnostic are reconciled with every
   slide at full size: each `note:` names something that is visibly a
   picture, plain text or background, and nothing differs from the browser
   that no diagnostic or known limit explains.
3. Title and body geometry and inherited style follow an edit of their slide
   layout; a slide that carries its own geometry or style keeps it.
4. Tagged text and image placeholders follow their slide layout.
5. A new slide from **every layout of every package** has the layout's
   placeholders, styles and background.
6. A table cell can be edited, and the table's sizes, strokes and fills match
   the browser.
7. A picture can be replaced and keeps its frame, crop and corner radius; an
   image with an EXIF orientation (JPEG and PNG) is upright.
8. Page numbers: hidden where the deck hides them; in final mode the bare
   number follows the slide's position; a decorated number and every number
   of a steps deck are literal and stay logical after slides are added or
   moved.
9. Bullet and numbered lists continue and restart correctly when items are
   added in Keynote, including after a nested list and in a list that starts
   at another number.
10. Link targets are inspected (they equal the package's targets, string for
    string) and one link of each scheme is clicked.
11. Speaker notes are present only where authored and repeat on step copies.
12. Every final and steps comparison is viewed, including pictures of
    rasterized content; draft and `present_only` slides are absent.
13. A code block's bordered box is a shape of its own, with and without a
    `title`: it moves without the code text, and a rounded CSS box has
    rounded corners.
14. A fragment whose first paragraph starts above the fragment's own box is a
    picture that looks like the browser's, and the export says so; other
    content of the slide stays text. Use a hand-written deck whose theme
    gives a blockquote's first paragraph a negative top margin.
15. A fragment with content the export does not write as text in the middle
    of a line (a generated separator between two footnote references,
    generated icons before links) is a picture that looks like the
    browser's, and the export says so. Use a hand-written deck.
16. A never-ending CSS animation is exported at its start: every slide of the
    layout has the same background and no note is printed for it. An
    animation that ends (a fade-in) leaves its text native and visible. Use
    two hand-written decks.
17. A paragraph whose lines are shifted by a left float that an ancestor owns
    (a blockquote's floated quote mark) is a picture that looks like the
    browser's, with the mark beside the text and not under it, and the export
    says so. Use a hand-written deck.
18. Content the layout hides with the legacy `clip: rect(0 0 0 0)` on an
    absolutely positioned box (the older visually hidden heading) is absent
    from the slide, and the export says so. Use a hand-written deck.
19. A fragment in which an empty `clip-path` hides part of the content (some
    words of a paragraph, one item of a list) is a picture with a gap where
    the browser shows one, other content of the slide stays text, and the
    export says so. Use a hand-written deck.

## Record of the last run

- Date: 2026-12-14 (for Issue #906). Operator: Claude Code through the
  scripts in `scripts/keyx-acceptance/`, with nobody at the machine.
- The link clicks of check 10 need a person, and no link was clicked in
  this run. The author clicked one link of each scheme by hand on
  2026-12-10 in a `links-numbers-notes-final` package with the same SHA-256
  as this run's
  (`3006aa7e43ab3e63e270967c183ae91a29921e567cdbba4c9c3a0167d45049e2`). By
  the rule in step 4 of "How to run it" (author decision 2026-12-12) those
  clicks count for this run (see the row of check 10).
- macOS 27.2.1, Keynote 16.0 (Keynote Creator Studio), Japanese interface.
  The fonts Inter and JetBrains Mono are not installed on this machine.
- Sources: branch `issue-906-clip-hidden` at commit `80be821`, which has one
  change since the previous record, for Issue #906. The legacy `clip`
  property with an empty rectangle on an absolutely positioned box now hides
  content like an empty `clip-path`. Whether an empty clip hides content is
  decided per content node, so a fragment in which only part of the content
  is hidden becomes a picture. Raster capture uses the paint decisions
  recorded at measurement, so hidden descendants (KaTeX's MathML) no longer
  enlarge a picture. The packages were exported with an optimized build of
  these sources.
- How the results below were established. Every stage was run on packages
  exported from these sources. Of the 25 packages, 23 have the same SHA-256
  as the packages of the 2026-12-10 run, in which every image and log was
  looked at; `math-final.keyx` and `math-steps.keyx` changed. `cmp` against
  the files kept from an earlier run with those hashes (itself confirmed
  against the 2026-12-10 files in the same way) found 485 of the 493 image
  files identical (comparison images, the Keynote slide images behind them
  and the images the other stages exported) and all eight stage logs
  identical; the open status and Keynote's warnings per package are the
  same, and the per-package check logs differ only in the name of the
  scratch document and one closing remark of the tool. The eight image files
  that differ are slide 1 of the two math packages (its comparison, its
  Keynote slide image, and the two images of that slide the `c1` and `c5`
  stages exported); the three comparisons of `math-final` were viewed (see
  the row of checks 2 and 12). Rows 1 to 13 of the table are therefore the
  results of the 2026-12-10 viewing, confirmed for this run by byte
  comparison, not by viewing the same images again, except for the math
  slides. The seven hand-written decks of the previous runs were exported
  and compared again: same package hashes, and Keynote's only warning for
  each was the missing font Inter. The comparison
  and Keynote slide images of five of them are byte-identical to the
  earlier run's; the fade-in deck's comparison differs in its browser half
  and was viewed, and the five comparisons of the deck of check 17, of which
  no earlier files were kept, were viewed. The decks of checks 18 and 19 are
  new, and their comparisons were viewed.
- **Four comparisons of hand-written decks were run twice.** In the first
  attempt Keynote stopped being the active application while the four decks
  of checks 15, 16 and 17 were compared: three reported status 4 ("cannot
  verify Warnings panel visibility while Keynote is inactive") and the
  fourth failed to export its slide images (status 1) and left its scratch
  document open, which was closed without saving. Who or what took the
  focus was not established. The four were run again and exited 3; only the
  second attempt is recorded. The scripted stages and the other five
  hand-written decks exited 3 or 0 at the first attempt.
- **No export had to be repeated.** The first export of every package gave
  the hash below.

Packages (SHA-256; a deck whose final and steps packages are equal has no
reveal steps):

| Package | SHA-256 |
| --- | --- |
| `cards-final.keyx` | `21b11eb46c4346929780427eb1d9cfd88c9f80f769a616e82dc88e554053a02d` |
| `cards-steps.keyx` | `21b11eb46c4346929780427eb1d9cfd88c9f80f769a616e82dc88e554053a02d` |
| `code-box.keyx` | `1fb8ab496cca37850ecaf311d8b379007024f8271ad8b36705658938e39e59ed` |
| `code-emphasis-final.keyx` | `eeb4f731e781c9ecbb8d26d76ad7b5a4f7484b538557e96d1a416aa7f7602b3d` |
| `code-emphasis-steps.keyx` | `754085bb973fe36c16d2760ab34f7a8fb2a9f235408a6742e70c155f1fd0b017` |
| `footnotes-final.keyx` | `b56afc15cadd20fa1e9b09b79875fdffdfde2485ef165dd0a0cd95232d145832` |
| `footnotes-steps.keyx` | `b56afc15cadd20fa1e9b09b79875fdffdfde2485ef165dd0a0cd95232d145832` |
| `image-showcase-final.keyx` | `8f07f8f2e2bf1dc2633546c4a0a46d40da68ff15e92e0ea17912460501e48a3b` |
| `image-showcase-steps.keyx` | `8f07f8f2e2bf1dc2633546c4a0a46d40da68ff15e92e0ea17912460501e48a3b` |
| `incremental-reveal-final.keyx` | `fe77cc0ee17a84093b53b167fe4114a0f5d1d284dbec495c5bd54638d3fc2149` |
| `incremental-reveal-steps.keyx` | `4cd713724a2e34bf58953162243fd57b3485c1ea85ca6a5b390057866cbccc22` |
| `links-numbers-notes-final.keyx` | `3006aa7e43ab3e63e270967c183ae91a29921e567cdbba4c9c3a0167d45049e2` |
| `links-numbers-notes-steps.keyx` | `413c4ea5deec1ad6dcbb5a0a4464a35adf1b55cb19008744381195dc613e6c31` |
| `lists.keyx` | `d17ef99264a58fe56645365c0bf7254f6af66a655bb1b25271790c65ab7ebe03` |
| `math-final.keyx` | `78c174aa1cfc82219c6bb032e653cc42a561fd2eefe82fa55e78fbe78e5ae3cc` |
| `math-steps.keyx` | `78c174aa1cfc82219c6bb032e653cc42a561fd2eefe82fa55e78fbe78e5ae3cc` |
| `minimal-final.keyx` | `e947183d6a61c1e22a8607e11c4949791bf453d1d7d75fd1c2e290f56f01f9d6` |
| `minimal-steps.keyx` | `e947183d6a61c1e22a8607e11c4949791bf453d1d7d75fd1c2e290f56f01f9d6` |
| `mixed-final.keyx` | `19beb2092b52c74b0d2ea7a698836b952896ec74abe20369c6b7c14337c05710` |
| `mixed-steps.keyx` | `19beb2092b52c74b0d2ea7a698836b952896ec74abe20369c6b7c14337c05710` |
| `notes-final.keyx` | `b3b42483554012380d1038a68a752b28f7357574a90f16773b71acdcfbc4da0e` |
| `notes-steps.keyx` | `839116575d88aa79eeb7fb99367bcfb3d04206af5dcac8ab08c7f5b2d92f1bce` |
| `pictures.keyx` | `d406dde60aeccf944f44d6b6beb883d1b3f16f027f208d79d3f13be82ceebf99` |
| `two-column-final.keyx` | `2f18abee1575dba8d2db7d38bcbde1326f540249d14b5e085c33a9c2bb730f12` |
| `two-column-steps.keyx` | `2f18abee1575dba8d2db7d38bcbde1326f540249d14b5e085c33a9c2bb730f12` |

All 25 exports exited 0. Their diagnostics are the same as in the previous
run (the logs differ only in the output path): the `@font-face` warning for
Inter and JetBrains Mono on the decks that use them; "content is rasterized
as a picture" for the math blocks, both embed cards, the two converted images
and the mixed deck's math; "generated content remains in the background" for
the two-column deck's four generated markers; "page-number decoration remains
in the background" for the decorated number; plain-text notes for the
relative, fragment and unsupported-scheme links; and "no slide fills this
slot" for layout slots no slide uses.

| Check | What was done | Result |
| --- | --- | --- |
| 1 | `c1`: all 25 packages opened; the title was edited, a slide added, the document saved as `.key`, closed and reopened | the stage's own checks passed for all 25: slide count +1 after the add and after reopening, and the edited title read back before saving and after reopening |
| 2, 12 | `compare`: all 25 packages, 101 comparisons (browser PDF left, Keynote right); viewed at full size against the package's log in the 2026-12-10 run, and in this run the three of `math-final` | Keynote's warnings were only "font not found" for Inter (20 packages) and JetBrains Mono (13); the five packages without those fonts opened with status 0. Every `note:` names something that is visibly a picture, plain text or background. Differences seen, all explained below; nothing else differed. Steps decks show one slide per reveal position with emphasis and revealed items as in the PDF. The notes decks' draft and `present_only` slides are absent. The math packages, whose bytes changed in this run: on all three slides the formula is a picture at the same place and of the same size in the browser and in Keynote, complete, with nothing cut off |
| 3 | `mixed`: the layout's title was moved, enlarged and recoloured and its font changed to Courier, and its body moved and recoloured | slides 1 and 2 followed (title 60,36 → 100,60, 24 → 30 pt, red; body blue); the title font of all three slides followed (Helvetica, the substitute for Inter, → Courier); slide 3, which carries its own title geometry, size and colour, kept them and took only the body colour it does not override |
| 4 | `mixed`: the layout's tagged `code` placeholder and its image were moved | the slide's code text (68,289 → 200,350) and image (69,323 → 300,400) followed; the code box shape, a separate object, stayed (see check 13) |
| 5 | `c5`: a new slide from every layout of all 25 packages (27 layouts), items read and images viewed | every new slide has the layout's title and body placeholders, its tagged placeholders (`code`, `footnotes`, `outro`, the image), its page number where the layout has one, and its background and decoration. Tagged text placeholders show their slot name as text (known limit) |
| 6 | `mixed`: the table read (2 × 2, widths 243.35 and 205.90, row height 24.75), one cell edited; table compared in check 2 | the cell took the new text and the table kept its size 449 × 50; sizes, strokes, header fill and bold header match the browser (the header looks lighter in the 1× comparison image; at 220 dpi the PDF's header is bold too) |
| 7 | `pictures`: geometry read, pictures on slides 1–3 replaced, images viewed | each replaced picture kept its frame (302,216 360 × 180; 257,131 450 × 450; 369,249 225 × 113), and slide 1 kept its rounded mask; the new image fills the kept frame. The oriented JPEG and PNG are upright before replacement, as in the browser |
| 8 | `numbers`: six packages; a slide inserted at 2 and the last slide moved to 1, images viewed | the hidden slide has no number. Final mode, bare number (`incremental-reveal-final`): 1, 2, 3, 4 by position after the move. Decorated number (`links-numbers-notes`): "Day 3 · 3" and "Day 1 · 1" stayed with their slides. Steps decks: every exported slide kept its logical number (`notes-steps` after the move: 3, 1, the new slide, 1, 2). A new slide made from the layout shows Keynote's own number for its position |
| 9 | `lists`: an item inserted after "Second", a nested item appended, an item appended, an item inserted after "Three", an item appended after "Eight" | 1, 2, 3 (new), nested 1, 2, 3 (new), 4, 5 (new); and 3, 4 (new), 5, a paragraph, 7, 8, 9 (new). Bullets unchanged. This is the check that failed in the first run |
| 10 | `links`: Keynote's PDF export of five packages; its link annotations compared per page with the targets in `main.json` | equal, string for string: 9, 17, 1, 1 and 0 targets. Relative, fragment and unsupported-scheme links are plain text in Keynote, as their notes say. No link was clicked in this run. The author did those clicks on 2026-12-10 in a `links-numbers-notes-final` package with the same SHA-256 as this run's and reported that all three behaved as expected (Issue #900); by the author's decision of 2026-12-12 that confirms the clicks for this run |
| 11 | `numbers`: presenter notes read for every slide of six packages | notes are present only on the slides that have them, with their paragraphs; both step copies of a slide carry the same notes; slides without notes have none |
| 13 | `codebox`: shapes read, the titled block's box moved down 120 pt, images viewed | each code slide has one shape for the box (851 × 24), with and without a title; the moved box left its code text and title in place; both boxes have rounded corners |
| 2 (Issue #889) | the hand-written two-slide deck of the previous runs whose theme hides the title with `position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%)` (`extra-hidden-heading.keyx`, SHA-256 `357c38958f46d27b743916d84e81da711127cfcd549b1820eaa79a2de6c93927`), exported and opened with `scripts/keyx-keynote-check.sh compare` | same package hash and the same two comparison images as in the earlier run, in which they were viewed: no title in the browser or in Keynote, the paragraph and the two list items at the same place. The images were not viewed again |
| 2 (Issue #870) | the hand-written deck of the previous runs whose list items are `display: flex` with two paragraphs each (`extra-side-by-side.keyx`, SHA-256 `50bfab4d271bfdf6ff417c09bfe018385ecc6122def2c75bb320195569725482`), same procedure | same package hash and the same comparison image as in the previous run, in which it was viewed: the list is one picture, two rows with the left and right paragraph side by side. The image was not viewed again |
| 14 (Issue #905) | a hand-written one-slide deck: a blockquote of two paragraphs and a paragraph, the default theme plus `blockquote { padding-top: 1px; } blockquote p:first-child { margin-top: -10px; }` (`extra-above-box.keyx`, SHA-256 `946b880fc53877fe9acbf94dfc434af4c431e6c840821efe1aff91bc58c97aaa`), exported, opened with `scripts/keyx-keynote-check.sh compare` | same package hash, check log and comparison image as in the previous run, in which the image was viewed; not viewed again. The export printed "content was exported as an image because its text starts above its own box" and "in-content border remains in the background". Browser and Keynote look the same: the quote bar, the two grey paragraphs beside it, and "Editable body." below. Keynote reports "Editable body." as a text item at 54,206 and no text item for the blockquote. Keynote's only warning was the missing font Inter |
| 15 (Issue #904) | a hand-written two-slide deck: the default theme plus a generated "," between adjacent footnote references and a generated 26 px icon before every body link (`extra-mid-line.keyx`, SHA-256 `776f1bbe8be64e265e3a96adb8649d17bd296ca0e33335654bce9bfebc67b50f`), same procedure | same package hash, check log and two comparison images as in the previous run, in which they were viewed; not viewed again. The export printed "content was exported as an image because in-flow content cannot share its native text geometry" once per slide. Slide 1: "A claim with two sources." with "1,2" raised after it looks the same in both, comma included; Keynote reports no text item for that paragraph and the two footnotes as text. Slide 2: three teal circles, each before its underlined link, look the same in both; "Editable paragraph." below is text. Being a picture, the three links are not links in Keynote. Only warning: the missing font Inter |
| 16 (Issue #887) | a hand-written two-slide deck: the default theme plus a radial gradient on `.peitho-slide` whose position is animated with `animation: glow 12s ease-in-out infinite alternate` (`extra-glow.keyx`, SHA-256 `906bc4b13912e197c4a4c77343eefad25556e08c4c1857f225bf2cb278c56be3`), same procedure | same package hash, check log and two comparison images as in the previous run, in which they were viewed; not viewed again. The export printed no note about the animation; the package holds one background image. Both slides have the same background in Keynote, with the bright centre of the gradient at the place it has in the browser's PDF, and their title and body are text. Keynote's slide image shows faint concentric bands in the gradient that the package's PNG does not have. Only warning: the missing font Inter |
| 16 | a hand-written one-slide deck: the default theme plus `.slot-body > * { animation: fade .4s both; }` fading in from `opacity: 0` (`extra-entrance.keyx`, SHA-256 `78c5fa76b454ae06d6d8fd504e5da72591f0338f67445eaeda0e3c763a524a26`), same procedure, the comparison viewed | same package hash, check log and Keynote slide image as in the earlier run; the comparison image differs from that run's in its browser half only. The export printed only the font warning and the unfilled-slot notes. In Keynote the body paragraph is fully visible and is a text item ("Editable entrance body." at 54,116). In this run the browser's reference PDF of the comparison does not show that paragraph at all: the PDF was printed at the start of the fade, which is not this exporter, and how faint the paragraph is differs from run to run. Only warning: the missing font Inter |
| 17 (Issue #814) | a hand-written five-slide deck: the default theme plus one rule per slide: a generated inline-block icon before an `em`, a generated "↗" after a link, `blockquote::before { content: "“"; float: left; font-size: 4em; }`, `strong::after { content: "BLOCK"; display: block; }`, and `em::before { content: "WWWW"; visibility: hidden; }` (`extra-float-beside.keyx`, SHA-256 `1a5035fcf26018f18eafaeb00daeb084ff8032fdc58161c75df91f373cba103b`), exported, opened with `scripts/keyx-keynote-check.sh compare`, the five comparisons viewed | Same package hash as in the previous run. Slide 3: the export printed "content was exported as an image because in-flow content cannot share its native text geometry", "in-content border remains in the background" and "generated content remains in the background" for the blockquote. Browser and Keynote look the same: the quote bar, the large quote mark, and the three-line paragraph to the right of the mark, none of it over the mark. Keynote reports one image on the slide and no text item for the paragraph. Slides 1 and 2 (the cases of check 15): the red icon between "Text before" and "and", and the red arrow after "the guide", look the same in both; one image each, and the export printed the image note for both. Slides 4 and 5 are two of the uncovered cases the guide lists, kept in the deck to see what they do, and they differ from the browser: on slide 4 the browser has "BLOCK" on a line of its own in the middle of the paragraph, and Keynote has the paragraph as text on one line, a little lower, with the red "BLOCK" of the background under its start (the export printed "generated content remains in the background"); on slide 5 the browser has a gap before "the span" and Keynote has none, and the export printed nothing for it. Only warning: the missing font Inter |
| 18 (Issue #906) | a hand-written two-slide deck: the default theme plus `.slot-title { position: absolute; width: 1px; height: 1px; overflow: hidden; clip: rect(0 0 0 0); white-space: nowrap; }` (`extra-legacy-clip.keyx`, SHA-256 `3b670d0b659770949ab76ffa4d4a303be6ddad48e2fd16227916b9551cc67a5b`), exported, opened with `scripts/keyx-keynote-check.sh compare`, the two comparisons viewed | The export printed "content is hidden by the layout's CSS and was not exported" for both titles. Browser and Keynote look the same: no title, the paragraph on slide 1 and the two list items on slide 2 at the same place (Keynote's bullets are smaller, as with every substitute font). Keynote reports "title showing: false", the body as text and no image on either slide. Only warning: the missing font Inter |
| 19 (Issue #906) | a hand-written two-slide deck: a paragraph "Visible start **clipped words** visible end." and a three-item list, each followed by a paragraph "Editable paragraph."; the default theme plus `.slot-body strong { clip-path: inset(50%); }` and `.slot-body li:nth-child(2) { clip-path: inset(50%); }` (`extra-partly-hidden.keyx`, SHA-256 `d3193c51f6837effde76a9ce23403dd8fdfe1a9549f6472183cb57ed97df2a8b`), same procedure, the two comparisons viewed | The export printed "content was exported as an image because CSS hides part of its content" once per slide. Browser and Keynote look the same. Slide 1: "Visible start", a gap of the same width in both, "visible end."; the hidden words are not drawn. Slide 2: the first item, an empty line where the second item is, the third item, with the bullets of the two visible items. Keynote reports one image per slide, no text item for the paragraph or the list, and the title and "Editable paragraph." as text items. Only warning: the missing font Inter |

Not done in this run: the variable-webfont check of the previous record
(Issue #910) was not repeated, because no source of that change is touched
and no checklist deck uses a variable webfont. A deck in which pinned slot
content is invisible at the start of a never-ending animation (it exports
nothing, with the hidden-content note) was not opened in Keynote; automated
tests cover that path. No deck with a table or a picture under a legacy
`clip`, and none of the known limits of Issue #906 (a transformed ancestor, a
nonempty legacy `clip`), was opened in Keynote; automated tests cover those
paths too. Nothing was edited in the two new decks.

Differences from the browser that were seen, with their cause:

- Substitute fonts. Without Inter and JetBrains Mono Keynote draws Helvetica;
  lines break at other places, code is not monospaced, and bullets are
  smaller. Keynote reports both fonts in its warnings and the export warns
  about both.
- Inline-code background boxes are part of the background image, so with a
  substitute font they no longer sit exactly behind their text (two-column
  deck). Known limit: background decoration does not follow text.
- Keynote exports slide images tagged Display P3; colours are equal after
  conversion to sRGB.
- The two uncovered shapes on slides 4 and 5 of the deck of check 17 (a
  mid-paragraph `display: block` pseudo-element and a `visibility: hidden`
  spacer pseudo-element). Known limits, listed in the guide; no note says
  so for the second.

What Issue #906 changed, as seen in this run. A heading hidden with the
legacy `clip` is gone (check 18), like the one hidden with `clip-path`. A
partly hidden fragment is a picture and is no longer editable text (check
19); that is the cost, and the export's note names the fragment. The
pictures of formulas in the math packages are smaller, because the capture
no longer counts KaTeX's hidden MathML copy as painted overflow (the author
accepted this on 2026-12-14); nothing visible is cut off.

Nothing was done by hand in Keynote's interface; every edit went through
Keynote's scripting interface. Keynote versions other than 16.0 and a machine with Inter and
JetBrains Mono installed were not tried.

## Development measurements

The sections below are the procedures and records of the measurements made
while the exporter was built (plan Tasks 1–16 and Issues #867 and #898). They
are history: they are not rerun for an acceptance run, and their package
hashes are of the fixtures of their day.

Package and reference tests do not establish that Keynote opens or renders a
package correctly; each task below was accepted only after its measurement.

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
