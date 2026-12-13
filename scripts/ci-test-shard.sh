#!/bin/bash
# Usage: scripts/ci-test-shard.sh <index> <count> [libtest arguments...]
#
# Runs shard <index> (1-based) of <count> of the workspace's unit and
# integration tests. A test belongs to the shard chosen by the POSIX checksum
# of its name, so the shards of one commit are exact complements: every listed
# test runs in exactly one. The libtest arguments (e.g. --ignored, --skip,
# --test-threads) apply both to the listing and to the run.
#
# Doctests are not covered: rustdoc does not match a listed doctest name with
# --exact (measured: 0 run), so the caller runs `cargo test --workspace --doc`
# separately. The script fails unless the run reports exactly the number of
# tests the listing assigned to this shard.
set -euo pipefail

if [[ $# -lt 2 || ! $1 =~ ^[1-9][0-9]*$ || ! $2 =~ ^[1-9][0-9]*$ || $1 -gt $2 ]]; then
    printf 'Usage: scripts/ci-test-shard.sh <index> <count> [libtest arguments...]\n' >&2
    exit 2
fi
index=$1
count=$2
shift 2

cargo_test=(cargo test --workspace --lib --bins --tests --)
listing=$("${cargo_test[@]}" --list --format terse "$@" | sed -n 's/: test$//p')

names=()
while IFS= read -r name; do
    sum=$(printf '%s' "$name" | cksum)
    if (( ${sum%% *} % count == index - 1 )); then
        names+=("$name")
    fi
done < <(printf '%s\n' "$listing" | LC_ALL=C sort -u)
if [[ ${#names[@]} == 0 ]]; then
    # Without a name, cargo test would run every test.
    printf 'Shard %s of %s has no tests; lower the shard count.\n' "$index" "$count" >&2
    exit 1
fi
# One name can be listed by several test binaries; each of them runs it.
expected=$(printf '%s\n' "$listing" | grep -cxFf <(printf '%s\n' "${names[@]}"))
printf 'Shard %s of %s: %s tests\n' "$index" "$count" "$expected"

log=$(mktemp)
"${cargo_test[@]}" --exact "$@" "${names[@]}" 2>&1 | tee "$log"
reported=$(sed -n 's/^test result: [a-zA-Z]*\. \([0-9]*\) passed; \([0-9]*\) failed; \([0-9]*\) ignored;.*/\1 \2 \3/p' "$log" |
    awk '{ n += $1 + $2 + $3 } END { print n + 0 }')
if [[ $reported != "$expected" ]]; then
    printf 'Shard %s of %s listed %s tests but the run reported %s.\n' "$index" "$count" "$expected" "$reported" >&2
    exit 1
fi
