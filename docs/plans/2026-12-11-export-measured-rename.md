# Issue #852: name the shared measured export pipeline

Implementation plan with the binding reviewer amendments. Re-read `pptxCapture.ts`, `pptxMeasure.ts` and `render.rs` after #859: the static capture sheet is emitted by Rust and adopted before geometry; retain that behavior and rename its `PptxCaptureSheetError` too. Applies the author's 2026-12-10 decisions supplied with the issue. The shared front half becomes `peitho_core::export::measured`: exports built from measured values. PDF and HTML keep their existing pipelines. No compatibility exports remain under `pptx`.

The contract is **identical `.pptx` and `.keyx` package bytes for every deck**. Preserve geometry, validation decisions, capture order/encoding, diagnostics order, serialization, ZIP order and metadata. Production terminal changes are limited to the shared-stage messages below. Renamed private HTML, generated bindings and their document fixture necessarily change; package goldens do not.

## Boundary, established from imports

`keyx/mod.rs`, `diagnostic.rs`, `layout.rs`, `slide.rs`, `text.rs`, `text/runs.rs`, `model.rs`, `package.rs` and `test_support.rs` use today's `pptx::{capture,measure,design,layout,ImageBytes,NativeImage}`. `keyx/package.rs` converts `pptx::package::MediaKind`; `keyx/text/runs.rs` consumes `ExternalUrl`, `LinkTarget`, **and `RelationshipTarget`**, calling `relationship_target()` before JSON serialization. Therefore **all of `links.rs` moves**, including its encoding and tests. Its OPC terminology does not make its actual use PowerPoint-only.

`export_keyx.rs` uses the same measurement document, settled capture client, environment switch, asset reader, and `ImageBytes::load` as PowerPoint. It currently also uses `pptx_package_error` for shared loading failures; that error boundary must split. Conversely, `pptx/slide.rs`, `master.rs`, and XML/package helpers consume the shared values but own PowerPoint emission.

Two extra splits follow from reading the code: `design.rs` contains `build`, `Placeholder::reference_xml`, `LayoutParts`, and `DesignParts`, which emit/register PowerPoint parts; `test_support.rs` also contains shared capture/derivation helpers. Neither file can move whole. In this checkout `BorderInput` and `CellOverrides` already live in `layout/derivation.rs`, re-exported through `layout.rs`; image loading types live in `mod.rs`, while `package.rs` owns `MediaKind`.

Path abbreviations in the inventories: **C** = `crates/peitho-core/src`, **CT** = `crates/peitho-core/tests`, **B** = `crates/peitho/src`, **BT** = `crates/peitho/tests`, **P** = `packages/peitho-present`. A directory row covers every child unless its split is specified.

### Every current core `pptx/` file

| Current path, relative to C | Decision and destination |
| --- | --- |
| `pptx/capture.rs` | Move to `export/measured/capture.rs`; move `east_asian` to measured `script.rs`. Keep the structured diagnostic contract, including variants produced only by PowerPoint. |
| `pptx/capture/pixels.rs` | Move to `export/measured/capture/pixels.rs`; pixel decoding, hashing and trimming are shared. |
| `pptx/measure.rs` | Move to `export/measured/measure.rs`; all wire types, validation, font resolution and IR classification are shared. |
| `pptx/design.rs` | Split: checked design values, `DesignInput`, `LayoutInput`, `LayoutId`, `PlaceholderKind`, geometry, styles and `PngBytes` go to `export/measured/design.rs`. Move PowerPoint `Placeholder`, its XML reference, `LayoutParts`, `DesignParts`, `build`, notes identities and their doctests into `pptx/layout.rs`. Delete the old design module. Preserve the existing value checks and integer units. |
| `pptx/layout.rs` | Split: remove the derivation module/re-export; retain only PowerPoint layout XML/escaping and the emission registration code extracted from `design.rs`. |
| `pptx/layout/derivation.rs` | Move to `export/measured/layout.rs`, including `BorderInput`, `CellOverrides`, all override/geometry types, `DerivedLayouts` and `derive`. There is no package/XML writer in this module. |
| `pptx/links.rs` | Move whole to `export/measured/links.rs`; keep `RelationshipTarget` and its grammar unchanged. |
| `pptx/package.rs` | Split: `MediaKind` and its unchanged extension/MIME facts go to `export/measured/media.rs`; OPC parts, branded handles, relationships, ZIP/XML writing stay. |
| `pptx/mod.rs` | Split: shared constants/binding writer, slot/image classification, `ImageBytes`, `InvalidImageBytes`, `NativeImage`, `EmissionInput` and loading/derivation entry go under `export/measured/` (`NativeImage` in `media.rs`, pipeline in `mod.rs`). Keep only emitter modules, `PptxOutput`, emission errors and `pptx::build`. |
| `pptx/master.rs` | Stay: presentation/theme/slide-master/notes-master XML only. Import measured design values directly. |
| `pptx/slide.rs` | Stay: slide/notes/text/table/picture XML only. Import measured captures, links and layout values directly. |
| `pptx/test_support.rs` | Split: `CaptureResults`, both capture extension traits, `load_images`, `derive`, `deduplicate_diagnostics` go to `export/measured/test_support.rs`; `build_design` and `emit_first_page_with_shape_id` stay. |

Add `C/export/mod.rs` and `C/export/measured/mod.rs`, exposed by `C/lib.rs`. Move `C/script.rs` and `C/script_tests.rs` to `export/measured/script.rs` and `export/measured/script_tests.rs`; both emitters and capture use that single script authority. `image_orientation.rs` stays at C and imports measured classification. `render.rs` stays at C: rename its measurement renderer and private protocol; keep `MeasureAnnotations` and import measured contracts; do not relocate ordinary rendering, PDF or HTML.

`ImageBytes::load` must return a shared `ImageLoadError::{Derivation,Image}`, rather than a PowerPoint error. `pptx::PackageBuildError` retains only `Design`, `Slide`, `Package`. Keep concrete sources/help and sealed capture-to-image ownership. Both emitters use the existing read-only `EmissionInput` view; do not expose writable fields to make the move compile. Replace ancestor-specific visibility with narrowly scoped crate access/getters where necessary, including `LayoutId` access; no measured production module imports either emitter.

