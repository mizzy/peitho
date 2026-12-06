#!/bin/bash
set -euo pipefail

repo=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd -P)
fixture="$repo/crates/peitho/tests/fixtures/pptx"
base=
snapshot=
while IFS='=' read -r key value; do
    case "$key" in
        RENDER_BASE) base=$value ;;
        DEBIAN_SNAPSHOT) snapshot=$value ;;
        ''|'#'*) ;;
        *) printf 'Unknown render-image.txt key: %s\n' "$key" >&2; exit 2 ;;
    esac
done < "$fixture/render-image.txt"

if [[ "$base" == *REPLACE_ME* || "$snapshot" == *REPLACE_ME* || -z "$base" || -z "$snapshot" ]]; then
    printf 'Unfilled pinned-renderer placeholders in %s/render-image.txt: replace sha256:REPLACE_ME and DEBIAN_SNAPSHOT=REPLACE_ME with a real digest and snapshot timestamp.\n' "$fixture" >&2
    exit 2
fi
if [[ ! "$base" =~ ^rust:[0-9]+\.[0-9]+\.[0-9]+-bookworm@sha256:[a-f0-9]{64}$ || ! "$snapshot" =~ ^[0-9]{8}T[0-9]{6}Z$ ]]; then
    printf 'Expected rust:<version>-bookworm@sha256:<64 hex digits> and Debian YYYYMMDDTHHMMSSZ; got base=%s snapshot=%s\n' "$base" "$snapshot" >&2
    exit 2
fi
if [[ ${CI+x} && ${UPDATE_GOLDEN+x} ]]; then
    printf 'UPDATE_GOLDEN is forbidden when CI is set.\n' >&2
    exit 2
fi
if [[ $# == 0 ]]; then
    printf 'Usage: scripts/pptx-e2e.sh <command...> | --build-only | --renderer-identity\n' >&2
    exit 2
fi

# Rust hashes the same recipe followed by the WOFF2 bytes in C filename order.
export LC_ALL=C
recipe=$({
    cat "$fixture/render-image.txt" "$fixture/Dockerfile" "$fixture/entrypoint.sh"
    cat "$repo"/crates/peitho-core/assets/fonts/*.woff2
} | shasum -a 256 | awk '{print $1}')
image="peitho-pptx-e2e:$recipe"
renderer="$base;debian-snapshot=$snapshot;recipe-sha256=$recipe;platform=linux/amd64"
if [[ $1 == --renderer-identity ]]; then
    printf '%s\n' "$renderer"
    exit 0
fi
docker build --platform linux/amd64 \
    --build-arg "RENDER_BASE=$base" --build-arg "DEBIAN_SNAPSHOT=$snapshot" \
    --file "$fixture/Dockerfile" --tag "$image" "$fixture"
if [[ $1 == --build-only ]]; then
    exit 0
fi

artifact_host=${PPTX_ARTIFACT_DIR:-"$repo/.screenshots/pptx"}
if [[ "$artifact_host" != /* ]]; then
    artifact_host="$repo/$artifact_host"
fi
mkdir -p "$artifact_host"
artifact_host=$(cd "$artifact_host" && pwd -P)
case "$artifact_host/" in
    "$repo/"*) artifact_relative=${artifact_host#"$repo/"} ;;
    *) printf 'PPTX_ARTIFACT_DIR must be a directory under %s (got %s).\n' "$repo" "$artifact_host" >&2; exit 2 ;;
esac

# Only these directories need root initialization; all commands and checkout
# writes use the caller's uid/gid, including UPDATE_GOLDEN on an arm64 Mac.
docker run --rm --platform linux/amd64 --shm-size=1g \
    --mount "type=bind,source=$repo,target=/workspace/peitho" \
    --mount "type=volume,source=peitho-pptx-target-$(id -u),target=/target" \
    --mount "type=volume,source=peitho-pptx-cargo-$(id -u),target=/cargo" \
    --env "PEITHO_UID=$(id -u)" --env "PEITHO_GID=$(id -g)" \
    --env "PEITHO_PPTX_RENDER_IMAGE=$renderer" \
    --env "PPTX_ARTIFACT_DIR=/workspace/peitho/$artifact_relative" \
    --env CI --env UPDATE_GOLDEN \
    "$image" "$@" 2>&1 | tee "$artifact_host/container.log"
