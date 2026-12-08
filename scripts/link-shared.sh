#!/usr/bin/env bash
# Link the desktop's shared models folder to a folder of models kept
# elsewhere (docs/design/20261207_01_SHARED_MODELS_FOLDER_PLAN.md, 2.7), so
# that apps opened from the Finder or a launcher, which see no
# VOICEXN_MODELS, find the models there.
#
#   scripts/link-shared.sh [<models folder>]
#
#   <models folder>  holds phonon-31m-en and stt-1b-en_fr (default
#                    $VOICEXN_MODELS, else <this repository>/models); each
#                    link points at the folder's real path
#   SHARED           the shared root (default: on macOS
#                    ~/Library/Application Support/voicexn/models; elsewhere
#                    ${XDG_DATA_HOME:-~/.local/share}/voicexn/models), as
#                    models::desktop_shared_root gives it
#
# A link already there is replaced; a folder or file that is not a link is
# left alone, and the script fails.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
MODELS="${1:-${VOICEXN_MODELS:-$ROOT/models}}"
if [[ -z "${SHARED:-}" ]]; then
    if [[ "$(uname -s)" == Darwin ]]; then
        SHARED="$HOME/Library/Application Support/voicexn/models"
    else
        SHARED="${XDG_DATA_HOME:-$HOME/.local/share}/voicexn/models"
    fi
fi
TSV="$ROOT/scripts/models.tsv"

mkdir -p "$SHARED"
status=0
for name in $(grep -v '^#' "$TSV" | cut -f1 | uniq); do
    if [[ ! -d "$MODELS/$name" ]]; then
        echo "error: no $name in $MODELS" >&2
        status=1
        continue
    fi
    real="$(cd -P "$MODELS/$name" && pwd)"
    link="$SHARED/$name"
    if [[ -e "$link" || -L "$link" ]] && [[ ! -L "$link" ]]; then
        echo "error: $link is not a link; left alone" >&2
        status=1
        continue
    fi
    ln -sfn "$real" "$link"
    echo "==> $link -> $real"
done
exit "$status"
