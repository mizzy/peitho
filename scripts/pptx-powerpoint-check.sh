#!/bin/sh
# Usage: scripts/pptx-powerpoint-check.sh minimal.pptx design-only.pptx
# Requires macOS, Swift, PowerPoint, a visible desktop, and Screen Recording
# permission for the terminal app. Does not use Accessibility or AppleScript.
# PPTX_POWERPOINT_TIMEOUT sets seconds per file. Any state other than opened
# fails; repair versus timeout is best-effort labelling of the observed windows.
# Remaining files report skipped once further launches are refused.
set -eu

if [ "$#" -eq 0 ]; then
    printf 'Usage: %s file.pptx [file.pptx ...]\n' "$0" >&2
    exit 2
fi
if [ "$(uname -s)" != Darwin ]; then
    printf 'This check requires macOS and Microsoft PowerPoint.\n' >&2
    exit 2
fi

script_dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
check_dir=$(mktemp -d "${TMPDIR:-/tmp}/peitho-powerpoint-check.XXXXXX")
trap 'rm -rf -- "$check_dir"' 0
trap 'exit 130' INT
trap 'exit 143' TERM
trap 'exit 129' HUP

swiftc -module-cache-path "$check_dir/modules" \
    "$script_dir/pptx-powerpoint-check.swift" -o "$check_dir/check"
"$check_dir/check" "$@"
