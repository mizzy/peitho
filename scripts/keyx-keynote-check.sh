#!/bin/sh
# Usage: scripts/keyx-keynote-check.sh open FILE OUTDIR
#        scripts/keyx-keynote-check.sh compare FILE DECK OUTDIR
# Requires macOS, Swift, Keynote 16 and a visible desktop. OUTDIR must be empty.
# Accessibility must already be trusted; this tool never requests that grant.
# Manual-inspection window PNGs also need existing Screen Recording permission.
# Status: 0 = no warnings; 2 = usage/environment; 3 = warnings present;
#         4 = manual warnings inspection required; 1 = other failure.
# Signals return the conventional 128 + signal number, after scratch cleanup.
set -eu

case "${1-}:$#" in
    open:3|compare:4) ;;
    *) printf 'Usage: %s open FILE OUTDIR\n       %s compare FILE DECK OUTDIR\n' "$0" "$0" >&2; exit 2 ;;
esac
if [ "$(uname -s)" != Darwin ]; then
    printf 'This check requires macOS and Keynote 16.\n' >&2
    exit 2
fi
if ! command -v swiftc >/dev/null 2>&1; then
    printf 'Swift is required to compile the Keynote check.\n' >&2
    exit 2
fi

script_dir=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
check_dir=$(mktemp -d "${TMPDIR:-/tmp}/peitho-keynote-check.XXXXXX")
check_pid=
# Swift writes these recovery files before requesting the document open.
# Keep the EXIT trap armed even when Swift aborts or exits unsuccessfully.
# shellcheck disable=SC2329 # Called by the EXIT trap below.
cleanup() {
    cleanup_status=$?
    trap - 0
    trap '' HUP INT TERM
    if [ -s "$check_dir/scratch-document-name" ] && [ -f "$check_dir/close-scratch.applescript" ]; then
        scratch_document=$(cat "$check_dir/scratch-document-name")
        if ! /usr/bin/osascript "$check_dir/close-scratch.applescript" "$scratch_document" >/dev/null 2>&1; then
            printf 'could not close scratch document %s; close it in Keynote by hand\n' "$scratch_document" >&2
        fi
    fi
    rm -rf -- "$check_dir"
    exit "$cleanup_status"
}
trap cleanup 0
# shellcheck disable=SC2329 # Called by the signal traps below.
forward_signal() {
    trap '' HUP INT TERM
    if [ -n "$check_pid" ]; then
        kill -"$1" "$check_pid" 2>/dev/null || :
        wait "$check_pid" || :
    fi
    exit "$2"
}
trap 'forward_signal HUP 129' HUP
trap 'forward_signal INT 130' INT
trap 'forward_signal TERM 143' TERM

swiftc -module-cache-path "$check_dir/modules" \
    "$script_dir/keyx-keynote-check.swift" -o "$check_dir/check"
PEITHO_KEYX_CHECK_STATE_DIR="$check_dir" "$check_dir/check" "$@" &
check_pid=$!
set +e
wait "$check_pid"
check_status=$?
# Forwarded signals exit from forward_signal before reaching this point.
if [ "$check_status" -ge 128 ] && [ "$check_status" -ne 129 ] &&
    [ "$check_status" -ne 130 ] && [ "$check_status" -ne 143 ]; then
    printf 'check aborted; Warnings panel visibility and the front window were not restored\n' >&2
fi
exit "$check_status"