### Files, fixtures, scripts and CI outside core `pptx/`

These rows also supply the file old → new names. PowerPoint integration tests may still consume shared fixtures; that alone does not make their format-specific assertions shared.

| Current item | Decision / new item |
| --- | --- |
| `C/pptx_measure_bootstrap.js` | Move to `C/export_measure_bootstrap.js`. |
| `P/src/pptxMeasure.ts` | Move to `P/src/exportMeasure.ts`. |
| `P/src/pptxCapture.ts` | Move to `P/src/exportCapture.ts`. |
| `P/src/pptxLineBoxes.ts` | Move to `P/src/exportLineBoxes.ts`. |
| `P/dist/pptx-measure.js` | Replace with generated `P/dist/export-measure.js`. |
| `P/test/pptxMeasure.test.ts` | Move to `P/test/exportMeasure.test.ts`. |
| `P/test/pptxMeasureDocument.test.ts` | Move to `P/test/exportMeasureDocument.test.ts`. |
| `P/test/pptxContentRects.test.ts` | Move to `P/test/exportContentRects.test.ts`. |
| `P/test/pptxMainCases.ts` | Move to `P/test/exportMainCases.ts`. |
| `P/test/recordPptxMain.mjs` | Move to `P/test/recordExportMain.mjs`; preserve its pinned historical source protocol, described below. |
| `P/test/fixtures/pptx-main-measurements.json` | Move byte-for-byte to `export-main-measurements.json`; retain revision and measurement values. |
| `P/test/fixtures/pptx-measure-document.html` | Move/regenerate as `export-measure-document.html` from Rust and rebuilt bundles. |
| `CT/pptx_measure.rs` | Move to `CT/export_measure.rs`. |
| `CT/pptx_layout_derivation.rs` | Split: measured assertions → `CT/export_layout_derivation.rs`; PowerPoint `design_xml`/package read-back assertions → `CT/pptx_build.rs`. |
| `CT/pptx_build.rs` | Split: shared sealed capture/loading/error assertions → `CT/export_pipeline.rs`; PowerPoint build/part assertions stay. |
| `CT/pptx_package.rs` | Stay: OPC/package tests. Import shared media/design types at their new paths. |
| `CT/pptx_slide.rs` | Stay: PowerPoint slide XML tests. |
| `CT/pptx_xsd.rs` | Stay: PowerPoint/OPC XSD tests, including encoded-target validation as `xs:anyURI`. |
| `CT/support/pptx_measure.rs` | Move to `CT/support/export_measure.rs`; update every `#[path]` consumer and the lib's `pptx_measure_test_support` module. |
| `CT/support/pptx_fixtures.rs` | Stay: sample PowerPoint packages for package/XSD/visual tests, despite using shared design values. |
| `CT/support/pptx_package.rs` | Stay: independent OPC checker with literal format contracts. |
| `B/cdp/pptx.rs` | Move to `B/cdp/export_measure.rs`; update `cdp.rs` module/imports and `network.rs` settled types/constants. |
| `B/tests/pptx_capture_tests.rs` | Split: shared capture/pixel/plan tests and utilities → `export_capture_tests.rs`; PowerPoint XML/anchor read-back cases → `pptx_export_tests.rs`. Remove the old capture file. |
| `B/tests/pptx_export_tests.rs` | Split: shared lifecycle/readiness/capture-mode/asset-reader/error tests → `export_measure_tests.rs`; PowerPoint command/output/emission/error-format assertions stay. |
| `B/main.rs` | Split by responsibility in place: rename shared capture helpers/tests; retain `export_pptx`, `build_pptx_output`, `write_pptx_output`, `run_chrome_pptx_with_timeout`, `run_pptx_export_with`, `PptxCapturedOutput`, `pptx_export_error`. Pass the closed export kind into shared preparation. |
| `B/export_keyx.rs`, `B/tests/keyx_export_tests.rs` | Stay; consume measured types/helpers/document and typed errors directly. |
| `B/labels.rs` | Stay; imports change to measured. Keep `render_pptx_diagnostic` and existing `ExportFormat` dispatch and output strings. |
| `BT/export_pptx.rs` | Stay: actual PowerPoint CLI/package/visual integration tests; update fixture paths, capture knob and shared imports. |
| `BT/export_keyx.rs` | Stay: Keynote CLI/package/schema tests; update shared imports and fixtures. |
| `BT/pptx_powerpoint_attestation.rs` | Stay: PowerPoint acceptance gate; update discovery/tests. |
| `BT/keyx_keynote_attestation.rs`, `BT/util/exporter_attestation.rs` | Stay; replace subtraction/exclusions with the two set unions below. |
| `BT/util/pptx_visual.rs` | Stay: LibreOffice-rendered PowerPoint comparisons; update moved deck/support paths, not renderer identity or goldens. |
| `BT/fixtures/pptx-capture/**` | Move whole to `BT/fixtures/export-capture/**` (deck, CSS, capture layout, SVG). |
| `BT/fixtures/pptx-fragment-fallback/**` | Move whole to `BT/fixtures/export-fragment-fallback/**` (both decks and both layouts). |
| `BT/fixtures/pptx-links-numbers-notes/**` | Move whole to `BT/fixtures/export-links-numbers-notes/**` (final/steps decks, layout, theme). |
| `BT/fixtures/pptx-mixed-slots/**` | Move whole to `BT/fixtures/export-mixed-slots/**` (deck, layout, theme, three PNGs and SVG). |
| `BT/fixtures/pptx-paragraph-columns/**` | Move whole to `BT/fixtures/export-paragraph-columns/**` (deck, CSS, all layouts). |
| `BT/fixtures/pptx/` deck/assets | Split: `cards.md`, `mixed.md`, `notes.md`, `layout.html`, `mixed.css`, `theme.css`, `native.png`, `converted.svg`, `converted.webp` → `BT/fixtures/export-measure/` with basenames/bytes unchanged. |
| `BT/fixtures/pptx/Dockerfile` | Stay byte-for-byte: PowerPoint pinned-renderer recipe. |
| `BT/fixtures/pptx/entrypoint.sh` | Stay byte-for-byte, including internal PowerPoint renderer names. |
| `BT/fixtures/pptx/render-image.txt` | Stay byte-for-byte: pinned base/snapshot. |
| `BT/fixtures/pptx/visual-thresholds.json` | Stay byte-for-byte: calibrated PowerPoint visual thresholds. |
| `BT/fixtures/pptx/visual-waivers.json` | Stay byte-for-byte: PowerPoint renderer waivers. |
| `BT/goldens/pptx/**`, `.screenshots/pptx/` | Stay: PowerPoint-only rendered images/artifacts. No golden updates. |
| `scripts/pptx-e2e.sh` | Stay: PowerPoint-only Docker runner; its remaining recipe path still exists after the fixture split. |
| `scripts/pptx-powerpoint-check.sh` | Stay: real PowerPoint package checker. |
| `scripts/pptx-powerpoint-check.swift` | Stay: PowerPoint accessibility/checker implementation. |
| `scripts/keyx-acceptance/build.py` | Stay; update its three matrix deck paths and links fixture path. Acceptance package names/source contents stay unchanged. |
| `scripts/keyx-acceptance/**` other files | Stay: inspected scripts reference orientation assets/examples, not moved Rust sources. Preserve Keynote tooling and deck bytes. |
| `.github/workflows/ci.yml`: `export_pptx` shard/filter | Stay: `export_pptx_` denotes actual PowerPoint exports. Ensure renamed shared ignored tests run in the other shard exactly once. |
| `.github/workflows/ci.yml`: `pptx-visual`, `pptx-visual-diagnostics` | Stay: PowerPoint-only job/artifact; preserve runner command and artifact paths. |
| `.github/workflows/ci.yml`: `dist/pptx-measure.js`, feature comment | Rename drift path → `dist/export-measure.js`; comment → `export-test-support`. Other workflows have no matching names. |
| `.gitignore`: `!P/dist/pptx-measure.js` | Rename allowlist entry → `!packages/peitho-present/dist/export-measure.js`. |
| `P/esbuild.config.mjs` | Change entry, IIFE global and output per name table. |
| `P/package.json`: `build` | Keep `node esbuild.config.mjs`; it already delegates to that config. No independent bundle path exists here. |
| `Makefile` | No current PPTX path/name to rename; verify its delegated builds still work, and update only if implementation introduces a stale reference. |
| `crates/peitho-core/Cargo.toml`, `crates/peitho/Cargo.toml` | Rename feature declaration, dev-dependencies and cfg consumers as below. |
| `CLAUDE.md` | Update every active old-path/name bullet, structure description, exporter/stylesheet invariants and Gates. Keep issue numbers, historical design-record filenames and PowerPoint-specific names. |
| `site/content/guide/cli.md` | Replace the Keynote paragraph explaining obsolete PPTX measurement messages with the shared document name and current messages. |
| `site/content/guide/frontmatter.md`, `layouts.md`, other guide files | Update stylesheet/shared-measurement wording and any moved filename references; retain genuine `export pptx` command/format descriptions. |
| `docs/testing/editable-pptx-powerpoint.md` | Keep filename; update current source-set descriptions only, leaving records/hashes untouched; edit source-set descriptions only. |
| `docs/testing/editable-keyx-keynote.md` | Keep filename; replace current mixed-source/exclusion description with measured set, leaving records/hashes untouched; edit source-set descriptions only. |
| Existing `docs/plans/*pptx*`, `docs/specs/*pptx*` | Stay untouched: history, including their old paths/names and links from active guidance. |

