#!/usr/bin/env bash
# Copies the reference `.h5p` test fixtures from `h5p-export-cli` into `tests/fixtures/`.
#
#   scripts/sync-fixtures.sh [path to h5p-export-cli repository]  # default: ../h5p-export-cli
#
# Copies `.h5p` files from `<h5p-export-cli>/test/fixtures` and
# `<h5p-export-cli>/test/fixtures-v128` into `tests/fixtures/` (gitignored; see Q2).
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
export_cli="${1:-${H5P_EXPORT_CLI_DIR:-$here/../h5p-export-cli}}"
target="$here/tests/fixtures"

src_classic="$export_cli/test/fixtures"
src_v128="$export_cli/test/fixtures-v128"

if [ ! -d "$src_classic" ] || [ ! -d "$src_v128" ]; then
  echo "Expected fixture folders not found under: $export_cli/test" >&2
  echo "Pass the path of h5p-export-cli: scripts/sync-fixtures.sh /path/to/h5p-export-cli" >&2
  exit 1
fi

rm -rf "$target"
mkdir -p "$target"
count=0
for src_dir in "$src_classic" "$src_v128"; do
  for f in "$src_dir"/*.h5p; do
    [ -f "$f" ] || continue
    cp "$f" "$target/$(basename "$f")"
    count=$((count + 1))
  done
done
echo "$count fixture packages copied to $target"
