#!/usr/bin/env bash
# Copies a local directory of H5P Core 1.28 libraries into `assets/h5p/libraries-v128`.
#
#   scripts/sync-libraries-v128.sh /path/to/libraries-v128
#   H5P_LIBRARIES_V128_DIR=/path/to/libraries-v128 scripts/sync-libraries-v128.sh
#
# Only library folders containing `library.json` (plus optional `SET.json`) are copied.
# The target directory is replaced on each run and is gitignored.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
source_dir="${1:-${H5P_LIBRARIES_V128_DIR:-}}"
target="$here/assets/h5p/libraries-v128"

if [ -z "$source_dir" ] || [ ! -d "$source_dir" ]; then
  echo "Usage: scripts/sync-libraries-v128.sh <path/to/libraries-v128>" >&2
  echo "   or: H5P_LIBRARIES_V128_DIR=<path> scripts/sync-libraries-v128.sh" >&2
  echo "Tip:   Run scripts/fetch-assets-v128.sh to download the prepackaged Core 1.28 assets." >&2
  exit 1
fi

rm -rf "$target"
mkdir -p "$target"
count=0
for dir in "$source_dir"/*/; do
  [ -d "$dir" ] || continue
  name="$(basename "$dir")"
  if [ -f "$dir/library.json" ]; then
    cp -R "$dir" "$target/$name"
    count=$((count + 1))
  fi
done
[ -f "$source_dir/SET.json" ] && cp "$source_dir/SET.json" "$target/SET.json"
echo "$count libraries copied from $source_dir to $target"

