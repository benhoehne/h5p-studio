#!/usr/bin/env bash
# Copies the H5P libraries for Core 1.28 from the tts repository into assets/h5p/libraries-v128.
#
#   scripts/sync-libraries-v128.sh [path to the tts repository]     # default: $TTS_DIR or ../tts
#
# Source: <tts>/h5p_libraries/v128 (written there by tools/h5p_fetch_set.py --libset v128).
# Only the library folders (<machineName>-<major>.<minor>) and SET.json are copied. The target is
# emptied first. The app installs the folders into the user's library folder at start (see
# src/ops/libraries_copy.ts); the target folder is not part of the git repository.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
tts="${1:-${TTS_DIR:-$here/../tts}}"
source_dir="$tts/h5p_libraries/v128"
target="$here/assets/h5p/libraries-v128"

if [ ! -d "$source_dir" ]; then
  echo "Not found: $source_dir" >&2
  echo "Pass the path of the tts repository: scripts/sync-libraries-v128.sh /path/to/tts" >&2
  exit 1
fi

rm -rf "$target"
mkdir -p "$target"
count=0
for dir in "$source_dir"/*/; do
  name="$(basename "$dir")"
  if [ -f "$dir/library.json" ]; then
    cp -R "$dir" "$target/$name"
    count=$((count + 1))
  fi
done
[ -f "$source_dir/SET.json" ] && cp "$source_dir/SET.json" "$target/SET.json"
echo "$count libraries copied from $source_dir to $target"