Also update non-PPTX-named consumers found by imports: the `keyx/**` modules above, `image_orientation.rs`, `script_tests.rs`, `render.rs`, `lib.rs`, `cdp.rs`, `cdp/network.rs`, and `BT/util/keyx_fixtures.rs` plus `keyx_{background,cli,note,number,picture,reveal,script,totality}_fixtures.rs`. No export command, extension, schema/cache directory, example title or authored deck text is renamed. Matrix fixtures are copied into temporary decks with explicit row/output names; verify these before moving any fixture. If a move can change package bytes through a path, leave that fixture in place and report why.

## Identifier and protocol names

Use `Export…` for shared crate/binding types that carried `Pptx`; keep natural unambiguous nouns within `export::measured`. Use the exact Rust, TS and protocol names below; keep `measure` or `capture` where `export` alone could imply PDF/HTML. Check every destination for collisions before renaming; if one collides, use `measured_export_*` for that name and report it. Existing neutral value names remain neutral. The following wire rows also mean `bindings/<old>.ts` → `bindings/<new>.ts`, with all generated imports updated.

| Old type / generated binding stem | New type / binding stem |
| --- | --- |
| `PptxMeasurement` | `ExportMeasurement` |
| `PptxCanvas` | `ExportCanvas` |
| `PptxPageIdentity` | `ExportPageIdentity` |
| `PptxRasterIdentity` | `ExportRasterIdentity` |
| `PptxCaptureClip` | `ExportCaptureClip` |
| `PptxDecorationKind` | `ExportDecorationKind` |
| `PptxDecorationDiagnostic` | `ExportDecorationDiagnostic` |
| `PptxBackgroundPreparation` | `ExportBackgroundPreparation` |
| `PptxRasterPreparation` | `ExportRasterPreparation` |
| `PptxRasterOverflow` | `ExportRasterOverflow` |
| `PptxTextGeometry` (hand-written binding writer) | `ExportTextGeometry` |

