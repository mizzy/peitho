# Editable PowerPoint export implementation plan

<!-- constrained-by ../specs/2026-12-02-editable-pptx-export-design.md -->
<!-- constrained-by ../../CLAUDE.md -->

Implement the [approved design](../specs/2026-12-02-editable-pptx-export-design.md): HTML layouts and theme CSS remain the only design source; Chrome supplies measurements; Rust checks fragment totality; a typed package owns every part and relationship. XSD validation checks syntax and schema constraints; Chrome/LibreOffice comparisons check fidelity. No command is exposed until the complete builder and capture pipeline work.

Repository prerequisites matter: `RenderedSlide` currently retains HTML and notes but loses its layout and checked slots; `Layout::slots()` is a `BTreeMap`, which loses declaration order. Preserve this evidence before implementing measurement. Reuse run extraction, list continuations, counted breaks, color conversion, XML escaping, and EMU conversion from `git show 7b37860^:crates/peitho-core/src/pptx.rs` and `git show 7b37860^:packages/peitho-present/src/measure.ts`, with new tests. The [historical plan](2026-07-06-pptx-export.md) records useful experiments, but its DOM authority, blank layout, hand-maintained relationships, virtual-time runner, and `image.decode()` wait are superseded.

## Delivery and gates

Each numbered task is one issue and one PR: write the named failing test, implement the behavior, refactor, then run its verification and **all** gates below. Dependencies name prerequisite tasks, not permission to defer their checks. Sketches show assertions; implement their fixture helpers in the listed test files. Before Task 16, assemble fixtures through completed part emitters directly. Land regenerated bindings and bundles with their source changes. Keep helper APIs usable and tested without dead-code allowances or unfinished branches.

Run from the repository root. Install `xmllint` before Task 4; Linux CI installs `libxml2-utils`. The following gates apply to every task, with the new bundle gate joining them in Task 6:

```sh
cargo test --workspace
cargo test --workspace
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all --check
git diff --exit-code bindings/
(cd packages/peitho-present && npm run build && npm test && npm run typecheck)
git diff --exit-code packages/peitho-present/dist/shell.js
git diff --exit-code packages/peitho-present/dist/preview.js
git diff --exit-code packages/peitho-present/dist/remote.js
git diff --exit-code packages/peitho-present/dist/viewer.js
# From Task 6 onward:
git diff --exit-code packages/peitho-present/dist/pptx-measure.js
```

Drift commands compare regenerated files against the intended committed version. They must be clean after the PR includes its generated changes. Browser-dependent tests use `#[ignore]`, the existing `test_chrome_path()` policy, bounded deadlines, and serial execution in Linux `e2e`; ordinary tests remain independent of Chrome. No export error becomes a screenshot-only or PDF fallback.

## Ordered tasks

### 1. Preserve checked IR and layout declaration order

**Dependencies:** None.

**Goal:** Make Rust capable of enumerating the exact source fragments and placeholder order after rendering.

**Files:** `crates/peitho-core/src/domain.rs`, `crates/peitho-core/src/layout.rs`, `crates/peitho-core/src/phase.rs`, `crates/peitho-core/src/render.rs`, `crates/peitho-core/src/notes.rs`, `crates/peitho-core/src/check.rs`, `crates/peitho-core/src/mapping.rs`, `crates/peitho-core/src/plain.rs` (plus test-only edits in `code_images.rs` and `include.rs`).

**Test:** `pptx_rendered_ir_preserves_slots_and_declaration_order` builds a layout declaring `title`, `zeta`, `alpha`, and verifies preserved contracts, resolved fragments, reveal metadata, page-number attributes, and notes. Sketch: `assert_eq!(slot_names(slide.layout().slots().keys()), ["title", "zeta", "alpha"]); assert_eq!(slide.slots().get(&zeta).unwrap().fragments().len(), 2);`. Existing example HTML hashes must remain unchanged.

**Implementation:** Retain immutable layout and checked resolved slots in `RenderedSlide`, with private constructors and read-only accessors. Store slots in one declaration-ordered `SlotMap` shared by `Layout`, `CheckedSlide`, and `RenderedSlide`, so no consumer of those three can iterate a different order (`MappedSlide` keeps its name-keyed map). `parse_layout` fills the `SlotMap` in declaration order; it is also the lookup. Arity errors and per-slide image resolution therefore follow declaration order (so `manifest.json` `images` order and the basename kept for byte-identical images in two slots can change for layouts that declare image-bearing slots non-alphabetically); `data-empty-slots`, `describe_layouts`, and the mapping help lists stay alphabetical by explicit sort. Update notes fixtures through valid render construction; preserve `Parsed → Mapped → Checked → Rendered` and its compile-fail test.

**Verification:** `cargo test -p peitho-core pptx_rendered_ir_preserves_slots_and_declaration_order`; `cargo test -p peitho edit_annotations_off_example_slide_hashes`.

### 2. Introduce the typed package and independent structural checker

**Dependencies:** None.

**Goal:** Make orphan parts and caller-allocated package identities impossible; serialize deterministically.

**Files:** `Cargo.toml`, `Cargo.lock`, `crates/peitho-core/Cargo.toml`, `crates/peitho-core/src/lib.rs`, `crates/peitho-core/src/pptx/mod.rs`, `crates/peitho-core/src/pptx/package.rs`, `crates/peitho-core/tests/pptx_package.rs`, `crates/peitho-core/tests/support/pptx_package.rs`.

**Test:** `pptx_package_derives_reachable_parts_and_identical_bytes` checks two serializations, insertion-ordered slides, deduplicated media, external links, and ZIP mutations removing a content type/media target or adding an orphan. Sketch: `assert_eq!(make_package(), make_package()); assert_package_structure(&make_package()).unwrap(); assert!(assert_package_structure(&zip_without_media()).is_err());`. Compile-fail doctests reject media without an owner and handles from another package.

