# CI: shard the test and e2e jobs by test name (Issue #827)

## Measured (six runs on 2026-12-12/13, after #828 and #830)

| Job | Time | Largest part |
|---|---|---|
| `e2e (rest)` | 15–25 min | `export_keyx` ignored tests 749 s, `export_pptx_fixture_matrix` 339 s |
| `e2e (export_pptx)` | 20–23 min | 50 serial tests, 1092 s |
| `test` | 17–32 min | `tests/export_keyx.rs` 692 s of 1340 s |
| `pptx-visual` | 10–17 min | the one visual test, 406–808 s |

A PR waits 22–25 minutes (32 in the worst run). Three jobs are equally long, so
shortening one does not shorten the wait.

Why the keyx tests are slow: every test compiles Apple's JSON Schemas with the
`jsonschema` crate built unoptimized. One test took 8.9 s locally, most of it
in `jsonschema_graph` and `ahash`.

## Changes

1. `scripts/ci-test-shard.sh <index> <count> [libtest arguments]` lists the
   workspace's unit and integration tests, keeps the names whose POSIX
   checksum modulo `<count>` selects this shard, and runs them with `--exact`.
   Shards of one commit are exact complements by construction, and a new test
   lands in one shard without moving the others. The script fails unless the
   run reports exactly as many tests as the listing assigned to the shard, so
   a name that `--exact` does not match cannot drop a test silently.
2. `test` runs as 3 shards and `e2e` as 7, each on its own runner. Feature
   unification is unchanged because every shard still builds `--workspace`.
3. Doctests are run whole in shard 1 of each job: rustdoc does not match a
   listed doctest name with `--exact` (measured: 0 of 4 ran).
4. `jsonschema`, `jsonschema-graph`, `referencing` and `ahash` are built with
   `opt-level = 3` in the dev profile. None of them is in the `peitho`
   binary's dependency tree (`cargo tree -e normal,build`), so the binary under
   test is unchanged. Local `tests/export_keyx.rs`: 162 s to 95 s.

The same tests run with the same arguments; nothing is skipped or filtered by
path.

## Not done

- `pptx-visual` is one test (7–13.5 min of the job) and is now the longest
  job. Caching its image and volumes saves at most about 2.5 minutes;
  splitting it needs a change to the test.
- The keyx tests could share one compiled schema set per test binary; that is
  a change to the test support code.
- A path filter for `pptx-visual` (option 2 of the issue) saves runner minutes
  only and can hide a regression; it needs an author decision.

## Measured after (run 49099597410 on the PR)

| Job | Time |
|---|---|
| `e2e` 1/7 … 7/7 | 10m32s, 5m23s, 6m36s, 12m13s, 5m07s, 7m08s, 5m21s |
| `test` 1/3 … 3/3 | 11m08s, 10m28s, 9m58s |
| `pptx-visual` | 11m20s |
| Wait (longest job) | 12m13s, from 22–25 min |

Counts against run 49095422570 on `main`: `test` 3212 passed and 118 ignored
before, and the same summed over the three shards; `e2e` 117 tests before
(50 + 67), and 117 summed over the seven shards.

## Balance

The checksum does not know durations, so the shards are uneven (5 to 12
minutes for `e2e`). When a shard grows past the others, change the count in
`ci.yml` (both the matrix and the argument).
