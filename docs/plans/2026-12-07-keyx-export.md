# Editable Keynote export implementation plan

<!-- constrained-by ../specs/2026-12-07-keyx-export-design.md -->
<!-- constrained-by ../../CLAUDE.md -->

Implement approach A from the [approved design](../specs/2026-12-07-keyx-export-design.md#author-decisions-2026-12-07). Its eight author decisions and closed Supported uses / Not supported lists bind every task. Reuse measurement → capture → layout derivation; add a sibling emitter consuming the sealed `ImageBytes`. The deliverable is an editable `.keyx` whose inherited objects follow their slide layout.

## Files and boundaries

Paths below are repository-relative. Each row names one responsibility; braces enumerate individual files with that responsibility.

| Create / modify | File | Responsibility |
|---|---|---|
| Create | `crates/peitho-core/src/keyx/mod.rs` | Compose the emitter and return `KeyxOutput` / located build errors. |
| Create | `crates/peitho-core/src/keyx/model.rs` | Serialize the supported JSON subset through typed values and checked point units. |
| Create | `crates/peitho-core/src/keyx/package.rs` | Own minted references, resource registration, and deterministic ZIP output. |
| Create | `crates/peitho-core/src/keyx/layout.rs` | Bind derived layouts and slots to Keynote placeholders and presets. |
| Create | `crates/peitho-core/src/keyx/text.rs` | Emit native paragraphs, run differences, lists, and hyperlinks. |
| Create | `crates/peitho-core/src/keyx/slide.rs` | Project each page's groups, decoration, background, notes, and number into slide objects. |
| Create | `crates/peitho-core/src/keyx/test_support.rs` | Assemble probe packages from completed emitters behind `keyx-test-support`. |
| Modify | `crates/peitho-core/src/lib.rs` | Expose the sealed Keynote export entry point. |
| Modify | `crates/peitho-core/src/pptx/mod.rs` | Supply a narrow borrowed emission view. **PowerPoint-attested.** |
| Modify | `crates/peitho-core/src/pptx/design.rs` | Supply read-only RGB channels. **PowerPoint-attested.** |
| Modify | `Cargo.toml`, `Cargo.lock`, `crates/peitho-core/Cargo.toml`, `crates/peitho/Cargo.toml` | Declare dependencies and the non-default test-support feature. |
| Create | `crates/peitho/tests/export_keyx.rs` | Exercise package structure, supported content, and CLI output. |
| Create | `crates/peitho/tests/util/keyx_schema.rs` | Fetch, authenticate, cache, and run Apple's schemas. |
| Create | `crates/peitho/tests/util/keyx_package.rs` | Independently inspect emitted ZIPs and resolve references. |
| Create | `crates/peitho/tests/util/keyx_fixtures.rs` | Build supported-form probe inputs and the existing PPTX fixture matrix. |
| Create | `crates/peitho/tests/fixtures/keyx/schema.sha256` | Pin the schema archive digest, without schema contents. |
| Modify | `crates/peitho/src/main.rs` | Declare and dispatch the Keynote subcommand. |
| Create | `crates/peitho/src/export_keyx.rs` | Own the Keynote CLI driver and export error presentation. |
| Modify | `crates/peitho/src/labels.rs` | Render the diagnostics stream for the selected application. |
| Create | `crates/peitho/src/tests/keyx_export_tests.rs` | Test driver failures and diagnostics before publishing bytes. |
| Create | `scripts/keyx-keynote-check.sh`, `scripts/keyx-keynote-check.swift` | Run the development-machine Keynote inspection and image comparison. |
| Create | `docs/testing/editable-keyx-keynote.md` | Maintain the acceptance checklist and actual run record. |
| Create | `crates/peitho/tests/keyx_keynote_attestation.rs` | Require an acceptance record matching exporter source bytes. |
| Modify | `.github/workflows/ci.yml` | Cache the authenticated schema for portable and Chrome tests. |
| Modify | `site/content/guide/cli.md` | Document the approved command and observed editing behavior. |
| Modify | `CLAUDE.md` | Record Keynote export invariants and acceptance gates. |
| Modify | `docs/plans/2026-12-07-keyx-export.md` | Record the six implementation-time measurements beside their tasks. |

Only two files under `pptx/` change. The exact new crate-internal surface is:

```rust
impl ImageBytes { pub(crate) fn emission_input(&self) -> EmissionInput<'_>; }
pub(crate) struct EmissionInput<'a>; // Private fields; constructed only above.
impl<'a> EmissionInput<'a> {
    pub(crate) fn design(&self) -> &'a design::DesignInput;
    pub(crate) fn pages(&self) -> impl ExactSizeIterator<
        Item = (design::LayoutId, &'a layout::PageOverrides<std::sync::Arc<NativeImage>>)>;
    pub(crate) fn diagnostics_with(&self, emission: Vec<capture::CaptureDiagnostic>) -> Vec<capture::CaptureDiagnostic>;
}
impl design::RgbColor { pub(crate) fn channels(self) -> [u8; 3]; }
```

The view reads private `ImageBytes.derived` / `.pages`, obtains each original layout ID inside `pptx`, and invokes the existing diagnostic deduplicator. `LayoutId`, `DesignInput::identified_layouts`, `NativeImage::{bytes,kind}`, and derivation's public read accessors already have sufficient visibility. Read `DerivedLayouts`, `PageOverrides`, `SlotGroup`, `SlotGeometry`, `ParagraphOverrides`, `RunOverrides`, tables, and picture placement through those accessors. Keep `PageOverrides::layout_id` restricted to `crate::pptx`; expose its value only through the view. Do not widen `derive`, raw capture results, constructors, fields, XML helpers, or the PPTX slide/package emitters. Move no code.

Freeze these two additions in Task 4. Invariant (5) requires that task to rerun the **whole** [PowerPoint checklist](../testing/editable-pptx-powerpoint.md), package/XSD checks, host Chrome matrix, pinned visual test, and no-repair script, then record the actual outcomes and hash. Leave `layout.rs`, `layout/derivation.rs`, `slide.rs`, `package.rs`, `capture.rs`, `measure.rs`, `test_support.rs`, the page-side measurer, bootstrap, image orientation, and `src/cdp/**` unchanged.

## Delivery rules

Each numbered task is one red → green → refactor cycle. Test snippets specify concrete assertions and new fixture-helper contracts, implemented in the listed support files. Before final composition, test support assembles completed emitters directly; no public alternate builder, fabricated production capture, or unfinished production fallback is introduced. Commands below are for the future implementation, not this document-writing change.

All package identities are created with their objects: invariant package-branded `LayoutRef`, layout-owned `PlaceholderRef`, kind-specific `PresetRef<K>`, and `DataRef`. Constructors and string serialization are private to registration. References cannot be created from strings; reject foreign-package handles at compile time and a foreign-layout placeholder before serialization. Bind the existing typed source `LayoutId` to the newly minted layout handle once; never recover a layout by its display name. Preset parents also use minted handles and can reference only already-created parents.

Convert checked EMU to points with `/ 12700.0` and hundredths of a point with `/ 100.0` at the emitter boundary. Alpha/crop fractions use `/ 100000.0`; RGB uses channels `/ 255.0`. Keynote tracking is an em fraction: divide checked letter spacing by effective checked font size, both in hundredths. Its numeric baseline shift is points: multiply the checked baseline fraction by effective font size in points. Use exact line spacing in points. Never convert back to CSS pixels or repeat derivation's votes, grouping, native classification, capture, or font probing.

Task 1 ends with reference checks and a manual Keynote 16 open; Task 2 adds schema validation. Later content tasks also run `cargo test -p peitho --test export_keyx keyx_schema_` and open their artifact in Keynote 16 using `com.apple.Keynote`. Register every completed content fixture in `fixtures::completed_packages()` for that schema suite. In each measurement task, append a **Measured** paragraph to that task in this plan before implementing the dependent mapping: versions, input/package hashes, requested values, observed values, selected mapping, and artifact paths. Copy acceptance outcomes into `docs/testing/editable-keyx-keynote.md`. An unperformed measurement or failed layout-following check is an unmet gate, not permission to guess, silently drop content, change decision 8, or claim completion. Keynote `.keyx` export is menu-only; scripts may open it, inspect it, export slide images, and save an edited test copy as `.key`.

`KEYX_ARTIFACT_DIR=.screenshots/keyx` retains named packages and matching source decks across reboots; `.gitignore` already ignores `.screenshots/`. Chrome tests are explicitly ignored with a requirement message, run serially in the existing CI e2e job with `PEITHO_CHROME_PATH`; a requested Chrome test without Chrome fails. Keynote checks run on the development Mac, never as a silently skipped CI test.

## Ordered tasks

### 1. Prove the typed container and open the minimal package

**Dependencies:** None. **Goal:** Generate one layout, one title placeholder, and one slide, then open it in Keynote 16 before adding other emitters.

**Files:** `keyx/{mod,model,package,test_support}.rs`, core `lib.rs`, core/Peitho Cargo manifests, `tests/export_keyx.rs`, `util/keyx_{package,fixtures}.rs`, Keynote checklist.

**Test:** `keyx_minimal_package` checks deterministic bytes, the three JSON entries, and reference resolution; an empty `Data/` needs no ZIP entry.

```rust
let bytes = fixtures::minimal_title_package()?;
let package = KeyxPackage::read(&bytes)?;
package.assert_all_references_resolve()?;
assert_eq!((package.layout_count(), package.slide_count()), (1, 1));
assert_eq!(bytes, fixtures::minimal_title_package()?);
fixtures::retain("minimal.keyx", &bytes)?;
fixtures::retain_minimal_source()?;
```

**Implementation:** Use serde structs/enums with finite point values, omitted-versus-null fields, and branded references. Register objects/references atomically; write UTF-8 `main.json`, `presets.json`, `{"package_version":"1.0"}` in `manifest.json`, and flat `Data/` resources with fixed ZIP order, timestamps, permissions, and compression. The independent checker imports no emitter model: walk all preset/parent/layout/indirect-resource references, including preset payloads. Reject duplicate entries/targets, missing targets, parent cycles, and escaping resource paths with JSON pointers.

```rust
Package::build(SizePt::new(960.0, 540.0)?, |mut p| {
    let paragraph = p.add_paragraph_preset(fixtures::title_style());
    let textbox = p.add_textbox_preset(paragraph, fixtures::probe_text_layout());
    let layout = p.add_layout("minimal");
    let title = p.add_title_placeholder(layout, textbox, fixtures::title_frame());
    p.add_slide(layout).fill_text(title, "Title")?;
    p.finish()
})
```

Declare `keyx-test-support = []` in core and enable it only on Peitho's dev-dependency alongside `pptx-test-support`; gate raw probe construction behind it. Retain an equivalent source deck for later PDF comparison.

**Verification:**

```sh
KEYX_ARTIFACT_DIR=.screenshots/keyx cargo test -p peitho --test export_keyx keyx_minimal_package -- --exact --nocapture
open -a "/Applications/Keynote Creator Studio.app" .screenshots/keyx/minimal.keyx
```

Record the version, package hash, observed layout/title/slide count, and open outcome in the Keynote checklist before Task 2. No Swift helper yet.

### 2. Add the authenticated Apple schema harness

**Dependencies:** 1. **Goal:** Validate every emitted form on all platforms, with explicit cold-cache network requirements.

**Files:** `Cargo.toml`, `Cargo.lock`, `crates/peitho/Cargo.toml`, `util/keyx_schema.rs`, `tests/export_keyx.rs`, `fixtures/keyx/schema.sha256`, `.github/workflows/ci.yml`.

**Test:** `keyx_schema_emitted_packages` validates every completed fixture and rejects missing required fields/wrong enums with instance/schema pointers. `keyx_schema_cache_` tests inject downloads for cold/offline failure, warm success, corruption/hash mismatch, and unresolved schema references.

```rust
for bytes in fixtures::completed_packages()? {
    schema::validate(&KeyxPackage::read(&bytes)?)?;
}
assert!(schema::validate(&fixtures::invalid_enum_package()?).is_err());
assert!(cache_with_failing_download().load().is_err());
```

**Implementation:** Add dev-only [`jsonschema`](https://docs.rs/jsonschema/0.64.1/jsonschema/) (draft 2020-12, default remote resolution disabled) and [`ureq`](https://docs.rs/ureq/3.6.0/ureq/) with Rustls. Fetch `https://developer.apple.com/download/files/keynote-interchange-format-json-schema.zip` with a 30-second deadline. Pin SHA-256 `8d72b25e155597dbab95b18b208e193146f31de5009e005b13c6a449ffdea6d3`, computed from the design experiment's archive; a fresh download must match, never automatically repin. Cache `schema.zip` under a digest-named directory in `PEITHO_KEYX_SCHEMA_CACHE`, default `.screenshots/keyx/schema-cache` at the repository root. Authenticate before atomic installation and on every read. CI caches that directory keyed by the pin file. Commit no Apple schema.

Load the archive's 242 JSON schemas into a registry under one synthetic base URI; prohibit other retrieval. Validate `main.json` against `Presentation.schema.json`, manifest against `Manifest.schema.json`, and preset entries against `Preset.schema.json` under `KeynoteInterchangeFormat-JSONSchema/`.

```rust
let schemas = schema::load_pinned()?;
schemas.validate("Presentation.schema.json", &package.main)?;
schemas.validate("Manifest.schema.json", &package.manifest)?;
for preset in &package.presets {
    schemas.validate("Preset.schema.json", preset)?;
}
```

Only `keyx_schema_warm_cache`, `keyx_schema_emitted_packages`, and ignored `keyx_schema_export_fixture_matrix` acquire the pinned schema. Plain `cargo test --workspace` runs the first two: a cold cache needs network. Other tests do not fetch it. Offline without a verified cache, fail with this message, followed by URL, cache path, expected hash, and transport-error context:

```text
Keynote schema validation did not run: no verified cached schema and download failed.
While online, warm the cache with:
cargo test -p peitho --test export_keyx keyx_schema_warm_cache -- --exact --nocapture
```

No silent skip or offline opt-out; a verified warm cache works offline. Corruption, changed archive, or missing schema also fails loudly.

**Verification:**

```sh
cargo test -p peitho --test export_keyx keyx_schema_warm_cache -- --exact --nocapture
cargo test -p peitho --test export_keyx keyx_schema_
```

**As built (2026-12-08):** Uses jsonschema 0.65.0 because 0.64.1 did not finish compiling Apple's reference graph; an HTTPS-only curl request with a 30-second limit replaces ureq to avoid aws-lc C/assembly builds. Apple's schemas are open-world: unknown or misspelled keys pass. Preset.schema.json itself only constrains `properties` to an object. Peitho adds its own stricter check for two emitted reference sites: Textbox's `preset_identifier` uses Stylesheet.ShapeStyle.ShapeProperties.schema.json, and ParagraphProperties' own `preset_identifier` uses ParagraphProperties.schema.json. Parents retain their descendants' kind; mixed-kind uses, unsupported reference sites and unused presets fail. Later tasks add mappings with the emitter that needs them. Measured 2026-12-08: all three k16 packages, hand2.keyx, mini.keyx and tour.keyx, are rejected at their first unsupported reference site, `main.json#/slides/0/contents/0/object/textbox/text/paragraphs/0/list_style/preset_identifier: unsupported reference site`. mini.keyx and tour.keyx also each contain 6 tableName-N-shapeStyle presets with `paragraph_properties: null`; ShapeProperties' non-null reference would reject those values once the unsupported sites are mapped, so that later task must decide how to handle this case. This gate covers Peitho's emitted packages, not arbitrary Keynote output, and does not replace reference checks or opening in Keynote. The e2e cache step is forward wiring for the later ignored `keyx_schema_export_fixture_matrix`; it has no consumer yet.

### 3. Add the Keynote check script and measure warnings

**Dependencies:** 2. **Goal:** Inspect real Keynote 16 imports and produce slide comparisons for human acceptance.

**Files:** Both Keynote scripts, fixture helpers, `tests/export_keyx.rs`, Keynote checklist.

**Test:** Open the minimal package and deliberately broken preset/layout/resource/style copies. Check the good document's structure and view its PNG/PDF comparison.

```swift
let count = try readSlideCount(document)
let title = try readTitle(document)
assert(count == 1 && title == "Title")
```

**Measurement 6, inside this task:** Bring each document frontmost; record the Warnings panel's actual text per dropped-content kind, including cases with no panel. Determine whether Accessibility can read it and assert absence. Record the result here and in checklist checks 1–2 before implementing the detector. Unreadable warning state prints `manual warnings inspection required`, retains artifacts, and returns a distinct nonzero status; recorded screen inspection is then required. Open alone never proves no warnings.

**Implementation:** Add positional modes `open FILE OUTDIR` and `compare FILE DECK OUTDIR`. Resolve `com.apple.Keynote`, require major version 16, inspect a scratch copy, and close only that copy. Compare mode exports every slide as PNG, runs the built Peitho binary's `export pdf DECK -o OUTDIR/reference.pdf`, renders PDF pages with PDFKit at the Keynote images' size, and writes side-by-side images for a human to view. Use `PEITHO_BIN` (default `target/debug/peitho`). Fail on slide-count/aspect-ratio mismatch or a 60-second operation/export timeout.

```swift
let images = try exportSlideImages(keynote, scratchCopy, deadlineSeconds: 60)
let reference = try renderPDF(referencePDF, at: images.map(\.size))
try writeSideBySide(images, reference, outputDirectory)
```

**Verification:**

```sh
scripts/keyx-keynote-check.sh open .screenshots/keyx/minimal.keyx .screenshots/keyx/minimal-open
scripts/keyx-keynote-check.sh compare .screenshots/keyx/minimal.keyx .screenshots/keyx/minimal-source/deck.md .screenshots/keyx/minimal-compare
```

**As built** — the script does not assert the minimal structure (`count == 1 && title == "Title"`) as the snippet above does: the same script opens the broken probes, whose structure legitimately differs, so it writes `structure.txt` and the checklist has a person read it.

**Measured** — Measurement 6, by hand on 2026-12-08 (Keynote 16.0, macOS 27.2.1, Japanese UI), before the detector was written.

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

The detector requires the measured text as well as the line-count shape; English menu titles are an unmeasured convenience and English panel text requires manual inspection. An exit status of 0 establishes only the measured no-warnings state, which includes the silent missing-preset case; it does not establish that content survived or that the slide looks right. Later measurement, same day: the panel is hidden while Keynote is not the active application, the Warnings menu item is disabled when no document is open, and the panel's own close button hides it in every state. Script run results are in the checklist's run record.

### 4. Read sealed derivation output and bind slide layouts

**Dependencies:** 3. **Goal:** Reuse the original derived layout identity, declaration order, geometry, and group partition without exposing mutable derivation state.

**Files:** `pptx/mod.rs`, `pptx/design.rs` (**both attested**), `keyx/{mod,model,layout,test_support}.rs`, test fixture/package helpers, `tests/export_keyx.rs`, the PowerPoint and Keynote checklist records.

**Test:** `keyx_layout_binding` uses one captured fixture with ordered `title`, `zeta`, image, `alpha` slots, a layout without title, and an unfilled slot. Assert one title, first other text-bearing placeholder as body, remaining text/image slots tagged with their source slot name; an unfilled slot stays absent with its existing note. Assert distinct source layouts remain distinct even when backgrounds match.

```rust
assert_eq!(package.placeholder_kinds("ordered")?, [
    DefinedTitle, DefinedBody, Tagged("image"), Tagged("alpha"),
]);
assert_eq!(package.slide_layout_ids()?, package.expected_layout_bindings()?);
package.assert_all_references_resolve()?;
```

Land the two accessor additions in ONE commit so PowerPoint acceptance runs once; the full manual checklist requires the author at the machine; schedule it.

Rejected: a sibling emitter without an accessor cannot read private `ImageBytes.derived` / `.pages`.

**Implementation:** Add exactly the view and RGB accessor listed above. Register Keynote layouts from `DesignInput::identified_layouts`; keep a typed source-ID → `LayoutRef` binding, then emit pages in the view's original order. Map the already ordered `LayoutInput::placeholders` according to decision 8. Only `SlotGroup::Placeholder` and first-image `PicturePlacement::Placeholder` use those handles; later groups are user objects. Add the minimal typed image object for this attachment probe, using Task 1's resource registration. Preserve the existing missing-placeholder/frame errors as located export failures.

```rust
let input = images.emission_input();
let layouts = LayoutBindings::register(&mut package, input.design())?;
for (source_id, page) in input.pages() {
    let layout = layouts.get(source_id)?;
    fixtures::emit_layout_probe(&mut package, layout, page)?;
}
```

**Measurement 4, inside this task:** Use generated title/body/tagged-text/tagged-image probe objects. Move each layout placeholder, change text font/size/color, and create a new slide from the layout. Record existing-slide and new-slide results, including tagged image replacement behavior. Verify attachment by observed edits, not repeated geometry. Keep decision 8's mapping; a failed follow test blocks the mapping until its cause is resolved. Record results here and in checklist checks 3–5. This probe establishes attachment; Task 10 measures full picture painting.

**As built** — differences from the sketch above:

- `LayoutBindings::get` does not exist, and `register` is private to `keyx::layout`: `emit` registers the layouts itself and yields `(&BoundLayout, page)` pairs, so a `LayoutId` from another derivation cannot be looked up and there is no missing-layout error.
- `pptx::build` now calls `EmissionInput::diagnostics_with` instead of repeating "derived, then emission, then deduplicate", so that rule has one definition. This is the only edit to existing PPTX code; the package bytes and diagnostics are unchanged.
- The two attested files carry no `cfg`: `keyx::{model, package, layout}` compile in every configuration behind a dead-code allowance in `keyx/mod.rs`, which a later task removes when the command uses them. Only `test_support` stays behind `keyx-test-support`.
- `Package::add_data_resource` deduplicates by kind and bytes.
- The independent checker, not one test, requires every placeholder object of a slide to match exactly one object of that slide's layout, and every user object to carry no placeholder information.
- The fixture has a fourth layout, `clash` (text slots `zeta`, `body`, no title), for the name-clash measurement below.
- `emit_layout_probe` in `test_support` walks a page's groups the way `pptx/slide.rs` does. It is a probe: the production walk of the slide task replaces and deletes it. Two probe choices currently live in `keyx::layout::emit`/`register`, not in `test_support`, and are not part of decision 8: `emit` takes a sample PNG, registers it even when no layout has a picture placeholder, and gives it to every tagged image placeholder; and every text placeholder's layout text, the defined title's included, is its slot name. The slide and picture tasks replace both.
- `cargo test -p peitho-core --doc` runs no Keynote doctest (they need `keyx-test-support`); `cargo test --workspace` runs them.

**Measured** — Measurement 4, 2026-12-08, Keynote 16.0 (macOS 27.2.1, Japanese UI), package `layouts.keyx` SHA-256 `8ffffa726a9b899918e705a52d5f77024a088237a986c27aed1f63ecf04ada80`. Method: a scratch copy opened in Keynote; layout items edited and slides added through Keynote's scripting interface (not the layout editor UI); every item's position, size, font, size and colour read back before and after; slide images exported and looked at. `scripts/keyx-keynote-check.sh open` on the same package returned 0 (no warnings).

Edits: every item of layout `ordered` moved by (+60, +40) and its text set to Courier 30 pt red; in `clash` the defined body moved to (300, 200) and the tagged `body` placeholder moved to (500, 400) and set to 40 pt.

| Object | Result |
|---|---|
| Slide 1 (`ordered`, no overrides): title, body, first image, tagged text `alpha` | all four took the new position and the new font, size and colour |
| Slide 1: the later text group and the second image (user objects) | unchanged |
| Slide 3 (`ordered`, title and first image carry their own position) | title stayed at (42, 60) and the image at (537, 150); title text took the new font, size and colour; body and `alpha` followed fully |
| Slides on `untitled` and `twin` | unchanged, as were those layouts |
| Slide 5 (`clash`) | the defined body moved to (300, 200) and kept 18.38 pt; the tagged `body` placeholder moved to (500, 400) and became 40 pt: Keynote keeps a tagged placeholder named `body` distinct from the defined body |
| New slide from `ordered` | four items at the edited layout positions with the edited text style: empty title, empty body, the image placeholder with the layout's sample image, and the tagged text placeholder |
| New slide: tagged text placeholder | contains the layout text (`alpha`) as real text, drawn in full colour on the exported slide image; the defined title and body are empty |
| New slide: tagged image replaced with a 300 × 300 PNG | the image kept the placeholder's position and 90 × 45 size |
| New slide from `clash` | empty defined body at (300, 200); tagged placeholder at (500, 400), 40 pt, containing `body` |

Selected mapping: decision 8 as specified; attachment is confirmed for the defined title, the defined body, tagged text and tagged image, on existing and new slides. Consequence for the slide task: whatever text a tagged text placeholder has in the layout appears as content on every new slide made from it, so the production emitter must choose that text deliberately (the probe uses the slot name). Not measured: the same edits made by hand in the layout editor; how the replacement image is cropped or scaled inside the frame (Task 10); slot names equal to Keynote's other predefined kinds (`object`, `slide_number`); a picture slot named `title`, which becomes a tagged `title` placeholder. Side effect seen: after the scripted edits Keynote autosaved the imported document as a `.key` in its iCloud documents folder; it was moved out afterwards. Artifacts: `.screenshots/keyx/m4/` (before/after item lists, slide images, the edited `.key`).

**Verification:**

```sh
KEYX_ARTIFACT_DIR=.screenshots/keyx cargo test -p peitho --test export_keyx keyx_layout_binding -- --exact --nocapture
cargo test -p peitho-core --doc
scripts/keyx-keynote-check.sh open .screenshots/keyx/layouts.keyx .screenshots/keyx/layouts-open
cargo test -p peitho-core --test pptx_package --test pptx_xsd
cargo test -p peitho --test export_pptx
PPTX_ARTIFACT_DIR=/private/tmp/peitho-pptx-review cargo test -p peitho --test export_pptx -- --ignored --test-threads=1 --skip pptx_visual_fidelity_and_regression
scripts/pptx-e2e.sh cargo test -p peitho --test export_pptx pptx_visual_fidelity_and_regression -- --ignored --exact --test-threads=1
scripts/pptx-powerpoint-check.sh /private/tmp/peitho-pptx-review/*.pptx
cargo test -p peitho --test pptx_powerpoint_attestation
```

The last command passes only after the full existing PowerPoint checklist, including its additional links/notes/orientation decks, is rerun and honestly recorded. Do not replace the hash merely to make it pass.

### 5. Put layout styles in presets and measure text geometry

**Dependencies:** 4. **Goal:** Let layout style edits affect inherited slide text while preserving the measured first-line position.

**Files:** `keyx/{model,package,layout,text}.rs`, fixture/package helpers, `tests/export_keyx.rs`, Keynote checklist.

**Test:** `keyx_presets_and_text_geometry` covers title/body/tagged slots, short/wrapped text, Latin/Japanese text, centered/right text, measured first-line displacement, and keyed style overrides. Assert a paragraph preset plus text-box preset for each text placeholder, the same text-box reference on layout/slide, and omitted run style for inherited text.

```rust
assert_eq!(package.slide_box_preset(0, "title")?, package.layout_box_preset("title")?);
assert!(package.first_title_run()?.get("style").is_none());
assert_eq!(points_from_emu(12700), 1.0);
assert_eq!(points_from_hundredths(4200), 42.0);
```

**Measurement 1, inside this task, before finalizing preset properties:** Compare the derived text frame and first line with Keynote for padding on all four edges, top/center/bottom `vertical_alignment`, `shrink_to_fit`, paragraph space-before, line pitch, wrapping, and keyed overrides. Include a box too small for its text. First measure whether the retained family name plus bold/italic selects the right Latin and Japanese faces in Keynote 16. If it does, use it. If it does not, **STOP and report to the author**: the only correct PostScript-name source is Chrome's font probe (`CSS.getPlatformFontsForNode` reports `postScriptName`); carrying it changes attested wire/capture files and requires a new author decision. No name synthesis or silent substitution. Derivation has already placed the frame at the first line and normalized its first paragraph's spacing for PowerPoint; measure how Keynote interprets that frame, avoiding a second inset or gap. Record the accepted text-box properties, verified font selection, and any correction expressed in retained checked units here and in checklist check 3. Do not infer a correction from PowerPoint behavior.

**Implementation:** Add paragraph and text-box preset registration using typed handles. Convert colors through the new channels accessor plus existing alpha; carry measured font, size, alignment, tracking, spacing, and indent. Emit no built-in preset name without registering it. Preserve explicit `false`/zero differences. Higher list levels use sparse paragraph presets inheriting the slot's base preset for properties that differ from level one; do not claim the format supplies editable per-indent layout styles. Verify this preset chain in Keynote with layout edits.

```rust
let paragraph = presets.paragraph(slot_style)?;
let textbox = presets.textbox(paragraph, measured_text_layout)?;
layout.bind_text_placeholder(slot, textbox)?;
slide.use_text_placeholder(slot, textbox)?;
```

**Measured** — Measurement 1, 2026-12-08, Keynote 16.0 (macOS 27.2.1, Japanese UI). Packages: `text-probe.keyx` SHA-256 `87d093df43c33c18c61bf282a23f5ecda8e888efb1633f23275386f95ebc8ec0` (54 one-object slides generated through `test_support`; each changes one property from a common Helvetica 24 pt, exact 30 pt pitch, zero padding, top-aligned 852 × 240 pt box at (54, 96)) and `text-geometry.keyx` `49bac4e1fddc0f90f6941a0f4f046fed285aa9945105d1ae7bdacde47ed6bd13`. Method: scratch copies opened in Keynote; item position, size and font read through the scripting interface; slides exported as 960 × 540 PNGs (1 px = 1 pt) and the ink rows and columns of every line measured. Earlier probe revisions (`60b711ae…`, `6461ddbc…`, `e39a2824…` with the first 35 slides, `fc41644e…` with 47, `0c3ca67a…` with 49) gave the same values for the objects they shared; the layout-edit row was measured on the earlier `text-geometry.keyx` `6cc61f51…`, which still had list paragraphs.

| Requested | Observed |
|---|---|
| family `Helvetica` with bold / italic flags | `Helvetica`, `Helvetica-Bold`, `Helvetica-Oblique`, `Helvetica-BoldOblique` |
| family `Hiragino Sans` with bold / italic flags | `HiraginoSans-W3` (regular, italic), `HiraginoSans-W6` (bold, bold italic); the family has no italic face |
| padding 0 | ink starts at the frame's x; first line at the frame's top |
| padding left / top 12 | text moved right / down by 12 |
| padding right 12, 240 pt wide box | lines wrap 12 pt earlier |
| padding bottom 12, bottom-aligned | block 12 pt higher than without it |
| vertical alignment center / bottom, 90 pt of text in 240 pt | block 75 / 150 pt lower |
| `shrink_to_fit` true, text fits | no change |
| `shrink_to_fit` true, 24 pt box | text scaled down |
| `shrink_to_fit` false, 24 pt box, valid height | only the first line is drawn; the others are not drawn at all |
| `height_valid` false, 24 pt box (layout placeholder, slide placeholder, user text box) | Keynote reports 852 × 90 at the same position and draws every line |
| `height_valid` false with center / bottom alignment | the box grows from its centre / bottom edge (reported y 63 / 30), so the first line moves |
| slide placeholder without `geometry` | not inherited from the layout: placed at (0, 0), 100 × 100 |
| `width_valid` false, 240 pt wide | no wrapping; width becomes the text's own (748 reported) |
| paragraph preset `space_before` 18 | not applied to the first paragraph of the box; later paragraphs 18 pt lower each |
| paragraph `style` with only `space_before` | the paragraph loses the box's paragraph preset and is drawn in Keynote's default 12 pt style |
| paragraph `style` with `preset_identifier` and `space_before` | that paragraph 18 pt lower, style kept |
| `line_spacing` exact 30 / 48 | pitch exactly 30 / 48; first baseline about 24.5 / 38.5 pt below the frame top (about 0.8 × pitch) |
| `line_spacing` relative 1 / 1.25 | pitch depends on the line's glyphs: 26 then 41 pt, and 33 then 48 pt, for a Latin line followed by lines with Japanese |
| family `Times New Roman` regular / bold / italic | `TimesNewRomanPSMT`, `TimesNewRomanPS-BoldMT`, `TimesNewRomanPS-ItalicMT` |
| family `Courier New` bold; `Hiragino Mincho ProN` bold | `CourierNewPS-BoldMT`; `HiraMinProN-W6` |
| family `Peitho Missing Family` (not installed) | drawn in Helvetica; Keynote's own import warning names the missing font |
| Japanese text in a Helvetica run | scripting reports Helvetica as the text's font (reading `font of character` one character at a time fails); the glyphs are a gothic fallback face Keynote chose |
| run style with only `bold`, only `font_size`, or only `font_name` | that run alone changes; the rest of the run's style stays the paragraph's |
| `\n` or U+000B inside a run string | a paragraph break: the preset's space-before is applied (48 pt between lines at pitch 30, space-before 18) |
| U+2028 inside a run string | a line break inside the paragraph (30 pt) |
| paragraph with `left_indent` 18 and `first_line_indent` 6, no list | first line starts 6 pt from the frame, later lines 18 pt: both are measured from the frame |
| `tracking` 0.1 at 24 pt, 19 characters | the line is 43 pt wider than with tracking 0: 2.4 pt per character, a fraction of the font size |
| `right_indent` 100 in the 852 pt box | lines wrap 100 pt before the frame's right edge |
| alignment center / right / justified | lines centred on the frame's centre / ending at its right edge / filling the column except the last line |
| layout text set to Courier 30 pt (`text-geometry.keyx`, scripted) | the title, body and tagged text of the three inheriting slides became Courier 30 pt; the keyed-override title on slide 4 kept its own font |

Selected mapping:

- The retained Latin family name with the bold and italic flags is written as is; Keynote picked the right faces for the five families measured, including three whose PostScript names differ from the family name, so the plan's STOP condition did not apply. A family Keynote does not have is reported by Keynote's own import warning. Weights other than regular and bold, and webfonts installed only for the browser, were not measured.
- The East Asian typeface of the derived font pair is written by splitting runs by script (author decision 2026-12-08, Issue #867; built and measured 2026-12-09). The effective pair of a run is its own overrides over the paragraph's base pair. When the two families are equal the run is written as before, byte for byte. When they differ, the run is cut into maximal stretches of characters with the same answer from the pptx capture's `east_asian` classifier (one definition, used by both exporters), and the East Asian stretches carry the East Asian family as a character-style `font_name`; every other property and the link are repeated on each stretch. Variation selectors (U+FE00–FE0F, U+E0100–E01EF) and the joiners U+200C/U+200D never start a stretch: they stay with the character before them. That set is `script::script_neutral`, defined outside the attested files and pinned by a parity test against the pptx font-probe collection, which skips the same code points inline; the pptx side should call the shared function at its next attested change. Presets keep the Latin family. The split is inside the only constructor of a styled run (`keyx/text/runs.rs`), so slot text, list item text, code, table cells, free text boxes, layout sample text and page-number text (literal and the suffix of an automatic number) cannot bypass it; the only authored text without a style is speaker notes, through a constructor named for them (counted line breaks and the empty number prompt are also style-less, and carry no authored text).
  - Limits that follow from the shared classifier: punctuation and symbols it calls Latin (`…`, `※`, `→`, `—`, curly quotes, `★`) inside Japanese text are written in the Latin family, so Keynote draws them in the Latin face or its own fallback, not in the pair's East Asian face. List bullet labels carry no font: the page's marker vocabulary yields only `•`, `◦` and `▪`, none of them East Asian (pinned by a test through the real derivation), and Apple's format has one label font per list style, not per level.
  - **Measured** in Keynote 16.0 with Helvetica + Hiragino Mincho ProN (`text-probe.keyx` slides 231–241, SHA-256 `3095e36b2067134b3d06c40c409452bbb80d687f94f604b73f0069dfe2e1ad0a`, 242 slides): the East Asian stretch is drawn in Mincho in a paragraph, a list item, a table cell, inline code (the highlight is continuous), a literal number text and the suffix of an automatic number; the control with an equal pair shows Keynote's gothic fallback; a link cut into three stretches is drawn with one continuous underline; in a bold italic run the Mincho stretch is bold and upright (the face has no italic). `葛` followed by U+E0100 is drawn in Mincho with no stray glyph or gap; whether the selected variant differs from the plain glyph could not be told at 1 px per point. Free text boxes and layout sample text were not among the probes; Rust tests cover them. The faces were read from exported slide images.
  - Slide 242 (after merging Issue #886): a rounded descendant box — the `pre` of a titled code block, radius 16 px, 2 px border — is drawn by Keynote as a rounded rectangle with its fill and stroke, behind the code text and inside the square outer box.
- A line break inside a paragraph is U+2028 (`KEYNOTE_LINE_BREAK`), never `\n`. Run text that itself contains `\n`, `\r`, U+000B, U+000C, U+0085 or U+2029 is an emission error: Keynote was measured to start a paragraph or line at `\n`, U+000B and U+2028 (the table above), and `\r`, U+000C, U+0085 and U+2029 are refused without a measurement.
- `Text` carries the text-box preset it was built against, and filling a placeholder with text built for another preset is an error.
- Task 5 maps only paragraph geometry and the six run properties. A list, bullet, link, underline, strike, baseline shift, highlight, code box, painted shape-owned box or decoration, on any fragment of any group, makes emission fail with an error naming the task that owns it (6, 7 or 8); nothing is dropped. A level whose style has a native marker gets `left_indent` only: the hanging indent derivation computed is PowerPoint's marker column, and Task 7 measures what Keynote's list style needs.
- Every text box is top-aligned with zero padding and `shrink_to_fit` false, and its geometry is the derived frame with `width_valid` true and `height_valid` false (`TextFramePt::new` is the one constructor). The derived height is therefore a hint: Keynote never drops a line that Chrome fitted, and the first line stays at the frame's top.
- A slide placeholder always carries its geometry, inherited frames included.
- A paragraph override always names the paragraph preset it refines (`ParagraphFormatting` can only be built from the box's own preset set). A run override is sparse: an omitted character property keeps the paragraph's value (measured).
- Line spacing is `exact` with the derived pitch, and the first paragraph's space-before stays the normalised zero. Keynote places the first baseline of an exact-pitch line where PowerPoint does for `a:spcPts`, so the frame derivation built for PowerPoint is used unchanged.

Not measured, and why it matters: the vertical position against Chrome. Chrome centres a line's extra leading, while Keynote (like PowerPoint) puts the baseline about 0.8 × pitch down, so text sits lower than in the PDF by an amount that depends on the font and the pitch (Task 3's `compare` saw about 4 pt for a 42 pt title). `export pptx` has the same offset. Correcting it needs the font's ascent, which is not on the measurement wire; that would be a change to attested files and an author decision. It becomes measurable against the PDF once a real deck can be exported. Also not measured: `width_valid` false as a policy (not used), list levels in Keynote's layout editor, and edits made by hand instead of through scripting.

**Verification:**

```sh
KEYX_ARTIFACT_DIR=.screenshots/keyx cargo test -p peitho --test export_keyx keyx_presets_and_text_geometry -- --exact --nocapture
scripts/keyx-keynote-check.sh open .screenshots/keyx/text-geometry.keyx .screenshots/keyx/text-geometry-open
```

### 6. Emit paragraphs, sparse run styles, and editable code

**Dependencies:** 5. **Goal:** Preserve text content and native editing, including independent groups in mixed slots.

**Files:** `keyx/{model,text,slide}.rs`, fixture/package helpers, `tests/export_keyx.rs`.

**Test:** `keyx_text_differences` covers bold/italic/strike, inline-code highlight, fenced-code syntax colors/blank lines, counted hard breaks, whitespace, JSON control escaping, and text/table/text or multiple-code grouping. Compare effective output against the inherited `TextStyles` level plus overrides; inherited runs have no style and differing runs reference only their sparse character preset.

```rust
assert_eq!(package.plain_text()?, fixtures::expected_text());
assert_eq!(package.character_delta("bold-off")?, json!({"bold": false}));
assert!(package.character_delta("inline-code")?.get("background_color").is_some());
assert_eq!(package.text_group_count("mixed")?, 3);
```

**Implementation:** Traverse existing `SlotGroup` variants exhaustively. Use layout defaults for the placeholder group and `DesignInput::root_style` for free text groups; `EmptyText` explicitly accounts for positionless empty text. Preserve `break_before`, paragraph spacing/alignment/margins/first-line indent, baseline and highlight. Emit only `ParagraphStyleOverrides` / `RunStyleOverrides` plus the level-to-base differences from Task 5. Native code boxes and in-content decorations use `BoxInput` / `DecorationInput` and existing ownership in the same back-to-front order as PPTX. Serialize free text losslessly with serde JSON rather than applying XML character removal.

```rust
let style = presets.character_delta(run.style())?;
paragraph.push_breaks(run.break_before());
paragraph.push_run(TextRun::new(run.text(), style));
```

**As built** (2026-12-08):

- `keyx/slide.rs` owns the single page emitter. It audits the page, writes the page's paint shapes, and only then yields the slot groups, so a caller cannot emit text without the boxes behind it or with them in front. The traversal over `SlotGroup` is exhaustive: the placeholder group uses the layout's level presets, later text groups are free text boxes against the root style, `EmptyText` emits nothing but its paint is still audited, and tables, pictures and rasters fail with the task that owns them. The test-support probe calls this emitter with a scope parameter.
- A run that differs from its paragraph references a character preset that holds only the differing properties. Presets are deduplicated package-wide by that delta and have no parent; an inheriting run has no style. This replaces Task 5's inline run styles.
- Run properties added: `strikethrough` and `underline` (`single`), `baseline_shift` in points (the derived fraction times the run's own font size; Keynote's `baseline` enum is not used because it also shrinks the glyphs), and `background_color` for inline-code highlight.
- Code keeps its spaces, tabs and blank lines. A counted hard break is one style-less run of U+2028 characters, never part of a styled run; run text that itself contains U+2028 is an emission error like the other separators.
- One deck-level emitter value owns the design and the lazily registered root text preset, and the slide closure gets a handle that can only register presets and data and write that slide's objects.
- A shape-owned painted box and each in-content decoration become a Keynote `shape` behind the text, in the pptx emitter's order (slot, group, text fragments, content fragment; box before decorations), with the frame and corner adjustment derivation already computed for the stroke's centre line. A rounded box is a bezier path of four arcs. A stroke outside Keynote's 0.25–100 pt range is an emission error naming the property.
- Free text is written by serde JSON as is; control characters are escaped, not removed.
- The fixtures use a white slide so the Keynote renders can be read by eye.

**Measured** — 2026-12-08, Keynote 16.0 (macOS 27.2.1, Japanese UI). `text.keyx` SHA-256 `8ab2880a00a96b8e2706cea94c63013e1212fc3ef5f360434486aea413a7c386`; probes are slides 55–69 of `text-probe.keyx` `f89af46d5d5dc12309df2883293c5325018c4ff16d87319df3ce435d55cd8669`. Method: scratch copies, slide images exported and read by eye; the stroke position was read from the pixels.

| Written | Observed |
|---|---|
| run referencing a parentless character preset `{"bold": true}` (slides 55 and 56; slide 56 is named `char-preset-parented` but uses the same parentless production form beside an inline style) | only that run is bold; identical to the inline style with the same delta. A preset with a parent was not measured and is not written |
| `strikethrough` / `underline` `single` | struck / underlined run |
| `baseline_shift` positive / negative | run raised / lowered at its written size |
| `background_color` on a mid-line run | a highlight behind that run only |
| leading spaces, double spaces, a tab, an empty line between two U+2028 | all kept |
| U+0001, U+007F and a tab in a run | no warning on import |
| filled, stroked, rounded shape under a text box | drawn behind the text |
| 3 pt stroke on a shape whose path starts at x 31.5 (`text.keyx` slide 2) | the stroke covers x 30–33 on the left and 477–480 on the right: centred on the path, as derivation's centre-line frame assumes |
| stroked shape with `fill` absent and no preset | unfilled, no shadow; identical to an explicit alpha-0 fill |
| filled shape with stroke `empty` | no outline, no shadow |
| U+2028 as its own run before a highlighted or underlined run, and inside that run | no visible difference; the separate run is kept so the break never carries a style |

`open` on `text.keyx` returned 0 with the no-warnings line.

Not measured: positions of this content against Chrome (the fixture geometry is synthetic); `double` strike or underline and wavy underline (derivation carries on/off only); character presets edited in Keynote's UI.

**Verification:**

```sh
KEYX_ARTIFACT_DIR=.screenshots/keyx cargo test -p peitho --test export_keyx keyx_text_differences -- --exact --nocapture
scripts/keyx-keynote-check.sh open .screenshots/keyx/text.keyx .screenshots/keyx/text-open
```

### 7. Preserve list levels and numbering sequences

**Dependencies:** 6. **Goal:** Render native lists without importing PowerPoint's repeated-`startAt` semantics into Keynote.

**Files:** `keyx/{model,text}.rs`, fixture/package helpers, `tests/export_keyx.rs`.

**Test:** `keyx_lists` covers bullets, nested numbering, non-one starts, same-level interruption, continuation paragraphs, nested plain paragraphs, adjacent source lists, and the existing nine-level clamp. Pin label color independently of run color and explicit no-label style when a list ends.

```rust
assert_eq!(package.numbered_ordinals("sequence")?, [3, 4, 5, 7, 8]);
assert_eq!(package.list_levels("nested")?, [0, 1, 0]);
assert_eq!(package.last_paragraph_list_label()?, NoLabel);
assert_eq!(list_text_indent_ratio(25.5, 22.0), 25.5 / 22.0);
```

**Implementation:** Mint list-style preset handles, reference `list_style` on each paragraph, and write zero-based `list_level`. Resolve effective bullet/indent from its layout level plus paragraph overrides. `label_indent` is the label position in points; `text_indent` is `(text_start_pt - label_start_pt) / effective_font_size_pt`, never a point value. Reconstruct the sequence within each text container from `ListDecision` identity, fragment location, level, scheme, and run-start seed. Same-level interruption and scheme/scope changes reset it; deeper paragraphs preserve the parent counter. Write each actual ordinal explicitly as `list_start`, avoiding assumed continuation. Retain clamping notes; emit an adjacent-list warning only if Keynote actually merges the lists. Check these sequences in Keynote before accepting the mapping.

```rust
let ordinal = numbering.ordinal(fragment.location(), paragraph, effective.bullet)?;
out.list_style = Some(presets.list(effective.list_style())?);
out.list_level = Some(paragraph.level().number() - 1);
out.list_start = ordinal;
```

**As built** (2026-12-08):

- Every list paragraph names a list-style preset and a zero-based `list_level`; presets are deduplicated package-wide like the other presets. In a placeholder a list style carries the derived defaults of every level plus the paragraph's own effective level; in a free text box, which has one root style, it carries the levels up to the paragraph's own. Derivation votes a level's bullet, margin and hanging indent separately, so a level default can be a combination no paragraph has, with a negative label column or gap. Such an entry at a level the paragraph does not use is written as a no-label entry with zero indents instead of failing the export; it changes nothing Keynote draws, only what an item looks like after the user moves it to that level in Keynote. The paragraph's own level is still validated.
- One resolved value per paragraph (no label, bullet, or number with its ordinal) is the only source of the level properties, the paragraph's list reference with `list_start`, and the paragraph's indent pair, so a numbered label without an ordinal and a native label with a paragraph indent cannot be built. The indent mapping is one function. For a native label, `label_indent` is the label position (`margin_left + first_line`) and `text_indent` is the gap to the text (`-first_line`) divided by the font size of the paragraph's preset; the paragraph then contributes no indent of its own, because Keynote adds paragraph indents to the list's (see **Measured**). Where a level preset carries a non-zero indent, the list paragraph overrides both to zero. A paragraph without a label keeps the ordinary paragraph indents from Task 5 and a `none` label.
- The ratio divides by the paragraph preset's font size, never by a run's size. The first version used the first run's size and Keynote put that item 8 pt too far right; the label glyph alone follows the first run.
- The label colour is the derived bullet colour, else the first run's colour, written as the list style's `font_color`, so it is independent of the text colour.
- Issue #898 (2026-12-10) replaced the first version, which wrote every native number as an explicit `list_start`: Keynote then kept every exported number when the list was edited (an item added after `3.` gave 3, 4, 4). `list_start` is now written only where Keynote's own count would differ or has not been measured. One planner (`Numbering::plan`) owns the ordinal and that decision (`ListStart`, which only it can construct: `ordinal()` and `written()`); it keeps, per written level, the last numbered paragraph (list preset, scheme, ordinal) and omits the start only when the same preset and scheme count on to this ordinal. A numbered or unlabelled paragraph clears the deeper levels, a bullet also clears its own level, and each text container starts empty; so the first numbered item of a container at a level, a number that is not the previous one plus one, another scheme or preset, and an item after a shallower paragraph all stay explicit. A clamped parent after its clamped child (both written at level nine) stays explicit too, unless its number is the child's last number plus one with the same preset, which is the measured flat shape on the wire. Count-on across unlabelled paragraphs and deeper items was measured at written levels one and two only; applying the same rule at levels three to nine is an extrapolation from those two, not a measurement. A later list whose first number is the previous number plus one, with the same preset, counts on (`1. 2.`, a paragraph, `3.`). The independent package checker applies the same rule to every text box and cell from the JSON alone: a numbered paragraph without a start must have a determined count, and a written start that equals the determined count is rejected, so a package with a start on every item fails. The ordinal itself is computed as before: the counter is rebuilt per text container from the derived list identity, fragment location, level, scheme and seed: a same-level paragraph that is not the next item of that list resets it, a deeper paragraph does not. Counters are keyed by the list identity (every Markdown list has its own), not by the clamped level, so a list clamped onto level nine does not reset its parent: the parent's next item counts on. Derivation produces five schemes (decimal, lower/upper alpha, lower/upper roman, each with a period); they map to Keynote's numeric/alpha/roman kinds with the `decimal` format. The right-parenthesis scheme of the shared enum maps to `paren`, measured below, though no deck derives it today.
- A paragraph after a list in the same container names an explicit `none` label style.
- The nine-level clamp note is kept. Emission diagnostics already pass through the one existing deduplication (`keyx/layout.rs` calls the pptx function), so a clamped list is reported once. The adjacent-ordered-lists warning describes PowerPoint merging equal starts and is not emitted: with explicit ordinals Keynote shows each list's own numbers.

**Measured** — 2026-12-08, Keynote 16.0 (macOS 27.2.1, Japanese UI). `lists.keyx` SHA-256 `fbb5adef4d5efb88b5c058d1bfe15279d1d76d2e5bf097e53015f16cc483ebf7`; probes are slides 70–83 of `text-probe.keyx` `25a20e407af1e59faa6c321654f577e70e5b2a21fb8f6fbe89195b55b4534625` (frame x 54, Helvetica 24 pt unless stated). Method: scratch copies, slide images exported at 1 px per point, ink columns read from the PNGs; the first glyph's side bearing adds about 1 px at 24 pt and 4 px at 48 pt.

| Written | Observed |
|---|---|
| `label_indent` 0, `text_indent` 1.0 (slide 70) | label ink from x 55, text from x 78–79: text starts at frame + `label_indent` + `text_indent` × font size |
| `label_indent` 18 (slide 71) | label 73, text 96–97 |
| the same list style plus paragraph `left_indent` 42 and `first_line_indent` 18 (slide 72) | label 91, first-line text 114, continuation lines 138: paragraph indents are added to the list's |
| paragraph preset 48 pt, no run override (slide 80) | text from x 106: the gap is 48 pt |
| paragraph preset 24 pt, whole text in a 48 pt run (slide 81) | text from x 82: the gap stays 24 pt; the label is drawn at 48 pt |
| paragraph preset 24 pt, first run 12 pt, second run 48 pt (slide 82) | text from x 79: the gap stays 24 pt; the label is drawn at 12 pt |
| numbered items with `list_start` 3, 4, 5, a child with 1, then 7, 8 (slide 73) | exactly those numbers |
| numbered items without `list_start` (slide 74) | Keynote counts 1, 2, 3, … on its own |
| numbered items, a `none` paragraph, numbered items without `list_start` (slide 75) | the count continues across the interruption (3, 4), so a restart needs an explicit number |
| three nested levels (slide 76) | each level at its own `label_indent` |
| `font_color` red on the list style, black text (slide 77) | red label, black text |
| `none` label with paragraph indents (slide 78) | no label; the text at the paragraph indent (x 103 for 48 pt) |
| `space_before` on list items (slide 79) | applied between items |
| numeric `paren` format with `list_start` 1, 2, 3 (slide 83) | `1)`, `2)`, `3)` |
| Issue #898: `lists.keyx` written with sparse starts (25 slides; the 16 earlier slides plus flat, start-at-three, nested, separated, bullet-gap, clamped count-on, bare-paragraphs, deeper-bullet and nested-continuation slides) | the 16 earlier slides are pixel-identical to the ones exported with a start on every item; the nine new slides show the numbers their source names |
| Issue #898: `1. 2.`, two plain paragraphs (the first is written with a `none` label style to end the list, the second with no list formatting), `3. 4.` with a start on 1 only | 1, 2, 3, 4: Keynote counts on across both |
| Issue #898: `1. P`, nested `1. a`, a second paragraph of `a`, `2. b`, `3. c` with its own nested `1. 2.`, `4. d`, then `2. Q`; starts on P, a and the deepest 1 only | level one 1, 2; level two 1, 2, 3, 4; level three 1, 2: a nested level counts on across an unlabelled paragraph and across deeper items too |
| Issue #898: `1.`, two nested bullets, `2. 3.` with a start on 1 only | 1, 2, 3: Keynote counts on across deeper bullets |
| Issue #898: a CLI-exported deck (`1. 2.` with a nested `1. 2.`, then `3.`; and `3. 4.`, a paragraph, `7. 8.`), items added in Keynote through its scripting interface | with a start on every item: 1, 2, 3 (new), nested 1, 2, 3 (new), 3, 4 (new) and 3, 4 (new), 4, …, 7, 8, 9 (new). With sparse starts: 1, 2, 3 (new), nested 1, 2, 3 (new), 4, 5 (new) and 3, 4 (new), 5, …, 7, 8, 9 (new) |
| `lists.keyx` (16 slides): bullets, non-one starts, a nested child, an interruption, continuation and nested plain paragraphs, two adjacent lists both starting at 1, the five derived schemes, items nested deeper than nine levels with a return to the clamped parents, a list in a free text box, a list after and before plain text, two sibling nested lists both starting at 1, and a slot whose voted level-two default has a negative label column | every number and level as written; the clamped parents continue at 2; the sibling lists show 1, 2 and 1; every item of the last slide sits at its own measured column; adjacent lists show 1, 2 and 1, 2; an alpha or roman label wider than its gap pushes its own text right |

`open` on `lists.keyx` returned 0 with the no-warnings line.

Not measured: positions against Chrome (the fixture geometry is synthetic). Keynote left-aligns a number at `label_indent`, while a browser right-aligns the marker against the text, so numbers of different widths do not end at the same x as in Chrome. Editing a list in Keynote's UI (adding an item to an explicitly numbered list) was not tried.

**Verification:**

```sh
KEYX_ARTIFACT_DIR=.screenshots/keyx cargo test -p peitho --test export_keyx keyx_lists -- --exact --nocapture
scripts/keyx-keynote-check.sh open .screenshots/keyx/lists.keyx .screenshots/keyx/lists-open
```

### 8. Emit text hyperlinks through the existing link decision

**Dependencies:** 7. **Goal:** Keep supported external links clickable and retain styled plain text for the existing rejected forms.

**Files:** `keyx/{model,text}.rs`, fixture/package helpers, `tests/export_keyx.rs`.

**Test:** `keyx_links` reuses the links fixture for HTTP(S), mailto, tel, Unicode/percent-encoded targets, relative/fragment targets, and unsupported schemes in paragraphs, lists, and cells. Malformed absolute URLs still fail at the existing checked boundary.

```rust
assert_eq!(package.hyperlink_targets()?, fixtures::expected_external_urls());
assert_eq!(package.hyperlink_text("plain-relative")?, None);
assert_eq!(package.link_color("external")?, fixtures::measured_link_color());
```

**Implementation:** Match `LinkTarget` directly. An external link becomes a `HyperlinkField` constituent containing its run and a registered sparse character preset; a plain-text target stays a run with the shared note. Use the admitted `ExternalUrl` through its checked relationship-target encoding, retaining valid percent escapes. Do not reparse rendered HTML, add object links, or reference Keynote's built-in hyperlink style by an unresolved name. Open and click HTTP(S), mail, and tel test targets in Keynote; inspect the target when launching its recipient app cannot be completed and record that check as incomplete.

```rust
match run.link() {
    Some(LinkTarget::External(url)) => out.push_hyperlink(url, styled_run),
    None | Some(LinkTarget::PlainText(_)) => out.push_run(styled_run),
}
```

**As built** (2026-12-09):

- Run emission is one private function for every paragraph (slot text, list items, code). It accepts only runs the text audit has returned, so the separator rejection cannot be skipped on this path (the font-pair rejection that also lived here was replaced by the script split of Issue #867; see Task 5). The model still lets another module build a run directly; Task 9 closes that when it adds cell text, by keeping run construction inside the text module. It matches the classified `LinkTarget` exhaustively: an external target becomes a `hyperlink` constituent, anything else stays a run.
- Apple's hyperlink field holds exactly one run, so each linked run is its own field with its own sparse character preset. Adjacent runs with the same target and different styles are separate fields with the same URL. A link that spans a counted hard break is two fields; the U+2028 break stays a style-less run between them. A field is built from a text piece, a type the break run is not, so a break cannot be wrapped in a link. A linked run with empty text is written as an ordinary run, without a note: it has nothing to click in the browser either, and a zero-length field was not measured.
- The field can only be built from the admitted `ExternalUrl`, and its URL is the same checked relationship-target encoding the pptx package writes, so both exporters write the same string. No new accessor in the attested sources was needed.
- The look of a link is the measured run style (colour, underline) in the run's character preset. No Keynote hyperlink style is referenced.
- Relative, fragment-only and unsupported-scheme links stay styled text and keep the shared `note:`. A malformed absolute URL still fails at the existing boundary. Tables are still rejected until Task 9, so links in cells are not emitted yet.
- The link rejection from Tasks 5–7 is gone. The test-side checker requires an absolute URL with an allowed scheme, one run, and resolving presets on every field.

**Measured** — 2026-12-09, Keynote 16.0 (macOS 27.2.1, Japanese UI). `links.keyx` SHA-256 `bd641b8de8a90655d81e7fbcd5e794d8ae6d5f3f4754afea8595a6e7efef2e50`; probes are slides 84–90 of `text-probe.keyx` `fe72a1f28be07534ce6277fd2a3a8904dc0ac88aecd0bbfe7bc90cabd87ddb5e`. Method: scratch copies; slide images exported and read by eye; the link targets Keynote kept were read from the link annotations of Keynote's own PDF export of each document.

| Written | Observed |
|---|---|
| all 26 hyperlink fields of `links.keyx` (HTTP(S) with encoded brackets, `%25`, an encoded `#`, an IPv6 host with a port, userinfo, `mailto:`, `tel:`, a link in a list item, a link on a code run (the fixture's measurement gives a code run a link; Markdown cannot author one), a link on both sides of a hard break) | the PDF export carries 26 link annotations with exactly the written strings, on the same slides |
| the seven probe links (slides 84–90), including `%2f`, encoded Unicode in path and query | the same seven strings |
| a field whose run has a blue, underlined character preset (slide 84) | blue underlined text |
| a field whose run has no style (slide 85) | drawn like the surrounding text: Keynote adds no link colour or underline of its own on import |
| two adjacent fields, same URL, blue underlined then red bold (slide 89) | each keeps its own style; both carry the URL |
| a field inside a numbered item (slide 90) | number and text as without the link |
| relative, fragment-only and unsupported-scheme links (`Relative`, `Fragment`, `Unsupported` on `links.keyx` slide 1) | plain styled text; slide 1 carries annotations for its 16 external targets only |

`open` on `links.keyx` returned 0 with the no-warnings line.

Not done: clicking a link in Keynote's window. That needs UI scripting (an accessibility permission), so the targets were inspected through the PDF export instead; opening the browser, mail and phone apps from Keynote remains unchecked. Whether Keynote's link editor shows two adjacent fields as one link was not looked at.

**Verification:**

```sh
KEYX_ARTIFACT_DIR=.screenshots/keyx cargo test -p peitho --test export_keyx keyx_links -- --exact --nocapture
scripts/keyx-keynote-check.sh open .screenshots/keyx/links.keyx .screenshots/keyx/links-open
```

### 9. Measure and emit native tables

**Dependencies:** 8. **Goal:** Match measured cell geometry and styling with an editable Keynote table.

**Files:** `keyx/{model,text,slide}.rs`, fixture/package helpers, `tests/export_keyx.rs`, Keynote checklist.

**Test:** `keyx_tables` covers unequal column widths, unequal row heights, empty cells/rows, header/body fills, four-sided padding, shared borders, colored runs, and cell links. Use the existing unsupported-table fixtures to ensure their classified raster path remains unchanged.

```rust
assert_eq!(package.table_column_widths()?, fixtures::column_points());
assert_eq!(package.table_row_heights()?, fixtures::row_points());
assert_eq!(package.cell_text(1, 1)?, "1");
assert_eq!(package.cell_strokes(1, 1)?, fixtures::resolved_cell_strokes());
```

**Measurement 2, inside this task:** Probe explicit column widths, `row_height`, cell padding, strokes on all edges, fills, empty rows, wrapping, and the first cell line against the checked derived geometry. Inspect actual dimensions and edit a cell. Determine whether rows grow and whether the already-positioned cell padding needs Keynote compensation. Record the field mapping, observed geometry, and compensation here and in checklist check 6 before finishing the emitter. `geometry.size` alone is known insufficient.

**Implementation:** Use `TableOverrides::{columns,rows}` and every `CellOverrides` field; never remeasure edges or recompute the grid. Write explicit column-header widths and row heights, explicit cell style/strokes, native text `value` plus `unformatted_value`, and a text cell format to avoid coercing authored strings. Reuse text/list/link emitters with root defaults for cells. Do not let theme table defaults choose colors or dimensions.

```rust
table.column_headers = columns_from_checked(table_input.columns())?;
table.content = table_input.rows().iter().map(emit_row).collect::<Result<_>>()?;
assert_eq!(table.number_of_columns, table.column_headers.len());
```

**As built** (2026-12-09):

- A native Markdown table becomes a Keynote `table` built only from derivation's checked columns, rows and cells: explicit column widths and row heights, and on every cell an explicit fill (`null` for none), four explicit strokes, padding, top alignment, `text_wrap` true, a string `value`, a rich-text `unformatted_value` and the text cell format. Column and row counts come from the checked vectors; a ragged row cannot be built. Title and caption are hidden, alternating fills are off, `auto_resize` is false, and there are no structural header or footer rows: header appearance is each cell's own fill and text.
- Cell text goes through the same audit, paragraph and list plan, sparse character presets, counted breaks and hyperlink fields as slot text, against the root style. Run and constituent construction is now private to the text module and the literal-text helpers exist only under test support, which closes the gap Task 8 recorded: in the production feature set the only text that does not come from audited runs is the layout prompt, which keeps its separator check; a cell run with a paragraph separator fails with the fragment, row and column (a font-pair mismatch failed the same way until Issue #867 replaced that rejection with the script split).
- One constructor builds a cell's text and yields both the cell-level text properties (the first paragraph's complete paragraph style) and the inline paragraphs, every one with an inline style, because Keynote reads one or the other depending on the cell (see **Measured**). An empty cell is the exception: one paragraph with no contents and no inline style, with the root preset at cell level; what Keynote applies when the user types into it was not measured. The measurement validator admits one paragraph per Markdown cell today; the multi-paragraph path is covered by unit tests.
- One function turns the derived padding (grid edge to text column) and the cell's four resolved strokes into Keynote's padding: derived − max(1 pt, stroke / 2) per side, in retained units before the one conversion to points, with Keynote's minimum of 2 pt left and right and 0 pt top and bottom. The derived padding is the distance from the grid edge to the positioned text frame; anything beyond it is a paragraph margin and becomes an indent, so nothing is counted twice. The compensation runs inside the cell constructor, which takes the derived padding and strokes and a required collector, so a cell cannot be built without reporting that a side was raised to the minimum and by how much. The emitter collects these Keynote-only facts with the fragment, row and column; Task 15 words them as notes and merges them into the one diagnostics stream. Apple's schema accepts a misspelt cell key (it rejects wrong value and stroke shapes), so the hand-written package checker, not the schema, is what pins the cell fields.
- A table the page classified as a raster still stops at the raster rejection (Task 10), for each of the five reasons. A cell stroke outside Keynote's 0.25–100 pt range is an emission error, like a shape stroke. These errors and the ragged-table error still name the plan task; Task 15 rewords them and has to account for the stroke case in its totality claim.

**Measured** — Measurement 2, 2026-12-09, Keynote 16.0 (macOS 27.2.1, Japanese UI). `tables.keyx` SHA-256 `4222e253d66d03de6e2d9011544db40621e43c4df4c75ca473d34b55b9a41e7f`; probes are slides 91–128 of `text-probe.keyx` `a600730d8e643759aa83b69e322c6105387f8543df6227c027222e818a8ad64b` (one table per slide at (54, 100), columns 120/200/80, Helvetica 24 pt, exact 30 pt pitch, white fill, 1 pt black strokes, zero padding unless stated). Method: scratch copies; table, row and column sizes and cell values read through the scripting interface; slide images exported at 1 px per point and edges, ink boxes and colours read from the pixels; link targets read from Keynote's PDF export. The earlier probe files (`9acba51f…`, `fdf17ca7…`, `344b6cc0…`, `7d0baf24…`, `b2532f9c…`) are prefixes of the final one.

| Written | Observed |
|---|---|
| column widths 120/200/80, row heights 40/40/40 and 30/60/90 (slides 91, 92) | exactly those sizes; edges at x 54, 174, 374, 454 |
| a 10 pt row under 24 pt text; text that needs two lines in a 40 pt row; 48 pt text (slides 93, 94, 99) | rows keep their height; the overflow is clipped |
| `geometry.size` 500 × 200 with a 400 × 120 grid (slide 100) | the grid wins: 400 × 120 |
| an empty row between filled ones and an empty cell (slide 98) | the row keeps its 40 pt; the cells draw their fill and strokes and nothing else |
| header row blue with white text, body cells pale yellow and pale cyan (slide 97) | each cell's own fill and text colour, with no theme colour added |
| 1, 3 and 6 pt strokes (slide 96) | centred on the cell edge |
| a cell whose four strokes differ from its neighbours' (slide 96) | its left and top strokes are drawn, its right and bottom ones are not: on a shared edge the right or lower cell's stroke wins |
| outer strokes absent, or explicitly `empty` (slides 101, 102) | no outline in either case |
| fill `null`, and fill omitted, over an orange shape (slide 109) | `null` is transparent; an omitted fill is white |
| black fill with alpha 0.25 / 0.5 / 1 over orange (slide 110) | blended as written |
| left padding 0, 0.25, 0.5, 1, 2, 3, 4, 6, 10 (slide 104); right padding with right-aligned text (105) | ink at 4, 4, 4, 4, 4, 5, 6, 8, 12 px from the edge, where a text box at the same x gives 1 (slide 108): 1 pt inset plus the padding, and a 2 pt minimum padding |
| one cell with padding left 20, top 10, right 5, bottom 0 (slide 95) | its text 18 px right of and 10 px below an unpadded cell's (20 against the 2 pt minimum) |
| top padding with the same values (slide 106) | 1 px lower than a text box, plus exactly the padding; no minimum |
| left and top padding 10 with strokes empty, 1, 4, 8 pt (slide 112); right padding 10 with the right stroke empty, 1, 8 pt (slide 118) | ink at padding + 1, 1, 2, 4 px beyond the text-box position: the content starts after max(1 pt, stroke / 2); a neighbour's stroke on the far side does not count |
| top / center / bottom `vertical_alignment` in a 90 pt row (slide 103) | first baseline 25, 55 and 84 px below the row top |
| one paragraph, unstyled run(s), inline paragraph alignment right or indents or 48 pt pitch, cell-level style left (slides 113, 114, 116) | the inline paragraph style is ignored, also with two unstyled runs or a U+2028 break |
| the same with a run that has a character preset, even one equal to the default or empty, or an inline character style (slides 116, 123); with a hyperlink field (116); with two paragraphs (117); with a list item (122) | the inline paragraph styles are used |
| a paragraph with no inline style in a two-paragraph cell (slide 114) | drawn in a small default font |
| indents on the cell-level text properties (slide 115) | `left_indent` and `first_line_indent` applied, measured from the padded edge |
| the same indents in both places, plain and styled cell (slide 117) | applied once |
| right-aligned text with `right_indent` 20 in both places, plain and styled cell (slide 128) | ink 21 px further from the right edge than without it, in both cells: applied once |
| a styled cell with indents only at cell level and a bare inline preset (slide 117) | no indent: for such a cell the inline style is the whole truth |
| a bulleted item, alone or two of them, in a cell (slides 114, 122) | label and text as in a text box |
| `text_wrap` false with a long line (slide 119) | one line, running into an empty right neighbour and cut by a filled one |
| a 200 pt cell with zero padding against text boxes 200, 198, 196, 194 pt wide (slides 120, 121) | wraps like the narrower boxes, as the 3 pt inset on each side predicts |
| `auto_resize` true (slides 124–127) | rows grow to fit (10 → 30.52, a three-paragraph 40 → 90.52), but rows that already fit change too (40 → 41, 30 → 30.52); 60 and 90 stay |
| `tables.keyx`: cells "1", "2026-01-01", "=x" | value class text, shown as written (Keynote reports the format as automatic) |
| `tables.keyx`: a link in a cell | the PDF export carries `https://example.com/cell` |

`open` on `tables.keyx` returned 0 with the no-warnings line.

Decisions from the measurement:

- `auto_resize` stays false: exact rows were chosen over rows that grow, because growing also moves rows that fit. The cost: if Keynote wraps a cell one line more than the browser did, that line is clipped.
- Padding is compensated for the stroke inset. Where the derived padding is smaller than 2 pt plus the inset (left or right) or smaller than the inset (top), Keynote's minimum applies and the text sits up to about 3 pt further in than in the browser, and the cell records the fact for a note. `tables.keyx` is such a case on its left and right sides (eight cells): its fixture padding is under 3 pt.
- `text_wrap` stays true for every cell. Turning it off for lines the browser did not wrap would need the measurement's soft-wrap fact, which derivation does not hand to this exporter.

Not measured: the bottom inset (cells are top aligned; it is written like the top); positions against Chrome for a real deck (the fixture geometry is synthetic); editing a cell and saving; a table inside a keyed or reveal page.

**Verification:**

```sh
KEYX_ARTIFACT_DIR=.screenshots/keyx cargo test -p peitho --test export_keyx keyx_tables -- --exact --nocapture
scripts/keyx-keynote-check.sh open .screenshots/keyx/tables.keyx .screenshots/keyx/tables-open
```

### 10. Measure pictures and carry every existing raster fallback

**Dependencies:** 9. **Goal:** Preserve native pictures and the PPTX classifier's fragment/whole-slot pictures with their exact placement.

**Files:** `keyx/{model,package,layout,slide}.rs`, fixture/package helpers, `tests/export_keyx.rs`, Keynote checklist.

**Test:** `keyx_pictures_and_fallbacks` covers PNG/JPEG/GIF bytes, SVG/WebP conversions, oriented JPEG/PNG captures, contain/cover crops, uniform radius, opacity, alt text, first/remaining image-slot groups, math/cards, whole-slot raster, and hidden-by-CSS diagnostics. Verify shared media bytes deduplicate and every indirect filename resolves.

```rust
assert_eq!(package.native_resource_bytes()?, fixtures::native_image_bytes());
assert_eq!(package.raster_placements()?, fixtures::captured_ink_frames_in_points());
assert_eq!(package.picture_sources("image-slot")?, [PlaceholderSource, UserSource]);
package.assert_all_references_resolve()?;
```

**Measurement 3, inside this task:** Compare placement, source crop, uniform rounded corners, opacity, and tagged image placeholders against Chrome/PDF. Replace the tagged image and edit its layout frame; record the native Keynote resource/mask/geometry representation that preserves the painted rect. Record results here and in checklist check 7 before implementing crop/corner mapping; do not assume DrawingML crop or corner values are Keynote path values.

**Implementation:** Register `NativeImage::{bytes,kind}` directly through `DataRef`; use captured PNG and `placement` for raster variants. Consume `PicturePlacement` for inherited versus overridden versus free placement. Apply crop/radius only to native pictures, using the measured Keynote mapping. Keep the shared orientation/raster decision even if Keynote could accept more source formats. Preserve existing diagnostic reasons and alpha trimming; perform no second capture, hidden-content test, or image-format sniff.

```rust
let resource = package.add_media(image.bytes(), image.kind())?;
let object = emit_picture(resource, picture_placement, opacity, crop, corner)?;
slide.push(object);
```

**Verification:**

```sh
KEYX_ARTIFACT_DIR=.screenshots/keyx cargo test -p peitho --test export_keyx keyx_pictures_and_fallbacks -- --exact --nocapture
scripts/keyx-keynote-check.sh open .screenshots/keyx/pictures.keyx .screenshots/keyx/pictures-open
```

**As built** (2026-12-09):

- A native picture becomes a Keynote `image` built from `NativeImage::{bytes, kind}` and derivation's `PicturePlacement`: the painted replaced-content frame as geometry, the checked alpha as `opacity`, the alt text as `description` (an empty authored alt is written as an empty string), and the placement as inherited (tagged; its geometry is the layout placeholder's frame), overridden (tagged, with its own frame) or free (untagged); a geometry is always written. Only the first picture of an image slot claims the layout's tagged placeholder; later pictures are free. The layout's image placeholder takes its sample resource from an existing first picture of the same bound layout; when that picture is animated the layout sample is a tagged movie (measured).
- Media bytes go into `Data/` through one registry (in `keyx/package.rs`) keyed by the bytes and the typed kind, so the same image used twice is one file, and every `indirect` reference is produced by that registry (a branded reference, not a string). The file extension comes from the typed kind; nothing sniffs a path or a format a second time.
- Crop and uniform rounded corners are written with the mapping Measurement 3 confirmed (see **Measured**): `image.geometry` holds the whole, uncropped image and `mask.geometry` the visible rect; a corner radius is a mask path of four circular arcs in mask-local coordinates, radius = shorter visible side × the checked corner fraction. The translation is one private function; the checked crop and corner values are not re-derived from CSS.
- Every raster variant the pptx classifier produces (a rasterized fragment, a whole-slot picture, a rasterized table for each of its reasons, math, cards, an image the orientation or clip decision sent to capture) becomes an `image` from the already captured, already trimmed PNG at the page-returned ink placement. Opacity, crop and corners are baked into those pixels, so no `opacity` or `mask` is written. A description is written only where derivation supplies one. Hidden-by-CSS fragments export nothing and keep their existing diagnostic. No second capture, trim, hidden-content test or format decision exists on the keyx side.
- **Animated images are written as Keynote `movie` objects** (author decision 2026-12-09 for animated GIFs; extended to animated PNGs because the measurement showed the same loss), because Keynote drops an animated GIF or PNG written as an `image` (see **Measured**). At registration `keyx/media.rs` walks a GIF's blocks or a PNG's chunks once and records still or animated and the loop count; one exhaustive factory then picks the image or the movie constructor, so an animated image cannot be written as an image. A GIF is animated when it has two or more complete frames; a PNG when an `acTL` chunk comes before the first `IDAT` (Chrome ignores a later one) and the file holds two or more `fcTL` frame chunks; the count `acTL` declares is not trusted, it supplies only the loop count. The walk never fails the export and decides from what it has read when it stops: a file with fewer than two frames up to that point (truncated early, stray bytes) is a still image, as in the pptx export, and a file cut after its second frame is still animated (a GIF frame counts once its image data is complete; a PNG frame counts at its `fcTL` chunk, before its data). What Keynote and Chrome do with such damaged files was not measured. The movie carries the derived geometry, opacity and description, volume 0, poster time 0, an empty stroke, and `loop_option` `repeating` when the file loops forever, `none` otherwise. A finite loop count therefore plays once (known limit). A movie in an image slot keeps the slot's `image` tag.
- A Keynote movie has no mask. An animated image whose placement needs a crop or rounded corners is a located error naming the fragment (author decision 2026-12-09; it can be relaxed later, for example to a still capture, by a new decision). Only the native-picture constructor can return it; rasters and layout samples use an infallible one. An animated image the page already sent to capture (non-uniform radii, `clip-path`, a mask, a transform) is unaffected: it exports as the still picture the page drew. Task 15 has to account for this case in its totality claim, as for the table stroke range.
- The independent package checker reads pictures and movies strictly: the resource resolves, its magic bytes match its extension, a still is referenced by an image and an animated file by a movie (its own GIF and PNG walk, not the emitter's), the mask stays inside the image frame, the movie fields are pinned, and the placeholder tag is what the caller expects. Mutation tests cover each rule; Apple's schema is open-world and does not catch them. The crop mapping itself is pinned by literal expectations (including an asymmetric crop), not by the checker.
- Two fixture builders moved from `crates/peitho-core/tests/pptx_build.rs` into the shared test support so the keyx tests build the same fallback decks; no pptx expectation, golden or attested file changed.

**Measured** — Measurement 3, 2026-12-09, Keynote 16.0 (macOS 27.2.1, Japanese UI). `pictures.keyx` SHA-256 `2f6ed3e50532df39ecfeaa2783b6f401491bbfc64092526d512cdc1a54b43084`; probes are slides 129–159 of `text-probe.keyx` `254b229454cd1336abfe3e0a95f971104c70c936d2095d2f89fcb70f631fff0f`. The probe image is a generated 400 × 200 PNG: a grid of 50 px cells in 32 distinct colours with a 4 px black border, so a stretch, a crop or a shift is readable from the pixels. Method: scratch copies; object counts, positions and sizes read through the scripting interface; slide images exported at 1 px per point and edges and cell colours read from the pixels; the documents closed without saving.

| Written | Observed |
|---|---|
| an `image` whose geometry has another aspect ratio than its resource, no mask | the image is stretched to the geometry (no fitting, no crop) |
| `image.geometry` = the whole image, `mask.geometry` = the visible rect, for crops on one side, two sides and all four | exactly the visible rect is drawn, with the expected grid cells at its edges: W = w / (1 − L − R), H = h / (1 − T − B), origin (x − L·W, y − T·H) |
| the same crop as an explicit rectangular mask path, a path in other coordinates, and the path-less form | all forms draw the same pixels; the path-less form is the one emitted |
| a mask path of four circular arcs in mask-local coordinates, radius 20 pt and 40 pt, alone and with a crop | corners are round with exactly that radius; the crop is unchanged |
| `opacity` 0.5; a PNG with alpha; a JPEG; a one-frame GIF | drawn as expected (half blend with the background; alpha kept) |
| `description` | kept; read back as the object's description |
| the same bytes referenced by two images | one file in `Data/`, both drawn |
| a tagged image placeholder, inherited and with an overridden frame | drawn at the layout's frame and at the overridden frame; the layout sample does not show through |
| a two-frame animated GIF as an `image` | **dropped**; Keynote reports that some objects could not be read and were removed (Apple's Image schema says to use Movie) |
| the same GIF as a `movie` (geometry, resource, `loop_option` `repeating`, volume 0, poster time 0, empty stroke) | kept at (100, 120), 400 × 200; repetition method is loop; opacity and volume as written; no warning |
| that movie untagged with no placeholder object on the slide, untagged beside a filled static placeholder, and tagged `image` (slides 153–155) | all three open without a warning; the untagged slide shows no empty placeholder; the tagged movie sits at its own frame. Tagged is emitted, so the slide still fills its slot |
| a layout whose image placeholder sample is a tagged movie, filled on one slide by the movie and on another by a still image (slides 156, 157) | both open as written (one movie; one image) at the frame; a new slide made from that layout in Keynote carries the movie as its placeholder |
| a two-frame animated PNG as an `image` (slide 158) | **dropped**, like the GIF |
| the same animated PNG as a `movie` (slide 159) | kept at (100, 120), 400 × 200, loop |
| `pictures.keyx` (five slides: baseline, crops and corners, overridden frame, animated GIF, animated PNG) | opens with the no-warnings line; slides 1–3 hold seven images each at the written frames, slides 4 and 5 one movie each at (100, 120), 400 × 200, loop, opacity 50 |

Not measured: replacing a tagged picture or movie in Keynote's UI, editing the layout frame by hand, and playing the movie in a slideshow (the scripting interface reports the loop setting; playback needs the UI). Comparison with Chrome's PDF was not done: the fixture geometry is synthetic.

### 11. Attach captured layout backgrounds and page overrides

**Dependencies:** 10. **Goal:** Preserve layout decoration and inherit the modal background without adding duplicate editable content.

**Files:** `keyx/{model,layout,slide}.rs`, fixture/package helpers, `tests/export_keyx.rs`.

**Test:** `keyx_backgrounds` uses two layouts, equal decoded pixels with different capture encodings, and one differing page. Assert a layout image fill, omitted slide background when inherited, and an explicit page background only for the derived override. Check static layout text and image-owned border/shadow appear once.

```rust
assert!(package.slide_json(0)?.get("background").is_none());
assert!(package.slide_json(2)?.get("background").is_some());
assert_eq!(package.layout_background_resource_count()?, 2);
```

**Implementation:** Consume `LayoutInput::background_png` and `PageOverrides::background`; the decoded-pixel vote has already happened. Use image fills with `technique: "stretch"` and registered resources. If a layout has no PNG, use the existing `DesignInput::theme().colors.light1` default as a solid fill. Keep emitted native fragment decoration below its content and do not copy decoration already owned by the captured background. Inspect a new slide from every layout and a page with an override in Keynote.

```rust
layout.background = image_background(package.add_png(layout_png)?, Stretch);
slide.background = page.background().map(|png| register_background(package, png)).transpose()?;
```

**Verification:**

```sh
KEYX_ARTIFACT_DIR=.screenshots/keyx cargo test -p peitho --test export_keyx keyx_backgrounds -- --exact --nocapture
scripts/keyx-keynote-check.sh open .screenshots/keyx/backgrounds.keyx .screenshots/keyx/backgrounds-open
```

**As built** (2026-12-09):

- A layout's background is the PNG derivation chose (`LayoutInput::background_png`), registered through the media registry and written as an image fill with technique `stretch`; a layout with no PNG gets a solid fill in the theme's existing `light1` colour (sRGB, alpha 1) and registers no media. A slide writes no `background` when it inherits and an image fill only when derivation gave the page an override (`PageOverrides::background`). The keyx side compares no pixels and votes on nothing.
- The background type has two private-field constructors, image (from a registered PNG reference) and solid (from a checked colour), and a PNG reference is minted only from signature-checked `PngBytes` (derivation is the only production source), so a background cannot name an unregistered file, another media kind or another technique. The production layout constructor takes the background as a required argument and the production slide setter takes only a PNG reference, so a layout without a background and a solid slide override cannot be written outside the test-support probes. Equal bytes are one file in `Data/`; two captures with equal decoded pixels but different encodings are already one background by derivation's vote.
- Decoration is not duplicated: what the captured background owns (static layout text, an image's own border and shadow) is only in the background image and gets no shape (the emitter never reads layout HTML, so static text cannot reach it; the border case is asserted); the fill shapes the emitter writes for native fragments stay at the bottom of the slide's objects, below all content, as before. `keyx_backgrounds` asserts the exact shapes and their frames for a fixture with one decoration of each owner. A reveal step copy carries its own override or inherits, page by page.
- The independent checker requires a background on every emitted layout and reads backgrounds strictly (exactly one of an image fill or a colour; the resource resolves and is a PNG by its bytes; technique `stretch`; sRGB, alpha exactly 1), with a mutation test per rule. The solid branch is not reachable from derivation today, which always supplies a PNG; it mirrors the pptx master's `light1` default.

**Measured** — 2026-12-09, Keynote 16.0 (macOS 27.2.1, Japanese UI). `backgrounds.keyx` SHA-256 `bf38674c458bbc62b5e9c00ef6aefb7b81e810827319fbd0abe9f42cc53ddba6`; probes are slides 160–169 of `text-probe.keyx` `4b49d1e70cf9a90cf2e12aae82994008e481846fba6032d404a5b8475c6f8a75`. Method as before: scratch copies, slide images exported at 1 px per point, pixels read, closed without saving. **Keynote's exported slide images carry the Display P3 profile**; colours must be converted to sRGB before they are compared with written values (a written sRGB (230, 153, 51) reads (218, 156, 73) in the raw file). Earlier measurements read black, white and positions, which the profile does not move.

| Written | Observed |
|---|---|
| layout image fill, `stretch`, 960 × 540 PNG; the slide writes no background (slide 160) | the slide shows the layout's image, edge to edge |
| the same layout, slide with its own image fill (slide 161) | the slide's image replaces the layout's |
| layout solid colour, slide inherits (slide 162); image layout with a solid slide override (slide 163) | the written colour, exact after conversion to sRGB (within 1/255) |
| `stretch` with a 1920 × 1080 and a 480 × 270 PNG (slides 168, 169) | both fill the slide exactly; the pixel size does not matter |
| `natural_size`, `scale_to_fill`, `scale_to_fit`, `tile` with a 960 × 540 PNG (slides 164–167) | the same picture as `stretch` at this size; only `stretch` is emitted |
| `backgrounds.keyx` (two layouts, four slides, one page override) | opens with the no-warnings line; slides 1 and 2 show their layout's background, slide 3 its override, slide 4 the other layout's; a new slide made in Keynote from each layout shows that layout's background |

Not measured: editing a layout's background in Keynote and watching inheriting slides follow (the new-slide check shows inheritance; the edit needs the UI). Since #871 the pptx derivation shares one background image between slides that draw the same pixels; the keyx emitter takes that result as is.

### 12. Preserve retained speaker notes

**Dependencies:** 11. **Goal:** Put authored notes on the page they already belong to, with no positional reassignment.

**Files:** `keyx/{model,slide}.rs`, fixture/package helpers, `tests/export_keyx.rs`.

**Test:** `keyx_notes` covers absent/empty notes, blank lines, CRLF/CR/LF boundaries, whitespace, and Unicode. Compare values through the sealed capture fixture and inspect the presenter-notes pane in Keynote.

```rust
assert_eq!(package.note_text(0)?, Some("First\n\nThird".into()));
assert_eq!(package.note_text(1)?, None);
assert_eq!(package.note_text(2)?, Some(String::new()));
```

**Implementation:** Emit `Slide.note` from `PageOverrides::notes` only, splitting preserved lines into paragraphs and using a registered no-label list preset. Do not rerun Markdown parsing or include discarded public slides' notes. Add a notes-body location to any emission diagnostic; retain note content independently of slide text styles.

```rust
slide.note = page.notes().map(|text| emit_note(text, presets.no_list())).transpose()?;
```

**Verification:**

```sh
KEYX_ARTIFACT_DIR=.screenshots/keyx cargo test -p peitho --test export_keyx keyx_notes -- --exact --nocapture
scripts/keyx-keynote-check.sh open .screenshots/keyx/notes.keyx .screenshots/keyx/notes-open
```

**As built** (2026-12-09):

- A slide's `note` comes from `PageOverrides::notes` only. A page without notes writes no `note`; reveal step copies repeat their slide's notes; notes of slides the public build discarded never reach the emitter. Nothing re-parses Markdown or reassigns notes by position.
- The sketched `Some(String::new())` case does not exist: an empty comment is not a note upstream, so an empty note is unreachable and `keyx_notes` expects absence there. Outer whitespace is trimmed and CRLF is normalised before the notes reach any exporter, so those corpus strings cannot reach the emitter unchanged either; inner whitespace, tabs and blank lines do.
- Every line ending is a paragraph boundary. The rule (CRLF and lone CR become LF, then split on LF, blank and trailing paragraphs kept) now lives once in `notes.rs`, and the keyx emitter uses only that. The pptx emitter still carries its own inline copy inside an attested file; a test builds the pptx notes part through the real emitter for a corpus and requires its paragraphs to equal the shared function's for LF, lone CR and blank or trailing paragraphs. CRLF is normalised before any exporter sees a note, so that arm is covered only by the shared function's own unit test. Replacing the inline copy with the shared function is to ride the next change to the attested files.
- A note paragraph writes its text, the registered no-label list preset and level 0, and **no paragraph style** (the type has no style field), because that is the form that takes Keynote's own note style (see **Measured**). A deck without notes registers nothing for notes.
- The export is total over notes. The pptx export never fails on a note, so the keyx one must not either: where slot text rejects U+000B, U+000C, U+0085, U+2028 and U+2029, the note emitter splits the line there as well (the audit's own separator list, not a second one) and keeps empty paragraphs. A note paragraph has no style, so the split loses nothing but the character itself. No other audit rule applies to note text, so note emission is infallible by type and has no error path. Other control characters are written as they are (U+0001 and U+007F measured kept; the rest unmeasured, as for slot text).
- The independent checker reads notes strictly (paragraphs of runs only, no `style`, the no-label list preset, level 0, no separator character inside a run), with a mutation test per rule.

**Measured** — 2026-12-09, Keynote 16.0 (macOS 27.2.1, Japanese UI). `notes.keyx` SHA-256 `b7cf6d00501930e29f04c6e80129ab7a00a3f20f9fdf90c8970ee461bab542ce`; probes are slides 170–185 of `text-probe.keyx` `c7cd1a8c2d17dbfe9968a6e1eb354dab5f3b6902a611969eccf2136265475261`. Method: scratch copies; each slide's presenter notes text, font and size read through the scripting interface; closed without saving.

| Written | Observed |
|---|---|
| one paragraph; three paragraphs with an empty middle one; leading and trailing spaces and a tab; CJK, an emoji and a combining mark (slides 170–173) | the text is returned exactly, one line per paragraph, blank line and whitespace kept |
| a paragraph whose style preset has empty properties, or an inline empty style (slides 175, 177, 179, 181) | Helvetica 12 pt |
| a paragraph style preset with Helvetica 24 pt (slide 174) | Helvetica 24 pt: a note can carry styles |
| a paragraph with no `style` key, with or without the list keys (slides 178, 180) | Keynote's own note style, the same a slide without notes reports and a note typed in Keynote gets (here HiraKakuProN-W3 22 pt; it depends on Keynote, not on the deck) |
| a note with zero paragraphs (slide 176) | reads as no note |
| a note run holding a raw U+2028, a raw U+000B, or U+0001 and U+007F (slides 182–184, written past the split by test support) | Keynote keeps each character in the note text; no warning |
| the note `A`, U+2028, `B` through the production path (slide 185) | two paragraphs, `A` and `B` |
| `notes.keyx` (ten slides) | opens with the no-warnings line; every note is returned exactly, in Keynote's own note style; slides without notes are empty; both step copies carry the same note; the note with U+2028 is two paragraphs |

Keynote would also have kept a raw U+2028 or U+000B inside a note; the emitter splits instead so that notes and slot text read the separator list the same way and no character Keynote may treat as a break sits inside a run. Raw U+000C, U+0085 and U+2029 were not measured.

Not measured: the presenter-notes pane and the presenter display on screen (the scripting interface returns text, font and size only), and editing a note in Keynote.

### 13. Measure page-number placeholders and choose the supported mapping

**Dependencies:** 12. **Goal:** Preserve the measured number, position, style, visibility, and logical numbering of step copies.

**Files:** `keyx/{model,layout,slide,mod}.rs`, fixture/package helpers, `tests/export_keyx.rs`, Keynote checklist.

**Test:** `keyx_page_numbers` uses the existing links/numbers/notes decks: plain current, `current_of_total`, prefixed/decorated numbers, hidden numbers, missing measurement, and keyed geometry/style. Pin literal text independently of any field result.

```rust
assert_eq!(package.displayed_number_texts()?, [Some("Day 1 · 1"), None, Some("Day 3 · 3")]);
assert_eq!(package.number_frames()?, fixtures::measured_number_frames());
assert_eq!(package.missing_number_warnings()?, fixtures::expected_missing_number_warnings());
```

**Measurement 5, inside this task:** Test `slide_number` with the measured frame/preset, hidden visibility, prefix/suffix, literal total, and insertion/reordering. Record which forms retain the measured position/style and update automatically. If that placeholder cannot reproduce a form, emit that form as its exact measured literal and report the loss of automatic numbering. Never invent a slide-number text field: the format cannot insert one inside text. Record the resulting field-versus-literal rule here and in checklist check 8 before implementation.

**Implementation:** Consume `PageNumberContent::{Field,Literal}` and `PageNumberOverrides`; keep all step-copy numbers literal. Use a typed `NumberEmission` decision derived from the recorded measurement for final pages. A hidden number explicitly suppresses the inherited number; a missing measurement keeps the existing warning/background behavior. Add a Keynote-specific located literal-number diagnostic without extending the shared PPTX diagnostic enum.

```rust
match number_emission(number, measured_number_policy)? {
    NumberEmission::Placeholder(value) => slide.push(value),
    NumberEmission::Literal { object, diagnostic } => {
        slide.push(object);
        diagnostics.push(diagnostic);
    }
}
```

**Verification:**

```sh
KEYX_ARTIFACT_DIR=.screenshots/keyx cargo test -p peitho --test export_keyx keyx_page_numbers -- --exact --nocapture
scripts/keyx-keynote-check.sh open .screenshots/keyx/numbers.keyx .screenshots/keyx/numbers-open
```

**As built** (2026-12-09):

- Derivation decides each page's number: `PageNumberContent::Field` or `Literal` with the measured prefix, current number and suffix, the layout placeholder's frame, style and wrap, and sparse per-page overrides. A hidden number and a missing measurement both arrive as no number (the missing case keeps its shared warning and stays in the background image). A deck with any step copy arrives all `Literal`, as in the pptx export.
- One typed function makes the only keyx decision, from Measurement 5. A number is written as Keynote's automatic placeholder exactly when it is a `Field`, its measured prefix is empty, and its measured current text equals the page's physical position in the package. The slide then carries the predefined `slide_number` text box at the page's frame with the measured suffix as its text, so `3 / 12` stays automatic for the `3`. Otherwise the exact measured text is written as an untagged text box at the same frame and style, with a Keynote-only fact naming the reason: a prefix, or a line break in the number's text. An upstream `Literal` is written the same way without a new fact: the pptx export has the same limit and says nothing there either. The facts are one per deck and reason, with the page count and the first location, like the shared missing-number warning.
- A measured prefix or suffix that contains a paragraph-separator character (the text audit's own list) takes the literal path with its text split into paragraphs there (CRLF is one break), every paragraph in the number's style. Number emission cannot fail on any measured string, and no run holds a separator.
- The comparison with the physical position is a guard, not a live case: measurement validation already rejects a number that is not the page's index plus one, and a deck with step copies arrives all `Literal`. If the guard ever fires it fires for the whole deck (every `Field` page becomes a literal with that reason), so a deck is never part automatic and part literal. The emitter owns the loop over the deck's pages, so the position the guard compares is the position the page is emitted at; a caller cannot skip or reorder pages.
- The decision is carried by type: it is made inside the one function that builds the number, which returns either an automatic number that holds only a suffix or a literal number that holds the full paragraphs, and each is accepted only by its own writer. Production has no visibility flag; hiding is omission.
- No number means the slide omits the object, which is enough to hide the layout's placeholder (measured); the same omission keeps a literal page from also showing the automatic number.
- The layout's placeholder carries the voted frame and a text box preset, and no text (Keynote ignores layout text). The field takes its style only from the object's text box preset, so a page with a style override gets a preset of its own, with the paragraph and run overrides merged in and deduplicated by the registry.
- The total in `current / total` is the measured literal, as in the pptx export.
- The independent checker reads number objects strictly (the predefined kind only on a text box, visible, frame, preset, text forms, no separator inside a run), with mutation tests. It cannot tell a wrongly tagged literal from an automatic number with a suffix; the literal strings pinned in `keyx_page_numbers` do that.

**Measured** — Measurement 5, 2026-12-09, Keynote 16.0 (macOS 27.2.1, Japanese UI). `numbers.keyx` SHA-256 `d94587640fccc3d07e813a3745f7f95444c1c2124de3b54aef055be4b1b4d5aa`; probes are slides 186–230 of `text-probe.keyx` `196b878789f37a25e984e8cc0c4320c672f646223d5b05962c3a00ede851a4d3`. Method: scratch copies; each text item's text, position, size, font and font size read through the scripting interface (an automatic number reads as U+FFFC); slide images exported and read; closed without saving.

| Written | Observed |
|---|---|
| a predefined `slide_number` text box or shape on the slide, empty text, `is_visible` true or omitted (slides 186, 187, 193, 220, 222) | the slide's physical number, at the written frame, in the text box preset's style |
| text on the slide's placeholder, in any of the three text forms (slides 195, 199–201, 205–207, 211–213, 217–219) | the number first, then the text: `195Day 1 · 1`, `2111 / 200`. A suffix is expressible, a prefix is not |
| text on the layout's placeholder (slides 196–198, 202–204, 208–210, 214–216) | ignored; only the number shows |
| the slide omits the object while its layout has one (slide 192); `is_visible` false (slides 188, 221) | no number |
| a frame override on the slide (slide 189) | the number moves to it |
| a paragraph or run style on the slide's text (slide 190) | styles the appended text only; the number keeps the preset's style |
| the slide's placeholder references another text box preset, without and with a suffix (slides 223, 224) | number and suffix take that preset's font, size, weight and colour |
| no-wrap and wrapping geometry with a long suffix, right aligned (slides 225, 226) | no-wrap: one line growing leftwards from the right edge; wrapping: the 80 pt box, several lines |
| the same no-wrap number centred and left aligned (slides 229, 230) | centred: the line stays centred on the written box (x 819–981 around 900); left: it starts at the box's left edge and runs past the right one |
| a custom tag named `slide_number`; an untagged literal (slides 194, 191) | ordinary text |
| production-path pages: an automatic number with a suffix, a literal with a prefix (slides 227, 228) | `227 / 228` automatic; `Day 3 · 228` as text |
| `numbers.keyx` (three slides), then slide 3 moved to the front in Keynote | opens with the no-warnings line; `1 / 3`, no number, `3 / 3`; after the move the moved slide shows `1 / 3` and the former first slide `2 / 3`: the current number renumbers, the total stays literal |

Not measured: inserting and deleting slides by hand, the Format panel's slide-number checkbox (both need the UI; the scripted move shows the renumbering), a literal number of several paragraphs in Keynote (in particular in a no-wrap box, a geometry only numbers use), and whether Chrome breaks a line at each separator character the split uses. The schema has no total-count field and no skipped-slide flag.

### 14. Preserve public reveal pages without another reveal consumer

**Dependencies:** 13. **Goal:** Emit exactly the retained final/step pages, their order, emphasis, notes, and logical page numbers.

**Files:** `keyx/{mod,slide}.rs`, fixture/package helpers, `tests/export_keyx.rs`.

**Test:** `keyx_reveal_pages` compares final and steps fixtures, including code emphasis, a hidden slot at an early step, `draft`, `present_only`, and `skip`. The public fixture has two retained logical slides, the first with two reveal steps.

```rust
assert_eq!(final_package.slide_count(), 2);
assert_eq!(steps_package.slide_count(), 4);
assert_eq!(steps_package.number_texts()?, ["1", "1", "1", "2"]);
assert_eq!(steps_package.notes_for_logical_slide("first")?.len(), 3);
```

**Implementation:** Iterate the sealed page view verbatim; use its page identities only for location/reporting. Reuse the shared measurement document's expansion and final-page-only layout votes. Do not read `public_reveal` in a new renderer, create Keynote builds/transitions, or translate `skip` into a Keynote skip flag. Inspect every reveal position in Keynote and compare its captured emphasis/background.

```rust
for (layout_id, page) in images.emission_input().pages() {
    emitter.emit_page(layouts.get(layout_id)?, page)?;
}
```

**Verification:**

```sh
KEYX_ARTIFACT_DIR=.screenshots/keyx cargo test -p peitho --test export_keyx keyx_reveal_pages -- --exact --nocapture
scripts/keyx-keynote-check.sh open .screenshots/keyx/reveal-steps.keyx .screenshots/keyx/reveal-steps-open
```

**As built** (2026-12-09):

- One production change: the Keynote-only cell-padding fact was recorded once per cell per page, so a table on a stepped slide reported it once per step copy. It is now reported once per logical fragment and cell, at its first occurrence, like the shared diagnostics. The shared deduplication key is local to an attested file, so `keyx/diagnostic.rs` carries an equivalent key with a test that pins the two against the same input; replacing it with the shared one is to ride the next change to the attested files. Otherwise the emitter needed nothing: it already owns the loop over the sealed page view (Task 13) and writes each page as it arrives: one page per logical slide in final mode, positions 0 to N per slide in steps mode, each with its own fragments, background, notes and number. Nothing in `keyx` reads `public_reveal`, and no Keynote build, transition, animation or skip key is written.
- `keyx_reveal_pages` shows it for one deck in both modes, with literals. The parser, renderer, measurement validation, derivation and emitter are the real ones; the measured values and the capture results (backgrounds, fonts) are written by hand in the fixture, so the test shows that what the page reports survives emission, not what Chrome reports. Asserted: 2 pages and 6 pages (both retained slides have three positions; the sketch's 2 and 4 is the case where only the first slide is stepped); the text present at each step, with the body slot absent at step 0; automatic numbers in final mode and literal `1, 1, 1, 2, 2, 2` in steps mode; the note on every copy of its slide; the `skip` slide present as an ordinary slide; `draft` and `present_only` content absent; the same layout placeholder geometry in both modes, because layouts are voted from final pages only, while early step pages carry their own measured title position; a background override exactly on the step pages whose stepped emphasis painted other pixels.
- The independent checker rejects a build, transition, animation or skip key on any slide, layout or object, with a mutation test per key and position.

**Measured** — 2026-12-09, Keynote 16.0 (macOS 27.2.1, Japanese UI). `reveal-final.keyx` SHA-256 `016ccdf6f7b79b7db1bb0c3a7ba62be329f304feacdcd9a6ea6002582c4bb64c`, `reveal-steps.keyx` `b99f38fbb78e0dc36fd26d5e1c4b8dad9eaf40a7ceb17c9af6cf83ef7caab521`. Method: scratch copies; every slide's text items, notes and skipped flag read through the scripting interface; slide images exported and looked at; closed without saving.

| Package | Observed |
|---|---|
| `reveal-final.keyx` | opens with the no-warnings line; two slides, fully revealed, automatic numbers, the note on slide 1, neither slide skipped |
| `reveal-steps.keyx` | opens with the no-warnings line; six slides: `Reveal` alone, then with `First.`, then with `First.` and `Second.`, each numbered `1` and carrying the same note; then three copies of the second slide numbered `2`, the first without emphasis, the second with the `alpha()` line highlighted and the other dimmed, the third with `beta()` highlighted; no slide skipped |

Not measured: real captures. The fixture's geometry, emphasis colours and background pixels are synthetic, so the highlight seen in Keynote is the fixture's; a real deck's step pages come with the CLI in Task 16. An early step page omits the text placeholder of a slot with no content yet; the exported image shows nothing there, and what the editing canvas shows for it was not looked at.

The plan's sketch helpers (`number_texts`, `notes_for_logical_slide`) were not built; the test reads the package directly.

### 15. Compose the total emitter and its single diagnostics stream

**Dependencies:** 14. **Goal:** Make the public `keyx::build(&ImageBytes)` complete over retained content, with every departure reported once.

**Files:** `keyx/{mod,text,slide}.rs`, `crates/peitho/src/labels.rs`, fixture/package helpers, `tests/export_keyx.rs`.

**Test:** `keyx_totality_and_diagnostics` runs all retained fragment kinds from the shared fixtures. Assert every native group emits content, every raster/whole-slot capture emits its picture, and upstream background/hidden dispositions retain their notes. Test logical-slide deduplication across reveal copies, deterministic stage order, a located serialization failure, and Keynote-specific number diagnostics. Existing PPTX diagnostic output must remain byte-identical.

```rust
let output = peitho_core::keyx::build(&images)?;
fixtures::assert_retained_content_accounted_for(&output, &expected)?;
assert_eq!(output.diagnostics, fixtures::expected_keynote_diagnostics());
assert!(!render_all(&output.diagnostics).contains("PowerPoint"));
```

**Implementation:** Exhaustively consume groups/content; no catch-all omission branch. Reuse `EmissionInput::diagnostics_with` to merge planning/capture/derivation and shared emission facts through the existing deduplicator. Wrap those facts in `KeyxDiagnostic::Shared`; append/deduplicate Keynote-only emission facts by logical location and kind into the same `KeyxOutput.diagnostics`. Preserve structured severity/source locations. Parameterize the exhaustive labels formatter by application/format; keep `render_pptx_diagnostic` as its unchanged-output wrapper. Use Keynote/`.keyx` wording, and do not turn PowerPoint-specific behavior into an unmeasured Keynote assertion. Free text needs no XML-removal note because JSON retains it.

```rust
let shared = input.diagnostics_with(emitter.take_shared_diagnostics());
let diagnostics = KeyxDiagnostics::finish(shared, emitter.take_keynote_diagnostics());
Ok(KeyxOutput { bytes: package.finish()?, diagnostics })
```

**Verification:**

```sh
KEYX_ARTIFACT_DIR=.screenshots/keyx cargo test -p peitho --test export_keyx keyx_totality_and_diagnostics -- --exact --nocapture
cargo test -p peitho --lib labels
scripts/keyx-keynote-check.sh open .screenshots/keyx/totality.keyx .screenshots/keyx/totality-open
```

**As built** — 2026-12-10.

- `keyx::build(&ImageBytes) -> Result<KeyxOutput, KeyxBuildError>` is public without the test-support feature; the text probe goes through it, while the property probes (table, number, note, text, background) still assemble their packages by hand; the dead-code allowances on the keyx modules are gone. `KeyxOutput.diagnostics` is one stream of `KeyxDiagnostic::{Shared, Keynote}`: shared facts first (planning and capture, derivation, shared emission facts, merged by `EmissionInput::diagnostics_with`), then Keynote-only facts in emission order, deduplicated by logical location and kind. The logical location is the shared `LogicalLocation` of the pptx capture; the keyx-local copy and its parity test are removed.
- The export is total over retained content except for three located errors, each an author decision: a shape or table-cell stroke outside Keynote's 0.25–100 pt range; an animated image whose placement needs a crop or rounded corners (2026-12-09); and run text of a native paragraph or table cell that contains LF, CR, U+000B, U+000C, U+0085, U+2028 or U+2029 (2026-12-10; Keynote starts a line or paragraph at LF, U+000B and U+2028, and the other four are unmeasured, as recorded under Task 5; ordinary newlines and tabs never arrive, because the page collapses them or counts them as breaks). The separator error names the fragment (and row and column for a cell) and the character as U+XXXX, says only that it cannot be written inside Keynote text, and asks for its removal from the Markdown. The stroke error names the width and the range and points at the layout CSS; the range is not a measurement but the bound in Apple's schema (`Stroke.Line` `width`: minimum 0.25, maximum 100). When a build fails, the diagnostics collected so far are dropped with it, as in the pptx export. Every other error construction site was audited as unreachable for input that passed validation and derivation; the audit table is in the pull request. A distinct Latin/East Asian font pair, the fourth candidate, was removed by Issue #867 before this task.
- No user-visible message names a plan task any more.
- `labels.rs` has one exhaustive formatter parameterized by application; `render_pptx_diagnostic` is its wrapper, and a test pins its output against literals taken from the previous formatter for 104 cases built from exhaustive matches over the diagnostic kind and its four nested enums, so a new variant does not compile until it has a case. `render_keyx_diagnostic` never says PowerPoint, PPTX or `.pptx`, and where the pptx message states what PowerPoint does, the Keynote message states only what peitho wrote (list levels deeper than nine: only nesting is flattened, because every item carries its own ordinal; gradient text; font fallback and substitution; unsupported link schemes; EXIF orientation). The one statement about Keynote is that a font that is not installed is shown in a substitute, which Task 5 measured. Two shared kinds are pushed only by the pptx emitter (adjacent ordered lists, characters removed from XML): the place that wraps shared facts classifies every kind with an exhaustive match and turns either of them into an internal build error, so they cannot be shown with a wording nobody checked.
- `keyx_totality_and_diagnostics` accounts for every input fragment against the package's objects independently of the emitter: text is compared per object in order, object counts come from the input groups, each hidden fragment must have its diagnostic and no object, and mutation checks cover a deleted object, a deleted paragraph in grouped text, a deleted cell paragraph, a deleted note, a deleted decoration shape, reordered text and an extra object. The fixture holds inline and block text, a numbered list clamped at level nine, a bullet list, external and plain-text links, counted breaks, an empty placeholder, a native table and a rasterized one, code boxes, decorations with and without a radius, native PNG/JPEG/GIF pictures, a cropped and a rounded still, an animated GIF, rasters with and without a reason, a whole-slot raster, a hidden fragment, a background, notes, literal numbers on step copies, an unfilled slot, and a second deck whose number is the automatic placeholder. The diagnostics are compared with an exact typed vector.

**Measured** — 2026-12-10, Keynote 16.0 (macOS 27.2.1, Japanese UI). `totality.keyx` SHA-256 `7b5b4c255aa20cd11857778e8293cbd62f30bddc73cd0e95c15f4612068767d4`.

| Check | Result |
|---|---|
| `scripts/keyx-keynote-check.sh open` | the no-warnings line; three slides, layouts `mixed` and `inline` |
| slides 1 and 2 (step copies of one logical slide) | nine and ten text items, nine images each, the note `Speaker note.` on both, number `1` on both |
| slide 3 | three text items, one image, no note, number `2` |

Not measured: appearance. The fixture's geometry and captures are synthetic (boxes overlap text), so the exported images only show that every object is drawn; a real deck comes with the CLI (Task 16).

### 16. Wire the approved CLI in its own driver

**Dependencies:** 15. **Goal:** Support `peitho export keyx [deck] [-o out.keyx]` with existing output, capture, and failure behavior.

**Files:** `crates/peitho/src/main.rs`, `crates/peitho/src/export_keyx.rs`, `src/tests/keyx_export_tests.rs`, `tests/export_keyx.rs`, fixture helpers.

**Test:** `export_keyx_cli_contract` checks default `deck.md` → adjacent `deck.keyx`, nested/explicit deck paths, `-o` and `--out`, rejected unsupported options, unknown frontmatter keys, and unchanged PPTX parsing. Driver tests check input overlap/symlinks before Chrome, resolved-asset-only reads, write/sink failures, retained failure workspace, network-idle help once, and output preservation before a successful build. `keyx_schema_export_fixture_matrix` uses real Chrome, `BuildTarget::Public`, and schema/reference checks for every emitted package.

```rust
Command::cargo_bin("peitho")?
    .args(["export", "keyx", "--help"]).assert().success()
    .stdout(predicate::str::contains("-o, --out <OUT>"));
```

**Implementation:** `main.rs` only declares `mod export_keyx`, `ExportCommand::Keyx { input, out }` (default `deck.md`, `#[arg(short, long)] out`), and dispatches to `export_keyx::export`. Keep the driver in `export_keyx.rs`: calling existing helpers is a smaller diff than parameterizing PPTX's driver and error/test surface. Reuse `build_artifacts`, `OutputFile`, workspace asset emission, `pptx-measure.html`, settling/measurement helpers, `CaptureExecutor`, per-operation deadlines, and CDP teardown. Keep Keynote output/error presentation and network-note formatting in the new file. Build while capture is alive; propagate Rust errors after Chrome shutdown. Print/flush the single diagnostics stream before `OutputFile::write`; preserve the network fact once in failure help. Leave the PPTX driver, `src/cdp/`, and `OutputFile` unchanged.

```rust
let images = ImageBytes::load(captured, |src| read_pptx_asset(workspace, assets, src))?;
let output = peitho_core::keyx::build(&images)?;
write_keyx_output(output, style, diagnostics_sink, |bytes| out.write(bytes))?;
```

**Verification:**

```sh
cargo test -p peitho --test export_keyx export_keyx_cli_contract -- --exact
cargo test -p peitho --bin peitho keyx_export_tests
KEYX_ARTIFACT_DIR=.screenshots/keyx cargo test -p peitho --test export_keyx keyx_schema_export_fixture_matrix -- --ignored --exact --test-threads=1 --nocapture
cargo test -p peitho --test export_pptx export_pptx_cli_contract -- --exact
```

Open every matrix artifact in Keynote before reporting this task complete.

**As built** — 2026-12-10.

- `main.rs` declares the module and `ExportCommand::Keyx { input, out }` and dispatches; the driver, its error presentation and its tests are in `export_keyx.rs`. No visibility in `main.rs` changed. `src/cdp/` and `OutputFile` are untouched. Two shared helpers in `main.rs` gained a seam without changing what the PPTX export does or prints: `with_pptx_capture` now delegates to `with_pptx_capture_error_handler`, passing the same error closure as before, so the Keynote driver can render the network note in its own wording; and `CdpExportKind` has a `Keyx` variant.
- The one shared seam that needed wording is `write_shared_assets`: the unavailable-stylesheet warning names the export, so it goes through `write_shared_assets_for_export`, which takes a closed export kind; the existing callers keep their text, pinned byte for byte.
- Wording. Messages the driver composes say Keynote and `.keyx` (`CdpExportKind::Keyx` supplies the label, operation and help; the network note in failure help is rendered from the typed diagnostic). Messages that originate in the shared measurement and capture pipeline pass through verbatim and still say PPTX (`PPTX measurement`, `PptxCapture…Error`, `pptx-measure.html`); they are renamed with the pipeline in Issue #852, because they live in attested files. A first version replaced the words in finished messages; review showed that it rewrote user data (a frontmatter key `pptx`, a slide key, paths, URLs), so no message is rewritten anywhere, and a regression test keeps such data verbatim.
- The matrix test runs the real CLI over ten fixture decks in both `public_reveal` modes, fails on any export failure, validates each package with Apple's schema and the independent checker, takes each picture placeholder's expected tag from the deck's own layout slot names, and compares the slide count in `main.json` with the printed count and with a literal expected count per deck and mode, so a steps mode that did not expand fails. The first run found that the checker, not the emitter, had the tag `image` hard-coded.

**Measured** — 2026-12-10, Keynote 16.0 (macOS 27.2.1, Japanese UI), Chrome on the same machine.

| Check | Result |
|---|---|
| matrix, two runs | 20 of 20 pass; the 20 packages are byte-identical between the runs |
| `scripts/keyx-keynote-check.sh open` on each of the 20 | all open; `image-showcase` and `image-showcase-steps` show the no-warnings line; the other 18 list only missing fonts (`Inter` on 18, `JetBrains Mono` on 12), which this machine does not have and which the export had already reported as `warning:` |
| slide counts | final and steps: `code-emphasis` 8 and 18, `incremental-reveal` 3 and 11, `notes` 3 and 4; the other decks have the same count in both modes |
| `examples/peitho-tour` through the CLI (26 slides, 49 s) | opens; gradient backgrounds, the table, the blockquote bar, strikethrough and bold, rounded code boxes and inline code highlights are drawn as in the browser, in substitute fonts |
| `examples/code-emphasis` (18 slides) and `examples/incremental-reveal` (11 slides), both `public_reveal: steps` | one slide per step; the emphasized lines move from step to step and the other lines are dimmed; list items appear one at a time |

This is the first measurement of real captures, real step pages and a real rounded descendant box; Tasks 11, 14 and Issue #886 had only synthetic fixtures. Not measured: a pixel comparison with the browser, and a machine that has the deck's fonts.

### 17. Document editing behavior and require honest acceptance attestation

**Dependencies:** 16. **Goal:** Ship the guide, invariant, and acceptance gate for the measured implementation.

**Files:** `site/content/guide/cli.md`, `CLAUDE.md`, `docs/testing/editable-keyx-keynote.md`, `crates/peitho/tests/keyx_keynote_attestation.rs`, this plan's measurement records.

**Test:** `keyx_keynote_attestation_matches_exporter_sources` fails until the actual checklist record exists. Cover changed bytes, added/removed/renamed files, ordering, length boundaries, symlinks/unexpected entries, and missing/duplicate/malformed hash lines, using the PowerPoint test's hashing algorithm.

```rust
assert_ne!(hash_sources(&original), hash_sources(&changed));
assert_eq!(recorded_hash(&record)?, exporter_source_hash(root)?);
assert!(recorded_hash("Exporter source hash: invalid").is_err());
```

**Implementation:** Hash `crates/peitho-core/src/keyx/**`, `crates/peitho/src/export_keyx.rs`, both Keynote scripts, and the existing PowerPoint attested set. A change to any PowerPoint-attested file now also requires the Keynote checklist. Sort repository-relative paths and hash length-prefixed paths/bytes exactly as `pptx_powerpoint_attestation.rs` does; do not hash the acceptance document itself. Require exactly one exporter-source hash line using the PowerPoint record's grammar, populated with the computed digest only after the full real-Keynote run. Record operator/date, macOS/Keynote versions, source/package/PDF hashes, script results, each numbered check's observed outcome, and explicitly incomplete checks. An incomplete required check leaves acceptance incomplete.

The fixed checklist is: (1) every package opens, saves as an edited test `.key`, closes and reopens; (2) warnings and every diagnostic reconcile with every slide at full size; (3) title/body geometry and inherited style follow layout edits, while intentional differences remain; (4) tagged text/image placeholders follow their layout; (5) new slides from every layout inherit expected placeholders, styles, and background; (6) table cells edit and match measured sizing/strokes/fills; (7) pictures replace and retain measured crop/radius/orientation; (8) number visibility/reordering/literal behavior matches Task 13; (9) bullet/numbered lists continue and restart correctly when edited; (10) links are inspected and clicked; (11) notes are present only where authored and repeat on steps; (12) all final/step comparisons are viewed, including raster/hidden content, and public filtering is correct.

Add an Editable Keynote guide section with the three approved forms, Keynote 16 requirement and `.pptx` route for earlier versions, measured layout-following behavior, native versus picture/background scope, font limitations, notes disclosure, and the measured number/reveal limits. Update the PowerPoint section's stale statement that only PowerPoint is tested while preserving the independently shipped `.pptx` → Keynote guidance. Add a CLAUDE invariant covering the sealed shared pipeline, typed references, sparse presets, totality/one stream, schema pin/offline failure, six measurement records, and Keynote attestation. Keep the three `public_reveal` consumers unchanged.

```sh
peitho export keyx
peitho export keyx slides.md
peitho export keyx slides.md -o out.keyx
```

**Verification:** Compare every matrix deck in both reveal modes using the matching retained source deck, view every side-by-side image, and complete the checklist on the final sources. Record the actual hash, then run:

```sh
scripts/keyx-keynote-check.sh compare .screenshots/keyx/two-column-final.keyx .screenshots/keyx/two-column-final-source/deck.md .screenshots/keyx/two-column-final-compare
cargo test -p peitho --test keyx_keynote_attestation
cargo test -p peitho --test pptx_powerpoint_attestation
cargo test --workspace
cargo test --workspace
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy -p peitho -p peitho-core -- -D warnings
cargo fmt --all --check
git diff --exit-code bindings/
(cd packages/peitho-present && npm run build && npm test && npm run typecheck)
git diff --exit-code packages/peitho-present/dist/shell.js packages/peitho-present/dist/preview.js packages/peitho-present/dist/remote.js packages/peitho-present/dist/viewer.js packages/peitho-present/dist/pptx-measure.js
UPDATE_PPTX_MEASURE_FIXTURE=1 cargo test -p peitho-core --lib render::tests::pptx_measure_document_fixture_matches_rust_output -- --exact
git diff --exit-code packages/peitho-present/test/fixtures/pptx-measure-document.html
KEYX_ARTIFACT_DIR=.screenshots/keyx cargo test -p peitho --test export_keyx -- --ignored --test-threads=1
```

**As built** — 2026-12-10.

- The hash set is narrower than planned (author decision 2026-12-10): the files only the PowerPoint export uses are outside the Keynote hash: `pptx/slide.rs`, `pptx/master.rs` and `pptx/test_support.rs` format pptx XML or support its tests and cannot change a `.keyx`. `pptx/links.rs` was first counted among them and review caught it: the Keynote export classifies and encodes every link through it, so it stays in the hash. `pptx/package.rs`, `pptx/layout.rs` and `pptx/mod.rs` are mostly pptx-only as well but hold types and the pipeline entry the Keynote export uses; they stay in the hash until Issue #852 splits them. The exclusion is a named constant in the test, the source-set walk and the hashing are shared with the PowerPoint test (`tests/util/exporter_attestation.rs`), and the PowerPoint test's set and hash are unchanged.
- The checklist is run with committed tooling, `scripts/keyx-acceptance/` (author decision 2026-12-10: the run must be repeatable): `build.py` exports 25 packages (the 20 of the fixture matrix, the links/page-number/notes deck in both modes, and three hand-written decks for pictures, lists and code boxes) and `keynote.sh` drives Keynote through nine stages. The scripts operate Keynote and write down what it reports; `c1` (title and slide counts read back) and `links` (PDF targets equal the package's) also check their own results, and a person judges every other check. The tooling is outside the hash.
- The acceptance document now leads with the checklist and the record of the last run; the measurement procedures and records of Tasks 1–16 follow under "Development measurements".
- Two deviations from the planned record. PDF hashes are not recorded: Chrome's reference PDF and Keynote's exported PDF differ from run to run for the same package, so the package hashes identify what was checked. And the hash was written with one item open, by the author's instruction of 2026-12-10: the link clicks of check 10 need a person at the machine and were tracked in Issue #900; the targets themselves were compared by script and matched. The author did the clicks later the same day and the record was completed.
- The first full run found one defect, numbered lists that kept their exported numbers after an edit. It was fixed in Issue #898 before this task merged, and the whole run was repeated on the fixed sources. Check 13 (a code block's box is a shape of its own) was added for the shape boxes of Task 6, which the first list of checks did not cover.

**Measured** (Keynote 16.0, macOS 27.2.1, 2026-12-10; the full record is in `docs/testing/editable-keyx-keynote.md`):

| Probe | Keynote 16 result |
| --- | --- |
| editing an imported `.keyx` through scripting | Keynote autosaves a `.key` of the same name into its iCloud Documents folder; the tooling moves those files out afterwards |
| Keynote's slide-image export | PNGs are tagged Display P3; colours equal the browser's after conversion to sRGB |
| Keynote's PDF export | link annotations carry the package's targets string for string, so targets can be compared without clicking |
| `set file name of image` on an exported picture | the picture is replaced and keeps its frame and mask |
| a new slide from a layout with tagged placeholders | the tagged text placeholders show their slot name as text |