| Other old name | New name / disposition |
| --- | --- |
| `pptx::{capture,measure,links}` | `export::measured::{capture,measure,links}` |
| `pptx::design` value types | `export::measured::design` |
| `pptx::layout` derivation types | `export::measured::layout` |
| `pptx::package::MediaKind` | `export::measured::media::MediaKind` |
| `pptx::{ImageBytes,InvalidImageBytes,EmissionInput}` | Same identifiers under `export::measured` |
| `pptx::NativeImage` | `export::measured::media::NativeImage` (crate-private) |
| `pptx::PackageBuildError::{Derivation,Image}` | `export::measured::ImageLoadError::{Derivation,Image}` |
| Shared `pptx::test_support` items | `export::measured::test_support` (only the items enumerated above) |
| `crate::script::script_neutral`, `pptx::capture::east_asian` | `crate::export::measured::script::{script_neutral,east_asian}` |
| `PptxImageKind` | `ExportImageKind` |
| `pptx_kind` | `export_image_kind` |
| `MeasureAnnotations` | `MeasureAnnotations` (still private to rendering) |
| `render_pptx_measure_document` | `render_export_measure_document` (including root export and test shim) |
| `pptx_measure_test_support` | `export_measure_test_support` |
| `export_bindings_pptxtextgeometry` | `export_bindings_exporttextgeometry` |
| `PptxCaptureClient` | `ExportCaptureClient` |
| `PptxMeasurementReady` | `ExportMeasurementReady` |
| `PptxCaptureOptions` | `ExportCaptureOptions` |
| `PptxNetworkTracking` | `ExportNetworkTracking` |
| `SettledPptx` | `SettledExportPage` |
| `PptxCaptureSource` | `ExportCaptureSource` |
| `PptxMeasurementDiagnostic` | `ExportMeasurementDiagnostic` |
| `PptxPageUnsettledDiagnostic` | `ExportPageUnsettledDiagnostic` |
| `PptxPackageDiagnostic` / `pptx_package_error` | Keep for emission errors; shared loading failures use new `ExportImageDiagnostic` / `export_image_error`, preserving sources/help. Keynote no longer imports a PowerPoint error adapter. |
| `prepare_pptx_measurement` | `prepare_export_measurement` |
| `with_pptx_capture` | `with_export_capture` |
| `with_pptx_capture_error_handler` | `with_export_capture_error_handler` |
| `read_pptx_asset` | `read_export_asset` |
| `pptx_network_diagnostic` | `export_network_diagnostic` |
| `pptx_error_with_network_diagnostic` | `export_error_with_network_diagnostic`; keep typed format selection so existing PPTX/Keynote diagnostic wording is preserved. |
| `pptx_background_capture_mode` | `export_background_capture_mode` |
| `pptx_background_capture_mode_from_env` | `export_background_capture_mode_from_env` |
| `cdp::measure_pptx` | `cdp::measure_export` |
| `decode_pptx_measurement` | `decode_export_measurement` |
| `execute_pptx_capture` | `execute_export_capture` |
| `wait_for_pptx_ready` | `wait_for_export_measure_ready` |
| `pptx_operation_deadline` | `export_operation_deadline` |
| `write_shared_assets_for_export(.., kind)` | Fold into `write_shared_assets(..)`; the warning becomes neutral for every caller instead of defaulting unrelated commands to `Pptx`. |
| `PeithoPptxMeasure` | `PeithoExportMeasure` (scoped IIFE global) |
| `MeasurePptxOptions` | `MeasureExportOptions` |
| `measurePptx` | `measureExport` |
| `beginPptxMeasurement` | `beginExportMeasurement` |
| `completePptxMeasurement` | `completeExportMeasurement` |
| `failPptxMeasurement` | `failExportMeasurement` |
| `waitForPptxDocument` | `waitForExportDocument` |
| `waitForPptxFonts` | `waitForExportFonts` |
| `waitForPptxSettle` | `waitForExportSettle` |
| `withoutPptxTransitions` | `withoutExportTransitions` |
| `preparePptxBackground` | `prepareExportBackground` |
| `isolatePptxRaster` | `isolateExportRaster` |
| `restorePptxRaster` | `restoreExportRaster` |
| `PptxPageUnsettledError` | `ExportPageUnsettledError` |
| `PptxUnsupportedContentError` | `ExportUnsupportedContentError` |
| `PptxCaptureStateError` | `ExportCaptureStateError` |
| `PptxCaptureDomError` | `ExportCaptureDomError` |
| `PptxCaptureLayoutError` | `ExportCaptureLayoutError` |
| `PptxCaptureOwnershipError` | `ExportCaptureOwnershipError` |
| `PptxCaptureClipError` | `ExportCaptureClipError` |
| `PptxCaptureSheetError` | `ExportCaptureSheetError` (static capture sheet adopted by the page) |
| `PptxTestClip`, `PptxTestPixels` | `ExportTestClip`, `ExportTestPixels` |
| `FakePptxClient`, `FakeSettledPptx` | `FakeExportClient`, `FakeSettledExportPage` |
| `pptxProbeStyles` | `exportProbeStyles` (test window property) |
| Shared test/helper `pptx_*` identifiers in moved measurement/derivation/capture tests, `render.rs`, `cdp.rs`, orientation/script tests | `export_*`, keeping suffixes; same rule for `assert_pptx_*`, `render_pptx_fragment_fixture`, `strip_pptx_measure_annotations`, `capture_pptx_background` → `assert_export_*`, `render_export_fragment_fixture`, `strip_export_annotations`, `capture_export_background`. Retained format-specific tests keep `pptx_*`. |
| `pptx_{measure_dump,measure_validate,background_dump,plan_dump}` | `export_{measure_dump,measure_validate,background_dump,plan_dump}`; update ignored-test instructions and filters. |
| `PPTX_MEASURE_JS`, `PPTX_SLIDE_LAYER_RULE` | `EXPORT_MEASURE_JS`, `EXPORT_SLIDE_LAYER_RULE` |
| `PPTX_MEASUREMENT_PAGE_TIMEOUT`, `PPTX_QUIET_PERIOD` | `EXPORT_MEASUREMENT_PAGE_TIMEOUT`, `EXPORT_QUIET_PERIOD` |
| `__PEITHO_PPTX_SLIDES__`, `__PEITHO_PPTX_EXPAND__`, `__PEITHO_MEASURE_JS__` | `__PEITHO_EXPORT_SLIDES__`, `__PEITHO_EXPORT_EXPAND__`, `__PEITHO_EXPORT_MEASURE_JS__` |
| `pptx-measure.html` (both exporters) | `export-measure.html` |
| `Peitho PPTX Measurement` (HTML title) | `Peitho Export Measurement` |
| `Symbol.for("peitho.pptx.measure")` | `Symbol.for("peitho.export.measure")` |
| `peitho-pptx-pages` | `peitho-export-pages` |
| `peitho-pptx-font-probe` | `peitho-export-font-probe` |
| `data-peitho-pptx-ready` | `data-peitho-export-ready` |
| `data-peitho-pptx-error` | `data-peitho-export-error` |
| `data-peitho-pptx-measure-error` | `data-peitho-export-measure-error` |
| `data-peitho-pptx-measured` | `data-peitho-export-measured` |
| `data-peitho-pptx-raster` | `data-peitho-export-raster` |
| `data-peitho-pptx-keep` | `data-peitho-export-keep` |
| `data-peitho-pptx-capture` | `data-peitho-export-capture` |
| `@layer peitho-pptx-capture` | `@layer peitho-export-capture` (including CSSOM name checks) |
| `PEITHO_PPTX_CAPTURE_EVERY_BACKGROUND` | `PEITHO_EXPORT_CAPTURE_EVERY_BACKGROUND`; retain exactly the `1`-only selection semantics. |
| `PEITHO_PPTX_MEASURE_DECK` | `PEITHO_EXPORT_MEASURE_DECK` |
| `PEITHO_PPTX_MEASURE_OUT` | `PEITHO_EXPORT_MEASURE_OUT` |
| `PEITHO_PPTX_MEASURE_PAGE` | `PEITHO_EXPORT_MEASURE_PAGE` |
| `PEITHO_PPTX_MEASURE_JSON` | `PEITHO_EXPORT_MEASURE_JSON` |
| `UPDATE_PPTX_MEASURE_FIXTURE` | `UPDATE_EXPORT_MEASURE_FIXTURE` |
| `PPTX_MAIN_MEASURE_SOURCE` | `EXPORT_MAIN_MEASURE_SOURCE` |
| Recorder temp prefix `test/.pptx-main-` | `test/.export-main-` |
| `pptx-test-support` | `export-test-support`; gates both shared mutation helpers and retained PowerPoint test-only helpers. Keep `keyx-test-support` separate. |

