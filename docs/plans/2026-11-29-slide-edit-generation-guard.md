# Slide-edit generation guard (Issue #753)

## Problem

`POST /slide-edit` carries absolute byte offsets (`start`, `end`) into the
combined deck source. The browser got those offsets from the preview
generation it loaded. After any deck change that shifts bytes (a preview
write through `/slide-edit`, `/slide-source`, or `/notes`, or an external
editor save), every offset after the change point is stale until the watch
rebuild lands. Today the server validates the range only against the fresh
source (`combined[start..end] == old` plus "is one of the slide's editable
spans"), so:

- a stale range usually answers the drift 409 by accident, and
- when the shifted range lands on another editable span of the same slide with
  identical text, the wrong span is rewritten.

## Decision

The server tracks source-prefix validity for each preview generation,
and the request names the sync session and generation its offsets came from.
Every `peitho preview` process starts at generation 0, so a generation alone
cannot distinguish a stale tab from an earlier process on the same port. The
route requires the session from the shell's initial `/sync` handshake to match
this server's sync session before calling `DeckWriter`. A foreign session
never reaches the writer.

Within that session, offsets are meaningful only against their generation's
source, so the server accepts a range only when `start <= end` and the bytes
up to `end` are unchanged between that generation's source and the fresh source:

```
generation_source[..end] == fresh_source[..end]
```

When that holds, `start..end` addresses the same bytes at the same position in
both sources, so the wrong-span case cannot happen. A change after `end` leaves
earlier offsets valid, so an edit above an earlier save keeps working before
the rebuild, as it does on `main`. The existing checks (editable span in the
fresh parse, `old` equality, the reparse comparison in `rewrite_block`) stay.
A same-length change before the block also refuses the edit until the reload:
the prefix check conservatively requires unchanged bytes, even when offsets
have not moved.

An unmatched session, an unknown generation (never recorded), an invalid range,
and a changed prefix are the same 409: "the preview is out of date (the deck
changed after this view was built); reload and retry". The route and writer
use one shared message constant in `server.rs`. The shell defers a generation
reload while an inline edit is open, so waiting with the editor open cannot
resolve the conflict. The stuck-draft symptom remains: the refusal is now
deliberate, and the editor keeps the draft and message. Escape discards the
edit and releases the pending reload; the user can then edit again.

Why not the issue's write counter ("refuse a request whose generation predates
the latest write"): it misses external editor saves, and it refuses edits above
the write point that are still valid. The prefix comparison is the invariant
itself ("these offsets address these bytes"), so it covers every source of
change with one check.

## Shape

`POST /slide-edit` requires all fields (`application/json`, `deny_unknown_fields`):

```json
{"key":"intro","start":120,"end":143,"old":"Peitho is a *fast* tool","new":"Peitho is a **very fast** tool","generation":0,"session":"<sync session>"}
```

- `BuildArtifacts` carries the combined source it was built from.
- `PreviewGenerationSources` (shared between the watch thread and the deck
  writer) keeps `latest: Option<(u64, String)>` for the newest recorded
  generation and its source, plus `common_prefix: BTreeMap<u64, usize>` for
  every older generation's known common-prefix byte length against the latest
  source. The shell defers reloads while an inline edit is open, so a page can
  lag several generations and must remain checkable after its cache directory
  is pruned. Per-generation common-prefix lengths encode the same prefix
  comparison as retaining every source. On each record, compute the byte-wise
  common-prefix length of the previous latest source and the new source,
  store it for the previous latest generation, and clamp every older length
  to its minimum with that length. Taking `min` on later records is the
  conservative step: a revert never re-widens an older generation's accepted
  prefix. A request for the latest generation compares the latest source and
  fresh source through `end` using `.get(..end)`; an older generation also
  requires `end` to be within its recorded common prefix. Unknown generations
  and invalid ends are refused. `checked_span(generation, fresh_source, start,
  end)` returns `Some(CheckedSlideEditSpan)` only when `start <= end` and the
  prefix check passes. This private newtype wraps `SourceSpan`, and the
  editable-span lookup requires it. The writer uses the matched editable span
  for the old-text comparison; it does not reuse raw request offsets.
  Recording happens before the generation becomes visible (before `swap_root` /
  `broadcast_reload`, and before the server starts for generation 0). A failed
  rebuild records nothing.
- `SlideEditRequest` / `SlideEditWrite` gain a required `generation: u64`
  (`deny_unknown_fields` already holds; a missing field is a 400).
- `SlideEditRequest` also requires `session: String` (missing is a 400).
  The route checks it before calling the writer, so `SlideEditWrite` does not
  carry the session.
- The preview shell stores its loaded `generation` and `session` once in
  `load()` and sends both with every slide edit, including the `pagehide`
  keepalive save and a restored discarded draft.

