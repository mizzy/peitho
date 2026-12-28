# Vendored crates

## tiny_http

`tiny_http/` is tiny_http 0.12.0 as published on crates.io (upstream commit
`212b1c45852fef2093dc1374875a9393c55eb4b9`, recorded in
`tiny_http/.cargo_vcs_info.json`), used through `[patch.crates-io]` in the
workspace `Cargo.toml`. It is licensed `MIT OR Apache-2.0`; both license texts
are in `tiny_http/LICENSE-MIT` and `tiny_http/LICENSE-APACHE`.

Why it is vendored: 0.12.0 is the latest release, upstream has had no commit
since May 2023, and its task pool can leave a new connection unserved
(Issue #928, upstream issue tiny-http/tiny-http#295).

### The one change

`tiny_http/src/util/task_pool.rs`, `TaskPool::spawn`. Only the condition is
taken from upstream pull request tiny-http/tiny-http#291 (open, not merged);
that pull request also moves it into a new function and adds a unit test:

```diff
-        if self.sharing.waiting_tasks.load(Ordering::Acquire) == 0 {
+        if self.sharing.waiting_tasks.load(Ordering::Acquire) <= queue.len() {
```

A notified worker stays counted in `waiting_tasks` until it reacquires the
queue lock. A connection accepted in that window was queued for a worker that
was already spoken for, and stayed queued until another connection closed.
Each queued task already reserves one waiting worker, so a new thread is now
spawned whenever the waiting workers do not outnumber the queue.

Every other file under `tiny_http/` is byte-identical to the crates.io package.

### Left out of the copy

Nothing the library build reads: `examples/` (including a sample TLS private
key), `benches/`, `tests/`, `.github/`, `.gitignore`, `.gitattributes`,
`Cargo.lock`, and cargo's `.cargo-ok` marker.

### Dropping it

Tracked in Issue #929.

When a tiny_http release contains the fix, remove `tiny_http/`, the
`[patch.crates-io]` entry and the workspace `exclude`, and bump the version.
`server::tests::simultaneous_keep_alive_connections_are_all_served` in
`crates/peitho/src/server.rs` fails without the fix.