Retained names have explicit reasons:

- The publish surface label is `private export measurement`, matching the shared private annotation names.

- `PptxOutput`, `PptxCapturedOutput`, `PptxPackageDiagnostic`, `ExportCommand::Pptx`, `CdpExportKind::Pptx`, PowerPoint functions/tests listed above, `.pptx`, `PPTX_ARTIFACT_DIR`, `PPTX_ANCHOR_TOLERANCE_EMU`, `PPTX_POWERPOINT_TIMEOUT`, `PEITHO_PPTX_RENDER_IMAGE`, `PEITHO_PPTX_USER_READY`, Docker image/volume/entrypoint names and visual artifacts are PowerPoint-specific. `keyx/diagnostic`'s `PptxEmitterOnlyDiagnostic` and “pptx-emitter-only” internal error remain accurate.
- `Measured*` values already lacking `Pptx`, `EMU_PER_CSS_PX`, `CELL_PADDING_ROUNDING_PX`, `TEXT_END_TOLERANCE_PX`, `data-peitho-{frag,slot,accepts,measure-probe,step,page-number,page-total}`, `peitho-frag` comments and API members `isolateRaster`/`restoreRaster`/`prepareBackground` are already neutral; keep their wire values. No measured payload key/tag, cache key or package part name changes.
- The recorder pins revision `80eb2118e61fc8d60184e31d78142997ffce1013`. Retain its archived `src/pptxMeasure.ts`, `measurePptx`, and old protocol literals in an **isolated test-only historical protocol descriptor**. Select that descriptor before constructing test DOM/expected errors when recording the archived source; never rewrite a returned error. Rename current recorder/test paths and environment variable, but do not rebase the revision or refresh frozen values to hide drift.
- The publish contamination detector recognizes only the new private attributes. Drop the reject-only `data-peitho-pptx-raster` case: measurement HTML never enters `dist/`, and `dist/` is rebuilt, so the legacy token has no reachable producer.

## Shared-stage messages

Construct text at the owning site. `ExportCaptureOptions` carries the existing closed `CdpExportKind` through CLI preparation where a message names an export; `Keyx` supplies “Keynote”, `Pptx` supplies “PPTX”. CDP/TS/core stages use neutral text. Never use substring replacement on a finished message, help, URL or user content. Keep existing source chains, location-once behavior and Chrome stderr help.

