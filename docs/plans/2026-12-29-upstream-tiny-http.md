# Return to upstream tiny_http (Issue #929)

## Why now

The vendored copy added for Issue #928 was to be dropped once a tiny_http
release contained the task-pool fix. tiny-http/tiny-http#291 was merged on
2026-12-28 (UTC) and released in 0.12.1; 0.12.2, published the same day, adds fixes
for CVE-2026-66752 and CVE-2026-66753. The task pool in the published package
(`TaskPool::dispatch`, called by `spawn`) has the same condition as the vendored
copy.

## Change

- `Cargo.toml`: `tiny_http = "0.12.2"`; remove the `[patch.crates-io]` entry and
  the workspace `exclude`.
- Remove `vendor/`, including its README and the license texts of the copy.
- `Cargo.lock`: only the tiny_http entry changes.
- `CLAUDE.md`: remove the directory entry and replace the vendoring pitfall.

## Effect on existing tests

0.12.2 answers requests whose body framing is ambiguous with 400 before peitho
sees them. Two cases of
`bodyless_get_classifier_rejects_body_framing_and_upgrades` built such requests
(`Content-Length: invalid`, and `Transfer-Encoding: chunked` with
`Content-Length: 0`), which can no longer be constructed. The first is removed;
the second keeps only `Transfer-Encoding: chunked`. `server.rs` production code
is unchanged.

## Check

`simultaneous_keep_alive_connections_are_all_served` must pass with 0.12.2 and
fail with 0.12.0 from crates.io. Measured on macOS: 0.12.0 failed 5 of 5 runs,
0.12.1 passed 3 of 3 and 0.12.2 passed 10 of 10. 0.12.1 is not a pre-fix version: it already
contains the fix.