**Implementation:** Add `zip` with XML compression enabled and dev-only `roxmltree` for read-back assertions. Implement opaque, package-branded presentation/master/layout/slide/notes/media handles and closed content/relationship kinds. Creation methods require owners and atomically register parts plus relationships; shared media attachment registers every owner's relationship. Derive content-type `Default`s for media and `.rels`, `Override`s for XML parts, root relationships, relative targets, relationship IDs, and slide IDs. Expose no raw part insertion or removal. Fix ZIP timestamps, entry order, permissions, compression settings, and document metadata. The independent checker requires every part's content type and every internal target to exist, rejects duplicate names/IDs and path escapes, exempts external hyperlinks from target existence, and checks reachability from root. Treat content-types and relationship files as OPC infrastructure, not orphan document parts.

**Verification:** `cargo test -p peitho-core --test pptx_package`; `cargo test -p peitho-core --doc`.

### 3. Build the standalone presentation design half

**Dependencies:** 2.

**Goal:** Establish a slide-independent design API and pin every suspected #151 cause with an explicit assertion.

**Files:** `crates/peitho-core/src/pptx/design.rs`, `crates/peitho-core/src/pptx/package.rs`, `crates/peitho-core/src/pptx/master.rs`, `crates/peitho-core/src/pptx/layout.rs`, `crates/peitho-core/src/pptx/mod.rs`, `crates/peitho-core/tests/pptx_package.rs`, `crates/peitho-core/tests/support/pptx_package.rs`.

**Test:** `pptx_master_parts_prevent_151_regressions` extends `DesignParts` from hand-built `DesignInput` into a minimal slide package with and without notes. Sketch: `assert_xpath(master, "p:cSld/p:bg"); assert_xpath(master, "p:txStyles/p:titleStyle/a:lvl1pPr"); assert_notes_body_matches_master(1);`. Also assert populated `bodyStyle`, `otherStyle`, presentation `defaultTextStyle`, no empty `typeface`, and 16:9 size `12192000 × 6858000` EMU.

**Implementation:** Implement `pptx::design::build_design(&DesignInput) -> Result<DesignParts>`. `DesignInput` contains only slide size, theme fonts/colors, used-layout geometry/background PNGs and ordered placeholder definitions, and page-number placeholder enablement; no `RenderedSlide`, slide-level IR, or per-slide measurements. Register presentation size, theme, one slide master, notes master, used layouts with placeholders/background media, notes size, `presProps`, `viewProps`, and `tableStyles` into the typed `Package`, with zero slides or notes slides. Return `DesignParts` owning that package, `LayoutHandle`s, layout-scoped `PlaceholderHandle`s carrying type/idx, and the notes-master handle. Allocate placeholder indices in HTML declaration order; derive master/layout relationships and layout ID lists through `Package`. Populate real text-style levels and schema-required theme format lists; use non-empty Latin, East Asian, and complex-script families from input theme fonts or a documented fallback. Always include master background and notes-master title/body/sldImg/sldNum placeholders, with body `idx="1"`. Emit no handout master. Add these semantic checks to the structural checker because XSDs alone do not establish the repair-dialog contract. Use a small placeholder-inheritance fixture for early LibreOffice inspection.

**Verification:** `cargo test -p peitho-core --test pptx_package pptx_master_parts_prevent_151_regressions -- --exact`.

### 4. Vendor ECMA-376 schemas and enforce offline XSD validation

**Dependencies:** 3.

**Goal:** Validate every generated XML part, including OPC infrastructure, before adding complex shapes.

**Files:** `crates/peitho-core/tests/ooxml-xsd/` (complete unmodified upstream schema trees), `crates/peitho-core/tests/ooxml-xsd/README.md`, `crates/peitho-core/tests/ooxml-xsd/LICENSE-ECMA.txt`, `crates/peitho-core/tests/ooxml-xsd/LICENSE-W3C.txt`, `crates/peitho-core/tests/ooxml-xsd/SHA256SUMS`, `crates/peitho-core/tests/ooxml-xsd/catalog.xml`, `crates/peitho-core/tests/ooxml-xsd/validate-presentation.xsd`, `crates/peitho-core/tests/pptx_xsd.rs`, `crates/peitho-core/tests/support/pptx_package.rs`, `.github/workflows/ci.yml`.

**Test:** `pptx_xsd_validates_minimal_package_and_rejects_wrong_order` validates the Task 3 package and deliberately swaps required child order. Sketch: `validate_all_xml(&minimal_package()).unwrap(); assert!(validate_all_xml(&wrong_order_package()).unwrap_err().contains("presentation.xml"));`.

