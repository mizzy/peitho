# Editable PowerPoint export implementation plan

<!-- constrained-by ../specs/2026-12-02-editable-pptx-export-design.md -->
<!-- constrained-by ../../CLAUDE.md -->

Implement the [approved design](../specs/2026-12-02-editable-pptx-export-design.md): HTML layouts and theme CSS remain the only design source; Chrome supplies measurements and resolved fonts; Rust checks fragment totality; a typed package owns every part and relationship. Structural and XSD checks establish package/schema integrity, Chrome/LibreOffice comparisons check fidelity, and early PowerPoint checks establish no repair dialog. No command is exposed until the complete builder and capture pipeline work.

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

Tasks 3, 13, 14, 15, and 16 require `scripts/pptx-powerpoint-check.sh` on their emitted fixtures, with output pasted in the PR. Codex's sandbox and CI cannot run this check; the implementer on a Mac with PowerPoint must. Shared fixture writers honor `PPTX_ARTIFACT_DIR` from Task 3 onward. Task 21 adds a source-hash attestation so later exporter changes require renewed PowerPoint acceptance before merging.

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

**Test:** `pptx_package_derives_reachable_parts_and_identical_bytes` checks repeatability, insertion-ordered slides, deduplicated media, parsed-URL hyperlinks, and package-wide relationship-ID uniqueness. `pptx_package_serializes_the_design_without_slides` calls `finish()` directly from the build closure and requires the initial layout and its media, with zero slides or notes slides. Mutate valid ZIPs to cover malformed non-media XML, missing content types/targets, orphans, foreign-part `r:*` references, wrong relationship Types, missing/duplicate mandatory relationships, list↔relationship mismatches, out-of-range IDs, a missing slide master, a master with its last layout removed, and a shared slide/notes-master theme. Reject unlisted second slide/notes masters reached through a layout/notes slide, a `.rels` Default changed to `application/xml`, and `_rels/[Content_Types].xml.rels` with a descriptive error rather than a panic. `pptx_package_pins_content_types_and_relationship_types` uses a literal table of exact MIME types and relationship Type URIs, independent of the production enums. Compile-fail doctests reject omitted first-layout writers, media without an owner, escaped handles, and handles from another package, including the supplied first layout.

**Implementation:** Add `zip` with XML compression enabled and dev-only `roxmltree` for read-back assertions. Implement opaque handles sharing a fresh, invariant lifetime brand within `Package::build`, closed part/relationship kinds, and PNG/JPEG/GIF media kinds only; SVG/WebP conversion belongs to Task 14. Require `DesignBodies::new(xml, slide_master_body, first_layout_body, notes_master_body)`, where `xml: DesignXml` holds presentation and theme bodies and the three writers receive their owning `PartWriter`. `Package::build(design, impl for<'p> FnOnce(Package<'p>, MasterHandle<'p>, LayoutHandle<'p>) -> T) -> T` registers the single slide master and its first layout before invoking the closure. Require that layout by type; `finish()` adds no runtime layout check, and `add_layout(master, …)` remains for further layouts. Owner-requiring methods register parts and relationships atomically; shared media attachment registers each owner's relationship. Hyperlink methods take a parsed `url::Url`. Accept one presentation body after the generated ID lists, and a master body split around its generated layout-ID list. The notes master owns a distinct theme part; the presentation relates to the slide master's theme. Derive media/`.rels` content-type `Default`s, XML `Override`s, root relationships, canonical relative targets, package-wide unique relationship IDs, and slide/master/layout IDs; expose no raw part insertion/removal. Fix ZIP timestamps, entry order, permissions, compression, and metadata.

The independent checker imports no exporter code and uses literal contracts. It parses every non-media XML part, including OPC infrastructure. Require each content type and internal target, root reachability, a slide master with at least one layout, unique names/IDs, and no path escapes; external hyperlinks are exempt from target existence. Every part with a slideMaster or notesMaster content type must be the target of the officeDocument part's matching relationship; every notes slide must target that presentation's notes master. Require `application/vnd.openxmlformats-package.relationships+xml` for every `.rels` part and return descriptive errors for sources without content types, including `[Content_Types].xml`. Resolve every namespace-qualified `r:*` attribute and `sldId`/`sldMasterId`/`sldLayoutId`/`notesMasterId` entry in that part's own `.rels`, with its required Type and target kind. Require each part kind's mandatory relationships exactly once, ID-list↔relationship bijections, and schema ID ranges. Require exactly one theme relationship per master, the presentation's slide-master theme relationship, and reject any theme part targeted by both a slide master and the notes master: the measured #151 cause. Treat content-types and relationship files as OPC infrastructure, not orphan document parts.

**Verification:** `cargo test -p peitho-core --test pptx_package`; `cargo test -p peitho-core --doc`.

### 3. Build the standalone presentation design half

**Dependencies:** 2.

**Goal:** Build the design independently of slides and prevent #151 with structural and early PowerPoint checks.

**Files:** `crates/peitho-core/src/pptx/design.rs`, `crates/peitho-core/src/pptx/package.rs`, `crates/peitho-core/src/pptx/master.rs`, `crates/peitho-core/src/pptx/layout.rs`, `crates/peitho-core/src/pptx/mod.rs`, `crates/peitho-core/tests/pptx_package.rs`, `crates/peitho-core/tests/support/pptx_package.rs`, `crates/peitho-core/tests/support/pptx_fixtures.rs`, `scripts/pptx-powerpoint-check.sh`, `scripts/pptx-powerpoint-check.swift`.

**Test:** `pptx_master_parts_prevent_151_regressions` builds minimal slides with and without notes inside the package scope, with one slide on each of the title-first and body-before-title layouts; assert distinct slide/notes-master theme targets and the presentation's relationship to the slide-master theme, then reject a shared-theme mutation. Require exactly body/sldImg/sldNum placeholders on the notes master; mutation tests reject a title placeholder, any type outside hdr/dt/sldImg/body/ftr/sldNum, and a missing type (default obj). Keep populated `titleStyle`/`bodyStyle`/`otherStyle`/`defaultTextStyle` and non-empty typefaces as hygiene, not #151 evidence. Pin title index zero (omit its XML `idx`), non-title indices from one in declaration order, and the slide-number index after all non-title placeholders, including layouts without a title. Assert real `slidenum` fields in layout and notes-master slide-number placeholders, with a fixed valid GUID, child order `rPr`, `pPr`, `t`, and cached text `‹#›`. Assert master background, notes body `idx="1"`, 16:9 size `12192000 × 6858000` EMU, and each used layout text-style level. The structural half of `pptx_design_only_package_is_valid` hand-builds `DesignInput`, calls `pptx::design::build` with a closure that only calls `finish()`, and requires zero slides/notes slides, expected design parts, and a passing structural checker; its XSD half belongs to Task 4.

**Implementation:** Implement `pptx::design::build<T>(&DesignInput, impl for<'p> FnOnce(Package<'p>, DesignParts<'p>) -> Result<T>) -> Result<T>` (the package is passed by value because `finish(self)` consumes it; the closure adds slides, or nothing, and returns the bytes). `DesignInput::new(slide_size, theme, first_layout, remaining_layouts)` requires a first layout and rejects duplicate layout names with `InvalidDesignValue`. All fields are private with read-only accessors. Derive every design body from that one input up front, including the first layout's writer, and pass them through `DesignBodies::new(xml, slide_master_body, first_layout_body, notes_master_body)`. Open `Package::build(design, |mut package, master, first_layout| …)`, include the supplied first layout handle in `DesignParts`, and register only the remaining layouts through `add_layout(master, …)`. Then pass the package plus branded `DesignParts` to the caller's closure. Invariant lifetime-branded handles cannot escape as a returned Package-plus-handles pair; the package has exactly one slide master and at least one layout by construction. `DesignParts<'p>` carries layout handles and layout-scoped placeholder type/idx; the notes master is implicit in `add_notes`, and the package is passed beside it. `DesignInput` contains slide size, theme fonts/colors, used-layout geometry/background PNGs, ordered placeholder definitions, page-number enablement/style, and per-placeholder text styles for levels One through the highest used level: size, color, bold, italic, resolved Latin/East Asian fonts, alignment, exact line spacing, space-before, left margin, first-line indent, and bullet. Emit them as each layout placeholder's `a:lstStyle` (`a:lvlNpPr` with `a:defRPr`). Input contains no slide IR or per-page measurements.

`DesignParts::notes_body_reference_xml()` returns the notes-slide body reference using the same placeholder-type enum and crate index constant as the notes master. Notes fixtures and the later notes emitter use this accessor. `Typeface::new` rejects leading `+` theme-font references and reports the offending value; design fonts must be resolved families.

