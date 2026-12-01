# Remote fast start

## Problem and causes

[Issue #758](https://github.com/mizzy/peitho/issues/758): phone remote controls
wait for the complete slide mirror before joining sync. Serial slide fetches add
one round trip per slide, and an inline static response can block the server's
accept loop while a slow client downloads it.
tiny_http also reads and drains some request bodies lazily, including on Request
drop after responding. An unread body on any method can therefore stall listener
dispatch even after static downloads and POST handlers move to workers.
A bodyless response can also block: tiny_http's SequentialWriter waits for the
previous pipelined response on the same connection to finish.

## Changes

1. In [remote.ts](../../packages/peitho-present/src/remote.ts), install controls,
   the scrub listener, rendering, sync, and the pointer bridge after manifest and
   notes load. Mount the mirror concurrently, replay the displayed position when
   it finishes, and destroy a shell that finishes after the remote is destroyed.
   Send no navigation to the mirror until its shell has a loaded manifest: its
   constructor subscribes before slides have loaded, and a failed load resolves
   with no slides. The real shell renders its own load errors; only log a rejected
   mount, leaving preview content and working controls intact. The pointer bridge
   listens on the existing preview root.
2. In [shell.ts](../../packages/peitho-present/src/shell.ts), fetch slide HTML
   concurrently with Promise.all, retaining manifest order, as preview already does.
3. In [server.rs](../../crates/peitho/src/server.rs), the listener thread only
   classifies; it never reads a body or writes a response. The classifier alone
   constructs BodylessGet, whose private field prevents bypassing body validation.
   Every BodylessGet gets its own response thread, including sync/pointer
   handshakes, long polls, embedded remote assets, and disk-backed static GETs.
   Every other request goes through that listener's FIFO to its own control
   worker, including preview deck writes. A GET that fails classification returns
   400 from the worker without entering GET handlers or long polls. Every GET
   handler, including static and remote-asset senders, requires BodylessGet and
   unwraps only when sending. Shutdown handles belong only to worker requests.
   handle_one uses the same classifier and can run its selected handler inline.

The predicate checks the method, body_length, and headers: Some(0) is empty,
while None is empty only without body framing. Transfer-Encoding overrides
Content-Length and also reports None; Expect and upgrade requests are queued
conservatively. Positive lengths are always queued, even when tiny_http already
buffered a small body. Passing classification never permits listener-thread I/O:
even a tiny handshake can wait behind a slow pipelined download or long poll.

Threading every request lets state-mutating POSTs overtake each other and lets
serve_forever return while a dequeued rehearsal write is still on a detached
thread, bypassing shutdown draining and its grace period. Reading bodies inline
instead stalls GET dispatch when any request body is delayed. Per-listener
workers preserve each queue's dequeue order and the base's isolation between LAN
and loopback requests; the base never guaranteed cross-listener POST ordering.
Accepted tradeoff: a stalled large body holds later requests on the same
listener's worker only, no worse than base; preview deck writes now share that
FIFO. After all listeners return and their senders close, serve_forever joins
every worker to drain queued rehearsal/audio and deck writes. Close requests retain
their shutdown handle and existing grace period. A worker panic stops listeners
and surfaces as a serving error.

Concurrency review: server clones share the root through an RwLock, sync and
pointer hubs through mutexes, and rehearsal/deck writes through their existing
mutexes. Static reads and socket writes use request-local data; shared lock
guards are released before sending responses.
GET response workers remain unbounded and each non-Range file response reads the
whole file; a small pool or semaphore is the upgrade path if LAN clients make it
matter.

## Tests and gates

Use TDD for pending, delayed, destroyed, and rejected mirror mounts; verify that
synced controls can post navigation before the mirror loads, and that a late
mirror adopts the displayed slide and reveal step. With the real shell and
delayed slide fetches, sync and navigation before loading must log no errors,
and the loaded mirror must show the current position. Guard delayed-preview
cleanup when mounting never started. Verify concurrent slide fetch starts and
stable mounting order. Isolated ephemeral-port TCP tests hold a large static
response unread while another client requests the manifest or posts to /sync;
each must respond within two seconds. Requests with unfinished bodies must also
leave bodyless GETs responsive: cover POST /sync, PUT /x, and GET /sync. Use a
2048-byte POST length without Expect to exercise tiny_http's lazy reader; it has
no cheap wire barrier because no response is sent before the body completes.
Use 100-continue as a barrier for the small-body Expect case. Pure routing tests
cover methods, lengths, Transfer-Encoding, Expect, and upgrades without sockets.
Pipeline a large static GET and a sync handshake on one connection, read only
the first response bytes as a dispatch barrier, and leave the large body unread;
another client's manifest GET must still answer within two seconds. A GET with
a one-byte body and a future sync poll seq must return 400 without delaying a
following POST. A stalled body on the extra listener must not delay loopback
navigation or Close POSTs. Verify per-listener POST order and queue draining with explicitly dequeued
request headers. A failed real slide fetch must leave controls usable without
replaying to the failed mirror. Test
cleanup only releases pending fetches and destroys the view; it never waits on
assertions in finally. Clean up connections and the listener even on failure.

Regenerate embedded bundles with npm run build. Run cargo test --workspace three
times, clippy with warnings denied, rustfmt check, bindings drift check, npm test,
and npm run typecheck. Verify rebuilt bundle consistency.

## E2E

Check the remote in a real browser with a delayed mirror. A real-phone Wi-Fi
check with an image-heavy deck is required: network emulation alone does not
exercise a slow download blocking server responses.
On iOS, tap Next while mirror images are still loading and measure navigation
latency to check connection-pool contention as part of this real-phone E2E.
