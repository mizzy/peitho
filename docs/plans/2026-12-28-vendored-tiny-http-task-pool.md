# Serve every connection: vendored tiny_http with the task-pool fix (Issue #928)

## Problem

Opening `present.html` right after `peitho present` starts sometimes left
requests unanswered: no slides, or slides in fallback fonts. The reporter saw it
in 7 of 10 runs with headless Chrome 159 and a 26-slide deck with 6 font files.

## Cause

tiny_http 0.12.0 dispatches each accepted connection to a thread pool
(`src/util/task_pool.rs`), and one connection holds its worker until it closes
(there is no read timeout, and browsers keep connections alive).

`TaskPool::spawn` queued the task whenever `waiting_tasks > 0`. A worker that
has been notified is still counted in `waiting_tasks` until it reacquires the
queue lock, so a connection accepted in that window was queued for a worker
that was already taken. Nothing woke for it; it waited until another connection
closed. The pool starts with four idle workers, so the fifth simultaneous
connection is the first that can be hit.

peitho's own threads (one per bodyless GET, one control worker per listener)
only handle requests tiny_http has already read, so nothing in `server.rs` can
avoid this. `peitho preview` uses the same server.

## Measured before the fix (peitho 1.54.0, macOS)

Raw sockets: start `peitho present --no-open --no-presenter --port 0`, connect N
sockets at once after the serving line, send a keep-alive `GET /manifest.json`
on each, wait 3 s.

| Simultaneous connections | Runs with an unanswered connection |
|---|---|
| 4 | 0 of 20 |
| 5 | 15 of 20 |
| 6 | 9 of 20 |
| 6, after opening 4 idle connections | 0 of 20 |

In all 9 stalled runs with six connections, closing one answered connection got
a stalled one served.

Headless Chrome 159 did not reproduce it here: 0 of 10 with a copy of
`examples/peitho-tour`, 0 of 10 with a copy of `examples/custom-fonts`. The
reporter's deck was not available.

## Fix

tiny_http 0.12.0 is the latest release and upstream has had no commit since May
2023; the fix (tiny-http/tiny-http#291) is open and unmerged. peitho is not
published to crates.io, so the crate is vendored in `vendor/tiny_http/` and
selected with `[patch.crates-io]`. The copy differs from the crates.io package
in one line, the condition from that pull request:

```diff
-        if self.sharing.waiting_tasks.load(Ordering::Acquire) == 0 {
+        if self.sharing.waiting_tasks.load(Ordering::Acquire) <= queue.len() {
```

Every queued task reserves one waiting worker, so a thread is spawned whenever
the waiting workers do not outnumber the queue. `vendor/README.md` records the
source, the change, what was left out of the copy, and how to drop it.

Rejected: opening four idle connections to the server at startup (the race
returns as soon as an extra worker goes idle), closing connections after each
response (tiny_http refuses a `Connection` response header), and replacing the
server (a rewrite of `server.rs` and new dependencies, out of proportion here).

## Test

`server::tests::simultaneous_keep_alive_connections_are_all_served` starts a
fresh server ten times for five and for six simultaneous keep-alive
connections and requires every one to be answered within 2 s. Against
unpatched tiny_http it failed 3 of 3 runs on macOS, on the first or second
attempt. An attempt can pass without exercising the race when the clients
connect before the pool's workers are idle, which is why each count gets ten
attempts; whether the unpatched crate fails it on Linux was not measured.

## Measured after the fix

Same raw-socket script against a release build of this branch: 0 of 20 runs
with an unanswered connection for 5, 6 and 12 simultaneous connections.

## Known

- The vendored crate is a path dependency, so cargo shows its two existing
  rustc warnings (an unused import and an unused trait) when it is compiled.
  They are left as they are to keep the copy one line from upstream.
- Whether this is what the reporter's Chrome runs hit is inferred from the
  matching symptom, not measured with their deck.