Only `/slide-edit` takes offsets. `/notes` and `/slide-source` are addressed by
slide key and body text, so they need no generation.

## Round 3 refinements

Keep the generation sources, their state, and `CheckedSlideEditSpan` inside an
inline `preview_generation` module. Expose recording, checked-span validation,
and span access or lookup; keep construction and state private. Update tests to
use that interface. Correct the return type in `CLAUDE.md` and clarify the older
inline-save conflict in the CLI guide.
Run workspace tests, Clippy with warnings denied, and formatting; do not commit.

## Round 4 refinements

Treat the loaded preview view as the pair of sync session and generation.
The channel's `sessionChanged` notification carries only a boolean, and its
generation replay previously dropped the session. Preserve the response's session
in that replay so the shell can compare it with its loaded session on both
the initial channel handshake and later re-handshakes. A change to either
identity value requests the same reload, with the existing edit and transition
deferral, state saving, and exactly-once release on commit, unchanged close,
or Escape. Keep direct generation reload requests unchanged.

Add regression tests before implementing the reload fix: a different session
with the same generation reloads while idle, waits for Escape during an inline
edit, and waits for a settling transition; replaying the loaded session and
generation does nothing. Cover commit and unchanged-close release as well,
including repeated replay while the reload is deferred. Verify that the initial
shell handshake rejects a missing session with "Invalid peitho sync session".

Correct the CLI guide's older inline-save 409 examples: a change after the
block can extend its span or change its slide key, such as text appended to
the same block or a key-carrying settings comment below it. Remove the manual
reload instruction for preview restarts and document automatic session reloads
in `CLAUDE.md`. Add a `ponytail:` comment on the generation-prefix map: it grows
by one 16-byte entry per rebuild for the life of the process, recording walks
all entries, and pruning generations no live page can hold is the upgrade path.

Rebuild the embedded bundles and run workspace tests, Clippy with warnings
denied, Rust formatting, and the presentation package's build, tests, and
typecheck. Leave all work uncommitted.

## Round 4 validation

The session-reload and session-replay regressions failed before the implementation
and pass with the fix. The missing-session handshake test also passes; its
validation was already implemented.

- `cargo test --workspace`: 2,087 passed, 40 ignored, no failures.
- `cargo clippy --workspace --all-targets -- -D warnings`: passed.
- `cargo fmt --all` and `cargo fmt --all --check`: passed.
- `npm run build && npm test && npm run typecheck` in the presentation package:
  passed, with 752 tests across 36 files. Rebuilt `dist/preview.js` and the
  shared-sync consumers `dist/shell.js` and `dist/remote.js`.
- `git diff --check` and the generated-bindings drift check: passed.

The environment's default Cargo launcher was unavailable, so the Rust checks
used the installed Cargo binary directly. All changes remain uncommitted.

Verified in Chrome: a stale inline edit answers the 409 and keeps the draft;
Escape reloads to the new generation and the retried edit saves. A stale range
landing on an identical span is refused. Restarting preview on the same port
reloads an open tab on its own.

## Round 5 refinements

The first-build error page remembers the session from its first sync response
and reloads when either the session or generation changes. A preview restart
on the same port can therefore release the error page even when both processes
start at generation 0. After a connection failure or idle poll timeout, request
a fresh handshake so a sequence reset cannot hide the new session.

Generation replay uses a typed preview view message carrying both session and
generation. The channel rejects sessionless replay, and the reload installer
requires only the view reload method. The present bridge and remote controller
ignore these preview view messages. Keep the shell's direct generation reload
method for its existing callers and tests.

## Round 5 validation

The error-page session and re-handshake assertions, session guard, and
sessionless-replay regressions failed before their fixes and pass with the
implementation. The installer contract test uses a shell with only build-error
and view-reload methods. The present bridge and remote ignore-message tests
now use replay messages carrying both session and generation.

- `cargo test --workspace`: 2,087 passed, 40 ignored, no failures.
- `cargo clippy --workspace --all-targets -- -D warnings`: passed.
- `cargo fmt --all` and `cargo fmt --all --check`: passed.
- `npm run build && npm test && npm run typecheck` in the presentation package:
  passed, with 756 tests across 36 files. Rebuilt `dist/preview.js`,
  `dist/shell.js`, and `dist/remote.js`.
- `git diff --check` and the generated-bindings drift check: passed.

All changes remain uncommitted.

## Residual

The shell learns its generation from the `/sync` handshake before fetching
content. A rebuild that swaps the root between the handshake and a fragment
fetch gives the page a newer fragment labelled with the older generation; the
generation poll then reloads the page at once. The prefix check against the
older source refuses such a range unless the newer build did not move it.
