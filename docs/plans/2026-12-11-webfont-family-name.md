# Webfont family names (Issue #910)

<!-- constrained-by ../../CLAUDE.md -->

[Issue #910](https://github.com/mizzy/peitho/issues/910): Chrome reports ID 1
`Noto Sans JP Thin` at weights 400/700. Correct the family once in shared core.
**Author decision 2026-12-11 (second): only variable faces are corrected.**
Static webfonts retain Chrome's weight-specific legacy family names.
Embedding, extra weights, installed-font renaming, and app-side measurement remain out of scope.

## File map

| Files | Change |
| --- | --- |
| `crates/peitho-core/src/export/measured/font_names.rs` (new) | Magic test, pure parser, facts, correction, private `ResolvedFont` construction. |
| `crates/peitho-core/src/export/measured/{mod,measure,capture,layout,test_support}.rs` | Raw reports, plan-owned facts, accessors, diagnostics/dedupe, fixture migration. |
| `crates/peitho/src/main.rs`, `crates/peitho/src/cdp/export_measure.rs`, `crates/peitho/src/export_keyx.rs` | Shared export-only scan/font callback and raw CDP reports. Asset writers and image reader stay unchanged. |
| `crates/peitho/src/labels.rs`, `crates/peitho-core/src/keyx/mod.rs` | Both note renderers; mechanically admit the new shared diagnostic in Keynote's exhaustive conversion. No emitter font logic. |
| `Cargo.toml`, `crates/peitho-core/Cargo.toml`, `Cargo.lock` | Promote locked `flate2` 1.1.9 to direct dependency; add only `brotli-decompressor` 6.4.2. |
| `crates/peitho-core/tests/{export_font_names,export_measure,pptx_build}.rs`, `crates/peitho-core/tests/support/export_measure.rs`, `crates/peitho/src/{cdp.rs,tests/export_measure_tests.rs,tests/export_capture_tests.rs}`, `crates/peitho/tests/export_keyx.rs` | Parser/pipeline regressions, scanner tests, one Chrome test with a Rust fixture helper. |
| `CLAUDE.md`, `site/content/guide/{cli,layouts}.md`, this plan | Shared-export font sentence, known limits, both export font sections, layout advice, design record. |

## Typed boundary and export seam

1. Core defines `ReportedFont { family: String, custom: bool }`;
   `FontUsage.font` in `FontProbeReport` becomes this raw type. The executor only
   copies Chrome's family/custom/glyph facts; capture order and locations stay core-owned.
2. Move `ResolvedFont` into `font_names`, retaining the re-export from `measure`.
   Fields/constructors are module-private; expose `family()` and `is_custom()` only.
   Only `FontNameFacts::resolve` constructs it, including unchanged outcomes.
   No public raw conversion, serde construction, or mutable access. Provenance
   merging accepts resolved values of the same family; tests use the same seam.
3. Inside `with_export_workspace`, immediately after emission and **before Chrome
   lookup/profile startup**, the shared seam snapshots editable-export font bytes with **one sorted recursive walk**.
   Chrome's network/disk cache is never deck evidence. Do not follow symlinks, including
   directory symlinks. Visit regular files under all roots, including `fonts/`,
   `theme-fonts/`, `katex-fonts/`, and layout assets under `assets/`.
4. Core exposes `pub fn is_font_magic(prefix: &[u8; 4]) -> bool`. The CLI reads
   only four bytes per file to sniff; short/non-font files are skipped. Only files
   passing that test are read fully. A separate small `read_fonts` callback yields
   `Vec<(PathBuf, Vec<u8>)>` from that snapshot: relative paths and selected font bytes.
   Failed file reads supply no readable match; they never produce separate output.
   Core validates paths, parses names, and decides every correction/outcome.
5. `CapturePlan::new(validated, scale, read_fonts)` calls that callback and owns
   the resulting private `FontNameFacts`. Font bytes are held from the snapshot
   through Chrome startup/measurement until this constructor parses them; only
   name facts survive parsing.
   `plan.execute(&mut executor)` accepts raw reports, validates coverage, and
   resolves drawn custom fonts **before ranking and family/script/variant selection**.
   Merge aliases only on `(resolved family, is_custom)` by summed glyph count;
   keep installed/custom entries separate, including main's custom-first tie break.
   Rank/list each corrected custom family once in fallback diagnostics.
   Non-custom reports bypass the facts. Invalid raw typefaces remain located errors;
   an invalid correction keeps a valid raw name with a note.
6. Keep sealed `PlannedCapture` font-resolved, then
   `ImageBytes::load(&captured, read)` → `pptx::build(&images)` / `keyx::build(&images)`.
   Writers, `write_shared_assets`'s return type, and the native-image reader/callback
   are unchanged; no asset inventory or generalized image request type is added.

## Parser and name policy

`parse_font_names(&[u8]) -> Result<Vec<FaceNames>, FontNameReadError>` is pure.
Recognized but unsupported/malformed fonts are unreadable; non-font prefixes are skipped.
Use magic, never extensions; validate lengths/offsets with checked arithmetic.
Each face is variable iff its directory contains `fvar`; never parse that table.
Keep this bit per sfnt/TTC face and read the same tag from WOFF/WOFF2 directories.

Fixed ceilings make the **entire file unreadable**, never a partly usable face/name:
4 MiB per `name` table; 64 MiB through WOFF2's name end; 4 KiB per encoded or
UTF-8-decoded ID 1/16/17 record; 256 KiB of decoded name records per face
(failed decoding charges its input bytes); 64 TTC faces. These are ceilings,
not claims about measured real-font maxima. WOFF checks before inflation;
WOFF2 checks before reading the prefix, using bounded buffers. A missing readable
match then follows the existing `NoReadableMatch` note path.

- sfnt: `0x00010000`, `OTTO`, `true`; TTC: `ttcf` versions 1/2, **every face**,
  with collection-relative table offsets. Do not support `typ1`.
- WOFF: stored or zlib-inflated `name`, exact original length, using existing
  `flate2` (currently locked transitively, not directly declared).
- WOFF2: single-font only; reject collection flavor. Parse known/explicit tags
  and UIntBase128 lengths; Brotli-decompress with `brotli-decompressor`, then slice
  untransformed `name` by cumulative stored table lengths. Honor transformed lengths,
  including zero-length transformed `loca`; never reconstruct glyph tables.
  Reject unknown transforms and incomplete names. Skip preceding stream data with
  an 8 KiB buffer, read exactly the name table, and stop at its end; later tables
  are neither decompressed nor validated. See [WOFF 2.0](https://www.w3.org/TR/WOFF2/).
- Record ID 16/17 presence **face-wide before filtering any tuple**, including
  language-tag/unsupported tuples; unusable required names prevent confirmation
  for a variable face. Read values as coherent `(platform, encoding, language)` sets. Windows
  platform 3 encodings 1/10 and Unicode platform 0 use strict UTF-16BE. Macintosh
  platform 1, encoding 0, English language 0 is used only if every byte is ASCII;
  otherwise ignore that record. Parse past version-1 language-tag structures,
  bounds-check them, and ignore language-tag records/associated names.
- Export-name preference: Windows US English `0x0409` (encoding 10 then 1),
  Macintosh English ASCII, then neutral Unicode platform language 0. Equal-priority
  conflicting records do not establish a name. Other-language Windows/Unicode
  records are **aliases only**, retained with ID 16/17 from their same tuple.
  Match Chrome against ID-1/ID-16 aliases; a variable localized match requires a usable
  English/Unicode counterpart in the same face. Never splice ID 1 and ID 17 across
  tuples or export a name by sorting other locales. Missing counterparts or unusable
  required names mean unchanged + note. English-first names are host-locale independent.

For a matched static face, confirm Chrome's name unchanged, regardless of ID 16/17.
For an eligible variable match, ID 16 wins; equality to it is already correct. Otherwise,
remove the complete ID-17 suffix from its paired ID 1 only at a Unicode-whitespace
word boundary, removing separator whitespace and requiring a non-empty remainder.
Matching faces/files, including variable/static mixtures, must agree; a static face's
result is the reported name. Never infer a family from CSS, filenames, or style words.

**Interpretation to confirm with the author:** “does not fit” means the following;
confirm the whitespace boundary too.

| Observation | Family / new note |
| --- | --- |
| Installed font | Original; no lookup or note. |
| Custom name matches only static faces, whatever ID 16/17 say | Original confirmed family; **no note**, including `Inter SemiBold`. |
| Variable: eligible ID 16, including an already-correct report | ID 16; no note. |
| Variable: ID 1 `Noto Sans JP Thin`, ID 17 `Thin`, no ID 16 | `Noto Sans JP`; no note. |
| Variable: ID 1 `Noto Sans`, neither ID 16 nor ID 17 anywhere | Original confirmed family; **no note**. |
| Variable: ID 17 does not fit, result is empty, no eligible counterpart, or required ID 16/17 exists only in unusable tuples | Original + `InapplicableNames` note. |
| Variable/static matches establish the same result | Agreed reported family; no note. |
| Matching faces/files establish different results, including a variable/static mixture | Original + `ConflictingResults` note. |
| Custom report has no readable match (data/network font, unreadable/unsupported file) | Original + note; unrelated unreadable files do not poison valid matches. |

Reading font files happens for **every pptx/keyx export**, before Chrome starts: one directory walk,
four bytes per file, then reading selected fonts and parsing their name tables.
A deck with no custom font report **never consults the facts**.

Add `DiagnosticKind::UnconfirmedWebfontFamily { family, reason }`, with
`FontNameReason::{NoReadableMatch, InapplicableNames, ConflictingResults}` and `Note` severity.
Extend the existing dedupe definition with a family-only key, preserving first
location and stream order across stacks/variants/scripts/slides/reveal copies.
Both label renderers use the shared message `font {family:?} keeps Chrome's reported
family name` followed by the corresponding reason: no readable deck font matches,
name records do not establish a family, or matching files disagree. Existing
“not embedded” warnings name the corrected family, including root-only fonts.
No separate printing; successful correction adds no note.

## TDD cycles

Freeze package hashes and exact rendered diagnostics for installed-only and confirmed
unchanged webfont fixtures before implementation; preserve them through the migration.

1. **Parser — red:** synthesize minimal sfnt, multi-face TTC, stored/zlib WOFF,
   and single-font WOFF2 in unit tests (test-only uncompressed Brotli metablocks;
   no compressor crate). Cover both Noto shapes, ID-16 precedence/already-correct,
   multiword suffix/boundary/empty-result failures, agreeing/conflicting faces,
   `fvar` presence per container/face, static/variable conflicts, committed compressed
   Inter SemiBold/Regular WOFF2 names, English priority, paired localized aliases, ignored
   non-ASCII Mac/tag records, malformed UTF-16, missing names, bad offsets/lengths,
   truncated streams, transformed-table offsets, and rejected collections/`typ1`.
   **Green:** implement extraction/resolution. **Refactor:** one bounded name reader.
2. **Export scan — red:** test sorted nested roots, theme/KaTeX/layout fonts,
   symlink skipping, short files, font bytes named `.bin`, and CSS named `.woff2`.
   Instrument reads to prove a large video costs only four sniff bytes; failed
   reads remain unmatched. **Green:** add the export-only walk/callback.
   Both export-driver regressions create a conflicting font-magic cache file only
   when the Chrome runner starts; only the earlier emitted deck font may affect output.
   **Refactor:** share it between formats without modifying writers or image loading.
3. **Types/diagnostics — red:** one compile-fail doctest rejects external
   `ResolvedFont` construction; positive tests use plan → execute → load → both builds.
   Cover every outcome above, corrected regular/bold and Latin/East Asian selection,
   fallback reports, roots, tables, page numbers, non-custom alias collisions,
   one note per family/first location, both plain/colored labels, and corrected
   embedding warnings. Prove aliases with 5+4 glyphs beat an 8-glyph alternative,
   and appear once as fallback to a 12-glyph alternative; both aliases are custom.
   Separately prove custom `X` and installed `X` remain distinct and retain main's
   count ranking and custom-first ties.
   **Green:** seal/resolve raw reports and wire the diagnostic.
   **Refactor:** migrate fixtures, retain glyph ranking/capture order, and require
   unchanged package hashes/terminal strings for confirmed names; keep goldens unchanged.
4. **Chrome — red:** add ignored
   `tests::export_capture_tests::webfont_family_real_chrome_both_emitters`.
   Choose **(a)**: a Rust test helper creates a tiny valid TrueType font at runtime,
   encoded `A` and empty advancing space glyphs plus `.notdef`, valid checksums,
   a real `wght` axis (100–900, default 100) in `fvar`, zero-delta `gvar` and `STAT`, ID 1
   `Peitho Export Fixture Thin`, ID 2 `Regular`, ID 17 `Thin`, no ID 16.
   Confirm acceptance by running this test in real Chrome **during implementation**.
   If rejected, replace it with **(b)**: a Rust helper rewrites `name` in committed
   `crates/peitho-core/assets/fonts/Inter-Regular.woff2` (present in both checkouts),
   preserving other tables and using the test-only uncompressed Brotli writer.
   Keep only the working helper; no FontTools, downloads, generator script, or new fixture file.
   Assert raw custom reports at 400/700, corrected families in both packages/styles,
   bold flags, corrected embedding warnings, and no unconfirmed note; missing Chrome fails.
   **Green:** confirm the fixture and shared path on macOS and Linux. **Refactor:**
   reuse the same captured `ImageBytes`. `.github/workflows/ci.yml` runs ignored
   Chrome tests serially on Ubuntu with `/usr/bin/google-chrome`; this name runs
   in the `rest` shard (it lacks `export_pptx_`). No workflow change is needed.
5. **Docs:** update CLAUDE's shared font sentence and known limits, both CLI font
   sections, layout advice, and this design record; document conservative notes and
   confirmed unchanged names. PowerPoint/Keynote face selection remains for manual acceptance.

## Verification commands

Implementation checks use the requested host target directory. The documented
pinned-renderer gate and application acceptance checks are run by the author.

```sh
cargo test -p peitho-core --lib export::measured::font_names::tests
cargo test -p peitho-core --test export_font_names
cargo test -p peitho-core --doc
cargo test -p peitho --bin peitho webfont_workspace
cargo test -p peitho --bin peitho tests::write_shared_assets
cargo test -p peitho --lib labels::tests
cargo test -p peitho --lib cdp::tests::export_font
cargo test -p peitho --bin peitho tests::export_capture_tests::webfont_family_real_chrome_both_emitters -- --ignored --exact --test-threads=1
cargo test -p peitho --test export_keyx keyx_schema_warm_cache -- --exact
cargo test -p peitho-core --test pptx_xsd
PPTX_ARTIFACT_DIR="$PWD/.screenshots/pptx-font-family" cargo test -p peitho --test export_pptx -- --ignored --skip pptx_visual_fidelity_and_regression --test-threads=1
KEYX_ARTIFACT_DIR="$PWD/.screenshots/keyx-font-family" cargo test -p peitho --test export_keyx keyx_schema_export_fixture_matrix -- --ignored --exact --test-threads=1
scripts/pptx-powerpoint-check.sh .screenshots/pptx-font-family/*.pptx
cargo test --workspace
cargo test --workspace
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy -p peitho -p peitho-core -- -D warnings
cargo fmt --all --check
git diff --exit-code bindings/
(cd packages/peitho-present && npm run build && npm test && npm run typecheck)
git diff --exit-code packages/peitho-present/dist/shell.js packages/peitho-present/dist/preview.js packages/peitho-present/dist/remote.js packages/peitho-present/dist/viewer.js packages/peitho-present/dist/export-measure.js
UPDATE_EXPORT_MEASURE_FIXTURE=1 cargo test -p peitho-core --lib render::tests::export_measure_document_fixture_matches_rust_output -- --exact
git diff --exit-code packages/peitho-present/test/fixtures/export-measure-document.html
git diff --check
scripts/pptx-e2e.sh cargo test -p peitho --test export_pptx pptx_visual_fidelity_and_regression -- --ignored --exact --test-threads=1
cargo test -p peitho --test pptx_powerpoint_attestation
cargo test -p peitho --test keyx_keynote_attestation
```

Full workspace runs include the two expected attestation failures; do not claim all gates pass.

## As built (2026-12-11)

- **Second author decision and measurement:** macOS Chrome reports committed static
  `Inter-SemiBold.woff2` as `Inter SemiBold` / `Inter-SemiBold` (family/PostScript).
  It has ID 1 `Inter SemiBold`, ID 2 `Regular`, ID 16 `Inter`, ID 17 `SemiBold`, no
  `fvar`; Regular/Bold have ID 1 and reported family `Inter`. The released exporter
  preserves this weight-specific family. Only `fvar` faces now use correction;
  mixed variable/static matches need agreement. `include_bytes!` tests on committed
  SemiBold/Regular fonts pass through real compressed Brotli, unchanged and without notes.
- The author's real deck exports `Noto Sans JP` in all 27 presets and uses that
  corrected family in the embedding warning. Static-font baseline behavior is
  preserved. Complete package/diagnostic hashes for unaffected installed and
  confirmed custom fixtures remain frozen; goldens and attestations are untouched.
- Every exported font name still passes the sealed core decision. ID 16/17 presence
  is recorded before tuple filtering, so unusable required names cannot masquerade
  as absent. Custom/installed invalid raw names still fail at plan sealing with
  the original fragment/source line and `invalid actual font family: ...` message.
- Corrected aliases merge glyph counts only for `(resolved family, is_custom)`;
  custom/installed duplicates remain separate, preserving main's original ranking.
  The regression covers both the merged winner and its single fallback entry in
  both emitters. The diagnostic wording and family-only dedupe remain unchanged.
- `with_export_workspace` takes the snapshot once immediately after emission,
  before even Chrome lookup, and hands it to each driver; no driver scans fonts.
  `ExportCaptureOptions` carries the owned snapshot. Core still parses eagerly
  at `CapturePlan::new`; the image callback and all asset writers are unchanged.
  Both snapshot regressions first reproduced cache contamination, then passed:
  a matching font-magic file created under the profile/cache at startup is never
  consulted. Scanning remains sorted, skips symlinks, and sniffs four bytes per file.
- Option (a), synthesis in Rust, is confirmed: the author loaded the original
  font through `@font-face` and measured `Peitho Export Fixture Thin`, PostScript
  `PeithoExportFixture-Thin`, custom true, one glyph for `A`, at weights 400/700.
  The author subsequently passed the ignored both-emitter Chrome test after the
  space-glyph and report-order fixes; the CDP group passed 49/49 outside the sandbox.
- The second decision requires a **variable** browser fixture. The helper now adds
  a valid `wght` axis with a Thin default, constant outlines via empty `gvar` data,
  and matching `STAT`/name records, using the OpenType
  [fvar](https://learn.microsoft.com/en-us/typography/opentype/spec/fvar),
  [gvar](https://learn.microsoft.com/en-us/typography/opentype/spec/gvar), and
  [STAT](https://learn.microsoft.com/en-us/typography/opentype/spec/stat) formats.
  Unit tests check the axis, advancing empty space, size below 2 KiB, and complete
  sfnt checksum `0xb1b0afba`. The variable fixture test
  `webfont_family_real_chrome_both_emitters` was rerun in real macOS Chrome and
  **passed on 2026-12-11**. Linux Chrome is not measured for this fixture until CI. No fallback
  was selected, and no FontTools, font downloads, or generator script was used.
- No real variable WOFF2 is committed: variable coverage uses the synthesized
  fixture plus the author's manual real-deck run with fontsource Noto Sans JP
  Variable, which wrote `Noto Sans JP` in both formats. The committed Inter WOFF2
  tests exercise real Brotli compression on static fonts.
- Parser amplification tests reject the whole file quickly for oversized WOFF
  inflation, WOFF2 name prefixes, shared name storage, oversized records/tables,
  and repeated TTC offsets. The name-stream test checks stopping exactly at name
  end and rejecting ceilings before any read. Limits are the fixed ceilings above.
- Data:/network-only webfonts without a matching readable deck file add one new
  `note:` per family. Their terminal output intentionally changes; they are not
  covered by the confirmed-unchanged baseline claim.
- Frozen hashes in `unaffected_font_packages_and_diagnostics_keep_their_baseline`
  were recorded from the pre-change exporter in this worktree, **not an independently
  run clean main checkout**. They are SHA-256 of each package's complete bytes and
  of `Debug` diagnostics for installed/custom `Unchanged Family` fixtures; they are
  not hashes of rendered terminal strings. The hashes themselves are unchanged.
- Tests were added before each implementation change and observed red for the
  static Inter rename, unusable extended names, glyph-count aggregation, profile
  cache contamination, and the browser fixture's missing variation axis.
- Round-2 verification: `cargo --offline test -p peitho-core` passed 2,016 tests,
  zero failures, one ignored (including 50 doctests); the font target has 18 tests
  and the pipeline target six. `cargo --offline test -p peitho --bin peitho` has
  458 passes, 13 ignored, and two sandbox-denied localhost-bind failures:
  `tests::preview_deck_writer_serves_generation_guarded_slide_edits_end_to_end`
  and `tests::preview_deck_writer_serves_slide_source_route_end_to_end`.
  Both clippy feature sets, formatting and bindings/protected-file checks pass.
- Main's `export_font_resolution_uses_the_largest_reported_platform_font` name and
  expectations are restored, with only the typed-API migration retained. Its red
  run and the new custom/installed `X` ranking test proved the over-wide merge;
  `(family, is_custom)` fixes both. The custom-first tie break is still exercised.
- All Cargo commands use the required target/schema-cache paths and offline cache.
  Docker, PowerPoint, Keynote, commits, protected-file updates, and a throwaway
  check over the real deck's font bytes remain outside this implementation run.

Both attestation hashes fail until the PowerPoint and Keynote checklists are rerun — do NOT touch the hashes or `docs/testing/*.md`; that step is done by hand later.
