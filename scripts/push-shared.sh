#!/usr/bin/env bash
# Push the voice models into the phone's shared models folder,
# /sdcard/voicexn/models (docs/design/20261207_01_SHARED_MODELS_FOLDER_PLAN.md,
# 2.7), which every app with All files access reads. No run-as: no app needs
# to be installed or debuggable.
#
#   scripts/push-shared.sh                    # both models; STT in q4k
#   STT_QUANTS="q4k q8_0" scripts/push-shared.sh
#   scripts/push-shared.sh --clean            # then remove .voicexn/partial
#
#   VOICEXN_MODELS  the folder holding phonon-31m-en and stt-1b-en_fr
#                   (default <this repository>/models)
#   SHARED          the shared root on the phone
#                   (default /sdcard/voicexn/models)
#
# A model already in <SHARED>/<name> with every file at its size and its
# SHA-256 is left alone. Otherwise it is staged in
# <SHARED>/.voicexn/partial/<name>/: a file already staged at its full size
# is kept, one in the current copy at its full size is copied on the phone,
# and the rest is pushed, with retries. The staged files' SHA-256, read with
# the phone's sha256sum, must match scripts/models.tsv. The staged folder
# then replaces <SHARED>/<name> with a rename; the older copy is moved to
# .voicexn/partial/<name>-old-<time>, and only --clean removes it.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
MODELS="${VOICEXN_MODELS:-$ROOT/models}"
SHARED="${SHARED:-/sdcard/voicexn/models}"
TSV="$ROOT/scripts/models.tsv"
PARTIAL="$SHARED/.voicexn/partial"
CLEAN=0
case "${1:-}" in
    "") ;;
    --clean) CLEAN=1 ;;
    *) echo "usage: scripts/push-shared.sh [--clean]" >&2; exit 2 ;;
esac

# The quantizations' files: q8_0 is model.q8.gguf.
GGUFS=" "
for quant in ${STT_QUANTS:-q4k}; do
    GGUFS+="model.${quant/q8_0/q8}.gguf "
done

dev_size() { adb shell stat -c %s "'$1'" 2>/dev/null | tr -d '\r'; }
local_size() { stat -L -f %z "$1" 2>/dev/null || stat -L -c %s "$1"; }

# Whether folder $1 holds `files` at their sizes, and a .safetensors in
# each of `dirs`.
sizes_ok() {
    local dir="$1" i d
    for i in "${!files[@]}"; do
        [[ "$(dev_size "$dir/${files[$i]}")" == "${sizes[$i]}" ]] || return 1
    done
    for d in ${dirs[@]+"${dirs[@]}"}; do
        adb shell "ls '$dir/$d' 2>/dev/null" | grep -q '\.safetensors' || return 1
    done
}

# Whether the SHA-256 of `files` in folder $1, read on the phone, are the
# manifest's.
sums_ok() {
    local dir="$1" i
    for i in "${!files[@]}"; do
        printf '%s  %s\n' "${shas[$i]}" "$dir/${files[$i]}"
    done | adb shell "sha256sum -c - >/dev/null 2>&1"
}

adb shell mkdir -p "'$PARTIAL'"
adb shell touch "'$(dirname "$SHARED")/.nomedia'"

for name in $(grep -v '^#' "$TSV" | cut -f1 | uniq); do
    src="$MODELS/$name"
    [[ -d "$src" ]] || { echo "error: no $name in $MODELS; libvoicexn's fetch scripts fetch it" >&2; exit 1; }
    target="$SHARED/$name"
    stage="$PARTIAL/$name"
    files=(); sizes=(); shas=(); dirs=()
    while IFS=$'\t' read -r model path size sha; do
        [[ "$model" == "$name" ]] || continue
        if [[ "$size" == dir ]]; then
            dirs+=("${path%/}")
            continue
        fi
        # A GGUF of the STT model only for the quantizations asked for.
        if [[ "$name" == stt-* && "$path" == *.gguf && "$GGUFS" != *" $path "* ]]; then
            continue
        fi
        [[ "$(local_size "$src/$path")" == "$size" ]] || { echo "error: $src/$path is not $size bytes" >&2; exit 1; }
        files+=("$path"); sizes+=("$size"); shas+=("$sha")
    done < "$TSV"

    if sizes_ok "$target" && sums_ok "$target"; then
        echo "==> $name: $target is complete and its SHA-256 match"
        continue
    fi

    adb shell mkdir -p "'$stage'"
    for i in "${!files[@]}"; do
        path="${files[$i]}"
        size="${sizes[$i]}"
        if [[ "$(dev_size "$stage/$path")" == "$size" ]]; then
            continue
        fi
        if [[ "$(dev_size "$target/$path")" == "$size" ]]; then
            echo "==> $name/$path: copied from the current copy"
            adb shell cp "'$target/$path'" "'$stage/$path'"
            continue
        fi
        for attempt in 1 2 3; do
            echo "==> $name/$path: push (attempt $attempt)"
            adb push "$src/$path" "$stage/$path" >/dev/null && break
            sleep 2; adb reconnect >/dev/null 2>&1 || true; sleep 3
        done
        [[ "$(dev_size "$stage/$path")" == "$size" ]] || { echo "error: $name/$path did not arrive" >&2; exit 1; }
    done
    for d in ${dirs[@]+"${dirs[@]}"}; do
        want=$(find -L "$src/$d" -maxdepth 1 -type f | wc -l | tr -d ' ')
        have=$(adb shell "ls '$stage/$d' 2>/dev/null | wc -l" | tr -d '\r ')
        if [[ "$have" != "$want" ]]; then
            echo "==> $name/$d/: push $want files"
            adb shell mkdir -p "'$stage/$d'"
            adb push "$src/$d/." "$stage/$d/" >/dev/null
        fi
    done
    echo "==> $name: checking sizes and SHA-256 on the phone"
    if ! { sizes_ok "$stage" && sums_ok "$stage"; }; then
        echo "error: $name: the staged copy is not the manifest's; it stays in $stage" >&2
        exit 1
    fi
    if adb shell "[ -e '$target' ]"; then
        old="$PARTIAL/$name-old-$(date +%s)"
        adb shell mv "'$target'" "'$old'"
        echo "==> $name: the old copy moved to $old"
    fi
    adb shell mv "'$stage'" "'$target'"
    echo "==> $name: in $target"
done

if [[ "$CLEAN" == 1 ]]; then
    adb shell rm -rf "'$PARTIAL'"
    echo "==> removed $PARTIAL"
fi
adb shell du -sh "'$SHARED'"
