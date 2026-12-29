#!/usr/bin/env bash
# Completes the draft release that release.yml made (Windows, Linux) with the signed macOS files of package-macos.sh.
#
#   scripts/finish-release.sh v0.3.8             # check: downloads the draft, builds latest.json and SHA256SUMS.txt
#   scripts/finish-release.sh v0.3.8 --publish   # the same, then uploads and makes the release public
#
# Needs gh (signed in). Without --publish nothing on GitHub changes.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
die() { echo "error: $*" >&2; exit 1; }
TAG=${1:?usage: finish-release.sh <tag> [--publish]}
case "${2:-}" in "") PUBLISH=0 ;; --publish) PUBLISH=1 ;; *) die "unknown argument: $2" ;; esac
VERSION=${TAG#v}
REPO=$(gh repo view --json nameWithOwner --jq .nameWithOwner)
MAC=target/release-macos/$VERSION
DIR=target/release-files/$VERSION

info() { sed -n "s/^$1=//p" "$MAC/build-info.txt"; }
[ -f "$MAC/build-info.txt" ] || die "no macOS build in $MAC (run scripts/package-macos.sh --tag $TAG)"
[ "$(info tag)" = "$TAG" ] || die "the macOS build is a test build, not one for $TAG"
[ "$(info notarized)" = 1 ] || die "the macOS build is not notarised"
[ "$(info commit)" = "$(git rev-parse "refs/tags/$TAG^{commit}")" ] || die "the macOS build is from another commit than $TAG"
[ "$(gh release view "$TAG" --json isDraft --jq .isDraft)" = true ] || die "$TAG is not a draft release"

rm -rf "$DIR"
mkdir -p "$DIR"
gh release download "$TAG" --dir "$DIR"
cp "$MAC"/H5P.Studio* "$DIR/"
for f in "$DIR"/*.sig; do node scripts/verify-updater-signature.mjs "${f%.sig}" "$VERSION"; done
python3 scripts/release-manifest.py "$DIR" "$TAG" "$REPO"

if [ "$PUBLISH" = 0 ]; then
  echo "Checked, nothing uploaded. Publish with: scripts/finish-release.sh $TAG --publish"
  exit 0
fi
gh release upload "$TAG" "$MAC"/H5P.Studio* "$DIR/latest.json" "$DIR/SHA256SUMS.txt" --clobber
gh release edit "$TAG" --draft=false --latest
