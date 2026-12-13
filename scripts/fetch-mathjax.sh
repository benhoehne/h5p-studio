#!/usr/bin/env bash
# Replaces assets/h5p/mathjax with a trimmed copy of MathJax 2.7.9 (npm package "mathjax").
#
#   scripts/fetch-mathjax.sh
#
# Why: legacy H5P.MathDisplay versions (scripts/mathdisplay.js, e.g. 1.0.5) load MathJax 2.7.5 from
# cdnjs at run time. H5P Studio is an offline desktop app, so the player points those versions at
# this local copy instead (served at /h5p/mathjax/, see H5PIntegration.libraryConfig).
#
# The tarball is checked against a pinned SHA-1 (the digest the npm registry publishes) and the
# script fails if it does not match. The target folder is emptied first. Only what MathJax 2 needs
# for input/TeX + input/MathML with output/HTML-CSS (TeX fonts, STIX local-font metrics) and
# output/CommonHTML is kept: no a11y extensions (only loaded on demand from the math menu, which
# the legacy config disables), no SVG/NativeMML output, no eot/svg/png fonts, no unpacked/ or
# config/ sources. Localization is kept in full because MathJax loads the browser locale.
# Needs curl, tar and shasum or sha1sum. Run it from any folder.
set -euo pipefail

VERSION="2.7.9"
URL="https://registry.npmjs.org/mathjax/-/mathjax-$VERSION.tgz"
SHA1="d6b67955c173e7d719fcb2fc0288662884eb7d3d"

here="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
target="$here/assets/h5p/mathjax"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

curl -fsSL "$URL" -o "$tmp/mathjax.tgz"

if command -v sha1sum >/dev/null 2>&1; then
  actual="$(sha1sum "$tmp/mathjax.tgz" | cut -d' ' -f1)"
else
  actual="$(shasum -a 1 "$tmp/mathjax.tgz" | cut -d' ' -f1)"
fi
if [ "$actual" != "$SHA1" ]; then
  echo "SHA-1 mismatch for mathjax-$VERSION.tgz: expected $SHA1, got $actual" >&2
  exit 1
fi

mkdir "$tmp/src"
tar -xzf "$tmp/mathjax.tgz" -C "$tmp/src"
src="$tmp/src/package"

rm -rf "$target"
mkdir -p "$target/jax/output/HTML-CSS/fonts" "$target/fonts/HTML-CSS/TeX"

cp "$src/MathJax.js" "$src/LICENSE" "$target/"
cp -R "$src/localization" "$target/localization"
cp -R "$src/extensions" "$target/extensions"
rm -rf "$target/extensions/a11y"
cp -R "$src/jax/element" "$target/jax/element"
cp -R "$src/jax/input" "$target/jax/input"
cp -R "$src/jax/output/CommonHTML" "$target/jax/output/CommonHTML"

# HTML-CSS: code plus the metrics of the TeX fonts and of the local STIX fonts (default
# availableFonts is ["STIX","TeX"]); the metric folders of the other font families are dropped.
for item in "$src/jax/output/HTML-CSS"/*; do
  [ "$(basename "$item")" = "fonts" ] || cp -R "$item" "$target/jax/output/HTML-CSS/"
done
for font in TeX STIX; do
  cp -R "$src/jax/output/HTML-CSS/fonts/$font" "$target/jax/output/HTML-CSS/fonts/$font"
done

# Web fonts: woff for modern webviews, otf as fallback.
for fmt in woff otf; do
  cp -R "$src/fonts/HTML-CSS/TeX/$fmt" "$target/fonts/HTML-CSS/TeX/$fmt"
done

test -f "$target/MathJax.js"
echo "MathJax $VERSION is in $target ($(du -sh "$target" | cut -f1))."