| Site | Current text / label | New text or typed mechanism |
| --- | --- | --- |
| `B/main.rs`, navigation | `PPTX workspace` | `format!("{} workspace", kind.label())`; Keynote reaches this with `Keyx`. |
| `CdpExportKind::operation` | `ordered PPTX capture` | Retain exhaustive typed selection: PPTX for `Pptx`, existing `ordered Keynote capture` for `Keyx`; never hard-code the PowerPoint branch in shared setup. |
| `CdpExportKind::help`, PowerPoint | `inspect pptx-measure.html and assets in the kept workspace` | `inspect export-measure.html and assets in the kept workspace`. |
| `CdpExportKind::help`, Keynote | `inspect pptx-measure.html and assets in the kept workspace for Keynote export` | `inspect export-measure.html and assets in the kept workspace for Keynote export`. |
| `B/cdp/pptx.rs`, JS probe | `PPTX font probe id already exists` | `export measurement font probe id already exists`. |
| Same, JS probe | `PPTX font probe rejected the font shorthand` | `export measurement font probe rejected the font shorthand`. |
| Same, probe creation | `Chrome did not create the PPTX font probe` | `Chrome did not create the export measurement font probe`. |
| Same, cleanup | `removing the PPTX font probe` | `removing the export measurement font probe`. |
| Same, readiness | `PPTX measurement` | `export measurement`; readiness help names `data-peitho-export-ready`. |
| Same, initialization | `PPTX initialization` | `export measurement initialization`. |
| Same, both cleanup/navigation uses | `discarding the PPTX measurement document` | `discarding the export measurement document`. |
| Same, disposal polling | `PPTX document disposal` | `export measurement document disposal`. |
| Same, both status checks | `PPTX capture document` | `export capture document`. |
| Same, JSON decoding | `invalid PPTX capture JSON: {error}` | `invalid export capture JSON: {error}`. |
| `C/pptx/measure.rs`, rect help | `Change the layout's CSS so visible content has a positive-size box, or use a layout supported by PPTX export` | Same sentence ending `supported by the PowerPoint and Keynote exports`. |
| Same, list/blockquote validation | `raw HTML inside a list or blockquote cannot be exported to pptx; replace the raw HTML with Markdown inside the list or blockquote` | `raw HTML inside a list or blockquote cannot be exported to PowerPoint or Keynote; replace the raw HTML with Markdown inside the list or blockquote`. |
| TS, timeout option | `Invalid PPTX timeoutMs: expected a finite number greater than 0` | `Invalid export measurement timeoutMs: expected a finite number greater than 0`. |
| TS/bootstrap, quiet-period option | `Invalid PPTX quietPeriodMs: expected a finite number greater than 0` | `Invalid export measurement quietPeriodMs: expected a finite number greater than 0`. |
| TS, document requirement | `PPTX measurement requires a document with a defaultView` | `export measurement requires a document with a defaultView`. |
| TS, font requirement | `PPTX measurement requires document.fonts` | `export measurement requires document.fonts`. |
| TS, document wait | `PPTX measurement timed out waiting for the document to finish loading` | `export measurement timed out waiting for the document to finish loading`. |
| Bootstrap | `PPTX measurement document is not ready` | `export measurement document is not ready`. |
| TS, initial context | `PPTX` | `export measurement`. |
| TS, Rust page record parsing | `Unable to parse Rust PPTX page records: {detail}` | `Unable to parse Rust export measurement page records: {detail}`. |
| TS, Rust page record validation | `Invalid Rust PPTX page records: expected an array of {key: string, step: non-negative safe integer, slots: [{name: string, empty: boolean}]}` | Construct the same field description after `Invalid Rust export measurement page records: expected an array of `. |
| TS, missing records | `Missing Rust page records: script#peitho-pptx-pages` | `Missing Rust page records: script#peitho-export-pages`. |
| TS, section count | `PPTX slide section count: expected {records.length}, found {sections.length}` | `export measurement slide section count: expected {records.length}, found {sections.length}`. |
| TS, unmatched section | `PPTX slide section {JSON-quoted key} step {step} matches no Rust page record` | `export measurement slide section {JSON-quoted key} step {step} matches no Rust page record`. |
| TS, geometry/slot/capture labels (all sites) | `PPTX page {key} step {step}` plus optional `slot {name}` | `export measurement page {key} step {step}` with the same location fields. |
| TS, structured error names | `PptxPageUnsettledError`, `PptxUnsupportedContentError`, six `PptxCapture…Error` labels | Use the exact renamed labels in the name table in class `.name`, message prefix and `fail` calls. CDP checks only the renamed exception `className`, never message text. |
| TS, raster annotation invariant | `data-peitho-pptx-raster must be on the element carrying data-peitho-frag` | `data-peitho-export-raster must be on the element carrying data-peitho-frag`. |
| `write_shared_assets[_for_export]` | `{warning}{file} imports {url:?}, {explanation} and {export_label} export skips it` (the default is PPTX for every command) | `{warning}{file} imports {url:?}, {explanation} and the PowerPoint and Keynote exports skip it`. Preserve missing/outside explanations and the following help line. |

Actual PowerPoint emission/failure labels, existing typed `labels.rs` diagnostics, Keynote emitter errors and non-measured PDF/OG messages stay byte-identical. Manual dump test names/environment instructions follow the name table; their debug-only background-clip label becomes `export capture background clip changed`. Test both kinds through readiness, probe, capture, derivation and cleanup failures; include user text containing “PPTX” and the old class name to prove it survives verbatim. For the stylesheet warning exercise build, present/preview workspace emission, PDF, HTML, PPTX and Keynote paths: none may claim an unrelated command is PPTX.

## Attestation sets

Define discovery once in `BT/util/exporter_attestation.rs`:

- **Shared S** = recursive Rust sources in `C/export/measured/**` and `B/cdp/**`, `P/src/exportMeasure.ts`, `P/src/exportCapture.ts`, `P/src/exportLineBoxes.ts`, `C/export_measure_bootstrap.js`, and `C/image_orientation.rs`.
- **PowerPoint** = S + recursive `C/pptx/**`.
- **Keynote** = S + recursive `C/keyx/**` + `B/export_keyx.rs` + `scripts/keyx-keynote-check.sh` + `scripts/keyx-keynote-check.swift`.

Use a shared discovery function and independent positive unions. Delete `KEYNOTE_EXCLUDED_POWERPOINT_SOURCES` and `exclude_powerpoint_only_sources`; no per-file emitter exclusions remain. Preserve intentional existing omissions (`render.rs`, `labels.rs`, `imagesReady.ts`, acceptance tooling, records, generated bundles/bindings); the listed set scope is unchanged except for the clean ownership split, including script classification now inside S.

Update tests for recursive discovery, future `export*.ts` additions (an explicit inventory test fails if any new matching file is unlisted), content/add/remove/rename sensitivity, stable ordering/length-prefixed hashes, required extras, and symlink/unexpected-entry rejection. Assert a change to each shared category affects both hashes; arbitrary nested PowerPoint sources affect only PowerPoint and Keynote sources only Keynote. Deleting/renaming an entire unselected emitter directory must not break discovery for the other kind. There must be no test that maintains a list of three excluded PowerPoint files.

Update discovery literals/tests alongside each move so no missing old bootstrap or directory causes a false failure. **Leave both recorded hashes and acceptance records unchanged.** At the end all attestation infrastructure tests pass; only `pptx_powerpoint_attestation_matches_exporter_sources` and `keyx_keynote_attestation_matches_exporter_sources` fail, specifically on recorded/current hash mismatch. A later human-run PowerPoint/Keynote checklist replaces the hashes and records, outside this implementation.

