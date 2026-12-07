# Settle fixture server: a connection without a request is not a request (Issue #826)

## Symptom

Three `export_pptx_*` e2e tests failed intermittently on the Linux runners, each at the
assertion that the first request recorded by the loopback fixture server starts with `GET `:

- `export_pptx_waits_for_delayed_fonts_and_images` (runs 47684978539, 47744857669)
- `export_pptx_network_timeout_then_ticking_layout_retains_both_help_lines_once` (run 47826253878)
- `export_pptx_network_waits_for_delayed_fetch_before_measuring_title` (diagnostic run below)

The export itself succeeded every time.

## Measurement

Not reproduced on macOS (25 runs) or in a 2-CPU Linux container with Debian's arm64
`chromium` (60 runs). Reproduced on GitHub's `ubuntu-latest` runners with Google Chrome
158.0.8127.88 by a throwaway workflow (run 47835108092) that logged every connection the
fixture accepted: 6 failures in 180 runs of the delayed-assets test alone, and 1 failure in
8 passes of the whole `export_pptx` shard.

Every failure has the same shape. One fixture origin receives two connections from
neighbouring source ports; the first one reaches EOF without a single byte, and Chrome's one
`GET` arrives on the second:

```
peer 127.0.0.1:38028 conn ""
peer 127.0.0.1:38038 conn "GET /font.woff2 HTTP/1.1\r\n…"
```

The unused connection is closed at once: in every captured failure its EOF was read within
15 ms of the moment the sibling fixture read its `GET`, and Chrome's `GET` was already waiting
on the second connection. No run recorded anything other than an empty connection or a
well-formed `GET`.

## Root cause

`SettleHttpServer` treated every accepted TCP connection as an HTTP request. For the unused
connection it recorded `""`, then applied its reply mode to it: slept the delay and answered a
closed socket, or, in `HttpReply::Hold`, parked on the dead socket for the rest of the test.
A test reading the first recorded request then saw `""`.

The product is not involved: the export issued exactly one `GET` per resource, and the
network-idle wait works on CDP request events, not on connections.

Why Chrome opens the second connection was not measured (a backup connect job and a
field-trial connection strategy both fit; Debian's `chromium` never did it). The fix does not
depend on the reason: an HTTP client may always open a connection it ends up not using.

## Fix

One seam, the server's accept loop: a connection that reaches EOF before sending any byte is
dropped and the loop goes back to accepting. It is not recorded, delayed, held, or answered.
Only the zero-byte case is skipped; a connection that sent part of a request and closed is
still recorded, so a truncated request stays a loud assertion failure. No assertion, timeout,
or retry changed.

`settle_http_server_ignores_a_connection_closed_without_a_request` (not ignored, no Chrome)
pins it in `Hold` mode, the strictest case. The delayed-assets assertion now prints the
recorded request (the sibling tests already printed theirs).

Not covered, because it was never observed: a connection that stays open and silent. The
server still reads with a 5 s timeout and panics on it, so that shape would fail loudly
rather than be skipped.