`TextStyle.line_spacing` uses `LineSpacing` (100..=158400 hundredths of a point, at least 1 pt). `space_before` uses `TextSpacing`, which permits zero. `BulletCharacter` rejects whitespace and control characters. Test these boundaries.

`TextStyles::new(first: TextStyle, deeper: Vec<TextStyle>)` requires level One and accepts at most eight contiguous deeper levels. Its fields are private; read-only accessors expose the first style, deeper styles, and ordered levels. Master/default text styles explicitly cover levels One through the maximum used across all layouts. Test the complete range in `titleStyle`, `bodyStyle`, `otherStyle`, and `defaultTextStyle`; removing the maximum-depth scan must fail the regression test.

`LayoutInput::new(name, background_png: Option<PngBytes>, placeholders, page_number)` validates unique placeholder names (including the synthesized `Slide number` name when page numbering is enabled) and at most one Title, returning `InvalidDesignValue` otherwise. Its fields are private with read-only accessors. `PngBytes::new(bytes)` checks the complete eight-byte PNG signature and retains immutable bytes; it is signature-checked, and decodability is not guaranteed. Test duplicate names, multiple titles, truncated/incorrect PNG signatures, and the text-style depth limit. Keep emitter-based fixtures in `tests/support/pptx_fixtures.rs`; the independent `tests/support/pptx_package.rs` checker imports no exporter code and uses literal contracts only.

Register presentation size, one slide master with its theme, notes master with its own theme, used layouts/placeholders/background media, notes size, `presProps`, `viewProps`, and `tableStyles`, with zero slides or notes slides. Relate the presentation to the slide master's theme. Reserve index zero for the Title placeholder and omit its XML `idx` attribute, using the schema default. Number every other placeholder from one in HTML declaration order, skipping the title; the slide-number placeholder takes the next index. Keep shape order in HTML declaration order; let `Package` derive relationships and ID lists. Populate real master/default text-style levels and required theme format lists; use resolved, non-empty typefaces. Include master background and notes-master body/sldImg/sldNum placeholders, body `idx="1"`; emit no handout master. The layout and notes-master `sldNum` placeholders contain a real `slidenum` field with a fixed valid GUID and cached text `‹#›`; write its children in schema order `a:rPr`, `a:pPr`, `a:t`. Retain a small placeholder-inheritance fixture for LibreOffice inspection: `minimal.pptx` has a slide on each layout, using test-local text shapes referencing the layout type/index and inheriting transforms without `xfrm`.

**Measured repair causes (2026-12-02, PowerPoint for Mac 16.115):** #151's original exporter repairs when the slide master and notes master share a theme; a separate notes-master theme fixes that package. The Task 3 minimal and zero-slide fixtures also repair when the notes master contains a `<p:ph type="title">` placeholder. Removing only that shape makes both files open cleanly; removing properties parts, `defaultTextStyle`, layout shapes, or layout backgrounds does not help. Emit body/sldImg/sldNum only and enforce the notes-master placeholder allowlist independently.

Add the shell script and small Swift helper using the on-screen window list from `CGWindowListCopyWindowInfo`, filtered by PowerPoint PID: a window named after the file means opened, a nameless window means repair, and a bounded timeout fails. Quit PowerPoint by PID between files, including after a repair result. Screen Recording permission for the terminal app is required; check `CGPreflightScreenCaptureAccess()` at startup and exit 2 with permission guidance when it is absent. Neither Accessibility nor AppleScript automation permission is needed. Require an opened window to remain stable for three seconds, and a repair window for one second. An unreadable file reports `unreadable`. Once launching is refused (an external PowerPoint instance appears, an owned instance cannot quit, or a launch fails or times out), all remaining files report `skipped`. Every state other than `opened` fails; `repair` versus `timeout` is best-effort labelling. A launch timeout warns that a PowerPoint instance may still be running. Save minimal and zero-slide design fixtures through `PPTX_ARTIFACT_DIR`.

**Verification:** `cargo test -p peitho-core --test pptx_package`. Acceptance requires both the minimal package and zero-slide design package to open in PowerPoint for Mac with no repair dialog via the script, with output pasted in the PR. Codex/CI cannot run it; the implementer on a Mac must.

### 4. Vendor ECMA-376 schemas and enforce offline XSD validation

**Dependencies:** 2, 3.

**Goal:** Validate generated XML, including OPC infrastructure and the zero-slide design, with one byte-pinned constant exception.

**Files:** `crates/peitho-core/tests/ooxml-xsd/` (complete unmodified upstream schema trees), `crates/peitho-core/tests/ooxml-xsd/README.md`, `crates/peitho-core/tests/ooxml-xsd/LICENSE-ECMA.txt`, `crates/peitho-core/tests/ooxml-xsd/SHA256SUMS`, `crates/peitho-core/tests/ooxml-xsd/.gitattributes`, `crates/peitho-core/tests/ooxml-xsd/catalog.xml`, `crates/peitho-core/tests/pptx_xsd.rs`, `crates/peitho-core/tests/support/pptx_package.rs`, `.github/workflows/ci.yml`.

**Test:** `pptx_xsd_validates_minimal_package_and_rejects_wrong_order` validates Task 3's minimal package and rejects swapped required child order. The XSD half of `pptx_design_only_package_is_valid` validates Task 3's shared zero-slide design fixture here. `pptx_core_properties_are_literal` requires both fixtures to pass the checker and a one-character change to `docProps/core.xml` to fail with its ZIP path. Also reject WordprocessingML roots, collect parse/namespace/XSD failures together, and check the schema checksum inventory while ignoring OS/editor metadata. A copied schema tree with an imported schema removed must fail with its import warning even when xmllint exits 0.

