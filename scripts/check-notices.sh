#!/usr/bin/env bash
# Checks that app packages contain THIRD_PARTY_NOTICES.md and the license texts of H5P core, MathJax and
# H5P.MathDisplay.
#   scripts/check-notices.sh <.app | .deb | .AppImage | -setup.exe>...
# An .msi can't be checked: it lists files by internal names. It gets the same resources as the setup.exe.
set -euo pipefail

[ $# -gt 0 ] || { echo "usage: $0 <package>..." >&2; exit 2; }
for package in "$@"; do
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
    *.exe) list=$(7z l -slt "$package" | tr '\\' '/') ;;
    *) echo "unknown kind of package: $package" >&2; exit 2 ;;
  esac
  for file in THIRD_PARTY_NOTICES.md assets/h5p/core/LICENSE.txt assets/h5p/mathjax/LICENSE \
    assets/h5p/bundled-libraries/H5P.MathDisplay-1.0/LICENSE.txt \
    assets/h5p/bundled-libraries/H5P.MathDisplay-1.0/dist/mathjax.LICENSE.txt; do
    # Not `grep -q`: it ends early, and `pipefail` would report the broken pipe.
    printf '%s\n' "$list" | tr -d '\r' | grep "$file\$" >/dev/null || { echo "$package: $file is missing" >&2; exit 1; }
  done
  echo "$(basename "$package"): notices are there"
done
