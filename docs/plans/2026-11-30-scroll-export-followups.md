# Scroll HTML export follow-ups (#762)

<!-- constrained-by ../../CLAUDE.md -->

Resolve [Issue #762](https://github.com/mizzy/peitho/issues/762) before release. This file is the implementation/design record.

## Fixed scope

- Keep `peitho export html`, `-o`/`--out`, `--title`, paired `--og-slide`/`--base-url`, and default deck-adjacent `html/`. Keep `BuildTarget::Public`; do not extend `publish` inspection.
- Preserve a serverless read-through handout: `file://`, local assets, animated GIFs, every public slide fully revealed, no notes/edit annotations, no per-slide URLs. JavaScript is required; no manifest/fragment fetches.
- Share navigation ownership and script execution through the existing TS modules and sole `packages/peitho-present/dist/viewer.js`; one embedded bootstrap per export page, no new bundle/global. PDF/lint retain their accepted parsed-script behavior.
- Use the canonical keyboard map; drop scroll-only `p` and Enter aliases and update the guide. Limit cleanup to stale `og.png` when OG is omitted; existing asset and capture-temporary-file cleanup remains.

## TDD sequence

Run each new regression red before implementing its task, then its focused Rust/vitest suite green. Proposed test names below are new unless explicitly described as existing. Paths are repository-relative; destroy listeners, restore mocks, and clear DOM/backlog state after every vitest test.

### 1. Validate URLs once; use context-specific escaping

- **Red:** `crates/peitho/src/main.rs::tests::export_html_base_url_is_typed_and_normalized`: clap accepts uppercase HTTP/HTTPS and a missing trailing slash; rejects relative/malformed/non-HTTP(S) URLs before build/Chrome; paired-flag errors remain. `crates/peitho-core/src/render.rs::tests::scroll_metadata_round_trips_escaped_values`: parse title/meta values containing `&<>"` rather than asserting entity spelling.
- **Files:** `crates/peitho/src/main.rs`, `crates/peitho/Cargo.toml`, `Cargo.lock`, `crates/peitho-core/src/render.rs`.
- **Shape:** add CLI-private `ScrollBaseUrl(url::Url)` with validating parser and explicit clap `value_parser`; carry it through `export_html`/`export_og_image`. Add `url.workspace = true` to the CLI. Normalize the URL path to end in `/` (before query/fragment); derive the image with `Url::join("og.png")`, never string concatenation. Test nested paths and query/fragment handling.
- Change `ScrollOg.page_url`/`image_url` to `url::Url`; delete `escape_attr`. Use existing `encode_text` for `<title>` and `encode_double_quoted_attribute` for metadata attributes, encoding serialized URLs only at HTML emission.

### 2. Expose the shared key map without importing the shell

- **Red:** `packages/peitho-present/test/keyboard.test.ts::exports_canonical_navigation_key_map` (new) imports the exported map and checks ArrowRight/PageDown/Space → next, ArrowLeft/PageUp → prev, Home/End → first/last. Extend `packages/peitho-present/test/viewer.test.ts`'s exact export-surface check for the new export-page APIs as they land.
- **Files:** `packages/peitho-present/src/keyboard.ts`, `packages/peitho-present/src/viewer.ts`, both tests above.
- **Shape:** export the existing Space-inclusive `keyMap` as a read-only map; existing keyboard installers continue consuming it. Retain `import type { NavigateTarget } from "./shell"`; the scroll module imports the map, `hasChordModifier`, and `isComposingKey` directly, never `index.ts` or a shell installer.
- The shell import in `keyboard.ts` remains type-only; no esbuild-metafile dependency test is needed. Keep the current esbuild entry/output configuration.

### 3. Mount inert slide HTML through one shared function

- **Red:** `render.rs::tests::scroll_and_capture_embed_script_safe_slide_records` (in `crates/peitho-core/src/render.rs`) parses both documents: no parser-inserted slide sections/scripts; JSON round-trips ordered `{key,index,html}`, including hostile `</script>`/`<` content; capture has only the selected slide and preserves its original index. New `packages/peitho-present/test/scrollPage.test.ts` checks rehydration, backlog-before-script ordering, fitted-layout-before-announcement, and one announcement per connected section.
- **Files:** the renderer/test files above; new `packages/peitho-present/src/scrollPage.ts`; `packages/peitho-present/src/viewer.ts`.
- **Shape:** serialize records into an `application/json` data island with every `<` replaced by literal `\u003c`, following `shadow_mounted_announce_script_from_entries`. Render empty mount containers, CSS, and one `embedded_distribution_viewer_script` bootstrap that reads the island and calls the module; no duplicated head backlog bootstrap.
- Implement a shared `mountSlide(entry, container, …)` for scroll and capture: initialize/validate the shared backlog, assign `innerHTML`, snapshot its `.peitho-slide` sections, call `scripts.ts`'s `executeInlineScripts`, apply the surface's final layout, then `announceShadowMounted(section, {root: section, key, index}, window)` for connected sections. Match distribution `showPosition` ordering/semantics; reuse script scope/namespace/attribute/external-script handling unchanged.
- Mount each slide once at load. Resize/navigation never remount or reannounce. Remove scroll's parsed-slide announcement path; capture uses the same mount function. Keep key/index authority in Rust records. Test script wrapping/data-island preservation structurally in vitest; actual script execution belongs to the browser checks below.

### 4. Move fitting and guarded navigation into TypeScript

- **Red:** `packages/peitho-present/test/scrollPage.test.ts`: `rapid_next_uses_pending_target` sends two keys while mocked geometry stays at slide 0 and expects targets 1 then 2; add reversed-direction, first/last boundary, and scroll-end cases. Parameterize the shared keys and ownership cases; test initial fit and resize with wide/tall windows.
- **Files:** `packages/peitho-present/src/scrollPage.ts`, its test, `crates/peitho-core/src/render.rs`, `site/content/guide/cli.md`.
- **Shape:** expose a scroll-page installer with `destroy()`. Its transition function owns `go(index)` and uses `pendingTarget ?? currentFromGeometry()` as the navigation origin. Set pending before smooth scrolling; clear only on `scrollend` (including the end of a user's own scroll). Programmatic intermediate `scroll` events must not clear it; cover that regression explicitly. After `scrollend`, reconcile from geometry, including previous-to-current-top behavior mid-slide. Do not add wheel/touch interruption detection or related tests.
- Key handling checks chord modifiers, shared target ownership, IME (`isComposing` and keyCode 229), and `defaultPrevented`, then resolves the exported map and prevents browser scrolling only for handled keys. No local selector/map copy; text entry keeps unshifted PageUp/PageDown navigation, while ranges/radios/buttons retain their shared keys.
- Click handling uses `pointerBelongsToTarget`/composed origin plus existing primary-button, modifier, selection, and wrapper guards. Links/controls keep their own actions without advancing the handout. Test nested/shadow targets, prevented events, selected text, and disposal.
- Move viewport fitting/resize listeners out of Rust's inline JS: preserve wrapper viewport height, aspect-preserving minimum scale, stage dimensions, and transform origin. Guide: document the canonical keys, Home/End, removed aliases, and interactive ownership.

### 5. Give the capture page an explicit readiness/error contract

- **Red:** `packages/peitho-present/test/scrollPage.test.ts::capture_waits_for_fonts_and_images`: deferred fonts plus cached/pending images keep readiness absent until settled; cover image load/error, font/mount rejection, script initialization errors, and terminal error signaling.
- **Files:** `packages/peitho-present/src/scrollPage.ts`, its test, `packages/peitho-present/src/viewer.ts`, `crates/peitho-core/src/render.rs`.
- **Shape:** capture entry observes initialization errors before mounting its selected slide using Task 3, waits for page load so external layout scripts finish, forces layout to start font loads, then awaits `document.fonts.ready` and every mounted `<img>` using `complete` plus load/error listeners with race-safe cleanup. Never call `image.decode()`. Capture failure records a useful message in `data-peitho-og-error`; a terminal `data-peitho-og-ready` marker is set on success and catch paths so Rust can report failure without waiting for timeout.
- Define image-error settlement explicitly in tests: it must release the wait; a failed image reports the asset failure through the error attribute. Keep readiness logic in the module, including the catch path, rather than adding another Rust-authored runtime.

### 6. Order OG screenshots through CDP

- **Red:** `crates/peitho/src/cdp.rs::tests::og_capture_waits_for_ready_before_screenshot` uses fake CDP responses to require navigate → readiness/error checks → screenshot; assert PNG/clip/scale parameters and reject missing/invalid/empty base64. Readiness tests cover null/document-not-yet-created, transient navigation-context errors, fatal protocol/runtime errors, and deadline diagnostics naming the OG attribute.
- **Files:** `crates/peitho/src/cdp.rs`, `crates/peitho/src/main.rs`, new `crates/peitho/tests/export_html.rs`, `crates/peitho/Cargo.toml`, `Cargo.lock` (`png` is a test-only decoder for pixel assertions).
- **Shape:** extend `CdpClient` with device metrics and `Page.captureScreenshot`; share the existing strict status/readiness decoding and retry machinery without changing PDF semantics. Before navigation, set CSS viewport to deck resolution, device scale factor 1, mobile false; capture PNG with `{x:0,y:0,width,height,scale:1}` clip.
- Replace `export_og_image`'s one-shot call with the PDF CDP session path: `chrome_export_args`, throwaway profile, `CdpChromeProcess`, DevTools discovery, page enable/navigation, bounded readiness polling, error check, capture, base64 decode, nonempty validation, then write `og.png`. Share connection/lifecycle helpers with `run_chrome_print_with_timeout`; preserve PDF-specific readiness/printing and diagnostics.
- Add CLI process regressions in `main.rs::tests` for early exit/timeout and stderr reporting. Reuse error kill/reap and successful best-effort `Browser.close` + grace + kill/reap; shutdown failure after writing must not fail capture. Retain capture-file cleanup on both outcomes. No `--screenshot`/virtual-time fallback; keep `ChromeCompletion::PngWritten` for embeds.
- **Browser red/green:** ignored tests in `crates/peitho/tests/export_html.rs` use `util::test_chrome_path`: delayed font/image and `peitho:shadow-mounted` layout mutation appear in the captured PNG at exact resolution; initialization failure fails the CLI before a fresh PNG is written. Existing Linux E2E CI runs these with an explicit Chrome path.

### 7. Pin output hygiene and public structure

- **Red:** `crates/peitho/src/main.rs::tests::export_html_without_og_removes_stale_png_only` pre-seeds `og.png` plus an unrelated sentinel, exports without OG, and expects only the PNG removed. Extend the existing `export_html_writes_every_slide_into_one_scrollable_page` with present-only/notes fixtures and structural JSON/HTML assertions.
- **Files:** `crates/peitho/src/main.rs`, `crates/peitho/tests/export_html.rs`.
- **Shape:** in the no-OG branch remove `out/og.png`; ignore only NotFound and surface other I/O errors. No output-directory wipe or new cleanup policy; `write_image_assets` already clears `assets/`. Preserve explicit `-o .`, default output placement, and byte-identical copied GIF assets.
- Replace export-HTML JS substring assertions in `main.rs` with `lol_html`/`serde_json` checks of title/meta, mount containers, ordered embedded slide records, CSS/assets, public slide count, and absent notes/edit annotations. Runtime key/script behavior is covered by vitest and real Chrome. Retain invalid 0/out-of-range OG-slide errors before Chrome.

## Documentation and completion gates

- Finish `site/content/guide/cli.md`: explain opening `html/index.html` through `file://`, sharing its asset directory, required JS, preserved animation, once-at-load scoped layout scripts, typed/normalized base URLs, ready-before-capture OG generation, stale-PNG removal, and the Task 4 keys.
- Add one concise `CLAUDE.md` invariant bullet: separate public `export html` handout; shared viewer bundle/ownership/script mounting; CDP-ready OG capture; design record `docs/plans/2026-11-30-scroll-export-followups.md`. Preserve the existing PDF/lint divergence and publish boundaries.
- Rebuild `packages/peitho-present/dist/viewer.js` with the TS source changes. Rebuild before Rust export checks, since Rust embeds the bundle; leave all changes in the working tree without committing or staging. No extra bundle or bootstrap.
- **Manual real-browser check (author-owned):** export to a temporary `html/`, open its `index.html` via `file://` in Chrome, and verify Space/PageDown/ArrowLeft/Home/End, rapid repeated/reversed presses, manual scrolling followed by `scrollend`, resize fitting, and link/control clicks without slide navigation. Use `examples/layout-scripts/deck.md` to verify the mount event/counter and repeated top-level declarations on two slides; use a temporary animated GIF deck and observe two animation frames. Confirm full reveal even with `public_reveal: steps` and no server/fetch dependency. The implementation agent does not perform these manual checks.
- **Manual font check (author-owned):** no subsetted CJK font deck currently exists under `examples/`; use a temporary CJK deck with a local subsetted font and compare `og.png` against the ready browser slide (glyphs, layout, selected slide, PNG dimensions). Do not add an unrelated example.
- Run all `CLAUDE.md` gates: `cargo test --workspace` three consecutive times; `cargo clippy --workspace --all-targets -- -D warnings`; `cargo fmt --all --check`; `git diff --exit-code bindings/`; in `packages/peitho-present`, `npm run build`, `npm test`, `npm run typecheck`. Verify repeated builds leave the generated bundles byte-identical without staging changes.
- If `PEITHO_CHROME_PATH` or local Chrome exists, run the new ignored Chrome tests with `PEITHO_CHROME_PATH` explicitly set: `cargo test -p peitho --test export_html -- --ignored --test-threads=1`. Record automated results and environment limitations; the author performs the manual browser/font checks.

## Implementation notes

- Amendments A and B are applied: the shell import in `keyboard.ts` stays type-only, no metafile test was added, and pending navigation clears only on `scrollend`. There are no wheel/touch interruption listeners or tests.
- Readiness also waits for page load before fonts/images, because shared script rehydration can pause at an external script. A separate red regression caught early readiness in that case. Resource-load errors from external scripts are observed during capture as well.
- CDP ordering tests use an in-memory response transport, so protocol assertions need no listening socket. The Chrome integration test deliberately uses a local server for delayed assets. The new `png` development dependency decodes the resulting screenshot for exact size and pixel assertions; `html-escape` is test-only in the CLI for semantic title checks.
- Each task had a red regression before implementation; its focused suite then passed. The ignored Chrome tests were attempted, but their green phase remains unverified because this sandbox denies socket binding and Chrome aborts before publishing DevToolsActivePort. Manual browser/font checks remain author-owned.

## Added regression test names

| File | Added tests |
| --- | --- |
| `crates/peitho-core/src/render.rs` | `scroll_metadata_round_trips_escaped_values`; `scroll_and_capture_embed_script_safe_slide_records` |
| `crates/peitho/src/main.rs` | `export_html_base_url_is_typed_and_normalized`; `og_cdp_early_exit_and_timeout_report_stderr_and_reap_chrome`; `export_html_without_og_removes_stale_png_only`; `export_html_without_og_surfaces_png_cleanup_errors` |
| `crates/peitho/src/cdp.rs` | `og_capture_waits_for_ready_before_screenshot`; `og_capture_rejects_missing_invalid_and_empty_png_data`; `og_capture_rejects_initialization_error_without_screenshot`; `og_readiness_is_strict_and_keeps_runtime_and_protocol_errors_fatal`; `og_readiness_retries_null_and_transient_contexts_and_names_attribute_on_timeout` |
| `crates/peitho/tests/export_html.rs` | `export_html_explicit_current_directory_preserves_source_and_gif_bytes`; `export_html_og_waits_for_delayed_assets_and_layout_mount_at_exact_resolution` (ignored); `export_html_og_initialization_failure_never_writes_a_fresh_png` (ignored) |
| `packages/peitho-present/test/keyboard.test.ts` | `exports_canonical_navigation_key_map` |

`packages/peitho-present/test/scrollPage.test.ts` adds 43 cases under these names (parameterized names retain their placeholders):

- `mounts_scoped_scripts_after_backlog_and_announces_after_layout`
- `announces_only_sections_connected_after_layout`
- `mounts_each_slide_once_and_rejects_an_invalid_backlog`
- `rapid_next_uses_pending_target`
- `reverses_pending_navigation_and_respects_boundaries`
- `scrollend_reconciles_geometry_and_previous_returns_to_current_top`
- `handles canonical key %s as %s`
- `uses shared ownership for %s / %s`
- `ignores chord and IME events %j`
- `ignores_prevented_events_removed_aliases_and_shifted_text_entry_page_keys`
- `guards_clicks_using_composed_origin_selection_and_wrapper`
- `fits_wide_and_tall_viewports_without_remounting_and_disposes_listeners`
- `capture_waits_for_fonts_and_images`
- `capture_reports_image_failure_and_releases_wait (cached=%s)`
- `capture_closes_the_image_complete_listener_race`
- `capture_waits_for_external_layout_scripts_before_fonts_and_images`
- `capture_reports_external_script_load_failure`
- `capture_signals_terminal_initialization_failure (%s)`

The existing viewer export-surface, public scroll-output, escaped-title, and invalid-OG-slide tests were extended; invalid slide coverage includes both zero and out-of-range values.

## Verification results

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

## Changed files

- Rust: `crates/peitho-core/src/render.rs`, `crates/peitho/src/main.rs`, `crates/peitho/src/cdp.rs`, `crates/peitho/tests/export_html.rs`, `crates/peitho/Cargo.toml`, `Cargo.lock`.
- TypeScript/runtime: `packages/peitho-present/src/scrollPage.ts`, `packages/peitho-present/src/keyboard.ts`, `packages/peitho-present/src/viewer.ts`, `packages/peitho-present/test/scrollPage.test.ts`, `packages/peitho-present/test/keyboard.test.ts`, `packages/peitho-present/test/viewer.test.ts`, `packages/peitho-present/dist/viewer.js`.
- Documentation: `CLAUDE.md`, `site/content/guide/cli.md`, `docs/plans/2026-11-30-scroll-export-followups.md`.
