#!/usr/bin/env bash
# Downloads and verifies the pinned H5P Core 1.28 runtime, editor, and libraries bundle
# from the public `assets-v128` release into `assets/h5p/{core,editor,libraries-v128}`.
#
#   scripts/fetch-assets-v128.sh
#
# Needs curl, tar, and sha256sum (or shasum).
set -euo pipefail

REPO="${H5P_STUDIO_REPO:-benhoehne/h5p-studio}"
TAG="${H5P_ASSETS_TAG:-assets-v128}"
ARCHIVE="h5p-assets-v128.tar.gz"
EXPECTED_SHA256="1154e3f67b5ae734bfa9959413bebf286e4c94ce13367e08c0aa2ccba8961deb"
URL="https://github.com/${REPO}/releases/download/${TAG}/${ARCHIVE}"

here="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

echo "Downloading ${URL}..."
curl -fsSL "$URL" -o "$tmp/$ARCHIVE"

if command -v sha256sum >/dev/null 2>&1; then
  actual="$(sha256sum "$tmp/$ARCHIVE" | awk '{print $1}')"
else
  actual="$(shasum -a 256 "$tmp/$ARCHIVE" | awk '{print $1}')"
fi

if [ "$actual" != "$EXPECTED_SHA256" ]; then
  echo "SHA-256 mismatch for ${ARCHIVE}: expected ${EXPECTED_SHA256}, got ${actual}" >&2
  exit 1
fi

rm -rf "$here/assets/h5p/core" "$here/assets/h5p/editor" "$here/assets/h5p/libraries-v128"
tar -xzf "$tmp/$ARCHIVE" -C "$here"
echo "Extracted H5P Core 1.28 assets into $here/assets/h5p/{core,editor,libraries-v128}."
