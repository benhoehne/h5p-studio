#!/usr/bin/env bash
# Checks that built app packages contain what a fresh installation needs and has to show: H5P core and
# editor, MathJax, the bundled H5P.MathDisplay (formulas in new content), and the third-party notices with
# the license texts.
#   scripts/check-package.sh <.app | .deb | .AppImage | -setup.exe | .msi>...
set -euo pipefail

MATH=assets/h5p/bundled-libraries/H5P.MathDisplay-1.0
FILES=(
  THIRD_PARTY_NOTICES.md
  assets/h5p/core/LICENSE.txt
  assets/h5p/core/js/h5p.js
  assets/h5p/editor/scripts/h5peditor.js
  assets/h5p/mathjax/LICENSE
  assets/h5p/mathjax/MathJax.js
  "$MATH/LICENSE.txt"
  "$MATH/library.json"
  "$MATH/h5p-math-display.css"
  "$MATH/dist/h5p-math-display.js"
  "$MATH/dist/mathjax.js"
  "$MATH/dist/mathjax.LICENSE.txt"
)

[ $# -gt 0 ] || { echo "usage: $0 <package>..." >&2; exit 2; }
for package in "$@"; do
  before='/'
  case "$package" in
    *.app) list=$(find "$package" -type f) ;;
    *.deb) list=$(dpkg-deb --contents "$package") ;;
    *.AppImage)
      tmp=$(mktemp -d)
      image=$(cd "$(dirname "$package")" && pwd)/$(basename "$package")
      (cd "$tmp" && "$image" --appimage-extract >/dev/null)
      list=$(find "$tmp" -type f)
      rm -rf "$tmp"
      ;;
    *.exe)
      list=$(7z l -slt "$package" | tr '\\' '/')
      before='[/ ]'
      ;;
    *.msi)
      # An .msi has no paths, only a table with the name of each file.
      list=$(LC_ALL=C grep -a -o -E 'THIRD_PARTY_NOTICES\.md|h5peditor\.js|MathJax\.js|h5p-math-display\.(css|js)|mathjax\.(js|LICENSE\.txt)' "$package" || true)
      before=msi
      ;;
    *) echo "unknown kind of package: $package" >&2; exit 2 ;;
  esac
  for file in "${FILES[@]}"; do
    if [ "$before" = msi ]; then
      case "$file" in */LICENSE | */LICENSE.txt | */library.json | */h5p.js) continue ;; esac # not unique
      pattern="^$(basename "$file")\$"
    else
      pattern="$before$file\$"
    fi
    # Not `grep -q`: it ends early, and `pipefail` would report the broken pipe.
    printf '%s\n' "$list" | tr -d '\r' | grep "$pattern" >/dev/null || { echo "$package: $file is missing" >&2; exit 1; }
  done
  echo "$(basename "$package"): complete"
done