**Implementation:** Obtain PresentationML, DrawingML, shared types, and their full import closure from `OfficeOpenXML-XMLSchema-Transitional.zip` inside the official [ECMA-376 Part 4, fifth edition, December 2016 archive](https://ecma-international.org/wp-content/uploads/ECMA-376-4_5th_edition_december_2016.zip). Obtain OPC content-type and relationship schemas from the official [Part 2, fifth edition, December 2021 archive](https://ecma-international.org/wp-content/uploads/ECMA-376-2_5th_edition_december_2021.zip). Record archive URLs, upstream member paths, and archive/file SHA-256 values in the vendor manifest; preserve upstream bytes and notices under [Ecma's text copyright license, version 1](https://www.ecma-international.org/wp-content/uploads/Ecma_text_copyright_policy_version_1.pdf), separately from Peitho's MIT license. Preserve the W3C notice on the vendored XML-namespace schema. Use local catalogs and a separate validation driver for imports lacking `schemaLocation`; do not patch standard schemas or weaken validation. Dispatch each XML root namespace to its schema and reject unrecognized generated parts. Run `xmllint --nonet --noout --schema` on every extracted XML/relationship part and report its ZIP path plus stderr. Install `libxml2-utils` in both CI jobs that execute workspace tests (`test`, `e2e`); missing `xmllint` fails the ordinary test with installation help.

**Verification:** `cargo test -p peitho-core --test pptx_xsd pptx_xsd_validates_minimal_package_and_rejects_wrong_order -- --exact`.

### 5. Define the measurement contract and Rust totality validator

**Dependencies:** 1, 2.

**Goal:** Require one compatible measurement for every IR fragment expected at each public page position.

**Files:** `crates/peitho-core/src/pptx/mod.rs`, `crates/peitho-core/src/pptx/measure.rs`, `bindings/PptxMeasurement.ts`, `bindings/PptxCanvas.ts`, `bindings/MeasuredPage.ts`, `bindings/MeasuredSlot.ts`, `bindings/MeasuredFragment.ts`, `bindings/MeasuredRect.ts`, `bindings/MeasuredBox.ts`, `bindings/BoxStyle.ts`, `bindings/MeasuredContent.ts`, `bindings/MeasuredParagraph.ts`, `bindings/MeasuredRun.ts`, `bindings/ListMarker.ts`, `bindings/MeasuredRow.ts`, `bindings/MeasuredCell.ts`, `bindings/UsedFont.ts`, `bindings/FontSource.ts`.

**Test:** `pptx_totality_rejects_missing_extra_duplicate_and_wrong_kind` checks missing code, unknown slots/IDs, duplicate IDs/pages, reordered pages, wrong content variants, and invalid coordinates. Sketch: `m.pages[0].slots[1].fragments.remove(0); assert_error_context(validate_measurement(&deck, &m), "intro", "body", "body:0");`. A steps case asserts future list items and footnotes are absent until their IR-derived reveal positions.

**Implementation:** Define the spec's serde/ts-rs types, using `kind`-tagged content variants and including table cell runs/fills/borders and row heights, paragraph spacing/list continuation/start values, counted breaks, hyperlinks, box decoration ownership, and page-number geometry. Generate and commit bindings. Derive expected ordered `(key, step)` pages and stable `<slot>:<n>` identities from retained IR; enumerate fragment kinds exhaustively. Reuse the existing list-item walker and `FootnoteEntry::reveal_step` for partial visibility. Final mode expects all content without applying stepped emphasis. Validate finite coordinates, canvas dimensions, slot membership, content kind, usable payloads, and exactly matching fragment sets; never collect into a map that overwrites duplicates. Return a validated measurement view consumed by later builders, with slide key, slot, fragment, and source line in errors.

**Verification:** `cargo test -p peitho-core pptx_totality_rejects_missing_extra_duplicate_and_wrong_kind`; `git diff --exit-code bindings/` after committing generated bindings.

### 6. Measure editable content in TypeScript and add the bundle gate

**Dependencies:** 5.

**Goal:** Produce the typed geometry/style payload without choosing which IR content exists.

**Files:** `packages/peitho-present/src/pptxMeasure.ts`, `packages/peitho-present/test/pptxMeasure.test.ts`, `packages/peitho-present/esbuild.config.mjs`, `packages/peitho-present/dist/pptx-measure.js`, `CLAUDE.md`, `.github/workflows/ci.yml`.

**Test:** `pptx measurement preserves fragment identity and editable runs` covers paragraphs, nested/continued numbered lists, footnotes, blockquotes, code titles, blank code lines, repeated hard breaks, tables, pictures, and raster markers. Sketch: `expect(code.content.kind).toBe("Text"); expect(codeRuns.map(r => r.color)).toContain("#ff0000"); expect(table.content.rows[0].cells[0].paragraphs[0].runs[0].text).toBe("A");`. Mock DOM geometry only in unit tests.

**Implementation:** Import generated bindings; group annotated DOM roots by fragment ID within each page, excluding only the shared reveal-hidden state. Walk text nodes once, preserving whitespace, run properties, inherited decorations, effective opacity, hyperlinks, measured spacing, and syntax-span colors. Measure table columns, rows, cell fills and solid borders; report `Raster` without image data. Unexpected CSS-hidden expected content must surface through Rust's missing/invalid measurement error. Track first computed font families used by editable runs; classify loaded `@font-face` families as `Deck`. Await `document.fonts.ready` and image load/error events, fail broken images, and expose explicit ready/error state plus a JSON-returning measurement entry point. Build a sourcemap-free IIFE to committed `dist/pptx-measure.js`. Add `git diff --exit-code packages/peitho-present/dist/pptx-measure.js` to CLAUDE.md Gates and `git diff --exit-code dist/pptx-measure.js` to CI's `node` job, immediately after the build.

**Verification:** `(cd packages/peitho-present && npm run build && npm test -- test/pptxMeasure.test.ts && npm run typecheck)`; `git diff --exit-code packages/peitho-present/dist/pptx-measure.js` after committing the bundle.

### 7. Render the private measurement document and reuse reveal expansion

**Dependencies:** 1, 6.

**Goal:** Add fragment annotations only to the measurement projection and measure the same reveal states as PDF.

**Files:** `crates/peitho-core/src/render.rs`, `crates/peitho-core/src/lib.rs`, `packages/peitho-present/src/pdfStepPages.ts`, `packages/peitho-present/test/pdfStepPages.test.ts`, `packages/peitho-present/dist/viewer.js`, `CLAUDE.md`.

**Test:** `pptx_measure_document_is_private_and_reuses_public_steps` checks stable IDs across inline headings, joined lists, code groups, footnotes, and raster fragments. Sketch: `assert!(measure.contains("data-peitho-frag=\"body:0\"")); assert!(!render_pdf_document(&deck).contains("data-peitho-frag")); assert!(measure.contains("PeithoViewer.expandRevealStepPages("));`. Test absent/explicit final equality, steps order, logical page-number preservation, and resolution independence.

**Implementation:** Add private `MeasureAnnotations::{Off, On}`; only `render_pptx_measure_document` requests `On`. Render the retained IR through existing seams, exposing per-fragment rendering there so the projection needs neither HTML-to-IR recovery nor a second syntax highlighter, and preserving source-to-render boundaries across joined Markdown runs; attach IDs without changing slot selectors, list coalescing, or geometry, grouping multiple roots under one identity. Keep ordinary slide HTML unchanged. Use logical aspect-ratio pixels, language, theme CSS, and shared assets; omit notes, edit metadata, shell, and PDF flattening. Reuse `viewer.js` backlog/parsed-slide announcement and `expandRevealStepPages`/`stepState.ts` without rerunning scripts. Stamp each clone's step position in the shared expander; preserve PDF behavior/canvas-copy tests and rebuild its bundle. Embed `dist/pptx-measure.js` after expansion. Install error/unhandled-rejection listeners before layout scripts; publish `data-peitho-pptx-ready` only after announcement, expansion, fonts, and images, and never overwrite `data-peitho-pptx-error`. Propagate initialization errors. In this PR update CLAUDE.md's two-path `public_reveal` bullet with `DeckFrontmatter → DeckSettings → render_pptx_measure_document` and the exhaustive three-consumer rule.

**Verification:** `cargo test -p peitho-core pptx_measure_document_is_private_and_reuses_public_steps`; `(cd packages/peitho-present && npm test -- test/pdfStepPages.test.ts test/stepState.test.ts test/viewer.test.ts)`; `cargo test -p peitho --test export_pdf -- --ignored --test-threads=1`.

### 8. Reject measurement annotation contamination at publish

**Dependencies:** 7.

**Goal:** Prevent measurement-only fragment identity from reaching published HTML.

**Files:** `crates/peitho-core/src/render.rs`, `crates/peitho/src/main.rs`, `crates/peitho/tests/publish.rs`.

**Test:** `publish_rejects_measure_fragment_attributes` checks real attributes on slides, nested extra HTML, uppercase HTML extensions, and linked directories; escaped code examples and script strings remain valid. Sketch: `assert_publish_rejects_preview_edit_annotation("data-peitho-frag", "body:0"); assert_eq!(find_edit_annotation("&lt;p data-peitho-frag='body:0'&gt;").unwrap(), None);`.

**Implementation:** Extend the closed `EditAnnotationHit` enum and `find_edit_annotation`'s parsed-HTML handlers with the fragment attribute. Generalize the CLI diagnostic from “preview-only” to “internal” annotations while preserving the existing recursive inspection and first-hit behavior. Keep checks for source attributes and edit comments.

**Verification:** `cargo test -p peitho --test publish`; `cargo test -p peitho-core find_edit_annotation`.

### 9. Extend shared CDP evaluation and clipped PNG capture

**Dependencies:** None.

**Goal:** Support measurement JSON and arbitrary clips at device scale factor 2 without changing PDF/OG semantics.

**Files:** `crates/peitho/src/cdp.rs`.

**Test:** `pptx_cdp_evaluation_and_clips_are_strict` uses a fake WebSocket peer to assert `returnByValue`, awaited promises, fractional/off-viewport clip coordinates, PNG decoding, and `deviceScaleFactor: 2`. Sketch: `assert_eq!(request["params"]["deviceScaleFactor"], 2); assert_eq!(clip["x"], 17.5); assert!(evaluate_exception().is_err());`. Cover missing values, invalid base64, empty captures, readiness timeout, and transient navigation contexts.

**Implementation:** Add typed JSON-returning `Runtime.evaluate` with `returnByValue`/`awaitPromise`, configurable `Emulation.setDeviceMetricsOverride`, and clipped `Page.captureScreenshot` with `captureBeyondViewport`. Route existing status evaluation and OG capture through these primitives, retaining OG's scale factor 1, so the new methods are used in production immediately. Reuse response correlation, unbounded frames, deadlines, and the narrow navigation-context retry policy. Keep the shared process lifecycle; the PPTX-specific label joins it when the CLI caller lands.

**Verification:** `cargo test -p peitho pptx_cdp_evaluation_and_clips_are_strict`; `cargo test -p peitho cdp::tests`; `cargo test -p peitho --test export_html -- --ignored --test-threads=1`.

### 10. Implement the background capture hide rule

**Dependencies:** 6.

**Goal:** Preserve HTML decoration exactly once while removing content recreated by editable shapes.

**Files:** `packages/peitho-present/src/pptxMeasure.ts`, `packages/peitho-present/test/pptxMeasure.test.ts`, `packages/peitho-present/dist/pptx-measure.js`.

**Test:** `pptx background pass hides content according to decoration ownership` checks solid code boxes, tables, pictures, raster cards, gradient/shadow/image-backed boxes, placeholder text, and static layout text. Sketch: `expect(mask(solidCode).wholeElement).toBe(true); expect(mask(shadowCard).wholeElement).toBe(false); expect(restoredHtml).toBe(originalHtml);`.

**Implementation:** Classify decoration by the properties each output shape can reproduce: solid fill, solid uniform border, uniform radius; table decoration uses supported cell properties. Hide whole shape elements only when their decoration transfers. Otherwise hide their content while retaining decoration, including code-line/range highlights that cannot transfer to a fragment's single shape. For placeholder text clear color, text shadow, text stroke, decoration color, and list markers without changing dimensions; preserve slot boxes, pseudo-element ornaments, and layout-static text. Provide page-scoped enter/restore operations and a raster-content isolation operation, restoring original attributes/styles even after capture failure. Ensure a raster whose decoration stays in the background does not bake the same decoration into its picture.

**Verification:** `(cd packages/peitho-present && npm run build && npm test -- test/pptxMeasure.test.ts && npm run typecheck)`.

### 11. Plan background/raster captures and export diagnostics

**Dependencies:** 7, 9, 10.

**Goal:** Define a complete capture transaction and its raster notes/font warnings before wiring the CLI.

**Files:** `crates/peitho-core/src/pptx/mod.rs`, `crates/peitho-core/src/pptx/measure.rs`.

**Test:** `pptx_capture_plan_accounts_for_backgrounds_rasters_and_diagnostics` checks ordered capture requirements, returned PNG accounting, and deduplication. Sketch: `assert_eq!(plan.raster_ids(), expected_ids); assert_eq!(report.font_warnings, ["Deck Sans"]); assert_eq!(report.raster_notes.len(), 3);`. Missing/extra captured images fail with page/fragment context.

**Implementation:** From validated IR/measurement, produce an ordered, CDP-independent plan: isolate and capture each `Math`, `EmbedCard`, and `GenericEmbedCard` by `(key, step, fragment ID)`, restore its content, enter the background pass, capture each page, then restore masks. Define typed PNG maps, hash bytes, and validate capture coverage before layout derivation. Produce structured diagnostics for one `note:` per raster occurrence naming kind/key/step/slot/ID and one deduplicated `warning:` per used `Deck` font family about substitution and changed line breaks. Keep this complete pure API in core; Task 17 executes its operations through the already-used CDP primitives. Do not embed fonts.

**Verification:** `cargo test -p peitho-core pptx_capture_plan_accounts_for_backgrounds_rasters_and_diagnostics`.

### 12. Derive used layouts, modal geometry, and background inheritance

**Dependencies:** 3, 4, 5, 11.

**Goal:** Derive layout-only `DesignInput` and separate per-page overrides from Chrome measurements.

**Files:** `crates/peitho-core/src/pptx/layout.rs`, `crates/peitho-core/src/pptx/design.rs`, `crates/peitho-core/src/pptx/mod.rs`, `crates/peitho-core/tests/pptx_package.rs`, `crates/peitho-core/tests/pptx_xsd.rs`.

**Test:** `pptx_layout_modes_inherit_and_override_deterministically` supplies three pages sharing a layout, one keyed rect/background variation, a tied mode, and an unused layout; validate its package with XSDs. Sketch: `assert_eq!(layout.body_rect(), common_rect); assert!(common_page.slot_override("body").is_none()); assert!(keyed_page.slot_override("body").is_some()); assert!(!package.has_layout("unused"));`.

Add `pptx_design_only_package_is_valid`: hand-build `DesignInput` with layout geometry, title/body/picture/number placeholders, background PNGs, theme fonts/colors, and slide size, without a deck or per-slide measurements. Call `pptx::design::build_design` and serialize its package without slide emission. Sketch: `let design = pptx::design::build_design(&input).unwrap(); let bytes = design.package.serialize().unwrap(); assert_eq!(slide_count(&bytes), 0); assert_eq!(notes_slide_count(&bytes), 0); assert_package_structure(&bytes).unwrap(); validate_all_xml(&bytes).unwrap();`. Assert the design layouts, placeholders, backgrounds, theme, and masters are present.

**Implementation:** Group pages by retained layout identity. Canonicalize px rectangles at the EMU boundary (`px × 9525`); select modes for slots and enabled page-number geometry with first deck-page occurrence breaking ties. Select each layout's background by exact PNG-byte hash frequency with the same tie rule. Keep only used layouts and preserve HTML slot declaration order in `DesignInput`, alongside slide size, derived theme fonts/colors, and page-number placeholder enablement. Return typed per-page geometry/background overrides only for differences, separately from `DesignInput`. Derivation emits no package parts; `pptx::design::build_design` alone registers masters/layouts/backgrounds and returns `DesignParts`. Slide emission consumes its handles and applies the per-page overrides.

**Verification:** `cargo test -p peitho-core pptx_layout_modes_inherit_and_override_deterministically`; `cargo test -p peitho-core --test pptx_xsd pptx_design_only_package_is_valid -- --exact`.

### 13. Emit editable placeholder text and measured text styles

**Dependencies:** 4, 5, 12.

**Goal:** Keep normal slot content editable and inherit geometry whenever it matches the layout.

**Files:** `crates/peitho-core/src/pptx/slide.rs`, `crates/peitho-core/src/pptx/mod.rs`, `crates/peitho-core/tests/pptx_xsd.rs`.

**Test:** `pptx_placeholder_text_preserves_runs_and_inheritance` checks title/body placeholders, code colors, code titles, list starts/continuations, blockquotes, and footnotes. Sketch: `assert_xpath(slide, "p:cSld/p:spTree/p:sp/p:nvSpPr/p:nvPr/p:ph[@type='body']"); assert!(!matching_placeholder_has_xfrm(slide)); assert_run_size(slide, 32.0 * 75.0);`. Validate the generated package against XSDs.

**Implementation:** Add slides using `LayoutHandle`s and `PlaceholderHandle`s from `DesignParts`, leaving its design parts unchanged. Write ordered `a:p`/`a:r` content with measured alignment, list level/marker/continuation, paragraph gaps, line heights, counted `a:br`, bold/italic/underline/strike, alpha/color, and non-empty Latin/East Asian font names. Use explicit `a:noAutofit`, measured insets, and preserved whitespace; never `a:normAutofit`. Emit a placeholder reference on each text-bearing slot, omit `a:xfrm` for matching geometry, and override it for keyed/content-sized differences. Transfer native code-box decoration to shape properties; leave baked decoration in its background.

**Verification:** `cargo test -p peitho-core pptx_placeholder_text_preserves_runs_and_inheritance`; `cargo test -p peitho-core --test pptx_xsd`.

### 14. Split mixed slots and emit native tables and pictures

**Dependencies:** 13.

**Goal:** Preserve source order and positions across text/table/raster boundaries.

**Files:** `crates/peitho-core/src/pptx/slide.rs`, `crates/peitho-core/src/pptx/measure.rs`, `crates/peitho-core/tests/pptx_xsd.rs`.

**Test:** `pptx_mixed_slot_keeps_every_group_and_editable_table` builds text → table → text → raster → text. Sketch: `assert_eq!(shape_kinds(slide), ["placeholder", "table", "textbox", "picture", "textbox"]); assert_table_cell_text(slide, 0, 0, "A");`. Assert every rect and source-fragment accounting entry, plus schema validity.

**Implementation:** Partition each validated mixed slot into contiguous text groups, tables, and raster fragments (`Math`, `EmbedCard`, `GenericEmbedCard`). Keep the first text group in its slot placeholder using the `PlaceholderHandle` from `DesignParts`, with a group-rect transform; later groups become ordinary text boxes. Emit tables as `p:graphicFrame` containing `a:graphic/a:graphicData/a:tbl` with measured widths/heights, editable cell runs, solid fills/borders. Emit rasters as `p:pic` with package-owned media relationships and measured transforms. Markdown images reach PPTX only through `image` slots as `ph type="pic"` picture placeholders, using their `PlaceholderHandle` from `DesignParts` and IR alt text; inherit matching geometry and override transforms only when it differs. Add only slide shapes/media, reusing existing layout and placeholder handles. Resolve picture sources only through resolved build assets; unknown sources fail. Preserve every existing slot contract for every output. No surplus fragment is merged into a last placeholder and no unknown variant is skipped.

**Verification:** `cargo test -p peitho-core pptx_mixed_slot_keeps_every_group_and_editable_table`; `cargo test -p peitho-core --test pptx_xsd`.

### 15. Add hyperlinks, slide-number fields, and speaker notes

**Dependencies:** 14.

**Goal:** Preserve navigation, logical page numbering, and editable hand-off notes.

**Files:** `crates/peitho-core/src/pptx/slide.rs`, `crates/peitho-core/src/pptx/package.rs`, `crates/peitho-core/tests/pptx_xsd.rs`.

**Test:** `pptx_links_numbers_and_notes_are_wired` checks external hyperlink targets, hidden page numbers, current/total text, and notes on reveal copies. Sketch: `assert_external_hlink(slide, "https://example.com/"); assert_xpath(slide, "//a:fld[@type='slidenum']"); assert_eq!(notes_text(step_copy), original_note);`.

**Implementation:** Emit `a:hlinkClick` with package-allocated external relationships, including links in table cells. Use measured page-number pseudo-content and the `sldNum` `PlaceholderHandle` already supplied by `DesignParts` to emit the slide field with a deterministic field ID, logical cached number, and literal total suffix when configured. Preserve the original logical number and total across step copies; test LibreOffice's treatment explicitly in visual tests. Emit plaintext notes with escaped text and blank paragraphs, body `idx="1"` matching the notes master, and relationships to both slide and the notes-master handle from `DesignParts`. Add only slide content, notes slides, and their media; layout placeholders and the notes master were registered by `pptx::design::build_design`, including when notes slides are absent. Notes never enter the measurement HTML, PDF, or distribution.

**Verification:** `cargo test -p peitho-core pptx_links_numbers_and_notes_are_wired`; `cargo test -p peitho-core --test pptx_xsd`.

### 16. Assemble the total core builder

**Dependencies:** 4, 5, 11, 12, 14, 15.

**Goal:** Compose the standalone design half with a total Rust IR walk to PPTX bytes.

**Files:** `crates/peitho-core/src/pptx/mod.rs`, `crates/peitho-core/src/pptx/measure.rs`, `crates/peitho-core/tests/pptx_package.rs`, `crates/peitho-core/tests/pptx_xsd.rs`.

**Test:** `pptx_build_is_total_and_repeatable` builds a mixed two-layout deck twice, then removes a measurement and a raster capture independently. Sketch: `assert_eq!(build(&deck, &m, &images).unwrap(), build(&deck, &m, &images).unwrap()); assert!(build(&deck, &missing_code, &images).is_err()); assert!(build(&deck, &m, &missing_raster).is_err());`.

**Implementation:** Implement `pptx::build(&Deck<Rendered>, &PptxMeasurement, images) -> Result<Vec<u8>>`: validate page/fragment coverage and capture keys, derive `DesignInput` and separate per-page overrides, then call `pptx::design::build_design(&input)` once. Pass its `DesignParts` and the overrides to slide emission, walking IR slots/fragments to add only slides, notes slides, and their media through the returned layout/placeholder/notes-master handles; serialize the same `Package`. Require every expected fragment to be consumed exactly once by the shape plan, including fragments coalesced into one text placeholder; reject unused measurements/captures and missing media. Keep image loading/capture in the CLI and package generation pure. Run structural and XSD checks over the resulting rich package in tests.

**Verification:** `cargo test -p peitho-core pptx_build_is_total_and_repeatable`; `cargo test -p peitho-core --test pptx_package --test pptx_xsd`.

### 17. Expose `peitho export pptx` with existing output rules

**Dependencies:** 8, 16.

**Goal:** Deliver the complete public export command with PDF-consistent errors and file protection.

**Files:** `crates/peitho/src/main.rs`, `crates/peitho/src/output_root.rs`, `crates/peitho/tests/export_pptx.rs`, `crates/peitho/tests/cli_help.rs`, `crates/peitho/Cargo.toml`, `Cargo.lock`.

**Test:** `export_pptx_validates_output_before_starting_chrome` exercises default input/output, `-o`, source/include/CSS/image/font overlap, symlink aliases, shallow asset directories, and recursive font roots with a fake Chrome sentinel. Sketch: `assert_export_refused("deck.md"); assert!(!chrome_started()); assert_eq!(read_source(), original_source);`. Add `export_pptx_cli_contract` for parsing/help/default placement, and ignored `export_pptx_minimal_smoke` to verify real Chrome produces editable text and placeholder references.

**Implementation:** Add `ExportCommand::Pptx`, `export_pptx`, and `CdpExportKind::Pptx` labels/help, using `build_artifacts`/`BuildTarget::Public`. Default to `input.with_extension("pptx")`; construct `OutputFile` before workspace emission or Chrome launch. Emit shared assets and `pptx-measure.html`. Use the existing CDP lifecycle (`--remote-debugging-port=0`, no virtual time/print flag), set logical canvas metrics with `deviceScaleFactor: 2`, navigate, poll ready/error, obtain JSON, and validate totality before capture. Translate local rects to document clips, accounting for scroll/fractional edges; restore masks on errors and recheck page-error state between passes. Load referenced picture bytes only from resolved assets. Print diagnostics, build, then write. Add ZIP/XML read-back dev dependencies. Preserve output-file overlap rules for input equality, recursive fonts, and shallow asset roots. Update `OutputFile` documentation. Match PDF errors, retained-workspace help, and best-effort shutdown; report emitted page count. Test public filtering with skipped slides retained.

**Verification:** `cargo test -p peitho --test export_pptx`; `cargo test -p peitho --test cli_help --test export_pdf --test export_html`; `cargo test -p peitho --test export_pptx export_pptx_minimal_smoke -- --ignored --exact --test-threads=1`.

### 18. Exercise the fixture matrix through Chrome, structure, and XSDs

**Dependencies:** 17.

**Goal:** Test real browser geometry and every generated XML part across the design's feature matrix.

**Files:** `crates/peitho/tests/export_pptx.rs`, `crates/peitho/tests/util/mod.rs`, `crates/peitho-core/tests/support/pptx_package.rs`, `crates/peitho-core/tests/support/pptx_xsd.rs`, `crates/peitho-core/tests/pptx_xsd.rs`, `crates/peitho/tests/fixtures/pptx/notes.md`, `crates/peitho/tests/fixtures/pptx/mixed.md`, `crates/peitho/tests/fixtures/pptx/cards.md`, `crates/peitho/tests/fixtures/pptx/layout.html`, `crates/peitho/tests/fixtures/pptx/theme.css`.

**Test:** Ignored `export_pptx_fixture_matrix` exports `examples/minimal/deck.md`, `examples/two-column/deck.md`, `examples/code-emphasis/deck.md`, `examples/math/deck.md`, `examples/image-showcase/deck.md`, `examples/footnotes/deck.md`, `examples/incremental-reveal/deck.md` in final and steps modes, and the notes/mixed/cards fixtures. Sketch: `assert_eq!(pptx_pages, expected_public_pages); assert_package_structure(&bytes).unwrap(); validate_all_xml(&bytes).unwrap();`.

**Implementation:** Share read-back/schema helpers without production exposure; pass the vendor schema root explicitly. Use throwaway deck copies for frontmatter overrides. Seed card caches with existing X/generic response and thumbnail fixtures plus cache-key helpers, avoiding network. Test delayed fonts/images, 2× clip pixel dimensions, off-viewport pages, annotation geometry neutrality, background masking/restoration, modal inheritance/overrides, raster notes, and font-warning deduplication. Add `export_pptx_page_errors_never_write_output` for script exceptions, broken assets, readiness timeout, and deliberately removed fragment nodes. Assert failure preserves an existing output. An explicit `PPTX_ARTIFACT_DIR` saves named fixture PPTXs for manual review; ordinary runs use temporary directories. The current Linux `e2e` command automatically runs these ignored tests and must fail if configured Chrome is absent.

**Verification:** `cargo test -p peitho --test export_pptx -- --ignored --test-threads=1`; `cargo test -p peitho --test export_pdf -- --ignored --test-threads=1`.

### 19. Add LibreOffice fidelity and golden regression E2E to Linux CI

**Dependencies:** 18.

**Goal:** Detect rendering failures that structural/schema checks cannot see.

**Files:** `crates/peitho/tests/export_pptx.rs`, `crates/peitho/tests/util/mod.rs`, `crates/peitho/tests/fixtures/pptx/visual-thresholds.json`, `crates/peitho/tests/goldens/pptx/` (one committed PNG per emitted fixture page), `.github/workflows/ci.yml`.

**Test:** Ignored `pptx_visual_fidelity_and_regression` converts every fixture PPTX with LibreOffice, rasterizes both its PDF and the matching Chrome `export pdf` output with Poppler, and compares corresponding pages. Sketch: `assert_eq!(lo_pages.len(), chrome_pages.len()); assert!(phash_distance(lo, chrome) <= fidelity_limit); assert!(phash_distance(lo, golden) <= regression_limit);`. A blanked or displaced-content negative control must fail even when backgrounds match.

**Implementation:** Extend the existing Linux `e2e` job to install `libreoffice-impress`, `poppler-utils`, `fonts-noto-core`, `fonts-noto-cjk`, and `libxml2-utils`; refresh font caches and log Chrome/LibreOffice/font versions. Use isolated LibreOffice user profiles and bounded process timeouts. Run `soffice --headless --convert-to pdf`, then `pdftoppm -png` at equal dimensions. Compare loose fidelity and tight committed-golden perceptual hashes; calibrate and commit numeric limits per fixture in `visual-thresholds.json`, including foreground-region checks against blank-slide false positives. Explicitly cover inherited placeholders, keyed transforms/backgrounds, CJK fonts, table borders, emphasis, and step-copy numbering. `UPDATE_GOLDEN=1` deliberately regenerates goldens; CI never updates them. Upload actual/reference/diff images and command logs on failure. Missing `soffice` or Poppler under `CI` is a hard failure, including executable probe failures; local absence is reported as an explicit skip only outside CI. The job continues to run the existing ignored PDF tests.

**Verification:** `CI=1 cargo test -p peitho --test export_pptx pptx_visual_fidelity_and_regression -- --ignored --exact --test-threads=1`; `CI=1 cargo test --workspace -- --ignored --test-threads=1`. Golden regeneration: `UPDATE_GOLDEN=1 cargo test -p peitho --test export_pptx pptx_visual_fidelity_and_regression -- --ignored --exact --test-threads=1`.

### 20. Document the hand-off contract and exporter invariants

**Dependencies:** 17, 19.

**Goal:** Explain editable content, capture limits, and operational requirements in the user-facing and embedded guides.

**Files:** `README.md`, `site/content/guide/cli.md`, `site/content/guide/frontmatter.md`, `site/content/guide/layouts.md`, `CLAUDE.md`, `crates/peitho/tests/docs.rs`.

**Test:** `docs_cli_describes_editable_pptx_export` verifies the embedded CLI guide includes the command, font warning, raster notes, and `public_reveal` behavior. Sketch: `cmd.args(["docs", "cli"]).assert().success().stdout(contains("peitho export pptx")).stdout(contains("font substitution"));`.

**Implementation:** Document default/explicit output, Chrome requirement, editable placeholders/tables/pictures, static layout text as background, per-fragment Math/card rasterization and `note:` output, unembedded fonts and substitution, notes included in PPTX but excluded from distribution/PDF, final/steps behavior and repeated edits across copies, and PDF-only `resolution`. Explain `.pptx` import in Keynote without promising direct `.key` output. Add a CLAUDE.md invariant bullet for HTML/CSS-only design, retained IR totality, typed package ownership, mandatory XSD/visual checks, and release PowerPoint verification; keep its third `public_reveal` consumer path and new bundle gate consistent with Tasks 6–7. Use existing guide pages so offline topic registration remains unchanged.

**Verification:** `cargo test -p peitho --test docs`; `cargo run -p peitho -- docs cli`; `zola --root site build --output-dir /private/tmp/peitho-pptx-guide`.

### 21. Record the manual macOS PowerPoint acceptance checklist

**Dependencies:** 19, 20.

**Goal:** Confirm actual PowerPoint opens the fixture matrix without repair and supports the intended editing workflow.

**Files:** `docs/testing/editable-pptx-powerpoint.md`.

**Test:** Manual `powerpoint_release_acceptance`: first treat each fixture as unverified, then record application version, OS, fixture hash, and pass/fail for opening without repair, editing placeholders/table cells, replacing pictures, following links, viewing notes, and using “Reset slide.” The reset check covers both inherited geometry and intentional per-slide overrides. Sketch: `open -a "Microsoft PowerPoint" "$fixture"`, then edit/save/reopen and assert retained content and intended placement after reset.

**Implementation:** Write a repeatable checklist required for each release touching the exporter, including both reveal modes, numbers, raster notices, and a machine missing a deck font. Generate the exact fixture PPTXs with the artifact-directory option and record real results; do not pre-fill passes. Resolve repair, editability, or reset failures in the owning exporter PR before accepting the release. Keep LibreOffice results separate because it cannot establish the absence of PowerPoint repair dialogs.

**Verification:** `PPTX_ARTIFACT_DIR=/private/tmp/peitho-pptx-review cargo test -p peitho --test export_pptx export_pptx_fixture_matrix -- --ignored --exact --test-threads=1`; `open -a "Microsoft PowerPoint" /private/tmp/peitho-pptx-review/minimal.pptx`. Complete and save the checklist for every generated fixture, then rerun the common gates.

## Risks and measurements to confirm early

- Deliberately stop at the design seam; `.potx` writing/CLI/content-type switching, CSS-variable → theme-slot mapping, levels 1–9 derivation, and empty-layout measurement remain [future work](../specs/2026-12-02-editable-pptx-export-design.md#future-extension-theme-export-potx).
- Use the Task 3 inheritance fixture before building rich slides: verify LibreOffice honors text/picture placeholder geometry and background inheritance, then check PowerPoint “Reset slide,” especially intentional transform overrides.
- Probe annotation boundaries for joined Markdown lists, multiple inline fragments, and partially revealed footnotes without changing Chrome geometry.
- Measure native-table and text spacing, code emphasis backgrounds, pseudo-element page numbers/list markers, opacity, font fallback classification, and complex decoration isolation. Confirm `sldNum` fields preserve logical numbers across reveal copies in both applications.
- Calibrate hash limits with font-identical Linux renders and deliberate missing-text/shifted-content controls; measure loose fidelity separately from tight regression. Check PNG-byte stability for background mode selection with layout scripts and canvas content.
- Confirm the schema import closure and local driver work with CI's `xmllint` without network, and probe SVG/WebP/GIF picture compatibility before freezing the image fixture goldens.
