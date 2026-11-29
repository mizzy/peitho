# Keep the Mac awake while presenting (Issue #757)

## Problem

Nothing stops macOS from sleeping during `peitho present`. Lingering on one
slide past the display or idle sleep timeout turns the display off or sleeps
the machine mid-talk.

## Decision

While `peitho present` serves, spawn `/usr/bin/caffeinate -d -i -w <pid>`
with peitho's own pid (`std::process::id()`):

- `-d` holds a display-sleep assertion, `-i` an idle-system-sleep assertion.
- `-w <pid>` makes caffeinate exit when peitho exits, so the assertions are
  released on a normal exit, an error, a crash, or a kill. peitho keeps no
  handle and needs no cleanup path.

Scope and behavior:

- Only the serving path of `peitho present` (after the server binds, before
  browsers open). `--no-serve` returns earlier and spawns nothing. `preview`
  and `build --watch` are unchanged.
- macOS only (`cfg!(target_os = "macos")`); elsewhere nothing is spawned.
- A spawn failure prints one `LabelStyle` warning on stderr and present
  continues: the talk must still start.
- stdin/stdout of caffeinate are null and stderr is inherited, so a
  caffeinate that starts and then fails still shows its error. It prints
  nothing on success.
- No opt-out flag until someone asks for one.

The argv is built by one pure function so a unit test pins it.

## Not covered

The phone remote (`/remote` via `--host`) can still sleep: the Screen Wake Lock
API needs a secure context, and `http://<ip>:6173` is not one.

## Docs

`site/content/guide/cli.md` `peitho present` section says display and idle
sleep are held off until present exits, and that closing the lid or choosing
Sleep still sleeps the Mac.

## Verification

Gates per `CLAUDE.md`. Manual: run `peitho present --no-open` on an example
deck, check `pmset -g assertions` lists caffeinate's
`PreventUserIdleDisplaySleep` / `PreventUserIdleSystemSleep`, stop present,
and check the assertions and the caffeinate process are gone.

## Validation

- `peitho present --no-open` spawned `/usr/bin/caffeinate -d -i -w <pid>`;
  `pmset -g assertions` listed `PreventUserIdleDisplaySleep` and
  `PreventUserIdleSystemSleep` on behalf of the peitho pid. After SIGTERM both
  processes and both assertions were gone.
- `kill -9` of peitho with its stderr piped: the reader saw EOF after 0.002 s
  and caffeinate had exited, so the inherited stderr does not hold the pipe.
- `peitho present --no-serve` spawned no caffeinate.
- `cargo test --workspace` (3 runs), Clippy with warnings denied, and
  `cargo fmt --all --check` passed; `bindings/` unchanged.