**Implementation:** Obtain PresentationML, DrawingML, shared types, and their full import closure from `OfficeOpenXML-XMLSchema-Transitional.zip` inside the official [ECMA-376 Part 4, fifth edition, December 2016 archive](https://ecma-international.org/wp-content/uploads/ECMA-376-4_5th_edition_december_2016.zip). Obtain OPC content-type and relationship schemas from the official [Part 2, fifth edition, December 2021 archive](https://ecma-international.org/wp-content/uploads/ECMA-376-2_5th_edition_december_2021.zip). Record archive URLs, upstream member paths, and archive SHA-256 values in the README; per-file hashes live only in `SHA256SUMS`, scoped to `transitional/*.xsd` and `opc/*.xsd`. Preserve upstream bytes and notices under [Ecma's text copyright license, version 1](https://www.ecma-international.org/wp-content/uploads/Ecma_text_copyright_policy_version_1.pdf), separately from Peitho's MIT license. Disable newline conversion for the whole vendor directory with `* -text`, and mark `*.xsd` as vendored. The schemas are test data under Ecma's license, separate from Peitho's MIT license; peitho-core is not published.

Dispatch PresentationML and DrawingML main roots directly to `transitional/pml.xsd`. Its import closure needs no location-less import, so no validation driver is used. Validation stays offline because of `--nonet` plus local relative schemaLocations in hash-pinned files. Point `XML_CATALOG_FILES` at an empty local OASIS catalog that only displaces the system catalog so a missing local file can never be resolved from the machine; do not patch standard schemas or weaken validation. Dispatch the extended-properties and OPC roots to their matching schemas; reject unrecognized roots, including WordprocessingML. Run `xmllint --nonet --noout --schema` on extracted XML/relationship parts. A part passes only if xmllint exits 0 and stderr is exactly `<extracted path> validates\n`; any other stderr is a recorded failure showing the complete stderr. Accept `docProps/core.xml` only when its bytes equal the literal owned by the independent checker; otherwise record a failure naming the path. Do not vendor the three Dublin Core schemas. Collect parse, namespace, literal, and schema failures so one run reports every bad part, with ZIP paths and xmllint stderr. Install `libxml2-utils` in both CI jobs that execute workspace tests (`test`, `e2e`); missing `xmllint` fails with installation help.

**Verification:** `cargo test -p peitho-core --test pptx_xsd`; `cargo test -p peitho-core pptx_core_properties_are_literal`.

### 5. Define the measurement contract and Rust totality validator

**Dependencies:** 1, 2.

**Goal:** Require one compatible measurement for every IR fragment expected at each public page position.

**Files:** `crates/peitho-core/src/pptx/mod.rs`, `crates/peitho-core/src/pptx/measure.rs`, `bindings/PptxMeasurement.ts`, `bindings/PptxCanvas.ts`, `bindings/MeasuredPage.ts`, `bindings/MeasuredSlot.ts`, `bindings/MeasuredFragment.ts`, `bindings/Rect.ts`, `bindings/BoxStyle.ts`, `bindings/MeasuredContent.ts`, `bindings/MeasuredParagraph.ts`, `bindings/MeasuredRun.ts`, `bindings/BaselineShift.ts`, `bindings/ListMarker.ts`, `bindings/MeasuredRow.ts`, `bindings/MeasuredCell.ts`, `bindings/MeasuredPadding.ts`, `bindings/MeasuredDecoration.ts`, `bindings/MeasuredPageNumber.ts`, `bindings/FontResolution.ts`, `bindings/ResolvedFont.ts`.

**Test:** `pptx_totality_rejects_missing_extra_duplicate_and_wrong_kind` checks missing code, unknown slots/IDs, duplicate IDs/pages, reordered pages, wrong content variants, and invalid coordinates. Sketch: `m.pages[0].slots[1].fragments.remove(0); assert_error_context(validate_measurement(&deck, &m), "intro", "body", "body:0");`. A steps case asserts future list items and footnotes are absent until their IR-derived reveal positions.

**Implementation:** Define serde/ts-rs types with exactly this spec contract, using `kind`-tagged content variants:

```text
PptxMeasurement { canvas: {w,h}, pages: Vec<MeasuredPage>, fonts: Vec<FontResolution> }
MeasuredPage    { key, step, slots: Vec<MeasuredSlot>, pageNumber: Option<MeasuredPageNumber> }
MeasuredSlot    { name, frame: Rect, fragments: Vec<MeasuredFragment> }
MeasuredFragment{ id, rect, box: BoxStyle, content: MeasuredContent, decorations: Vec<MeasuredDecoration> }
MeasuredContent = Text { paragraphs } | Table { columns, rows } | Picture { src } | Raster
MeasuredParagraph { align, level, list: Option<ListMarker>, spaceBeforePx, linePitchPx, runs }
MeasuredRun     { text, fontFamily (CSS computed list), sizePx, color, bold, italic, underline, strike,
                  letterSpacingPx, baselineShift: None | Super | Sub, highlight: Option<Color>,
                  href: Option<String>, breakBefore }
MeasuredCell    { rect, padding: {l,t,r,b}, fill, borders, paragraphs }
MeasuredDecoration { rect, fill: Option<Color>, border }   // in-content solid boxes: blockquote bar, emphasized code line band
MeasuredPageNumber { rect, text, style: run style }          // from the slide root's ::before/::after
FontResolution  { cssFamily, latin: ResolvedFont, eastAsian: Option<ResolvedFont> }
ResolvedFont    { family, custom: bool }   // what Chrome actually drew with; custom = loaded via @font-face
```

Keep table row heights, list continuation/start values, counted breaks, and box-decoration ownership in their supporting types. No vertical-anchor field: measured `y` already includes vertical alignment; text shapes are top-anchored with zero insets and no autofit. `linePitchPx` is exact consecutive-line-box spacing. Generate and commit bindings. Derive expected ordered `(key, step)` pages and stable `<slot>:<n>` identities from retained IR; enumerate fragment kinds exhaustively. Reuse the existing list-item walker and `FootnoteEntry::reveal_step` for partial visibility. Final mode expects all content without applying stepped emphasis. Validate finite coordinates, canvas dimensions, slot membership, content kind, usable payloads, and exactly matching fragment sets; never collect into a map that overwrites duplicates. Return a validated measurement view consumed by later builders, with slide key, slot, fragment, and source line in errors.

**Verification:** `cargo test -p peitho-core pptx_totality_rejects_missing_extra_duplicate_and_wrong_kind`; `git diff --exit-code bindings/` after committing generated bindings.

### 6. Measure editable content in TypeScript and add the bundle gate

**Dependencies:** 5.

**Goal:** Produce the typed geometry/style payload without choosing which IR content exists.

**Files:** `packages/peitho-present/src/pptxMeasure.ts`, `packages/peitho-present/test/pptxMeasure.test.ts`, `packages/peitho-present/esbuild.config.mjs`, `packages/peitho-present/dist/pptx-measure.js`, `CLAUDE.md`, `.github/workflows/ci.yml`.

**Test:** `pptx measurement preserves fragment identity and editable runs` covers element attributes and comment-delimited inline fragments, frame geometry independent of title length, paragraphs, nested/continued lists, footnotes, code titles/blank lines, counted breaks, tables, pictures, and rasters. Assert Range rects, exact consecutive-line pitch, letter spacing, super/sub, inline highlights, blockquote bars/code-line bands, cell padding, and page-number pseudo-element geometry/style. Mock DOM geometry only in unit tests; retain syntax-color and table-run assertions.

**Implementation:** Import generated bindings; group annotated roots by fragment ID and use `Range.getClientRects()` between boundary comments for multi-fragment inline slots, excluding only shared reveal-hidden content. For `MeasuredSlot.frame`, measure an inline slot's nearest block-level ancestor's content box inside the slide; measure every other slot element's border box. Walk text nodes once, preserving whitespace, effective opacity, hyperlinks, syntax colors, and measured paragraph gaps. Derive `linePitchPx` from consecutive line boxes, `letterSpacingPx` from computed spacing, `baselineShift` from super/sub (including footnote markers), and `highlight` from an inline element's solid background. Report in-content solid boxes as `MeasuredDecoration` (blockquote bar, emphasized code-line band), separately from the fragment's own box.

Measure table columns/rows, cell fills/solid borders and four-sided padding. Measure page-number rect/text/run style from the slide root's `::before`/`::after` computed style; report no measurement when absent. Report `Raster` without image data and full computed `font-family` lists only; actual font resolution happens over CDP in Tasks 9/11. Unexpected CSS-hidden expected content must become a Rust missing/invalid-measurement error. Await `document.fonts.ready` and image load/error events, fail broken images, and expose ready/error state plus a JSON-returning measurement entry point. Build a sourcemap-free IIFE to committed `dist/pptx-measure.js`. Add its drift check to CLAUDE.md Gates and CI's `node` job immediately after the build.

**Verification:** `(cd packages/peitho-present && npm run build && npm test -- test/pptxMeasure.test.ts && npm run typecheck)`; `git diff --exit-code packages/peitho-present/dist/pptx-measure.js` after committing the bundle.

### 7. Render the private measurement document and reuse reveal expansion

**Dependencies:** 1, 6.

**Goal:** Add fragment annotations only to the measurement projection and measure the same reveal states as PDF.

**Files:** `crates/peitho-core/src/render.rs`, `crates/peitho-core/src/lib.rs`, `packages/peitho-present/src/pdfStepPages.ts`, `packages/peitho-present/test/pdfStepPages.test.ts`, `packages/peitho-present/dist/viewer.js`, `CLAUDE.md`.

**Test:** `pptx_measure_document_is_private_and_reuses_public_steps` checks stable IDs across inline headings, joined lists, code groups, footnotes, and rasters. Assert `data-peitho-frag="body:0"` on fragment elements and `<!--peitho-frag title:0-->` boundaries in multi-fragment inline slots, with no added wrappers. Neither form appears in ordinary HTML/PDF/present/preview. Test absent/explicit final equality, shared steps expansion/order, logical page-number preservation, and resolution independence.

**Implementation:** Add private `MeasureAnnotations::{Off, On}`; only `render_pptx_measure_document` requests `On`. Render retained IR through existing fragment seams, preserving boundaries across joined Markdown runs without HTML-to-IR recovery or a second highlighter. Put `data-peitho-frag="<slot>:<n>"` on fragment elements, grouping multiple roots under one identity. Multi-fragment inline slots use `<!--peitho-frag <slot>:<n>-->` boundary comments, never wrapper elements, so selectors, list coalescing, and geometry remain unchanged. Keep ordinary slide HTML unchanged. Use logical aspect-ratio pixels, language, theme CSS, and shared assets; omit notes, edit metadata, shell, and PDF flattening. Reuse `viewer.js` backlog/parsed-slide announcement and `expandRevealStepPages`/`stepState.ts` without rerunning scripts. Stamp each clone's step position in the shared expander; preserve PDF behavior/canvas-copy tests and rebuild its bundle. Embed `dist/pptx-measure.js` after expansion. Install error/unhandled-rejection listeners before layout scripts; publish `data-peitho-pptx-ready` only after announcement, expansion, fonts, and images, and never overwrite `data-peitho-pptx-error`. Propagate initialization errors. Update CLAUDE.md's two-path `public_reveal` bullet with `DeckFrontmatter → DeckSettings → render_pptx_measure_document` and the exhaustive three-consumer rule.

**Verification:** `cargo test -p peitho-core pptx_measure_document_is_private_and_reuses_public_steps`; `(cd packages/peitho-present && npm test -- test/pdfStepPages.test.ts test/stepState.test.ts test/viewer.test.ts)`; `cargo test -p peitho --test export_pdf -- --ignored --test-threads=1`.

### 8. Reject measurement annotation contamination at publish

**Dependencies:** 7.

**Goal:** Prevent measurement-only fragment identity from reaching published HTML.

**Files:** `crates/peitho-core/src/render.rs`, `crates/peitho/src/main.rs`, `crates/peitho/tests/publish.rs`.

**Test:** `publish_rejects_measure_fragment_annotations` checks both real `data-peitho-frag` attributes and `<!--peitho-frag body:0-->` marker comments on slides, nested extra HTML, uppercase HTML extensions, and linked directories. Escaped attribute/comment examples and script strings remain valid. Assert each form produces its closed hit variant and CLI diagnostic.

**Implementation:** Extend the closed `EditAnnotationHit` enum and `find_edit_annotation`'s parsed element/comment handlers to reject both forms, never by substring scan. Generalize the CLI diagnostic from “preview-only” to “internal” annotations while preserving recursive inspection and first-hit behavior. Keep checks for source attributes and edit comments; escaped examples remain ordinary text.

**Verification:** `cargo test -p peitho --test publish`; `cargo test -p peitho-core find_edit_annotation`.

### 9. Extend shared CDP evaluation and clipped PNG capture

**Dependencies:** None.

**Goal:** Establish actual-font reporting on macOS/Linux, then support measurement JSON and arbitrary clips at device scale factor 2.

**Files:** `crates/peitho/src/cdp.rs`.

**Test:** First run ignored `pptx_cdp_platform_fonts_report_actual_families` on macOS and Linux Chrome: a Latin probe, a Japanese probe exercising fallback, and an `@font-face` probe must report their expected real families/custom flags. Record versions and results in the PR; if any probe fails, stop and report, with no first-family fallback. `pptx_cdp_evaluation_and_clips_are_strict` uses a fake WebSocket peer to cover DOM/CSS enablement, node lookup/font reports, `returnByValue`, awaited promises, fractional/off-viewport clips, decoded PNGs, and scale factor 2; include protocol exceptions, missing values, invalid base64, empty captures, deadlines, and navigation-context retries.

**Implementation:** Expose `DOM.enable`, `CSS.enable`, node lookup, and experimental `CSS.getPlatformFontsForNode` to perform that first measurement before continuing. Probes use characters the deck actually contains, grouped by computed CSS family list and script class (Latin/CJK), including characters drawn through web-font fallback; never choose the first declared family. Add typed JSON-returning `Runtime.evaluate` with `returnByValue`/`awaitPromise`, configurable `Emulation.setDeviceMetricsOverride`, and clipped `Page.captureScreenshot` with `captureBeyondViewport`. Route status evaluation and OG capture through these primitives, retaining OG's scale factor 1. Reuse response correlation, unbounded frames, deadlines, narrow navigation-context retries, and the shared process lifecycle; the PPTX label joins it in Task 17.

**Verification:** Run the platform-font probe test on both macOS and Linux before acceptance. `cargo test -p peitho pptx_cdp_evaluation_and_clips_are_strict`; `cargo test -p peitho cdp::tests`; `cargo test -p peitho pptx_cdp_platform_fonts_report_actual_families -- --ignored --test-threads=1`; `cargo test -p peitho --test export_html -- --ignored --test-threads=1`.

### 10. Implement the background capture hide rule

**Dependencies:** 6.

**Goal:** Preserve HTML decoration exactly once while removing content recreated by editable shapes.

**Files:** `packages/peitho-present/src/pptxMeasure.ts`, `packages/peitho-present/test/pptxMeasure.test.ts`, `packages/peitho-present/dist/pptx-measure.js`.

**Test:** `pptx background pass hides content according to decoration ownership` checks solid code boxes, tables, pictures, raster cards, gradient/shadow/image-backed boxes, placeholder/static layout text, blockquote bars, emphasized code-line bands, and inline backgrounds. Assert both page-number attributes are removed, transferred shapes/highlights disappear, and non-representable in-content decoration remains with a diagnostic. The background operation is terminal.

**Implementation:** Classify each shape's own decoration by supported solid fill, solid uniform border, uniform radius, or table-cell properties. Hide the whole element when its decoration transfers; otherwise hide content while retaining decoration. Separately hide representable in-content `MeasuredDecoration` boxes and inline backgrounds transferred to `a:highlight`. Keep non-representable in-content gradients/shadows/images in the background and report each for `note:` output. Clear placeholder text color, shadow, stroke, decoration color, and list markers without changing dimensions; retain slot boxes, layout ornaments, and static layout text. Remove `data-peitho-page-number` and `data-peitho-page-total` from the slide root before capture. Complete raster isolation/capture first, excluding any decoration retained in the background. The background pass is last; discard the page afterwards, with nothing restored.

**Verification:** `(cd packages/peitho-present && npm run build && npm test -- test/pptxMeasure.test.ts && npm run typecheck)`.

### 11. Plan background/raster captures and export diagnostics

**Dependencies:** 7, 9, 10.

**Goal:** Define ordered captures, actual-font resolution, and complete export diagnostics before wiring the CLI.

**Files:** `crates/peitho-core/src/pptx/mod.rs`, `crates/peitho-core/src/pptx/measure.rs`, `crates/peitho-core/Cargo.toml`, `Cargo.lock`, `crates/peitho/src/cdp.rs`.

**Test:** `pptx_capture_plan_accounts_for_backgrounds_rasters_and_diagnostics` checks raster-before-background ordering, returned-image coverage, and equal hashes for differently encoded PNGs with identical pixels. Cover custom fonts actually used (including fallback), declared-but-unused fonts, raster/decorative/plain-link notes, and enabled page numbers without pseudo-element measurement. Missing/extra captures fail with page/fragment context. CDP tests verify deck-character probes produce separate Latin/East Asian `ResolvedFont` values and preserve `custom`.

**Implementation:** From validated IR/measurement, produce a pure ordered capture/probe plan. Resolve computed family lists over Task 9's CDP font probes, using the deck's characters per family/script class, and fill `FontResolution` with actual Latin/East Asian families and `ResolvedFont.custom`. Complete font probes and isolate/capture each `Math`, `EmbedCard`, and `GenericEmbedCard` by `(key, step, fragment ID)` before the terminal background pass; undo only raster isolation before entering it. Capture each background last and discard the page. Define typed PNG maps, decode with the existing `png` crate, hash dimensions and normalized decoded pixels, and validate coverage before layout derivation; PNG file bytes do not define background identity.

Return structured `note:` diagnostics for each rasterized fragment, non-representable in-content decoration, and fragment-only/relative link kept as plain text, naming page/slot/fragment where applicable. Deduplicate substitution/line-break `warning:` diagnostics by actual used font family with `ResolvedFont.custom == true`; unused declarations do not warn, custom fonts used through fallback do. Warn when page numbers are enabled but no pseudo-element measurement exists. Task 17 executes the plan and renders every label through `peitho::labels::LabelStyle`, never literal prefixes. Keep core planning pure and fonts unembedded.

**Verification:** `cargo test -p peitho-core pptx_capture_plan_accounts_for_backgrounds_rasters_and_diagnostics`.

### 12. Derive used layouts, modal geometry, and background inheritance

**Dependencies:** 3, 4, 5, 11.

**Goal:** Derive layout-only `DesignInput` and separate per-page overrides from Chrome measurements.

**Files:** `crates/peitho-core/src/pptx/layout.rs`, `crates/peitho-core/src/pptx/design.rs`, `crates/peitho-core/src/pptx/mod.rs`, `crates/peitho-core/tests/pptx_package.rs`, `crates/peitho-core/tests/pptx_xsd.rs`.

**Test:** `pptx_layout_modes_inherit_and_override_deterministically` covers equal `(x,y,w)` with different heights/title lengths, keyed geometry/background changes, first-occurrence ties, and unused layouts. Require the modal frame's maximum matching height and no height-only transform override. Assert per-property/per-level text-style modes weighted by character count (including resolved fonts), pixel-identical backgrounds with different PNG encodings, and schema validity. Design-only structural/XSD tests already live in Tasks 3/4.

**Implementation:** Group pages by retained layout identity. Canonicalize px geometry at the EMU boundary (`px × 9525`); select each slot's modal `(x,y,w)`, breaking ties by first deck occurrence. Set layout placeholder height to the maximum among pages sharing that mode; generate a transform override only when `(x,y,w)` differs. Derive enabled page-number geometry/style from its measurements. For each placeholder and list level from One through the highest used level, select each paragraph/run-style property independently, weighted by character count with first-occurrence ties: size, color, bold, italic, resolved Latin/East Asian fonts, alignment, exact line spacing, space-before, left margin, first-line indent, and bullet. Select background mode by decoded-pixel hash frequency with the same tie rule.

Keep only used layouts and HTML slot declaration order in `DesignInput`, including text styles, slide size, theme fonts/colors, and page-number enablement. Return separate per-page overrides for differences. Derivation emits no package parts; `pptx::design::build` opens the `Package::build` scope and registers the design, and slide emission consumes its branded handles and overrides.

Every `InvalidDesignValue` raised while deriving `DesignInput` from measurements is reported with the layout, slot, and source line it came from.

**Verification:** `cargo test -p peitho-core pptx_layout_modes_inherit_and_override_deterministically`; `cargo test -p peitho-core --test pptx_xsd`.

### 13. Emit editable placeholder text and measured text styles

**Dependencies:** 4, 5, 12.

**Goal:** Keep slot content editable, inheriting layout geometry and formatting and overriding only measured differences.

**Files:** `crates/peitho-core/src/pptx/slide.rs`, `crates/peitho-core/src/pptx/design.rs`, `crates/peitho-core/src/pptx/mod.rs`, `crates/peitho-core/tests/pptx_xsd.rs`.

**Test:** `pptx_placeholder_text_preserves_runs_and_inheritance` covers title/body placeholders, code colors/titles, list starts/continuations, blockquotes, and footnotes. Matching geometry emits no `a:xfrm`; matching run/paragraph properties inherit, ordinary body runs have no run properties, and differing properties override individually. Assert exact `a:lnSpc/a:spcPts`, `spc`, `baseline`, `a:highlight`, zero insets/top anchoring, and decoration rectangles below text. Emit and test a per-slide `<p:bg>` for a differing background and no override for matching pixels. Run `assert_package_valid(&bytes)` on every positive package. Include fractional-px measurements (24.5px font and 30.3px line pitch, plus fractional coordinates/alpha), ordered starts 0 and 32768, depth ten, and U+000B/U+000C in body and code. Assert integer output, literal-number/level-nine fallbacks, and page/slot notes; integer-px fixtures alone hide conversion bugs.

**Implementation:** Slide emission takes `&LayoutParts` from `DesignParts` within the package scope. The layout handle and its ordered placeholder definitions travel together; the emitter uses `layout.handle()` and `layout.placeholders()` from that same value, rather than accepting a layout handle plus loose placeholders. Write ordered `a:p`/`a:r`, list levels/markers/continuations, paragraph gaps, counted `a:br`, whitespace, alignment, bold/italic/underline/strike, and color/alpha; write run/paragraph properties only where they differ from the layout style. Use resolved Latin/East Asian fonts and size `px × 75`; map exact `linePitchPx` to `a:lnSpc/a:spcPts`, letter spacing to `a:rPr/@spc`, super/sub to `@baseline`, and inline solid backgrounds to `a:highlight`. Use `anchor="t"`, zero insets, and `a:noAutofit`; measured `y` already includes vertical alignment. Reference each slot's placeholder through `Placeholder::reference_xml()` from `layout.placeholders()`. This accessor owns the type/index pairing and the omitted title index, emits exactly the same `<p:ph .../>` element as the layout, and is also used by the fixtures. Inherit transforms unless `(x,y,w)` differs. Transfer code-box decoration to shape properties and emit `MeasuredDecoration` rectangles under text; non-representable decoration stays in the background. Apply and test the per-slide `<p:bg>` override from Task 12, preserving layout background inheritance otherwise.

Measured schema facts from the adversarial review (2026-12-02, xmllint 2.9.13 against the unmodified vendored schemas through this gate): unitless `sz="1837.5"`, `a:spcPts val="2400.5"`, `spc="1.5"`, fractional `a:off`/`a:ext`, negative extents, fractional `a:alpha/@val`, and `srgbClr` values other than six hex digits are rejected. `ST_TextFontSize` is 100..=400000, spacing points are 0..=158400 (the existing positive `LineSpacing` domain bound still applies), and letter spacing is -400000..=400000. Every emitted EMU, hundredth-of-a-point, and 1/1000-percent value must pass through ONE typed conversion: shared newtype constructors round once to integers and enforce the field's range, rejecting non-finite/out-of-range values rather than clamping. Emitters format only the checked integers. Offsets may be signed; extents must be nonnegative. RGB values serialize as exactly six hex digits. Task 14 must reuse these conversions for tables and pictures.

Measured list limits: `a:buAutoNum/@startAt` is 1..=32767 and paragraph `lvl` is 0..=8. A list starting at 0 or above 32767 must use literal number text plus an explicit `a:buNone` override, with a `note:` naming page/slot. Nesting deeper than nine levels is emitted at level nine (`lvl="8"`) with a page/slot `note:`. Neither fallback may silently change content or numbering.

Measured text rules: `a:highlight` exists in the Transitional schema and follows fill/effect properties, before `a:latin`, `a:ea`, and `a:hlinkClick` in `a:rPr`. Every text body requires at least one `a:p`. `xml:space="preserve"` on `a:t` is rejected and unnecessary: `a:t` is `xsd:string`, which preserves whitespace. Never pretty-print slide XML. XML 1.0 rejects C0 controls other than tab/LF/CR, even as references such as `a&#x0B;b`. Introduce one shared text-escaping seam that removes those forbidden characters, records a `note:` naming page/slot, and then escapes text; Task 15 reuses it for notes. `mc:Ignorable` on a root is rejected, so no Markup Compatibility is emitted under this gate.

**Verification:** `cargo test -p peitho-core pptx_placeholder_text_preserves_runs_and_inheritance`; `cargo test -p peitho-core --test pptx_xsd`. Acceptance requires the implementer to run the Task 3 PowerPoint script on these text/decoration/background fixtures with no repair dialog and paste its output in the PR.

### 14. Split mixed slots and emit native tables and pictures

**Dependencies:** 13.

**Goal:** Preserve source order and positions across text/table/raster boundaries.

**Files:** `crates/peitho-core/src/pptx/slide.rs`, `crates/peitho-core/src/pptx/design.rs`, `crates/peitho-core/src/pptx/measure.rs`, `crates/peitho-core/tests/pptx_xsd.rs`.

**Test:** `pptx_mixed_slot_keeps_every_group_and_editable_table` builds text → table → text → raster → text and a slot containing several code blocks. Assert ordered placeholder/table/textbox/picture/textbox groups, separate code boxes, every measured rect/accounting entry, and editable table cells with four-sided padding. PNG/JPEG/GIF remain native; SVG/WebP image slots require captured PNGs and `note:` diagnostics. Missing converted captures fail. Include fractional-px column widths, row heights, four cell margins, picture geometry, and opacity, plus empty cells. Assert integer serialization, `a:txBody` before `a:tcPr`, and `<a:p/>` in empty cells. Run `assert_package_valid(&bytes)` on every positive package.

**Implementation:** Partition mixed slots into contiguous text groups, tables, and raster fragments (`Math`, `EmbedCard`, `GenericEmbedCard`); each code block in a multi-code slot is its own measured group with its own decoration. Keep the first text group/code block in its placeholder with a group-rect transform; later groups become ordinary text boxes. Emit `p:graphicFrame`/`a:tbl` with measured columns/rows, editable runs, solid fills/borders, and cell padding as `a:tcPr` `marL/marT/marR/marB`. Emit raster pictures with package-owned media relationships and measured transforms.

Markdown images enter only through `image` slots as `ph type="pic"`, with the existing placeholder handle and IR alt text; inherit matching geometry and override differing `(x,y,w)`. Keep native PNG/JPEG/GIF. Rasterize SVG and WebP to PNG through the existing Chrome capture path, extending the capture plan/accounting and listing each conversion in `note:`: native SVG would require `asvg:svgBlip` plus PNG fallback, and PowerPoint does not render WebP blips. The package receives only supported media kinds. Resolve sources only through resolved build assets; unknown sources fail. Add only slide shapes/media, preserve all slot contracts, account for every fragment, and skip no unknown variant.

Measured schema facts (xmllint 2.9.13, unmodified vendored schemas): fractional unitless `a:off`/`a:ext`, negative extents, fractional `a:gridCol/@w`, fractional `a:tcPr` `marL/marT/marR/marB`, fractional `a:alpha/@val`, and non-six-digit `srgbClr` are rejected. Reuse Task 13's ONE typed conversion/newtype constructors for every EMU, hundredth-of-a-point, and 1/1000-percent value, including table column widths, row heights, cell padding, picture transforms, and opacity. Colors reuse the six-digit RGB type. Round once and enforce each field's range; keep signed offsets and nonnegative extents. Do not add table-specific float formatters.

Measured cell order and whitespace rules: `a:tcPr` follows `a:txBody`; every text body contains at least one `a:p`, so empty cells emit `<a:p/>`. Do not add `xml:space="preserve"` to `a:t`, pretty-print slide XML, or emit Markup Compatibility/`mc:Ignorable` under this gate. Cell runs reuse Task 13's legal `a:highlight` order and shared text-escaping seam.

**Verification:** `cargo test -p peitho-core pptx_mixed_slot_keeps_every_group_and_editable_table`; `cargo test -p peitho-core --test pptx_xsd`. Acceptance requires the Task 3 PowerPoint script on mixed-slot, multi-code, table, and picture fixtures, with no repair dialog and output pasted in the PR by the implementer on a Mac.

### 15. Add hyperlinks, slide-number fields, and speaker notes

**Dependencies:** 14.

**Goal:** Preserve navigation, logical page numbering, and editable hand-off notes.

**Files:** `crates/peitho-core/src/pptx/slide.rs`, `crates/peitho-core/src/pptx/package.rs`, `crates/peitho-core/tests/pptx_xsd.rs`, `crates/peitho-core/tests/support/pptx_package.rs`.

**Test:** `pptx_links_numbers_and_notes_are_wired` checks absolute-URL relationships and `ahyp:hlinkClr val="tx"`, including table links; fragment-only/relative hrefs remain styled plain text with notes. Assert `slidenum` fields in final mode, literal logical numbers throughout a file with step copies, literal total suffixes, no `sldNum` shape on `page_number: false` slides, and repeated notes on reveal copies. Missing pseudo-element measurements produce no shape and a warning. Cover all three measured URL probes below and their encoded forms, a missing `a:hlinkClick/@r:id`, braced uppercase field GUIDs, empty notes, and U+000B/U+000C in body, code, and notes with page/slot diagnostics. Byte-assert the hyperlink-colour extension independently of XSD, with wrong namespace/name/value controls. Run `assert_package_valid(&bytes)` and check notes-master wiring.

**Implementation:** Parse absolute hrefs into URLs for package-allocated external `a:hlinkClick` relationships. Add `a:hlinkClick/a:extLst/a:ext/ahyp:hlinkClr val="tx"` so measured run color survives PowerPoint's hyperlink styling. Keep fragment-only/relative hrefs as plain text with measured style and `note:` diagnostics. Use `MeasuredPageNumber` geometry/style and the design's `sldNum` placeholder handle. Emit a deterministic-ID `slidenum` field in final mode (also steps mode without step copies), plus a literal total suffix. If any slide has step copies, use literal logical numbers for every page number in that file: PowerPoint recomputes fields from actual slide position on open, as measured, so cached text cannot preserve logical numbers. These literal numbers no longer renumber on reorder. Omit the shape for `page_number: false` or absent pseudo-element measurement; Task 11 warns for the latter when enabled.

Emit escaped plaintext notes with blank paragraphs, using `DesignParts::notes_body_reference_xml()` for the body placeholder reference and relationships to the slide and package's single notes master (implicit in `add_notes`). The accessor shares the notes master's placeholder type and index constant; the notes emitter does not construct the type/idx pairing itself. Add only slide content, notes slides, and their media; design placeholders/masters already exist, including when no notes slides are emitted. Notes stay out of measurement HTML, PDF, and distribution.

Measured relationship-target facts (xmllint 2.9.13, unmodified `opc-relationships.xsd`): `url::Url` serialization can retain characters that fail `xs:anyURI`. The probes `https://example.com/a[1]?q=[x]`, `https://example.com/%zz`, and `https://example.com/#a#b` are rejected. After URL parsing, ONE typed relationship-target conversion percent-encodes raw `[`/`]`, a `%` not followed by two hex digits, and each `#` after the first fragment separator. Preserve valid percent escapes. The expected forms are `https://example.com/a%5B1%5D?q=%5Bx%5D`, `https://example.com/%25zz`, and `https://example.com/#a%23b`. The package stores/serializes only that validated target type, followed by XML attribute escaping; no second repair seam is added. PowerPoint behavior on these encoded targets joins this task's manual PowerPoint check.

Measured hyperlink-extension limits: `a:ext` has a lax wildcard, so a wrong `hlinkClr` namespace, element name, or value still validates. XSD therefore gives no assurance for this extension. The test must byte-assert the emitted extension with URI `{A12FA001-AC4F-418D-AE19-62706E023703}`, namespace `http://schemas.microsoft.com/office/drawing/2018/hyperlinkcolor`, and `val="tx"`, including wrong-namespace/name/value mutation controls. Add the structural rule that each `a:hlinkClick` requires a non-empty `r:id` resolving to a hyperlink relationship; XSD accepts the element without that attribute. Use `assert_package_valid` for the package; the extension byte assertion is an additional independent Task 15 check.

Measured text/field rules: reuse Task 13's one text-escaping seam for body, code, and notes. It removes XML 1.0-forbidden C0 controls other than tab/LF/CR and records a page/slot `note:` (using the notes-body identity for notes); references such as `&#x0B;` cannot carry them. Fields require a braced uppercase GUID in `a:fld/@id`; retain deterministic IDs and `a:rPr`, `a:pPr`, `a:t` child order. Every text body, including empty notes, contains an `a:p`. Keep `a:highlight` after fill/effect and before fonts/links. Never add `xml:space="preserve"`, pretty-print slide XML, or emit Markup Compatibility/`mc:Ignorable` under this gate.

**Verification:** `cargo test -p peitho-core pptx_links_numbers_and_notes_are_wired`; `cargo test -p peitho-core --test pptx_xsd`. Acceptance requires the Task 3 PowerPoint script on link/number/note fixtures, including behavior of all three encoded URL forms, with no repair dialog, with output pasted in the PR by the implementer on a Mac. The implementer also manually activates all three encoded links and records their behavior alongside the script result.

### 16. Assemble the total core builder

**Dependencies:** 4, 5, 11, 12, 14, 15.

**Goal:** Compose the standalone design half with a total Rust IR walk to PPTX bytes.

**Files:** `crates/peitho-core/src/pptx/mod.rs`, `crates/peitho-core/src/pptx/measure.rs`, `crates/peitho-core/tests/pptx_package.rs`, `crates/peitho-core/tests/pptx_xsd.rs`.

**Test:** `pptx_build_is_total_and_repeatable` builds a mixed two-layout deck twice, then removes a measurement and a raster capture independently. Sketch: `assert_eq!(build(&deck, &m, &images).unwrap(), build(&deck, &m, &images).unwrap()); assert!(build(&deck, &missing_code, &images).is_err()); assert!(build(&deck, &m, &missing_raster).is_err());`.

Successful fixture packages must pass `assert_package_valid(&bytes)` so schema-global roots cannot bypass the structural part-kind contract. The two halves remain callable for mutation tests.

**Implementation:** Implement `pptx::build(&Deck<Rendered>, &PptxMeasurement, images) -> Result<Vec<u8>>`: validate page/fragment coverage and capture keys, derive `DesignInput` with its required first layout and separate overrides, then call `pptx::design::build(&input, |package, parts| …)` once. The design builder supplies that first layout's writer to `Package::build(design, |package, master, first_layout| …)`, registers remaining layouts, and includes the supplied first layout handle in `DesignParts<'p>`. Inside the design builder's caller closure pass the package, `DesignParts<'p>`, and overrides to slide emission, walking IR slots/fragments to add slides, notes slides, and media through branded handles; call `finish()` on that same package and return the bytes from the closure. Consume every expected fragment exactly once, including coalesced text; reject unused measurements/captures and missing media. Keep loading/capture in the CLI and package generation pure. Run `assert_package_valid(&bytes)` on the full design fixture matrix assembled from completed emitters.

**Verification:** `cargo test -p peitho-core pptx_build_is_total_and_repeatable`; `cargo test -p peitho-core --test pptx_package --test pptx_xsd`. Acceptance requires the Task 3 PowerPoint script on the full fixture matrix with no repair dialog and its output pasted in the PR by the implementer on a Mac; Codex/CI cannot run it.

### 17. Expose `peitho export pptx` with existing output rules

**Dependencies:** 8, 16.

**Goal:** Deliver the complete public export command with PDF-consistent errors and file protection.

**Files:** `crates/peitho/src/main.rs`, `crates/peitho/src/output_root.rs`, `crates/peitho/tests/export_pptx.rs`, `crates/peitho/tests/cli_help.rs`, `crates/peitho/Cargo.toml`, `Cargo.lock`.

**Test:** `export_pptx_validates_output_before_starting_chrome` exercises default input/output, `-o`, source/include/CSS/image/font overlap, symlink aliases, shallow asset directories, and recursive font roots with a fake Chrome sentinel. Add `export_pptx_cli_contract` for parsing/help/default placement and `LabelStyle`-formatted notes/warnings, and ignored `export_pptx_minimal_smoke` for editable text and placeholder references. Failure preserves sources and existing output. The positive smoke test calls `assert_package_valid_with(&bytes, &schema_root)` with the vendor root derived from the workspace root; schema validity alone cannot pin the root for a part kind.

**Implementation:** Add `ExportCommand::Pptx`, `export_pptx`, and `CdpExportKind::Pptx` labels/help, using `build_artifacts`/`BuildTarget::Public`. Default to `input.with_extension("pptx")`; construct `OutputFile` before workspace emission or Chrome launch. Emit assets and `pptx-measure.html`. Use the existing CDP lifecycle (`--remote-debugging-port=0`, no virtual time/print flag), logical canvas metrics at scale factor 2, ready/error polling, measurement JSON, and Rust totality validation before capture. Execute Task 11's actual-font resolution and capture plan, including Task 14's SVG/WebP conversion captures. Translate rects to document clips with scroll/fractional edges; recheck page errors between passes. Capture backgrounds last and discard the page on completion or failure. Load native picture bytes only from resolved assets. Render every `note:`/`warning:` via `peitho::labels::LabelStyle`, build, then write. Add ZIP/XML read-back dev dependencies. Preserve overlap rules for input equality, recursive fonts, and shallow asset roots; update `OutputFile` documentation. Match PDF errors, retained-workspace help, and best-effort shutdown; report emitted page count and test public filtering with skipped slides retained.

**Verification:** `cargo test -p peitho --test export_pptx`; `cargo test -p peitho --test cli_help --test export_pdf --test export_html`; `cargo test -p peitho --test export_pptx export_pptx_minimal_smoke -- --ignored --exact --test-threads=1`.

### 18. Exercise the fixture matrix through Chrome, structure, and XSDs

**Dependencies:** 17.

**Goal:** Test real browser geometry and every generated XML part across the design's feature matrix.

**Files:** `crates/peitho/tests/export_pptx.rs`, `crates/peitho/tests/util/mod.rs`, `crates/peitho-core/tests/support/pptx_package.rs`, `crates/peitho-core/tests/pptx_xsd.rs`, `crates/peitho/tests/fixtures/pptx/notes.md`, `crates/peitho/tests/fixtures/pptx/mixed.md`, `crates/peitho/tests/fixtures/pptx/cards.md`, `crates/peitho/tests/fixtures/pptx/layout.html`, `crates/peitho/tests/fixtures/pptx/theme.css`.

**Test:** Ignored `export_pptx_fixture_matrix` exports `examples/minimal/deck.md`, `examples/two-column/deck.md`, `examples/code-emphasis/deck.md`, `examples/math/deck.md`, `examples/image-showcase/deck.md`, `examples/footnotes/deck.md`, `examples/incremental-reveal/deck.md` in final and steps modes, and the notes/mixed/cards fixtures. Sketch: `assert_eq!(pptx_pages, expected_public_pages); assert_package_valid_with(&bytes, &schema_root).unwrap();`.

**Implementation:** Share the read-back/schema helpers from `crates/peitho-core/tests/support/pptx_package.rs` without production exposure. The CLI test derives the absolute vendor schema root from the workspace root and passes it explicitly to `assert_package_valid_with(&bytes, &schema_root)`, which runs both structural and XSD checks; `assert_package_valid(&bytes)` is the peitho-core convenience wrapper. Keep the individual halves available for mutation tests. Use throwaway deck copies for frontmatter overrides. Seed card caches with existing X/generic response and thumbnail fixtures plus cache-key helpers, avoiding network. Test delayed fonts/images, actual Latin/CJK/web-font resolution, 2× clips, off-viewport pages, geometry neutrality of both annotation forms, terminal background masking, page-number removal, editable decorations/highlights, modal geometry/style inheritance, per-slide backgrounds, SVG/WebP PNG conversions, plain-link notes, and custom-font warning deduplication. Add `export_pptx_page_errors_never_write_output` for script exceptions, broken assets, readiness timeout, and deliberately removed fragment nodes; preserve existing output on failure. Reuse `PPTX_ARTIFACT_DIR` for named fixture PPTXs; ordinary runs use temporary directories. Linux `e2e` runs these ignored tests and fails if configured Chrome is absent.

**Verification:** `cargo test -p peitho --test export_pptx -- --ignored --test-threads=1`; `cargo test -p peitho --test export_pdf -- --ignored --test-threads=1`.

### 19. Add LibreOffice fidelity and golden regression E2E to Linux CI

**Dependencies:** 18.

**Goal:** Detect rendering failures that structural/schema checks cannot see.

**Files:** `crates/peitho/tests/export_pptx.rs`, `crates/peitho/tests/util/mod.rs`, `crates/peitho/tests/fixtures/pptx/visual-thresholds.json`, `crates/peitho/tests/fixtures/pptx/Dockerfile`, `crates/peitho/tests/fixtures/pptx/render-image.txt`, `scripts/pptx-e2e.sh`, `crates/peitho/tests/goldens/pptx/` (one committed PNG per emitted fixture page), `.github/workflows/ci.yml`.

**Test:** Ignored `pptx_visual_fidelity_and_regression` converts every fixture PPTX with LibreOffice, rasterizes its PDF and matching Chrome `export pdf` output with Poppler, and compares pages with loose fidelity and tight golden hashes. For every measured fragment rect, require ink and compare its ink bounding box with Chrome's within committed tolerances. Blanked text, a missing line, shifted content, or a rewrapped paragraph must fail even when whole-page hashes pass. Both tiers and negative controls run in the same digest-pinned container locally and in CI.

**Implementation:** Provision one container image containing fixed LibreOffice/Noto versions, Chrome, Poppler, and `libxml2-utils`; commit its immutable digest reference in `render-image.txt`. `scripts/pptx-e2e.sh` runs Docker with that exact image for CI and local `UPDATE_GOLDEN=1`, propagating the flag and writing regenerated artifacts to the checkout. Render both fidelity references and golden comparisons inside it, so host/runner updates cannot move goldens and a Mac can regenerate them. Log tool/font versions, isolate LibreOffice profiles, bound timeouts, and use equal `pdftoppm -png` dimensions. Commit per-fixture hash and per-fragment ink/bounding-box tolerances in `visual-thresholds.json`. Cover inherited geometry/styles, keyed transforms/backgrounds, Latin/CJK fonts, tables, emphasis/highlights, links, and literal step-copy numbers. CI never regenerates goldens; upload actual/reference/diff images and logs on failure. Missing `soffice`/Poppler or executable-probe failures under CI are hard failures. Keep existing ignored PDF tests in the job.

Run Microsoft's Open XML SDK validator once against the reproduced #151 package with the shared slide/notes-master theme. Record validator version, output, and whether it flags that package in the PR; add SDK validation to CI only if it does. XSD validity alone does not detect this measured repair cause.

**Verification:** `CI=1 scripts/pptx-e2e.sh cargo test -p peitho --test export_pptx pptx_visual_fidelity_and_regression -- --ignored --exact --test-threads=1`; `CI=1 scripts/pptx-e2e.sh cargo test --workspace -- --ignored --test-threads=1`. Regenerate with `UPDATE_GOLDEN=1 scripts/pptx-e2e.sh cargo test -p peitho --test export_pptx pptx_visual_fidelity_and_regression -- --ignored --exact --test-threads=1`. Include the SDK measurement result in the PR.

### 20. Document the hand-off contract and exporter invariants

**Dependencies:** 17, 19.

**Goal:** Explain editable content, capture limits, and operational requirements in the user-facing and embedded guides.

**Files:** `README.md`, `site/content/guide/cli.md`, `site/content/guide/frontmatter.md`, `site/content/guide/layouts.md`, `CLAUDE.md`, `crates/peitho/tests/docs.rs`.

**Test:** `docs_cli_describes_editable_pptx_export` verifies the embedded CLI guide includes the command, actual-used-font warning, raster/decoration/plain-link notes, `public_reveal` behavior, and literal numbering/reorder limits for step copies. Retain the command and font-substitution output assertions.

**Implementation:** Document default/explicit output, Chrome requirement, editable placeholders/tables/pictures/decorations, inherited layout formatting, static layout text as background, Math/card and SVG/WebP rasterization, non-representable decoration and fragment-only/relative-link notes, actual-used custom-font warnings, and unembedded-font substitution. Explain pseudo-element page-number warnings, final-mode fields, literal numbers throughout exports with step copies (no renumber on reorder), repeated edits across copies, notes included in PPTX but excluded from distribution/PDF, and PDF-only `resolution`. Explain Keynote `.pptx` import without promising direct `.key` output. Add CLAUDE.md invariants for HTML/CSS-only design, IR totality, typed package ownership, distinct master themes, XSD/visual gates, early PowerPoint checks, and source-hash-attested manual acceptance for exporter changes. Keep the third `public_reveal` path and bundle gate consistent with Tasks 6–7. Reuse existing guide pages.

**Verification:** `cargo test -p peitho --test docs`; `cargo run -p peitho -- docs cli`; `zola --root site build --output-dir /private/tmp/peitho-pptx-guide`.

### 21. Record the manual macOS PowerPoint acceptance checklist

**Dependencies:** 19, 20.

**Goal:** Confirm actual PowerPoint opens the fixture matrix without repair and supports the intended editing workflow.

**Files:** `docs/testing/editable-pptx-powerpoint.md`, `crates/peitho/tests/pptx_powerpoint_attestation.rs`.

**Test:** `pptx_powerpoint_attestation_matches_exporter_sources` fails for a missing/malformed/stale recorded source hash; a mutation control proves changed source bytes or file membership invalidate it. Manual `powerpoint_release_acceptance` records application version, OS, fixture hashes, exporter-source hash, and real results: no repair dialog via the script, editable placeholders/table cells, replaceable pictures, working links with retained colors, notes, “Reset Slide” keeps position AND formatting, and “New Slide” from each layout has full-width styled placeholders. Cover inherited geometry and keyed overrides, and verify titles remain on one line after reset.

**Implementation:** Require the checklist for every change to `crates/peitho-core/src/pptx/**` or `packages/peitho-present/src/pptxMeasure.ts`, before merge and therefore before release. Record a deterministic SHA-256 over sorted, length-delimited repository-relative paths and bytes of all those files; the ordinary test recomputes it and rejects stale attestation. Update the recorded hash only after the implementer on a Mac reruns PowerPoint acceptance, never automatically. Generate exact fixture PPTXs, run the no-repair script, then edit/save/reopen and exercise Reset Slide plus New Slide from every layout. Include both reveal modes, field/literal numbering, hidden numbers, raster/decoration/link notes, and a machine missing a used deck font. Record actual outcomes without pre-filled passes; fix failures in the owning exporter PR. LibreOffice cannot establish no PowerPoint repair dialog, and Codex/CI cannot perform the manual checks.

**Verification:** `PPTX_ARTIFACT_DIR=/private/tmp/peitho-pptx-review cargo test -p peitho --test export_pptx export_pptx_fixture_matrix -- --ignored --exact --test-threads=1`; `scripts/pptx-powerpoint-check.sh /private/tmp/peitho-pptx-review/*.pptx`. Complete the checklist with source/fixture hashes and script output, then run `cargo test -p peitho --test pptx_powerpoint_attestation` and the common gates.

## Risks and measurements to confirm early

- Deliberately stop at the design seam; `.potx` writing/CLI/content-type switching, CSS-variable → theme-slot mapping, levels 1–9 derivation, and empty-layout measurement remain [future work](../specs/2026-12-02-editable-pptx-export-design.md#future-extension-theme-export-potx).
- #151 is measured, not uncertain: PowerPoint for Mac 16.115 repairs a package whose slide master and notes master share a theme; giving the notes master its own theme fixes it. Regress this structurally and run the Task 3 no-repair script on minimal/zero-slide packages before rich XML; populated styles, non-empty typefaces, and master background remain hygiene.
- A second repair cause is measured (2026-12-02, PowerPoint for Mac 16.115): a `title` placeholder on the notes master triggers the repair dialog. A notes master may only hold `hdr`, `dt`, `sldImg`, `body`, `ftr`, and `sldNum` placeholders; the independent checker enforces this restriction.
- Experimental `CSS.getPlatformFontsForNode` must first report expected Latin, Japanese, and `@font-face` families on macOS and Linux Chrome in Task 9. Use actual deck characters per CSS family/script; stop and report failure instead of guessing the first family.
- Use Task 3's inheritance fixture early: verify geometry/background inheritance, modal `(x,y,w)` with maximum matching height, and character-weighted layout styles. Check PowerPoint Reset Slide position/formatting and New Slide from every layout, including keyed overrides.
- Measured on Task 3's fixture (2026-12-02, PowerPoint for Mac 16.115, by hand through the UI): title and body text are directly editable and a new paragraph takes the layout style; Reset Slide restores direct formatting (bold, 32 pt) to the layout's style (24 pt, regular) and keeps the text; New Slide from each layout creates its placeholders at the layout geometry with the layout text styles; a demoted paragraph takes the layout's level-two style (alignment, bullet, italic, size); enabling Slide Number shows the real position at the layout's `sldNum` frame. Two consequences to document for users and to recheck on real slides in Task 21: Reset Slide adds every layout placeholder the slide did not use as an empty placeholder (not shown in a slide show), and it discards per-slide overrides, so a slide whose geometry or run formatting differs from its layout returns to the layout's values.
- Probe attribute/comment boundaries for joined Markdown lists, multiple inline fragments measured with Range rects, and partially revealed footnotes without changing Chrome geometry.
- Verify exact line pitch, letter spacing, super/sub, highlights, table padding, solid decoration transfer, and pseudo-element page-number removal. PowerPoint recomputes `slidenum` fields from position, so step-copy files use literal logical numbers; verify those and link colors in both applications.
- Calibrate fidelity/regression and per-fragment ink tolerances inside the digest-pinned container with missing-line/rewrap/shift controls. Compare decoded pixels for background modes, including canvas/layout-script captures; encoder bytes must not affect equality.
- Confirm offline schema imports/catalogs and the literal `core.xml` exception. Rasterize SVG/WebP to PNG as decided in Task 14; verify native GIF and conversion captures before freezing goldens. Measure the SDK validator against shared-theme #151 before deciding whether it adds a CI gate.

- Measured schema probes (2026-12-02, xmllint 2.9.13, unmodified vendored schemas through the same offline gate) reject fractional unitless font size/spacing, EMU coordinates and extents, column widths, cell margins, and alpha; negative extents and non-six-digit `srgbClr` also fail. Tasks 13/14 round once in shared range-checked newtype constructors for EMU, hundredths of a point, and 1/1000 percent, never in individual emitters. Require fractional-px fixtures such as 24.5px font and 30.3px line pitch. Limits include size 100..=400000, spacing points 0..=158400, and letter spacing -400000..=400000.
- Measured list limits are startAt 1..=32767 and lvl 0..=8. Task 13 tests start 0, start 32768, and depth ten: out-of-range starts use literal number text plus `a:buNone`, and excessive nesting uses level nine. Both require page/slot notes; no silent normalization.
- Measured `xs:anyURI` rejects the URL serializations `https://example.com/a[1]?q=[x]`, `https://example.com/%zz`, and `https://example.com/#a#b`. Task 15 adds one typed target conversion after URL parsing that percent-encodes brackets, malformed percent escapes, and extra fragment markers; its three encoded forms are checked in PowerPoint as well as by `assert_package_valid`.
- Measured XML 1.0 parsing rejects forbidden C0 controls even as `&#x0B;`. Tasks 13/15 share one text-escaping seam that removes C0 other than tab/LF/CR and notes page/slot; body, code, and notes fixtures contain U+000B and U+000C.
- Measured `a:ext` wildcard laxness permits wrong hyperlink-colour namespace/name/value, and XSD permits `a:hlinkClick` without `r:id`. Task 15 byte-asserts URI `{A12FA001-AC4F-418D-AE19-62706E023703}`, namespace `http://schemas.microsoft.com/office/drawing/2018/hyperlinkcolor`, and `val="tx"`, and adds the required-r:id structural check.
- Other measured Tasks 13–15 constraints: Transitional `a:highlight` follows fill/effect and precedes fonts/links; `a:fld/@id` is a braced uppercase GUID; every text body has an `a:p` (empty cells use `<a:p/>`); `a:tcPr` follows `a:txBody`. `xml:space="preserve"` on `a:t` is rejected and unnecessary because `xsd:string` preserves whitespace, so slide XML is never pretty-printed. `mc:Ignorable` is rejected on roots; no Markup Compatibility is emitted under this gate.
