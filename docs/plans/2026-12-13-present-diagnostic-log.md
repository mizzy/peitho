# Present diagnostic log (Issue #700)

## Why

Issue #700 (pressing `S` sometimes leaves a black window and the swap never
completes) has not been reproduced, by the author or in development. The cause
is unknown. This change fixes nothing: it leaves evidence so the next
occurrence can be narrowed down, and so other failures during a talk can be
too. `peitho present` had no log: warnings go to the terminal, no request is
recorded, and a page has no way to tell the server what it saw.

## Author decisions (2026-12-13)

- Always on for the serving path of `peitho present` (not `--no-serve`, not
  preview). An opt-in flag would be missing on the day the bug happens.
- One file per session: `.peitho/logs/present-YYYYMMDD-HHMMSS.jsonl`,
  CWD-relative like the caches and rehearsal records. Never enters `dist/` or
  any cache.
- At most 5 MiB per session; the ten newest session files are kept.
- A log failure is one terminal warning and the talk goes on.
- No slide bodies or speaker notes. Request paths under `slides/` and `assets/`
  are masked; page error messages can name a slide file or quote a layout
  script's error. Home paths are redacted.

## Design

### One writer: `crates/peitho/src/present_log.rs`

`PresentLog` is a cheap clone (`Arc`) with one method that matters,
`event(&self, name: &str, fields: serde_json::Value)`. It is the only code
that touches the file.

- `PresentLog::open(dir)` never fails. It creates the directory, attempts to remove
  scheme-matching files beyond the nine newest, then creates the new file
  with `create_new` (collision suffix `-2`…, as rehearsal records do). Failed
  removals are ignored and retried next session. Any other failure prints one
  `LabelStyle` warning and returns a log that drops every event.
- One line per event: `{"t":"<local RFC 3339 with milliseconds>","ms":<since
  open>,"event":"<name>", …fields}`. Keys always start with `t`, `ms`, then
  `event`, followed by the caller's fields; callers cannot override those keys.
  Written with one `write_all` under a mutex and no flush call beyond that
  (the file is unbuffered), so a crash loses nothing already written.
- Size cap: when the next line would pass 5 MiB, write one
  `{"event":"log-full"}` line and drop everything after it.
- A write error prints one warning and disables the log. Nothing panics and
  nothing returns an error to a caller, so no call site can fail a talk.
- Home directory redaction lives here, once: in the serialized line `<home>/`
  becomes `~/`, and a string value exactly equal to home becomes `~`.
  Trailing `/` is trimmed from HOME before matching; empty, relative, or
  slash-only values are ignored. No caller redacts.
- ponytail: synchronous append under a mutex. Lines are a few hundred bytes;
  move to a channel and a writer thread only if a measurement shows a stall.

### Server events (Rust)

`present()` opens the log after the server binds and passes it to the server
(`with_present_log`) and to `browser::open_browser_plan`.

