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