## Mechanical task order and checks

Use `CARGO_TARGET_DIR=/private/tmp/peitho-keyx-target` and the author-provided warm schema cache for every Cargo command. Do not run Chrome or Docker here. Each row is a compiling checkpoint; move with `git mv` and adjust direct imports, doctests and exact test expectations rather than adding compatibility re-exports. Keep path-dependent consumers/discovery tests in the same checkpoint as their move. Focused tests below must pass; the two expected attestation mismatches and sandbox-denied socket/Chrome cases are the only local final-suite exceptions.

| Step | Files and action | Verification command(s) |
| --- | --- | --- |
| 0. Freeze evidence | Build/copy the original binary and save source/renderer hashes before implementation. The author already holds baseline packages. Chrome and Docker cannot run in this environment: leave matrix/package-byte, shared Chrome, and pinned visual comparisons for the host. Do not depend on historical acceptance hashes. | `cargo build -p peitho`; preserve the binary and protected-file hashes; inspect matrix source/output naming before fixture moves. |
| 1. Separate mixed foundations | Add `export/mod.rs`, measured `mod.rs`/`design.rs`/`media.rs`; split `pptx/design.rs`, `layout.rs`, `package.rs`. Migrate all value-type imports directly. Registration stays in `pptx/layout.rs`; temporary direct references from moved values to the still-unmoved measurement module are allowed only until step 2. Update positive shared discovery for the new files. | `cargo check -p peitho`; `cargo test -p peitho-core --test pptx_package --test pptx_slide --test pptx_xsd --test pptx_build`; `cargo test -p peitho --test export_keyx`. |
| 2. Move the Rust front half | Move capture/pixels, measure, links, derivation, script/tests and shared test support; split `mod.rs`/`ImageLoadError` and the CLI's loading-error adapter. Use read-only emission input for `pptx::build`. Update lib/render/keyx/orientation/CDP imports and shared Rust test/support filenames. Establish both final attestation unions now, including their tests; remove all old `pptx` shared exports/dependencies. | `cargo test -p peitho-core`; `cargo test -p peitho --test export_keyx`; `cargo test -p peitho --test pptx_powerpoint_attestation --test keyx_keynote_attestation -- --skip attestation_matches_exporter_sources`. |
| 3. Rename shared Rust types/features | Apply type table everywhere, feature/cfg/dev-dependency changes, binding writer/header/test. Generate all bindings, delete the eleven obsolete `Pptx*.ts` files, update TS type imports and rebuild the still-current bundle. Update the Rust-produced document fixture if embedded binding changes alter it. | `cargo test -p peitho-core export_bindings`; `cargo check -p peitho`; `cargo test -p peitho-core --doc`; in P: `npm run build && npm test && npm run typecheck`. |
| 4. Rename the browser protocol atomically | Move TS/test/recorder/bundle/bootstrap/document names; update render constants/annotations, bootstrap placeholders, CDP expressions/selectors/class-name decoder, both CLI document writers/readers, `.gitignore`, esbuild and current fixture gate. Apply TS/CDP neutral messages and remove the legacy attribute rejection. Update the historical recorder descriptor without altering recorded measurements. | In P: `npm run build && npm test && npm run typecheck`; `UPDATE_EXPORT_MEASURE_FIXTURE=1 cargo test -p peitho-core --lib render::tests::export_measure_document_fixture_matches_rust_output -- --exact`; rerun that test without update; `cargo test -p peitho --lib`; publish/private-annotation tests. |
| 5. Rename CLI/CDP ownership | `git mv B/cdp/pptx.rs B/cdp/export_measure.rs`; rename remaining helper/test identifiers and split shared CLI test modules; thread `CdpExportKind` through preparation and its fakes. Apply typed workspace/help messages and neutral stylesheet warning; preserve per-format diagnostics and error sources. | `cargo test -p peitho --bin peitho`; `cargo test -p peitho --test export_pptx --test export_keyx --test export_html --test export_pdf`; list host ignored shared-capture tests with `PEITHO_CHROME_PATH` set. |
| 6. Use the script helper | In moved `capture.rs`, replace only the inline variation-selector/joiner filter predicate with `!script::script_neutral(*ch)`. Update the helper's now-obsolete “wire this next time” comment. No character range/order change. | `cargo test -p peitho-core script_neutrals_match_real_powerpoint_font_probes`; `cargo test -p peitho-core native_bullets_are_not_east_asian`; `cargo test -p peitho --test export_keyx keyx_script_`. |
| 7. Move integration fixtures and update active guidance | Apply fixture directory splits and update `BT/util/keyx_*`, `pptx_visual.rs`, matrix paths and `scripts/keyx-acceptance/build.py`. Update CLAUDE active bullets/Gates, guide, current testing path lists, CI bundle drift/filter references. Inspect Makefile/package scripts/delegating workflows; retain their format-specific items. | Inspect both host matrix commands below; `for file in scripts/pptx-e2e.sh scripts/pptx-powerpoint-check.sh scripts/keyx-keynote-check.sh; do bash -n "$file"; done`; compare `scripts/pptx-e2e.sh --renderer-identity` with baseline; audit old-name occurrences excluding history and enumerated keep cases. |
| 8. Prove completion | Run all local gates below and supply exact host commands for package/log comparisons, ignored shared Chrome tests and pinned visual checks; check regenerated artifacts for drift after establishing the intended diff. Report exactly the two hash-gate failures, with current hashes for later human acceptance, without changing either document's hash/record. | Commands below, plus `git diff --check`; inspect final scope/imports and generated diff. |

During step 3 the old fixture-update command still applies until step 4 renames it. Use the real names at each checkpoint. Regeneration commands are implementation work, not instructions to run while writing this plan.

## Evidence for no output change

On the host, use a fresh `/private/tmp/peitho-852/` evidence directory, with original/revised binaries in separate subdirectories and identical Chrome path/version, installed fonts, environment, caches and sources. Copy the baseline binary before editing so later builds cannot replace it. Run the original twice first to detect environmental nondeterminism. Seed offline card caches exactly as the existing fixture helpers do.

