#!/usr/bin/env bash
# Copies `.h5p` test fixture packages from a local folder into `tests/fixtures/` (gitignored).
#
#   scripts/sync-fixtures.sh /path/to/h5p-fixtures
#   H5P_FIXTURES_DIR=/path/to/h5p-fixtures scripts/sync-fixtures.sh
#
# Searches the provided directory (and direct subdirectories) for `*.h5p` files.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
source_dir="${1:-${H5P_FIXTURES_DIR:-}}"
target="$here/tests/fixtures"

if [ -z "$source_dir" ] || [ ! -d "$source_dir" ]; then
  echo "Usage: scripts/sync-fixtures.sh <path/to/h5p-fixtures-dir>" >&2
  echo "   or: H5P_FIXTURES_DIR=<path> scripts/sync-fixtures.sh" >&2
  exit 1
fi

rm -rf "$target"
mkdir -p "$target"
count=0
while IFS= read -r -d '' f; do
  cp "$f" "$target/$(basename "$f")"
  count=$((count + 1))
done < <(find "$source_dir" -maxdepth 2 -type f -name '*.h5p' -print0)

echo "$count fixture packages copied from $source_dir to $target"

