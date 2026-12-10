# Keynote acceptance tooling

These scripts rerun the [Keynote acceptance checklist](../../docs/testing/editable-keyx-keynote.md).
They require macOS, Keynote 16 (default: `/Applications/Keynote Creator Studio.app`),
Python 3, zsh, Swift with PDFKit, Chrome, and a built peitho binary. Allow the
terminal to automate Keynote when macOS requests it. Set `KEYNOTE_APP` to the
application name or path on machines with a different installation.

From the repository root:

```sh
scripts/keyx-acceptance/build.py OUT PEITHO_BIN
scripts/keyx-acceptance/keynote.sh OUT PEITHO_BIN compare c1 c5 mixed pictures lists codebox numbers links
```

`keynote.sh` exits 1 when any stage reports a non-zero status. The `compare`
stage passes on the checker's status, and status 3 means Keynote showed
warnings; on a machine without the decks' fonts that is expected, so read
`OUT/compare-status.txt` and the per-package check logs instead of the exit code.

Use an absolute path for OUT and PEITHO_BIN. OUT must be new or empty for the build.
Both scripts derive the repository root from their own location.

The build exports 25 packages: ten fixture decks in final and steps modes, two
links/numbers/notes decks, and three hand-written decks from [decks/](decks/).
It saves each exact input deck in `OUT/<name>-source/`, its package in
`OUT/<name>.keyx`, and its exit code, stdout, and stderr in `OUT/<name>.log`.
Picture orientation fixtures, the picture layout/base CSS, and the code theme
are copied from their repository sources at build time; only the custom picture
grid and extra CSS live beside the hand-written decks. Embed-card fixtures seed
the cache so those rows use the same recorded responses.

| Stage | Actions and outputs |
| --- | --- |
| `compare` | Run the existing browser/Keynote visual comparison for every package; write `check/`, per-package check logs, and `compare-status.txt`. |
| `c1` | Open each package, record slide/layout counts, export images, edit the title, add a slide, save as `.key`, reopen, and check the result (`open-edit-save-reopen.applescript`). |
| `c5` | Add a slide from every layout, record its items, and export images (`new-slide-per-layout.applescript`). |
| `mixed` | Record layouts, edit their text/image positions and styling, then edit a table cell, replace a picture, reorder slides, and add a slide (`layout-record`, `layout-edit`, `table-picture-reorder`). |
| `pictures` | Record image geometry, export images, replace pictures on slides 1–3, and export again. |
| `lists` | Insert and append ordered/nested list paragraphs; export before and after. |
| `codebox` | Record shapes, move the titled code box down 120 points, and export before and after. |
| `numbers` | Record titles, skipped flags, and presenter notes, then insert/reorder slides and export images for six packages. |
| `links` | Export five packages as PDF; print PDF and package URL targets with `pdflinks.swift` and `package-links.py`, compare their per-page URL multisets, and fail with a unified diff on mismatch; fail on a missing package. |

Stage logs live in `OUT/stage-<stage>.log` (`OUT/stage-codebox.log` for `codebox`),
except `compare`, which uses `OUT/compare-status.txt`. Scratch imports, images,
edited `.key` files, and PDFs live in `OUT/run/`.
`export-images.applescript` is also available for a direct
image export: pass the complete scratch document stem, output directory, and
Keynote application as its three arguments. `lib.applescript` supplies document
lookup and item descriptions. Picture replacement uses the repository's
`crates/peitho-core/tests/fixtures/exif-jpeg/up.png`.

The acceptance AppleScripts bring Keynote to the front and open only uniquely named scratch
copies whose names start with `peitho-acc`. Run one acceptance script at a time
and keep only one scratch copy open at a time. Document lookup matches a complete
package stem, optionally followed by its extension; `notes-final` cannot match
`notes-final-2`. The three mixed-deck actions share that one document in a single
AppleScript call. After every call, a cleanup helper closes any remaining
`peitho-acc` documents without saving, including when an action fails. The script
never quits Keynote. Every osascript call's stderr stays visible in its stage log.
The `compare` stage delegates scratch handling and recovery to the existing
Keynote checker and keeps its diagnostics in the per-package check logs.

Keynote autosaves edited imports into its iCloud Documents folder
(`~/Library/Mobile Documents/com~apple~Keynote/Documents`). At the end, the script
moves files named `peitho-acc*.key` from there into `OUT/run/autosaved/`.
