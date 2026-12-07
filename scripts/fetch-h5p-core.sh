#!/usr/bin/env bash
# Replaces the H5P core files (assets/h5p/core) and the H5P editor client files (assets/h5p/editor)
# with the versions of H5P Core 1.28 from GitHub.
#
#   scripts/fetch-h5p-core.sh                 # the versions pinned below
#   scripts/fetch-h5p-core.sh <core ref> <editor ref>
#
# core:   https://github.com/h5p/h5p-php-library          (tag 1.28.0, coreApi 1.28)
# editor: https://github.com/h5p/h5p-editor-php-library   (tag moodle-1.28.2)
#
# The target folders are emptied first, so no file of an older core stays behind. The editor
# folder keeps what the editor client needs at run time (no PHP files, no sources of the styles).
# Needs curl and unzip. Run it from any folder.
set -euo pipefail

CORE_REF="${1:-1.28.0}"
EDITOR_REF="${2:-moodle-1.28.2}"

here="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
target="$here/assets/h5p"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

fetch() { # <repository> <ref> <name>
  curl -fsSL "https://github.com/h5p/$1/archive/$2.zip" -o "$tmp/$3.zip"
  if command -v unzip >/dev/null 2>&1; then
    unzip -q "$tmp/$3.zip" -d "$tmp/$3"
  else
    python3 -m zipfile -e "$tmp/$3.zip" "$tmp/$3"
  fi
  mv "$tmp/$3"/*/ "$tmp/$3-src"
}

fetch h5p-php-library "$CORE_REF" core
fetch h5p-editor-php-library "$EDITOR_REF" editor

rm -rf "$target/core"
mkdir -p "$target/core"
for dir in fonts images js styles; do
  cp -R "$tmp/core-src/$dir" "$target/core/$dir"
done
cp "$tmp/core-src/LICENSE.txt" "$target/core/LICENSE.txt"

rm -rf "$target/editor"
mkdir -p "$target/editor"
for dir in ckeditor images language libs scripts styles; do
  cp -R "$tmp/editor-src/$dir" "$target/editor/$dir"
done
rm -rf "$target/editor/styles/scss"

echo "Core $CORE_REF is in $target/core, editor $EDITOR_REF is in $target/editor."
