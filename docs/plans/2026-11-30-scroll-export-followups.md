# Scroll HTML export follow-ups (#762)

<!-- constrained-by ../../CLAUDE.md -->

Resolve [Issue #762](https://github.com/mizzy/peitho/issues/762) before release. This file is the implementation/design record.

## Fixed scope

- Keep `peitho export html`, `-o`/`--out`, `--title`, paired `--og-slide`/`--base-url`, and default deck-adjacent `html/`. Refuse output directories containing build inputs and PDF files overwriting inputs at construction, including `-o .` beside the deck; only the recursive fonts root forbids output inside it (review round 3). Keep `BuildTarget::Public`; do not extend `publish` inspection.
- Preserve a serverless read-through handout: `file://`, local assets, animated GIFs, every public slide fully revealed, no notes/edit annotations, no per-slide URLs. JavaScript is required; no manifest/fragment fetches.
- Share navigation ownership and script execution through the existing TS modules and sole `packages/peitho-present/dist/viewer.js`; one embedded bootstrap per export page, no new bundle/global. PDF/lint retain their accepted parsed-script behavior.
- Use the canonical keyboard map; drop scroll-only `p` and Enter aliases and update the guide. Limit cleanup to stale `og.png` when OG is omitted; existing asset and capture-temporary-file cleanup remains.

## TDD sequence

Run each new regression red before implementing its task, then its focused Rust/vitest suite green. Proposed test names below are new unless explicitly described as existing. Paths are repository-relative; destroy listeners, restore mocks, and clear DOM/backlog state after every vitest test.

### 1. Validate URLs once; use context-specific escaping

- **Red:** `crates/peitho/src/main.rs::tests::export_html_base_url_is_typed_and_normalized`: clap accepts uppercase HTTP/HTTPS and a missing trailing slash; rejects relative/malformed/non-HTTP(S) URLs before build/Chrome; paired-flag errors remain. Reject usernames/passwords with an error explaining that credentials would be published in `og:url`; strip fragments while retaining queries. `crates/peitho-core/src/render.rs::tests::scroll_metadata_round_trips_escaped_values`: parse title/meta values containing `&<>"` rather than asserting entity spelling.
- **Files:** `crates/peitho/src/main.rs`, `crates/peitho/Cargo.toml`, `Cargo.lock`, `crates/peitho-core/src/render.rs`.
- **Shape:** add CLI-private `ScrollBaseUrl(url::Url)` with validating parser and explicit clap `value_parser`; carry it through `export_html`/`export_og_image`. Add `url.workspace = true` to the CLI. Reject credentials, remove the fragment, and normalize the URL path to end in `/` before the query; derive the image with `Url::join("og.png")`, never string concatenation. Test nested paths and query/fragment handling.
- Change `ScrollOg.page_url`/`image_url` to `url::Url`; delete `escape_attr`. Use existing `encode_text` for `<title>` and `encode_double_quoted_attribute` for metadata attributes, encoding serialized URLs only at HTML emission.

### 2. Expose the shared key map without importing the shell

- **Red:** `packages/peitho-present/test/keyboard.test.ts::exports_canonical_navigation_key_map` (new) imports the exported map and checks ArrowRight/PageDown/Space → next, ArrowLeft/PageUp → prev, Home/End → first/last. Extend `packages/peitho-present/test/viewer.test.ts`'s exact export-surface check for the new export-page APIs as they land.
- **Files:** `packages/peitho-present/src/keyboard.ts`, `packages/peitho-present/src/viewer.ts`, both tests above.
- **Shape:** export the existing Space-inclusive `keyMap` as a read-only map; existing keyboard installers continue consuming it. Retain `import type { NavigateTarget } from "./shell"`; the scroll module imports the map, `hasChordModifier`, and `isComposingKey` directly, never `index.ts` or a shell installer.
- The shell import in `keyboard.ts` remains type-only; no esbuild-metafile dependency test is needed. Keep the current esbuild entry/output configuration.

### 3. Mount inert slide HTML through one shared function

- **Red:** `render.rs::tests::scroll_and_capture_embed_script_safe_slide_records` (in `crates/peitho-core/src/render.rs`) parses both documents: no parser-inserted slide sections/scripts; JSON round-trips ordered `{key,index,html}`, including hostile `</script>`/`<` content; capture has only the selected slide and preserves its original index. New `packages/peitho-present/test/scrollPage.test.ts` checks rehydration, backlog-before-script ordering, fitted-layout-before-announcement, and one announcement per connected section.
- **Files:** the renderer/test files above; new `packages/peitho-present/src/scrollPage.ts`; `packages/peitho-present/src/viewer.ts`.
- **Shape:** serialize records into an `application/json` data island with every `<` replaced by literal `\u003c`, following `shadow_mounted_announce_script_from_entries`. Render empty mount containers, CSS, and one `embedded_distribution_viewer_script` bootstrap that passes the island to the module; JSON parsing and mounting share a catch path that replaces the root with escaped error text and a readable error style; no duplicated head backlog bootstrap.
- Implement shared mounting and announcement pieces for scroll and capture: `mountSlide` validates the backlog, assigns `innerHTML`, snapshots its sections, rehydrates through `scripts.ts`, and returns the mounted record/sections. Mount every scroll slide first, fit the complete surface once, then announce connected sections in record order through the separate shared `announceSlide` step. Capture uses the same pieces around its one selected slide. Match distribution `showPosition` ordering/semantics; reuse script scope/namespace/attribute/external-script handling unchanged.
- Mount each slide once at load. Resize/navigation never remount or reannounce. Remove scroll's parsed-slide announcement path; capture uses the same mount function. Keep key/index authority in Rust records. Test script wrapping/data-island preservation structurally in vitest; actual script execution belongs to the browser checks below.

### 4. Move fitting and guarded navigation into TypeScript

- **Red:** `packages/peitho-present/test/scrollPage.test.ts`: `rapid_next_uses_pending_target` sends two keys while mocked geometry stays at slide 0 and expects targets 1 then 2; add reversed-direction, first/last boundary, debounced scroll-idle, aligned-target, and timer-disposal cases using fake timers. Parameterize the shared keys and ownership cases; test initial fit and resize with wide/tall windows.
- **Files:** `packages/peitho-present/src/scrollPage.ts`, its test, `crates/peitho-core/src/render.rs`, `site/content/guide/cli.md`.
- **Shape:** expose a scroll-page installer with `destroy()`. Its transition function owns `go(index)` and uses `pendingTarget ?? currentFromGeometry()` as the navigation origin. Set pending before smooth scrolling. Skip an already-aligned target within the 8px tolerance only when no target is pending. If a smooth scroll is pending, even an aligned target calls `scrollIntoView` to cancel the previous motion and becomes the new pending origin. A single debounced document `scroll` listener clears pending after 150ms of inactivity, including after a user's own scroll. Intermediate events reset the deadline without clearing pending immediately. Reconcile from geometry after that idle interval, including previous-to-current-top behavior mid-slide. Dispose the timer with the listeners. Do not depend on `scrollend` or add wheel/touch interruption detection.
- Key handling checks chord modifiers, shared target ownership, IME (`isComposing` and keyCode 229), and `defaultPrevented`, then resolves the exported map and prevents browser scrolling only for handled keys. No local selector/map copy; text entry keeps unshifted PageUp/PageDown navigation, while ranges/radios/buttons retain their shared keys.
- Click handling reuses `createClickNavigationGuard` for movement-threshold, noncollapsed-selection, and shared pointer ownership checks. Keep primary-button, modifier, and wrapper checks local and destroy the shared guard with the page. Links/controls keep their own actions without advancing the handout. Test nested/shadow targets, prevented events, selected text, and disposal.
- Move viewport fitting/resize listeners out of Rust's inline JS: preserve wrapper viewport height, aspect-preserving minimum scale, stage dimensions, and transform origin. Guide: document the canonical keys, Home/End, removed aliases, and interactive ownership.

### 5. Give the capture page an explicit readiness/error contract

- **Red:** `packages/peitho-present/test/scrollPage.test.ts::capture_waits_for_fonts_and_images`: deferred fonts plus cached/pending images keep readiness absent until settled; cover image load/error, font/mount rejection, script initialization errors, and terminal error signaling.
- **Files:** `packages/peitho-present/src/scrollPage.ts`, its test, `packages/peitho-present/src/viewer.ts`, `crates/peitho-core/src/render.rs`.
- **Shape:** capture entry observes initialization errors before mounting its selected slide using Task 3, waits for page load so external layout scripts finish, forces layout to start font loads, then awaits `document.fonts.ready` and mounted images that request a resource using `complete` plus load/error listeners with race-safe cleanup. Never call `image.decode()`. Capture failure records a useful message in `data-peitho-og-error`; a terminal `data-peitho-og-ready` marker is set on success and catch paths so Rust can report failure without waiting for timeout.
- Define image-error settlement explicitly in tests: it must release the wait; a failed requested image reports the asset failure through the error attribute. Skip images with no `src` attribute and empty `currentSrc`; a nonempty `currentSrc` still requires settlement even without `src`. Keep readiness logic in the module, including the catch path, rather than adding another Rust-authored runtime. Pass the data island into capture too; parsing errors become terminal readiness errors. Its dimension options contain only the used `canvasWidth` and `width`; physical height remains in Rust CSS/CDP metrics.

### 6. Order OG screenshots through CDP

- **Red:** retain the pure `og_readiness_retries_null_and_transient_contexts_and_names_attribute_on_timeout` regression for readiness retry/deadline behavior and unchanged evaluation errors. The real-Chrome tests below cover ordered capture and initialization failure; remove the test-only transport enum and fake-CDP ordering tests. Production uses the plain WebSocket field and one call path. Readiness delegates directly to the shared poller, without re-wrapping its errors.
- **Files:** `crates/peitho/src/cdp.rs`, `crates/peitho/src/main.rs`, new `crates/peitho/tests/export_html.rs`, root `Cargo.toml`, `crates/peitho/Cargo.toml`, `Cargo.lock` (`png` is a test-only decoder for pixel assertions).
- **Shape:** extend `CdpClient` with device metrics and `Page.captureScreenshot`; share the existing strict status/readiness decoding and retry machinery without changing PDF semantics. Before navigation, set CSS viewport to deck resolution, device scale factor 1, mobile false; capture PNG with `{x:0,y:0,width,height,scale:1}` clip.
- Replace `export_og_image`'s one-shot call with the PDF CDP session path: `chrome_export_args`, throwaway profile, `CdpChromeProcess`, DevTools discovery, page enable/navigation, bounded readiness polling, error check, capture, base64 decode, nonempty validation, then write `og.png`. Share connection/lifecycle helpers with `run_chrome_print_with_timeout`; preserve PDF-specific readiness/printing and diagnostics.
- Add CLI process regressions in `main.rs::tests` for early exit/timeout and stderr reporting. Reuse error kill/reap and successful best-effort `Browser.close` + grace + kill/reap; shutdown failure after writing must not fail capture. Retain capture-file cleanup on both outcomes and emit a `LabelStyle` warning if removal fails. OG help must describe the selected slide and script/font/image failures without pointing at the deleted capture file; PDF keeps its retained-workspace advice. No `--screenshot`/virtual-time fallback; keep `ChromeCompletion::PngWritten` for embeds.
- **Browser red/green:** ignored tests in `crates/peitho/tests/export_html.rs` use `util::test_chrome_path`: delayed font/image and `peitho:shadow-mounted` layout mutation appear in the captured PNG at exact resolution; initialization failure fails the CLI before a fresh PNG is written. Existing Linux E2E CI runs these with an explicit Chrome path.

### 7. Pin output hygiene and public structure

- **Red:** `crates/peitho/src/main.rs::tests::export_html_without_og_removes_stale_png_only` pre-seeds `og.png` plus an unrelated sentinel, exports without OG, and expects only the PNG removed. Extend the existing `export_html_writes_every_slide_into_one_scrollable_page` with present-only/notes fixtures and structural JSON/HTML assertions.
- **Files:** `crates/peitho/src/output_root.rs`, `crates/peitho/src/main.rs`, `crates/peitho/src/lint.rs`, `crates/peitho/tests/export_html.rs`.
- **Shape:** in the no-OG branch remove `out/og.png`; ignore only NotFound and surface other I/O errors. No output-directory wipe. `OutputRoot::new` and `OutputFile::new` share a private overlap check before any output mutation: an output directory cannot contain any input, a PDF file cannot overwrite an input, and only the recursive fonts directory forbids output inside it. Input kinds distinguish individual files, shallow directory roots, and recursive directories; layouts/css/syntaxes also retain every direct-child source file for PDF destination checks. Compare absolute lexical paths with `.`/`..` normalized independently of canonical paths; resolve a nonexistent output through its nearest existing ancestor. Name the output/input and help: "choose an output directory outside the deck's sources, e.g. the default". All writers accept the checked root, including OG temporary HTML and PNG output. Removal methods perform no further guard. `BuildArtifacts` retains deck/includes, layouts/css/syntaxes/fonts roots, and every original and canonical image/layout source, including aliases deduplicated by content. Build/watch, HTML/PDF export, lint, and present/preview caches construct roots before emission/cleanup; preview error pages validate only deck/include inputs known before asset resolution, excluding unvalidated asset paths. Preview child roots pass through the same constructor before generation replacement. Default output placement and byte-identical copied GIF assets remain.
- Replace export-HTML JS substring assertions in `main.rs` with `lol_html`/`serde_json` checks of title/meta, mount containers, ordered embedded slide records, CSS/assets, public slide count, and absent notes/edit annotations. Runtime key/script behavior is covered by vitest and real Chrome. Retain invalid 0/out-of-range OG-slide errors before Chrome.

## Documentation and completion gates

- Finish `site/content/guide/cli.md`: explain opening `html/index.html` through `file://`, sharing its asset directory, required JS, preserved animation, once-at-load scoped layout scripts, typed/normalized base URLs, ready-before-capture OG generation, stale-PNG removal, and the Task 4 keys.
- Add one concise `CLAUDE.md` invariant bullet: separate public `export html` handout; shared viewer bundle/ownership/script mounting; CDP-ready OG capture; design record `docs/plans/2026-11-30-scroll-export-followups.md`. Preserve the existing PDF/lint divergence and publish boundaries.
- Rebuild `packages/peitho-present/dist/viewer.js` with the TS source changes. Rebuild before Rust export checks, since Rust embeds the bundle; leave all changes in the working tree without committing or staging. No extra bundle or bootstrap.
- **Manual real-browser check (author-owned):** export to a temporary `html/`, open its `index.html` via `file://` in Chrome, and verify Space/PageDown/ArrowLeft/Home/End, rapid repeated/reversed presses, manual scrolling followed by a 150ms idle interval, resize fitting, and link/control clicks without slide navigation. Use `examples/layout-scripts/deck.md` to verify the mount event/counter and repeated top-level declarations on two slides; use a temporary animated GIF deck and observe two animation frames. Confirm full reveal even with `public_reveal: steps` and no server/fetch dependency. The implementation agent does not perform these manual checks.
- **Manual font check (author-owned):** no subsetted CJK font deck currently exists under `examples/`; use a temporary CJK deck with a local subsetted font and compare `og.png` against the ready browser slide (glyphs, layout, selected slide, PNG dimensions). Do not add an unrelated example.
- Run all `CLAUDE.md` gates: `cargo test --workspace` three consecutive times; `cargo clippy --workspace --all-targets -- -D warnings`; `cargo fmt --all --check`; `git diff --exit-code bindings/`; in `packages/peitho-present`, `npm run build`, `npm test`, `npm run typecheck`. Verify repeated builds leave the generated bundles byte-identical without staging changes.
- If `PEITHO_CHROME_PATH` or local Chrome exists, run the new ignored Chrome tests with `PEITHO_CHROME_PATH` explicitly set: `cargo test -p peitho --test export_html -- --ignored --test-threads=1`. Record automated results and environment limitations; the author performs the manual browser/font checks.

## Implementation notes

- Amendment A remains applied: the shell import in `keyboard.ts` stays type-only and no metafile test was added. The later review supersedes amendment B: use a 150ms document-scroll idle debounce instead of `scrollend`, which older Safari/WebKit do not emit. There are no wheel/touch interruption listeners or tests.
- Readiness also waits for page load before fonts/images, because shared script rehydration can pause at an external script. A separate red regression caught early readiness in that case. Resource-load errors from external scripts are observed during capture as well.
- CDP ordering is covered by the real-Chrome tests; the test-only transport and fake-CDP tests have been removed. The Chrome integration test uses a local server for delayed assets and captures at the valid 1280×720 logical resolution, with 1:1 pixel samples. The workspace-owned `png` development dependency decodes the screenshot for size/pixel assertions; `html-escape` is test-only in the CLI for semantic title checks.
- Each task had a red regression before implementation; its focused suite then passed. The ignored Chrome tests were attempted, but their green phase remains unverified because this sandbox denies socket binding and Chrome aborts before publishing DevToolsActivePort. Manual browser/font checks remain author-owned.

## Added regression test names

| File | Added tests |
| --- | --- |
| `crates/peitho-core/src/render.rs` | `scroll_metadata_round_trips_escaped_values`; `scroll_and_capture_embed_script_safe_slide_records` |
| `crates/peitho/src/main.rs` | `export_html_base_url_is_typed_and_normalized`; `export_html_base_url_rejects_credentials_before_build`; `og_cdp_early_exit_and_timeout_report_stderr_and_reap_chrome`; `export_html_without_og_removes_stale_png_only`; `export_html_without_og_surfaces_png_cleanup_errors`; `initial_preview_error_root_refuses_overlap_before_cleanup`; `initial_preview_error_root_preserves_included_source`; `initial_preview_directory_asset_failure_serves_error_page`; `initial_preview_file_as_parent_asset_failure_serves_error_page`; `initial_preview_missing_asset_inside_cache_serves_error_page`; `file_url_encodes_reserved_path_characters_for_every_export_surface` |
| `crates/peitho/src/output_root.rs` | `output_inside_directory_input_is_refused_before_creation`; `canonical_output_inside_symlinked_directory_input_is_refused`; `missing_parent_segments_do_not_hide_canonical_directory_overlap`; `symlinked_output_is_compared_with_lexical_input_location`; `canonical_output_contains_symlinked_deck_is_refused`; `shallow_asset_roots_allow_nested_workspaces`; `nonexistent_path_beneath_a_file_does_not_break_output_validation`; `output_file_writes_normal_pdf_destination_inside_shallow_root`; `output_file_refuses_canonical_alias_of_input`; `cache_reset_creates_and_replaces_only_private_generation`; `cache_root_refuses_author_chosen_output_directory`; `clear_dir_rejects_non_filename_paths_without_mutation`; `remove_file_rejects_non_filename_paths_without_mutation` |
| `crates/peitho/src/cdp.rs` | `og_readiness_retries_null_and_transient_contexts_and_names_attribute_on_timeout` |
| `crates/peitho/tests/export_html.rs` | `shallow_css_root_allows_default_build_output`; `shallow_css_root_allows_default_html_output`; `shallow_css_root_allows_present_cache`; `export_html_separate_directory_preserves_animated_gif_bytes`; `overlapping_output_is_refused_before_any_mutation`; `lexical_symlink_input_inside_output_is_refused_without_mutation`; `nonexisting_output_under_symlinked_parent_works`; `present_cache_overlap_is_refused_before_cache_cleanup`; `present_cache_overlap_with_shell_override_is_refused_before_cleanup`; `export_html_reports_capture_cleanup_failure_as_warning`; `export_html_og_waits_for_delayed_assets_and_layout_mount_at_exact_resolution` (ignored); `export_html_og_initialization_failure_never_writes_a_fresh_png` (ignored) |
| `crates/peitho/tests/export_pdf.rs` | `export_pdf_refuses_deck_file_before_chrome`; `export_pdf_refuses_css_file_before_chrome`; `export_pdf_refuses_file_inside_fonts_before_chrome`; `export_pdf_normal_destination_reaches_chrome` |
| `packages/peitho-present/test/keyboard.test.ts` | `exports_canonical_navigation_key_map` |

`packages/peitho-present/test/scrollPage.test.ts` adds 57 cases under these names (parameterized names retain their placeholders):

- `mounts_scoped_scripts_after_backlog_and_announces_after_layout`
- `announces_only_sections_connected_after_layout`
- `mounts_each_slide_once_and_reports_an_invalid_backlog`
- `renders_json_load_failures_as_visible_text`
- `mounts_all_slides_then_fits_once_before_ordered_announcements`
- `drag_gestures_do_not_advance_the_scroll_page`
- `noncollapsed_selections_with_empty_text_do_not_advance`
- `rapid_next_uses_pending_target`
- `reverses_pending_navigation_and_respects_boundaries`
- `scroll_idle_reconciles_geometry_and_previous_returns_to_current_top`
- `debounces_scroll_idle_without_scrollend`
- `aligned_idle_target_does_not_leave_pending_navigation (top=%s)`
- `aligned_pending_target_cancels_inflight_scroll (top=%s)`
- `destroy_clears_scroll_idle_timer_and_listener`
- `handles canonical key %s as %s`
- `uses shared ownership for %s / %s`
- `ignores chord and IME events %j`
- `ignores_prevented_events_removed_aliases_and_shifted_text_entry_page_keys`
- `guards_clicks_using_composed_origin_selection_and_wrapper`
- `fits_wide_and_tall_viewports_without_remounting_and_disposes_listeners`
- `capture_waits_for_fonts_and_images`
- `capture_ignores_images_without_a_requested_resource`
- `capture_checks_current_src_without_a_src_attribute`
- `capture_reports_image_failure_and_releases_wait (cached=%s)`
- `capture_closes_the_image_complete_listener_race`
- `capture_waits_for_external_layout_scripts_before_fonts_and_images`
- `capture_reports_external_script_load_failure`
- `capture_signals_terminal_initialization_failure (%s)`

The existing viewer export-surface, public scroll-output, escaped-title, and invalid-OG-slide tests were extended; invalid slide coverage includes both zero and out-of-range values.

## Verification before review follow-ups

| Gate | Result |
| --- | --- |
| `cargo test --workspace`, three consecutive final runs | Each stopped in `peitho --lib`: 159 passed, 45 existing server tests failed because the sandbox cannot bind `127.0.0.1:0`. |
| `cargo clippy --workspace --all-targets -- -D warnings` | Passed. |
| `cargo fmt --all --check` | Passed. |
| `git diff --exit-code bindings/` | Passed. |
| `npm run build && npm test && npm run typecheck` in `packages/peitho-present` | Passed: 38 files, 800 tests. |
| Repeated `npm run build` | All four bundle hashes stayed identical; only `dist/viewer.js` differs from the starting tree. |
| Focused CDP, export, process, and render regressions | Passed: 23 CDP tests, 8 CLI export tests, 1 GIF/current-directory integration test, 1 OG process test, and 3 render-filter tests. |
| New ignored Chrome tests, with the local Chrome path explicitly set | Attempted; blocked. Chrome aborts with SIGABRT before publishing DevToolsActivePort, and the delayed-asset server cannot bind a listening socket. Neither Chrome green result is claimed. |
| Additional `cargo test --workspace --no-fail-fast -- --skip server::tests` | Core: 1,337 passed, 1 ignored. CLI: 390 passed, 2 existing HTTP tests blocked by binding. Present integration: 11 passed, 28 existing HTTP tests blocked by binding. All other targets passed. |
| Manual real-browser and CJK font checks | Not performed, as requested; author-owned. |

The managed Cargo wrapper also cannot open its protected target lock in this sandbox. Verification used the real Cargo executable with a writable temporary target directory. The Markdown skills' dagayn graph tools and CLI were unavailable, so documentation references were checked directly. No changes were staged or committed.

## Review follow-up verification

- Exercised the changed scroll-idle/alignment, empty-image, URL credential/fragment, and evaluation-error regressions red before implementation, then green. Navigation tests use fake timers and verify timer/listener disposal.
- `cargo test -p peitho`: 155 passed and 45 existing server tests failed because the sandbox cannot bind `127.0.0.1:0`.
- Focused export tests: 9 CLI tests and the non-ignored export integration test passed; both Chrome tests remain ignored. The remaining 19 CDP unit tests passed.
- `cargo clippy --workspace --all-targets -- -D warnings` and `cargo fmt --all --check`: passed.
- `npm run build && npm test && npm run typecheck`: passed, with 807 tests across 38 files; `dist/viewer.js` was rebuilt.
- Binding drift and whitespace checks passed. No ignored/manual Chrome checks were run during these follow-ups, and no changes were staged or committed.

## Changed files

- Rust: `crates/peitho-core/src/render.rs`, `crates/peitho/src/main.rs`, `crates/peitho/src/output_root.rs`, `crates/peitho/src/lint.rs`, `crates/peitho/src/cdp.rs`, `crates/peitho/tests/export_html.rs`, `Cargo.toml`, `crates/peitho/Cargo.toml`, `Cargo.lock`.
- TypeScript/runtime: `packages/peitho-present/src/scrollPage.ts`, `packages/peitho-present/src/keyboard.ts`, `packages/peitho-present/src/viewer.ts`, `packages/peitho-present/test/scrollPage.test.ts`, `packages/peitho-present/test/keyboard.test.ts`, `packages/peitho-present/test/viewer.test.ts`, `packages/peitho-present/dist/viewer.js`.
- Documentation: `CLAUDE.md`, `site/content/guide/cli.md`, `docs/plans/2026-11-30-scroll-export-followups.md`.

## Review round 1 and maintainer verification

- Data-loss regressions cover fonts, Markdown images, layout media, the deck and included Markdown inside generated paths, canonical aliases through symlinks, and an `og.png` input. At round 1, both in-place export and `build --out .` were covered, and disjoint-input in-place GIF export was allowed. Review round 2 supersedes that policy: any overlap now fails at construction.
- Added cleanup tests: `output_cleanup_preserves_deck_adjacent_fonts`, `output_cleanup_preserves_layout_assets_inside_assets_directory`, `output_cleanup_preserves_markdown_images_inside_assets_directory`, `export_html_cleanup_preserves_og_png_used_by_layout`, `output_cleanup_preserves_deck_file_inside_generated_directories`, `output_cleanup_preserves_included_deck_sources`, and `output_cleanup_checks_canonical_paths_through_symlinks`.
- The module owns JSON parsing, visible load failures, batched fitting/announcement, and the shared click guard. The viewer bundle still imports no shell runtime. Invalid base URLs again include the example `https://example.com/slides/talk/`.
- The maintainer reported running on macOS with Chrome: both ignored Chrome tests passed. HTTP-served manual checks passed for PageDown/Space/ArrowLeft/Home/End, rapid repeated presses, manual scrolling followed by ArrowRight, and link clicks without advancing.
- The maintainer also verified independent per-slide counters in the layout-scripts example and changing animated GIF frames. An OG export of a Hiragino Mincho webfont deck rendered with that webfont at 1920×1080.
- `file://` loading is exercised by OG capture opening `og-capture.html` through a file URL. The reported handout checks were HTTP-served; this record does not claim a separate manual `file://` handout session.

### Agent validation for review round 1

- Red regressions reproduced temporary-source deletion, invisible bootstrap failures, per-slide fitting/early announcements, drag-click navigation, noncollapsed empty-text selections, and the missing URL example before the fixes.
- `cargo test -p peitho`: 155 passed; 45 existing server tests failed because this sandbox cannot bind listening sockets.
- Focused checks passed: 8 non-ignored export/input-protection tests, 51 shared asset/write tests, 2 URL tests, and 3 render-filter tests. The two Chrome tests remained ignored in the agent environment.
- `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --all --check`, binding drift, and whitespace checks passed.
- `npm run build && npm test && npm run typecheck` passed: 811 tests across 38 files. The rebuilt viewer includes the shared click guard and no shell/presenter/preview runtime modules.
- The same removal guard also protects generated theme/KaTeX font and slide directories; the extended regression first reproduced deletion of `theme-fonts/deck.md`. No changes were staged or committed.

## OutputRoot refactor (superseded validation policy)

This records the first refactor in `a8f977b`; review round 2 below replaces its per-removal policy.

- `crates/peitho/src/output_root.rs` owns the output directory and canonical input set behind private fields. Construction canonicalizes inputs once; derived preview-generation roots share that immutable set. Its removal guard is private, and `clear_dir`/`remove_file` always apply it.
- Distribution, HTML/PDF export, shared assets, image/font/theme/KaTeX assets, slide fragments, present/preview cache output, and the lint workspace receive an `OutputRoot`. Existing tests construct the same type; writers no longer thread input lists or call an optional guard.
- Direct production removals left in place: whole `.peitho/present-cache` replacement; whole preview-generation replacement, error-page generation, and stale-generation pruning; and temporary `og-capture.html` cleanup. These are peitho-owned cache/temporary lifecycle operations rather than subpath cleanup in an author-chosen output directory. Preview error pages have no successful `BuildArtifacts` and write no slide assets.
- This refactor preserves behavior and the existing regression tests; it does not add a new cleanup policy or change the prior browser verification record.

### OutputRoot validation

- Existing focused Rust regressions passed unchanged in behavior: 8 export/input-protection tests (2 Chrome tests ignored), 51 write tests, 13 cache tests, and 13 emitter tests. The groups overlap; their counts are not a combined total.
- Workspace Clippy with all targets and `-D warnings`, formatting, binding drift, and whitespace checks passed.
- Production direct-removal calls outside `OutputRoot` were inspected and are limited to the private cache/generation and temporary-capture exceptions listed above. No changes were staged or committed.

## Review round 2: refuse overlapping output roots

Historical record: review round 3 below narrows inside-input refusal to recursive fonts and corrects failed-preview input tracking.

- Author decision: an output directory overlapping any build input is refused up front. This replaces support for in-place `-o .` and the lazy per-removal guard. Neither existing sibling files/directories nor generated files may be changed by a refused emission.
- `OutputRoot::new` compares both lexical absolute and canonical identities against both forms of each input, in both containment directions for directory inputs. It also retains symlink entry locations when a parent alias resolves (including macOS `/var` → `/private/var`), so canonicalization cannot hide an input symlink inside output. Nonexistent output tails are appended to the canonical nearest existing ancestor; collapsing missing `a/..` segments re-resolves any symlinks exposed by that normalization. Child preview roots also call this constructor; `clear_dir`/`remove_file` only remove under a validated root. OG capture HTML creation/cleanup and final PNG writes use that root.
- Input tracking preserves every lexical asset reference before canonicalization/content deduplication and all include origins before canonical deduplication. Initial preview failures retain attempted inputs so their error-page workspace is checked too. Present builds/checks its root before replacing its entire private cache, including any CLI `--shell` source among its inputs. PDF and lint workspaces use the same constructor.
- Red regressions reproduced in-place overwrites/deletions, loss of lexical symlink protection, cache deletion before reading a present deck, directory-input containment, canonical/output aliases, missing `..` path segments hiding a symlink, shell overrides inside the present cache, and preview error-page cleanup before refusal. The separate-directory animated GIF regression and nonexistent output under a symlinked parent remain successful.
- Command behavior beyond build/HTML export: watch rebuilds report overlap without emitting; present and preview refuse overlapping caches before cleanup, including preview's initial error page. PDF export and lint validate their temporary workspaces with the same policy.
- Whole private present-cache replacement, preview-generation replacement, and stale-generation pruning remain direct lifecycle removals after root validation. Temporary `og-capture.html` cleanup is no longer an exception.
- Documentation updates cover build/export output placement and the short `CLAUDE.md` constructor invariant. The maintainer's browser verification above remains the runtime record; this Rust-only change requires no manual browser checks or TS rebuild.


### Agent validation for review round 2

- `cargo test -p peitho --bin peitho output_root::tests`: 5 passed, after the constructor/alias regressions were confirmed red.
- `cargo test -p peitho --test export_html`: 6 passed; 2 Chrome tests ignored. Tree snapshots verify refusal preserves the deck, CSS, existing HTML/OG PNG, unrelated sibling assets, and present-cache inputs; the layout-asset alias case also exercises content deduplication.
- `cargo test -p peitho --bin peitho`: 397 passed; 2 existing end-to-end preview server tests failed because the sandbox denies binding `127.0.0.1:0`. All constructor, write/emitter, cache, watch, lint-workspace, and export unit tests passed.
- `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --all --check`, binding drift, and whitespace checks passed. Cargo used the local toolchain with `CARGO_TARGET_DIR=/private/tmp/peitho-762-target` because the managed wrapper's protected target lock is inaccessible here.
- No TS changes, so npm tests/build were unnecessary for this round. No ignored Chrome or manual browser checks were run; the maintainer's verification above remains the browser record. No changes were staged or committed.


## Review round 3: recursive input scope, PDF files, and preview errors

- Red first (confirmed): default build/HTML export and present-cache output with `css: .`; nested workspaces with shallow layouts/css/syntaxes roots; existing fonts containment regressions remain binding.
- Carry input kinds explicitly. Only the recursively copied fonts directory forbids output inside it; all input roots/files still forbid an output directory containing them. Retain the direct-child layout/CSS/syntax files as individual inputs for file-output checks.
- Add a checked `OutputFile` beside `OutputRoot`, sharing the path identity/overlap logic. Validate the PDF destination before workspace emission or Chrome startup and write PDF bytes only through this type. Test deck/CSS collisions, fonts containment, and normal PDF destination writes.
- Red first (confirmed): initial preview failures for `<script src="./">`, a file used as a parent (`a.png/b.png`), and a missing asset inside the cache. Error pages check only deck/include sources known before asset resolution. Handle `NotADirectory` like missing paths during canonicalization/identity discovery.
- Update the short `CLAUDE.md` invariant, guide, and current plan policy. Run focused Rust tests, workspace Clippy with `-D warnings`, and formatting; no commits or manual browser checks.

### Review round 3 implementation

- `BuildInput::{File, Directory, RecursiveDirectory}` carries the input kind through artifacts and output constructors. Only the fonts directory is recursive; shallow roots retain their selected direct-child files. An output directory still cannot contain any input root/file; shallow CSS/layout/syntax roots may contain nested outputs.
- `OutputFile` validates the final PDF destination before temporary workspace creation or Chrome startup. It and `OutputRoot` use the same private overlap/identity implementation. PDF printing receives only `&OutputFile` and writes through it; normal PDF destination writes and symlink collisions are covered without needing Chrome. A CLI test confirms a normal `-o handout.pdf` reaches the fake printer with `css: .`; actual Chrome printing remains covered by the existing ignored test.
- `canonicalize_with_missing` and parent-alias discovery treat `NotADirectory` like `NotFound`. Failed initial preview validates its error-page cache using only the deck and include origins gathered before asset resolution. Tests cover invalid directory assets, a file used as a parent, and a missing asset inside the cache; deck/include overlap protection remains.
- The prior 500ms OG fake-Chrome regression was fixed in `f8da48e`: case tuples carry 10s for early exit and 2s for timeout. This round preserves those deadlines.


### Agent validation for review round 3

- Red regressions confirmed: three `css: .` CLI cases, shallow-root workspace construction, the `NotADirectory` identity case, all three unsafe PDF destinations, and all three initial-preview asset failures. The new `OutputFile` contract tests were also added before introducing the type.
- `cargo test -p peitho --bin peitho output_root::tests`: 9 passed, including the existing fonts/symlink regressions and normal PDF destination writes.
- `cargo test -p peitho --test export_html`: 9 passed; 2 Chrome tests ignored. `cargo test -p peitho --test export_pdf`: 4 passed; 8 Chrome tests ignored. The normal PDF CLI case deliberately stops at fake Chrome; the existing ignored test remains the real-printing check.
- `cargo test -p peitho --bin peitho initial_preview`: 9 passed, including deck/include protection and the original asset diagnostics rendered in error pages.
- Broader `cargo test -p peitho --bin peitho`: 405 passed; the same 2 preview server tests failed because this sandbox cannot bind listening sockets. No other failures.
- `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --all --check`, binding drift, and whitespace checks passed. The local Cargo toolchain used `CARGO_TARGET_DIR=/private/tmp/peitho-762-target` for the existing sandbox target-lock restriction.
- No TS/runtime bundle changes, npm run, ignored Chrome tests, or manual browser checks in this round. No changes were staged or committed.


## Review round 4: scroll cancellation, capture diagnostics, and root lifecycle

- Red first: rapid ArrowRight/ArrowLeft back to an aligned slide must issue a cancelling scroll and retain that pending origin. Aligned idle targets still skip scrolling. Move every scroll/capture fixture through the production JSON data island and remove the array-only input arm.
- Red first: OG failure help names the selected slide's layout scripts/fonts/images, without pointing at deleted capture HTML; failure to delete capture HTML emits a `LabelStyle` warning while preserving the capture result. File URLs must encode spaces, `#`, and `%` for OG/PDF/lint and the shared embed callers.
- Introduce a name-only preview generation helper and checked-root `reset()` for whole present-cache and preview generation/error-page replacement. Keep pruning policy in the preview helper and route its removals through `OutputRoot::clear_dir`, leaving no direct production output-root removals in `main.rs`.
- Update layout script surface/scope/root documentation and remove the unreleased shortcut-history sentence. Rebuild the viewer bundle and run focused Rust tests, Clippy, fmt, and npm build/test/typecheck. No commits or manual browser checks.

### Review round 4 implementation

- Scroll fixtures all serialize their records into `slideData`, matching the renderer's production input. The test-only `slides` arm is gone. Idle aligned destinations skip scrolling; pending aligned destinations issue a cancelling smooth scroll and retain their pending index until scroll idle. Three tolerance cases first failed red, then passed with the other 54 scroll/capture cases.
- OG CDP errors have help about the selected slide's script/font/image failures, without naming the removed capture file. Capture-file cleanup failures emit the shared `LabelStyle` warning and preserve the capture result. A fake-Chrome CLI regression forces cleanup to fail by replacing the temporary capture file with a directory.
- The shared `file_url` uses absolute `url::Url::from_file_path` conversion for every caller (OG, PDF, lint, embed wrappers). A red/green regression round-trips spaces, `#`, and `%` for all three export page names with no URL fragment/query.
- At round 4, `OutputRoot::reset` replaced the checked root and recreated it (the final review below moves this capability to `CacheRoot`); present and preview normal/error generations use it. Generation children use `preview_generation_name`, and pruning receives `&OutputRoot` and calls `clear_dir` with each original child name. Generation retention policy stays in the preview helper. The direct-removal exceptions recorded in earlier rounds are superseded: production `main.rs` has no raw `remove_dir_all` calls; fixture cleanup in unit tests remains direct.
- Layout documentation includes HTML export's load timing, light-DOM section root, and classic inline scope wrapping. The CLI guide drops unreleased shortcut history. The short navigation invariant now distinguishes aligned idle targets from pending cancellation.


### Agent validation for review round 4

- Red regressions reproduced all three aligned-cancellation tolerance failures, unescaped URL fragments, stale OG capture-file help, and silently ignored capture cleanup failure. The new reset contract was added before the method.
- Focused scroll/capture vitest: 57 passed. `npm run build && npm test && npm run typecheck` passed: 814 tests across 38 files. The rebuilt `dist/viewer.js` contains the cancellation change and production-only JSON input; the other committed bundles did not change.
- `cargo test -p peitho --bin peitho`: 407 passed, including URL encoding, OG process/help, reset, and cache/pruning regressions. The same 2 preview server tests failed because this sandbox cannot bind `127.0.0.1:0`.
- `cargo test -p peitho --test export_html --test export_pdf`: 10 HTML and 4 PDF tests passed; 2 HTML and 8 PDF Chrome tests remained ignored. The new fake-Chrome cleanup warning regression passed while preserving the original capture failure.
- Workspace Clippy with all targets and `-D warnings`, formatting, binding drift, and whitespace checks passed. Cargo used the local toolchain with `CARGO_TARGET_DIR=/private/tmp/peitho-762-target` for the existing target-lock restriction.
- No ignored Chrome or manual browser checks were run. No changes were staged or committed.


## Final review: cache reset capability and cleanup names

- Restrict whole-root replacement to a separate `CacheRoot`, with named factories for the fixed present cache and reserved preview generations/error pages. `OutputRoot` keeps only targeted cleanup; cache-only reset is unavailable to author-chosen build/HTML roots. Restore the short ownership comment.
- Red first: `clear_dir` and `remove_file` reject anything except one normal filename component, before any filesystem mutation. Cover parent traversal, absolute paths, nested/normalized paths, separators, and ordinary valid names.
- Preserve cache replacement/pruning and input-overlap behavior; adjust private-cache fixtures to reserved paths. Run focused Rust tests, workspace Clippy with `-D warnings`, and fmt. No commits.


### Final review implementation and validation

- Whole-root replacement belongs only to `CacheRoot`, with a fixed present-cache constructor and a preview-generation constructor restricted to the reserved `.peitho/preview-cache` namespace. Writers borrow `as_output()`; `OutputRoot` has no reset method or public child-to-cache conversion. The ownership comment explains why peitho-private caches may be wiped while author-chosen roots may contain unrelated files.
- Both targeted cleanup methods validate one unchanged `Component::Normal` and reject separators before joining or accessing the filesystem. Tests reject parent/absolute/nested/normalized paths, empty/dot names, trailing separators, and backslashes, preserving source, sibling, and nested files. Both traversal cases were confirmed red before implementation.
- The cache reset regression now uses a private preview generation; a new constructor regression refuses an ordinary author output directory. Private-cache fixtures use the reserved preview path.
- Focused Rust checks passed: 13 output-root tests, 16 cache tests, 9 initial-preview tests, and 10 HTML plus 4 PDF integration tests. These groups overlap. Existing Chrome tests remained ignored.
- `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --all --check`, binding drift, and whitespace checks passed. Cargo used the local toolchain and `CARGO_TARGET_DIR=/private/tmp/peitho-762-target` for the existing sandbox target-lock restriction.
- No TS changes, ignored/manual browser checks, staging, or commits in this final follow-up.
