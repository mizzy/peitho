#!/bin/bash
set -euo pipefail

if [[ ${PEITHO_PPTX_USER_READY:-} != 1 ]]; then
    mkdir -p /cargo /target "$HOME"
    chown "$PEITHO_UID:$PEITHO_GID" /cargo /target "$HOME"
    exec gosu "$PEITHO_UID:$PEITHO_GID" env HOME="$HOME" PEITHO_PPTX_USER_READY=1 "$0" "$@"
fi

# Chrome loads the committed WOFF2s; give LibreOffice the same faces, rather
# than calibrating thresholds around an avoidable font substitution.
mkdir -p "$HOME/.local/share/fonts"
for source in crates/peitho-core/assets/fonts/*.woff2; do
    copy="$HOME/.local/share/fonts/${source##*/}"
    cp "$source" "$copy"
    woff2_decompress "$copy"
    rm "$copy"
done
fc-cache -f

printf 'Pinned renderer: %s\n' "$PEITHO_PPTX_RENDER_IMAGE"
rustc --version
cargo --version
soffice --version
pdftoppm -v
chromium --version
dpkg-query -W chromium libreoffice-impress poppler-utils libxml2-utils \
    fonts-noto-core fonts-noto-cjk fonts-noto-mono woff2
fc-list -f '%{family}: %{style}: %{file}\n' | LC_ALL=C sort | \
    grep -E 'Noto|Inter|JetBrains'

exec "$@"
