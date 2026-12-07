# Missing stylesheet `@import` warnings in every rendering command (Issue #829)

## Problem

A missing stylesheet in the theme CSS's leading `@import` statements with a
relative path URL is silent in `build`, `export pdf`, `present`, `preview`,
`lint`, and `export html`, and fatal in `export pptx` with
`PPTX initialization failed: Unable to load STYLE` (no URL, no importing file).

Cause, measured on v1.52.0:

- `pptx_measure_bootstrap.js` installs a capturing `window` `error` listener
  that treats every resource error as terminal. The measurement document
  inlines the theme CSS in a `<style>` element, so a failed `@import` fires
  `error` on that `STYLE` element. The event carries no URL, so the message
  can only say `STYLE`.
- No shared Rust check validates these imports, so other commands can succeed
  without a diagnostic.

## Author decision (2026-12-07)

This PR is interim: checked imports that are missing or point outside the
output produce a `warning:` in every command that renders the deck, naming the
importing file and URL. They do not fail the command, including `export pptx`.
Whether they should become errors or lint findings is a separate issue.

The imports remain in `peitho.css`: browsers ignore missing targets, while
outside paths load only where those paths are served. Only PPTX measurement
skips these imports by substituting empty stylesheets.

Only the theme CSS's leading `@import` statements with a relative path URL are
checked. Imports inside an imported stylesheet, CSS-escaped URLs,
query/fragment-only URLs, and network/scheme/rooted URLs are not checked.
This list is not exhaustive: any import whose URL the prelude scanner does not
read as a plain path is unchecked, including CSS escapes, unquoted `url()` values
containing whitespace, quotes, or parentheses, and `var()`.
The scanner still judges an `@import` after a statement-form `@layer` in the
prelude, even though this placement is invalid per css-cascade-5 and browsers
never fetch it. The warning remains truthful about the missing or outside-output
target, and the empty `data:` replacement in PPTX measurement is harmless.
In a real-Chrome measurement on 2026-12-07, an unchecked missing nested import
was silently skipped and did not fail PDF or PPTX export.
Other unchecked forms, including CSS-escaped URLs, rooted paths (`/x.css`),
encoded separators (`%2F`/`%5C`), and network URLs, can still make `export pptx`
fail with "Unable to load STYLE" without an import warning.

## Design

One check, one seam:

- `ThemeCss` records each leading-prelude `@import` statement once, at
  construction in `build_theme_css`: the importing `CssFile` name, the URL
  (`url("…")`, `url(…)`, or a string), and the byte range of its URL value
  alone (excluding quotes and `url(...)` syntax). Only prelude imports are
  checked because browsers ignore an `@import` after other rules. The prelude
  stays at the start of the rendered CSS, so the ranges stay valid in
  `Deck<Rendered>::css()`.
- `Deck<Rendered>::check_stylesheet_imports` takes the output root (`&Path`) and
  checks `output_root.join(path).is_file()` after assets are written. It returns
  an opaque `UnavailableStylesheetImports<'deck>` (core-only constructor, borrows
  the deck); the predicate-taking helper is `pub(crate)` for core unit tests.
  Only relative path URLs are judged; scheme
  URLs, protocol-relative, rooted, and `data:` URLs are not (existing
  behaviour). The check trims only ASCII C0 controls and space around the whole
  URL before stripping query/fragment suffixes; it preserves path whitespace,
  including NBSP and spaces before those suffixes. It then percent-decodes the
  path and normalizes `.`/`..` before checking the file. Malformed
  percent escapes, non-UTF-8 results, and paths with encoded separators
  (`%2F`/`%5C`, any case) stay unjudged; HTTP servers do not treat encoded
  slashes as path separators. The result carries a closed
  `StylesheetImportReason` enum through its iterator: `Missing` for an absent
  in-root target or a directory URL (raw final path segment empty, `.` or `..`),
  `OutsideOutput` for a `..` escape. Neither directory URLs nor root escapes
  consult the predicate; root escapes take precedence. An outside path may load
  when served under a subdirectory or clamped at a server root, but is not part
  of the output.
- The CLI's `write_shared_assets` is the single emission seam every rendering
  command uses. After writing the assets it runs the check against the output
  root on disk (so `fonts:` copies, theme fonts, and KaTeX fonts all count),
  prints one `warning:` per reported import through `LabelStyle`, distinguishing
  missing targets (browsers ignore them) from paths outside the output (they
  load only where those paths are served), and stating that PPTX export skips
  both, followed by one `help:` line after all warnings, and returns the result.
  No warnings means no help line.
  The author decision for #829 overrides the `PptxOutput.diagnostics`-only
  rule for this shared pre-pipeline warning.
- `write_export_workspace` writes shared assets once, then passes the check
  result to its entry-HTML rendering closure. PDF ignores that result; PPTX
  passes it to `render_pptx_measure_document`. Test workspace writers use the
  same path. A `cfg(test)` shim in `peitho-core/src/lib.rs` alone retains the
  deck-only renderer call for attested `pptx/capture.rs`.
- `render_pptx_measure_document` takes that result and replaces only those
  URL values, for either reason, with `data:text/css,` in the inline CSS: the
  `file://` measurement workspace never contains those targets. Each import
  still declares the same layer in the same order and keeps its supports/media
  conditions. The empty stylesheet contributes no rules and fires no load
  error; no page-side URL guessing is added. `export pptx` therefore writes
  shared assets before rendering the measurement document.

## Tests

- Core: prelude import attribution per file and URL forms; the check judges
  only relative path URLs, decodes valid percent escapes, leaves undecodable
  paths and encoded separators unjudged, normalizes in-root paths, and exposes
  distinct missing/root-escape reasons without I/O for directory URLs or escapes
  (directory regression verified failing before the fix); the measurement
  document replaces both kinds of URL while retaining layers, conditions, and
  all other CSS bytes.
  NBSP remains part of a literal path, and a space before `?` or `#` is not
  trimmed (both regressions verified failing before the fix). Compile-fail
  doctests prevent public callers from substituting an existence predicate or
  calling the crate-private helper.
- CLI: the issue's reproduction (a copy of `examples/keynote` plus
  `css/00-missing.css` with `@import url("fonts/missing/index.css");`):
  `build` with two missing imports, a directory URL (`fonts/`), and a root escape
  succeeds with four import warnings for the two reasons, each asserted exactly
  once by its specific message, and one help line after them, even if `fonts/`
  exists in the output and the outside file exists next to it. Unrelated
  diagnostics do not affect those counts.
  Encoded separators produce no import warning or help. `export pdf` and
  `export pptx` (real Chrome, `#[ignore]`
  like the other Chrome tests) succeed, warn, and write output. The PPTX
  import includes `layer(fonts)` to check the empty `data:` stylesheet on
  `file://`. An import that does exist under `fonts/` produces no warning
  or help.
  The shared export workspace test checks copied stylesheets before rendering,
  rejects directories as files, and preserves original CSS while replacing only
  unavailable URLs in the measurement document.