| Event | When | Fields |
|---|---|---|
| `session-start` | log opened | peitho version, OS, the present flags (booleans and port; no deck path), slide count |
| `displays` | after layout detection | every display's frame and which is primary; each window's role, serialized `placement`, `fullscreen` boolean, `cdpPosition` (the fullscreen step's requested position, or null), and `saved` bounds (only for a Restored placement). On detection failure: the error |
| `browser-spawn` | each window command | role, ok or error text |
| `fullscreen` | per window | `stage`: `start`, `request` (each `Browser.setWindowBounds` fullscreen request, with the state seen before it), `done` (final bounds and state), `failed` (error text, which covers the timeout) |
| `request` | every HTTP response except `/pointer` and a 204 response to `POST /diagnostics` (its `client` event is the record) | method, path, optional `from` (the parsed Referer's path component only, omitted if absent or invalid; no scheme, host, port, query or fragment), status, duration ms. For `GET /sync`: `seq` asked for and whether it was a handshake. For an accepted `POST /sync`: the parsed body (index/step/swapped/timer/close are state, not content) and the resulting `seq`. Both `path` and `from` mask paths under `slides/` or `assets/` as `slides/*` / `assets/*`: file names there derive from headings |
| `client` | `POST /diagnostics` | the page's JSON object, see below |
| `session-end` | `serve_forever` returns | ok or error text |

`/pointer` is skipped: a laser pointer stream would fill the cap and says
nothing about window state.

The request hook is at the single response seam (`send_response` and its
JSON sibling take what they need to log; do not add a log call per route).

`POST /diagnostics`: 404 when no log is installed (preview, tests), body at
most 16 KiB, must be a JSON object, otherwise 400. Answers 204. It goes
through the ordered control worker like every other POST.

### Page events (browser)

The black-window failure class includes "the bundle failed before any of its
code ran", so the reporter cannot live in the bundle. A small classic inline
script, `crates/peitho-core/src/present_diagnostics.js`, is embedded with
`include_str!` at the top of `<body>` in `present.html` and `presenter.html`
(the swapped routes serve the same two files). It defines
`window.__peithoDiagnostic(event, fields)` and installs listeners. The remote
page is out of scope.

Every report uses `fetch('/diagnostics', {method:'POST'})` with every failure
swallowed. Only `pagehide` and `swap-navigate` use `keepalive:true`, so ordinary
reports do not consume the shared keepalive budget needed by rehearsal exit
saves. The inline reporter centrally truncates string `fields.message` values
to 500 characters for every event; non-string values are unchanged. Every
report carries:

- `event`, `page` (pathname), `pageId` (random per load), `sinceLoadMs`
- `window`: `screenX`, `screenY`, `outerWidth`, `outerHeight`, `innerWidth`,
  `innerHeight`, `devicePixelRatio`, `visibilityState`, `hasFocus`,
  whether `fullscreenElement` is set, and `screen`
  (`width`, `height`, `availLeft`, `availTop`, `availWidth`, `availHeight`)

Events from the inline script itself: `boot` (script ran), `error` (window
`error` in the capture phase, so a failed module or asset load is seen;
`unhandledrejection`), `visibilitychange`, `fullscreenchange`, `pagehide`.

Each page load reports at most 50 `error` events across both error sources. The
51st becomes one `errors-suppressed` event without a message; later `error`
events are dropped. Other events are unaffected.

Events from the page's module script in the two templates: `config-loaded`,
`mounted`, `boot-failed` (the `showError` path, with the message).

Events from the bundle, through one helper `reportDiagnostic` in a new
`packages/peitho-present/src/diagnostics.ts` (a no-op when the global is
missing, so `--shell` bundles and other surfaces are unaffected):

- `sync-handshake` (state received: seq, index, swapped)
- `swap-request` (route known or not, the value posted)
- `swap-post` (ok, or the failure the bridge already sends to `console.error`)
  Success reporting stays best-effort: the server's `POST /sync` line records
  the same fact.
- `swap-navigate` (from, to, and cause: `message` for a live message, `replay`
  for per-poll absolute-state replay, or `handshake` for handshake replay)
  immediately before each existing `location.replace`
- `sync-error` at the bridge's other existing `console.error` sites

Error messages keep their wording up to the 500-character cap. They may name
a slide file or quote a layout script's error; slide bodies and speaker notes
are not otherwise collected.

### What reading a #700 log answers

Per window (`pageId`, `page`): did the swap POST arrive; did each page
receive it and start navigating; did the counterpart route and its assets
get requested and with what status; did the new page boot, load its config,
mount, and handshake; what were its bounds, visibility and focus at each of
those; did any error fire. And from launch: which display each window was
planned for and how the fullscreen requests went.

`session-end` is not guaranteed to be the last line: request threads and the
fullscreen thread may log after it or be cut off at exit.

## Not done

- No reading of window bounds over CDP at swap time. Nothing on the Rust side
  runs at swap time and no CDP connection is kept; the page reports its own
  geometry instead.
- No log for preview, lint, or exports.
- No fix for #700.

## Tests

Rust: line shape; 5 MiB cap writes `log-full` once; pruning keeps the newest
ten and ignores non-matching names; home redaction at directory boundaries,
with root and empty HOME ignored; an unwritable directory
gives a dropped log and no panic; request events (status, `slides/*`
redaction, `/pointer` absent, `POST /sync` body and seq); `/diagnostics`
404 without a log, 204 with one, 400 for a non-object and for an oversize
body; both templates contain the inline script before the module script.

TypeScript: the evaluated inline reporter uses keepalive only for `pagehide`
and `swap-navigate` and centrally caps string messages without changing caller
fields; `reportDiagnostic` is a no-op without the global and swallows a
throwing global; the sync bridge reports `swap-request`, `swap-post` and
`swap-navigate` (all three causes, preserving both navigations when a live swap
message is followed by its absolute-state replay).

Real browser (by hand, recorded in the PR): two pages against a real
`peitho present`, a swap, and the resulting log.
