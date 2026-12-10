#!/bin/zsh
# usage: scripts/keyx-acceptance/keynote.sh OUT PEITHO_BIN STAGE...
KEYNOTE_APP=${KEYNOTE_APP:-"/Applications/Keynote Creator Studio.app"}
set -u
setopt pipefail

usage() {
  print -u2 'usage: scripts/keyx-acceptance/keynote.sh OUT PEITHO_BIN STAGE...'
  print -u2 'Stages: compare c1 c5 mixed pictures lists codebox numbers links'
}

if (( $# < 3 )); then
  usage
  exit 2
fi

OUT=${1:A}
BIN=${2:A}
shift 2
for stage in "$@"; do
  case $stage in
    compare|c1|c5|mixed|pictures|lists|codebox|numbers|links) ;;
    *)
      print -u2 -r -- "Unknown stage: $stage"
      usage
      exit 2 ;;
  esac
done
PACKAGES=("$OUT"/*.keyx(N.))
if (( ${#PACKAGES} == 0 )); then
  print -u2 -r -- "OUT must already contain at least one .keyx package: $OUT"
  exit 2
fi
T=${0:A:h}
REPO=${T:h:h}
RUN=$OUT/run
REPLACEMENT=$REPO/crates/peitho-core/tests/fixtures/exif-jpeg/up.png
RUN_ID=$(uuidgen) || exit 1
SCRATCH_PREFIX=peitho-acc-${RUN_ID:l}
SCRATCH_NAME=''
mkdir -p "$RUN" || exit 1

for script in lib layout-record layout-edit table-picture-reorder; do
  osacompile -o "$RUN/$script.scpt" "$T/$script.applescript" || exit 1
done

copy_open() { # package stage directory -> one uniquely named scratch import
  local nm=$1 stage=$2 directory=$3
  if [[ ! -f "$OUT/$nm.keyx" ]]; then
    print -u2 -r -- "Missing required package for $stage: $OUT/$nm.keyx"
    return 1
  fi
  SCRATCH_NAME=$SCRATCH_PREFIX-$stage-$nm
  mkdir -p "$directory" &&
    cp "$OUT/$nm.keyx" "$directory/$SCRATCH_NAME.keyx" &&
    open -g -a "$KEYNOTE_APP" "$directory/$SCRATCH_NAME.keyx"
}

run_applescript() {
  local result=0 cleanup_result=0
  osascript "$@" "$KEYNOTE_APP" || result=$?
  # This also runs when the acceptance AppleScript fails halfway through an edit.
  osascript "$T/close-scratch.applescript" "$KEYNOTE_APP" || cleanup_result=$?
  if (( result != 0 )); then
    print -u2 "AppleScript failed: $1 (exit $result)"
    return "$result"
  fi
  return "$cleanup_result"
}

run_stage() {
  local stage=$1 nm f result=0 code
  case $stage in
    compare)
      for f in "${PACKAGES[@]}"; do
        nm=${f:t:r}
        code=0
        PEITHO_BIN="$BIN" "$REPO/scripts/keyx-keynote-check.sh" compare \
          "$f" "$OUT/$nm-source/deck.md" "$OUT/check/$nm" \
          > "$OUT/check-$nm.txt" 2>&1 || code=$?
        print -r -- "$nm: exit $code"
        (( code == 0 )) || result=$code
      done ;;
    c1)
      for f in "${PACKAGES[@]}"; do
        nm=${f:t:r}
        copy_open "$nm" c1 "$RUN/$nm" &&
          run_applescript "$T/open-edit-save-reopen.applescript" \
            "$RUN/$nm/$SCRATCH_NAME.keyx" "$nm" "$RUN/$nm" "$SCRATCH_NAME" || result=$?
      done ;;
    c5)
      for f in "${PACKAGES[@]}"; do
        nm=${f:t:r}
        copy_open "$nm" c5 "$RUN/$nm" &&
          run_applescript "$T/new-slide-per-layout.applescript" \
            "$nm" "$RUN/$nm" "$SCRATCH_NAME" || result=$?
      done ;;
    mixed)
      copy_open mixed-final mixed "$RUN/mixed" &&
        run_applescript "$T/mixed.applescript" \
          "$RUN/mixed" "$SCRATCH_NAME" "$REPLACEMENT" "$RUN" || result=$? ;;
    pictures)
      copy_open pictures pictures "$RUN/pictures" &&
        run_applescript "$T/pictures.applescript" \
          "$RUN/pictures" "$SCRATCH_NAME" "$REPLACEMENT" || result=$? ;;
    lists)
      copy_open lists lists "$RUN/lists" &&
        run_applescript "$T/lists.applescript" "$RUN/lists" "$SCRATCH_NAME" || result=$? ;;
    codebox)
      copy_open code-box codebox "$RUN/code-box" &&
        run_applescript "$T/code-box.applescript" "$RUN/code-box" "$SCRATCH_NAME" || result=$? ;;
    numbers)
      for nm in links-numbers-notes-final links-numbers-notes-steps notes-final notes-steps incremental-reveal-final incremental-reveal-steps; do
        copy_open "$nm" numbers "$RUN/n-$nm" &&
          run_applescript "$T/numbers-notes.applescript" \
            "$nm" "$RUN/n-$nm" "$SCRATCH_NAME" || result=$?
      done ;;
    links)
      for nm in links-numbers-notes-final links-numbers-notes-steps mixed-final footnotes-final cards-final; do
        if rm -f -- "$RUN/l-$nm/keynote.pdf" &&
          copy_open "$nm" links "$RUN/l-$nm" &&
          run_applescript "$T/export-pdf.applescript" \
            "$nm" "$RUN/l-$nm/keynote.pdf" "$SCRATCH_NAME"; then
          print -r -- "== $nm: annotations in Keynote's PDF"
          swift "$T/pdflinks.swift" "$RUN/l-$nm/keynote.pdf" | tee "$RUN/l-$nm/pdflinks.txt" || {
            result=$?
            continue
          }
          print -r -- "== $nm: hyperlink targets in main.json"
          python3 "$T/package-links.py" "$OUT/$nm.keyx" "$RUN/l-$nm/pdflinks.txt" || result=$?
        else
          result=$?
        fi
      done ;;
    *)
      print -u2 -r -- "Unknown stage: $stage"
      return 2 ;;
  esac
  return "$result"
}

FAILED=0
for stage in "$@"; do
  case $stage in
    compare) log=$OUT/compare-status.txt ;;
    *) log=$OUT/stage-$stage.log ;;
  esac
  run_stage "$stage" 2>&1 | tee "$log" || FAILED=1
done

# Keynote autosaves edited imports into iCloud Documents; collect scratch files.
mkdir -p "$RUN/autosaved" || FAILED=1
for saved in "$HOME/Library/Mobile Documents/com~apple~Keynote/Documents"/peitho-acc*.key(N); do
  mv "$saved" "$RUN/autosaved/" || FAILED=1
done
exit "$FAILED"
