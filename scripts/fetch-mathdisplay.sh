#!/usr/bin/env bash
# Builds the library H5P.MathDisplay 1.0.50 (LaTeX formulas, with MathJax 4) into
# assets/h5p/bundled-libraries/H5P.MathDisplay-1.0.
#
#   scripts/fetch-mathdisplay.sh
#
# Why: H5P.MathDisplay is an add-on. No content type depends on it and the H5P Hub does not offer it, so without a copy
# in the app formulas stay plain LaTeX until a package that contains the library is opened.
#
# There is no official download of the built library (no GitHub release, no npm package; the source has no dist/), so it
# is built here:
# - The source is pinned by commit and SHA-256. Its package-lock.json pins every npm package by checksum, `npm ci`
#   refuses others, and no install script of a package runs.
# - The result is compared with a pinned SHA-256 over all files. It is the same on macOS, Linux and Windows.
#
# Kept is what the installed library needs, and the license texts. Every name must end in an extension that H5P allows
# in libraries: the app puts the library into saved packages, and Moodle, Drupal and WordPress refuse a package with any
# other file. Hence LICENSE.txt instead of LICENSE, and no dist/sre/require.mjs and .d.mts (only for Node.js).
# Needs curl, tar and Node.js 22 with npm. Run it from any folder. After a version change, update the pins.
set -euo pipefail

VERSION="1.0.50"
COMMIT="d9a6233533c02d0d86286eca6fb390991a007767" # tag 1.0.50
SOURCE_SHA256="5c695d1426cd6efc5852bc391c3de1a30577506ea6a10f17cab2ece3ce5eb8e8"
RESULT_SHA256="00c000e9e0b0bc2eb3cb90fec38ea78a1b62b0d161fc071197f63a9769da1c99"
URL="https://codeload.github.com/h5p/h5p-math-display/tar.gz/$COMMIT"

here="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
target="$here/assets/h5p/bundled-libraries/H5P.MathDisplay-1.0"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

check() { # <what> <expected> <actual>
  [ "$2" = "$3" ] || { echo "SHA-256 mismatch for $1: expected $2, got $3" >&2; exit 1; }
}

curl -fsSL "$URL" -o "$tmp/source.tgz"
check "the source" "$SOURCE_SHA256" \
  "$(node -e 'process.stdout.write(crypto.createHash("sha256").update(fs.readFileSync(0)).digest("hex"))' <"$tmp/source.tgz")"

mkdir "$tmp/src"
tar -xzf "$tmp/source.tgz" -C "$tmp/src" --strip-components 1
(
  cd "$tmp/src"
  npm ci --ignore-scripts --no-audit --no-fund
  npm run build
)

out="$tmp/out"
mkdir "$out"
cp "$tmp/src/library.json" "$tmp/src/h5p-math-display.css" "$out/"
cp "$tmp/src/LICENSE" "$out/LICENSE.txt"
cp -R "$tmp/src/dist" "$out/dist"
rm "$out/dist/sre/require.mjs" "$out/dist/sre/require.d.mts"
cp "$tmp/src/node_modules/mathjax/LICENSE" "$out/dist/mathjax.LICENSE.txt"
# A checkout on Windows may have CRLF line ends.
tr -d '\r' <"$here/scripts/mathdisplay-licenses.txt" >"$out/dist/mathjax-parts.LICENSES.txt"

# Hash of the list "<sha256>  <path>", sorted by path.
check "the built library" "$RESULT_SHA256" "$(cd "$out" && node -e '
  const sha = (data) => crypto.createHash("sha256").update(data).digest("hex");
  const files = fs.readdirSync(".", { recursive: true }).filter((f) => fs.statSync(f).isFile());
  const list = files.map((f) => f.split(path.sep).join("/")).sort().map((f) => `${sha(fs.readFileSync(f))}  ${f}\n`);
  process.stdout.write(sha(list.join("")));
')"

rm -rf "$target"
mkdir -p "$(dirname "$target")"
cp -R "$out" "$target"
echo "H5P.MathDisplay $VERSION is in $target ($(du -sh "$target" | cut -f1))."
