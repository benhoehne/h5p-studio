#!/usr/bin/env bash
# STOPGAP SCRIPT (see plan/plan.md Q1):
# The canonical upstream source of the `classic` H5P library set has not yet been decided.
# Until Q1 is answered, this script copies `<path>/libraries` into `assets/h5p/libraries`.
#
#   scripts/sync-libraries-classic.sh [path to assets/h5p root]   # default: ../Lumi_v128/assets/h5p
#
# Only library folders containing `library.json` (and optional `SET.json`) are copied.
# The target folder is emptied first and is gitignored.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
source_root="${1:-${LUMI_ASSETS_DIR:-$here/../Lumi_v128/assets/h5p}}"
source_dir="$source_root/libraries"
target="$here/assets/h5p/libraries"

if [ ! -d "$source_dir" ]; then
  echo "Not found: $source_dir" >&2
  echo "Pass the path containing libraries/: scripts/sync-libraries-classic.sh /path/to/assets/h5p" >&2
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
echo "$count classic libraries copied from $source_dir to $target"