Run these for `before` and `after`, using their corresponding test builds/binaries and separate artifact directories:

```sh
PPTX_ARTIFACT_DIR=/private/tmp/peitho-852/before/pptx cargo test -p peitho --test export_pptx export_pptx_fixture_matrix -- --ignored --exact --test-threads=1
KEYX_ARTIFACT_DIR=/private/tmp/peitho-852/before/keyx cargo test -p peitho --test export_keyx keyx_schema_export_fixture_matrix -- --ignored --exact --test-threads=1
scripts/keyx-acceptance/build.py /private/tmp/peitho-852/before/keyx-acceptance /private/tmp/peitho-852/before/peitho
```

That covers ten matrix decks in final/steps modes (20 per format) and Keynote's 25 acceptance packages. Additionally freeze the PowerPoint checklist's links/number/notes decks, both EXIF orientation sources and the hand-written rounded code-box source **once**, and export those exact sources with both binaries. Preserve/run the shared capture, mixed-slot, paragraph-column and fragment-fallback fixtures, plus existing Keynote picture/script/list/number/notes/package-hash tests. Use the same absolute source locations for paired binary exports; renaming a fixture must not accidentally change its authored settings/assets or cache inputs. For capture optimization, repeat the relevant deck comparisons with the old/new background switch set to `1` and unset.

Compare the complete sets of relative output package names, then **`cmp` every whole ZIP**, including compressed bytes/metadata, and retain SHA-256 manifests and logs. A missing/extra package fails. XML/JSON comparisons alone are insufficient. Compare stdout and stderr as well: preserve exit codes, diagnostics severity/order/locations and user data; permit only the explicit message/name changes above (and the corresponding kept-document paths). Do not normalize package bytes, rewrite final messages, update frozen measurements, thresholds or goldens to get a pass. Unchanged emitter algorithms plus these byte checks, wire round-trips, sealed-boundary/doctests, existing snapshots and literal package-hash assertions provide the regression evidence.

Run the pinned renderer with `UPDATE_GOLDEN` unset:

```sh
scripts/pptx-e2e.sh cargo test -p peitho --test export_pptx pptx_visual_fidelity_and_regression -- --ignored --exact --test-threads=1
cargo test --workspace -- --skip pptx_powerpoint_attestation_matches_exporter_sources --skip keyx_keynote_attestation_matches_exporter_sources
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy -p peitho -p peitho-core -- -D warnings
cargo fmt --all --check
cargo test -p peitho --test pptx_powerpoint_attestation
cargo test -p peitho --test keyx_keynote_attestation
```

Run `cargo test --workspace` through every test binary, allowing only sandbox-denied socket/Chrome tests and exactly the two attestation hash mismatches. Repeat eligible workspace checks per CLAUDE Gates when useful; report sandbox limitations explicitly. The last two commands must fail **only** their recorded/current hash assertions, with discovery/infrastructure tests green; do not ignore/disable the tests or refresh attestations. Provide commands to run both host ignored matrices/shared Chrome cases separately, skipping `pptx_visual_fidelity_and_regression` on the host and excluding only manual dump utilities that require explicit inputs. Keynote schema checks need their pinned warm cache; never turn an unavailable dependency into a skipped success. Real PowerPoint/Keynote acceptance and attestation renewal remain the later human-run work.

Finally rebuild TS, regenerate bindings and the renamed HTML fixture a second time and require no further changes from the intended generated versions. CLAUDE/CI drift targets become `bindings/`, `P/dist/export-measure.js`, and `P/test/fixtures/export-measure-document.html`; unrelated embedded bundles must remain unchanged. Verify the actual diff is established before using `git diff --exit-code` as a regeneration gate.

## Risks and reviewer decisions

- **User-visible names:** the background environment knob is documented in CLAUDE and used in tests; dump knobs/feature are developer interfaces, and `pptx-measure.html` is visible in retained-workspace help and the Keynote guide. Rename them deliberately without runtime aliases. No discovered measurement symbol/type name is persisted in package data or a cache; saved failed workspaces and private HTML can outlive the process.
- **Generated paths:** ts-rs exports use `../../bindings/` with `TS_RS_EXPORT_DIR` from `.cargo/config.toml`; moving a module must not change that output root. Explicitly remove stale generated files. Fix relative `include_str!`/`include_bytes!` and `#[path]` uses in moved modules/tests, including tolerance-source inclusion, EXIF fixtures, bootstrap, bundle and support files; move emission doctests with the emitter. Compile tests/doctests in both test-feature and production configurations.
- **Private protocol:** update producer/consumer literals together, persistent CSS sheet/layer identity checks, font probe cleanup, bootstrap terminal errors and exception `className` dispatch. Update `PrivateAnnotationHit`'s closed list in the same change as raster annotation output; cover new private attributes, fragment comments, escaped examples and the existing `data-peitho-step` exception. Keep the single parser pass.
- **Renderer identity:** moving deck/assets out of `fixtures/pptx/` must leave its Dockerfile, entrypoint, pins, thresholds and waivers in place. `scripts/pptx-e2e.sh` and `pptx_visual.rs` hash recipe bytes plus WOFF2s, so gratuitous recipe/comment edits would invalidate identity despite unchanged packages. Keep those bytes and image/volume/environment names.
- **Path consumers:** `scripts/keyx-acceptance/build.py`, both format matrices, capture tests and visual helpers name the moved fixtures; update all four families together. Inspect scripts/Makefile/workflows/config and active docs with case-sensitive searches for `pptx`, `Pptx`, `PPTX`; classify survivors, rather than bulk-renaming genuine PowerPoint operations or rewriting history.
- **API/visibility:** the neutral Rust path, shared error split, feature and TS imports are source-level renames. Do not retain compatibility re-exports or weaken constructor/brand/capture ownership guarantees. Keep XML-safe value validation, shared integer geometry and exact script/link/media decisions even where their historical names mention the format.

No blocking boundary question remains. The reviewer requires only new private attributes in the publish detector and retains the pinned recorder's historical vocabulary in a minimal test-only descriptor. Neither decision changes package output.
