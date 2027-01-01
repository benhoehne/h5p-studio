#!/usr/bin/env bash
# Builds the universal macOS app on this Mac, signs it with the Developer ID (hardened runtime, no entitlements),
# notarises and staples it, and makes the release files:
#
#   target/release-macos/<version>/H5P.Studio_<version>_universal.dmg
#   target/release-macos/<version>/H5P.Studio.app.tar.gz and .sig   (in-app updater)
#   target/release-macos/<version>/build-info.txt                   (commit, checked by finish-release.sh)
#
#   scripts/package-macos.sh --tag v0.3.8     # release build: the tag must be HEAD and match the app version
#   scripts/package-macos.sh                  # test build of a clean checkout
#   options: --no-notarize    sign only, no upload to Apple (finish-release.sh refuses such a build)
#            --keep-assets    use assets/h5p as it is instead of fetching the pinned versions (test builds only)
#
# Environment (names and paths only, never the secrets themselves):
#   APPLE_SIGNING_IDENTITY   default: the first "Developer ID Application" identity in the keychain
#   APPLE_NOTARY_PROFILE     keychain profile for notarytool, default: developer-id-notary
#   UPDATER_KEY_FILE         private updater key, default: ~/.tauri/h5p-studio.key
#
# The updater archive is made from the stapled app: an app installed by an update has to carry the ticket too.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
ROOT=$PWD
die() { echo "error: $*" >&2; exit 1; }

TAG="" NOTARIZE=1 FETCH=1
while [ $# -gt 0 ]; do
  case "$1" in
    --tag) TAG=${2:?--tag needs a value}; shift ;;
    --no-notarize) NOTARIZE=0 ;;
    --keep-assets) FETCH=0 ;;
    -h | --help) sed -n '2,/^set -euo/p' "${BASH_SOURCE[0]}" | sed '$d; s/^# \{0,1\}//'; exit 0 ;;
    *) die "unknown argument: $1" ;;
  esac
  shift
done

RUST=1.87.0 # same as .github/workflows
TARGET=universal-apple-darwin
CONF=crates/app-tauri/tauri.conf.json
VERSION=$(node -p "require('./$CONF').version")
IDENTITY=${APPLE_SIGNING_IDENTITY:-$(security find-identity -v -p codesigning | sed -n 's/.*"\(Developer ID Application:[^"]*\)".*/\1/p' | head -n1)}
PROFILE=${APPLE_NOTARY_PROFILE:-developer-id-notary}
KEY=${UPDATER_KEY_FILE:-$HOME/.tauri/h5p-studio.key}

# Everything that can fail cheaply is checked before the build.
[ -z "$(git status --porcelain)" ] || die "the checkout has uncommitted changes"
if [ -n "$TAG" ]; then
  [ "$TAG" = "v$VERSION" ] || die "tag $TAG does not match app version $VERSION"
  [ "$(git rev-parse -q --verify "refs/tags/$TAG^{commit}")" = "$(git rev-parse HEAD)" ] || die "$TAG is not HEAD"
  [ "$FETCH" = 1 ] || die "--keep-assets is for test builds, not for a tag"
fi
[ -n "$IDENTITY" ] || die "no Developer ID Application identity in the keychain"
[ -f "$KEY" ] || die "updater key not found: $KEY"
if [ "$NOTARIZE" = 1 ]; then
  xcrun notarytool history --keychain-profile "$PROFILE" >/dev/null 2>&1 ||
    die "notary profile '$PROFILE' is missing or Apple refuses it (run: xcrun notarytool history --keychain-profile $PROFILE)"
fi

if [ "$FETCH" = 1 ]; then
  ./scripts/fetch-h5p-core.sh
  ./scripts/fetch-mathjax.sh
  ./scripts/fetch-mathdisplay.sh
fi
for f in core/js/h5p.js editor/scripts/h5peditor.js mathjax/MathJax.js bundled-libraries/H5P.MathDisplay-1.0/library.json; do
  [ -f "assets/h5p/$f" ] || die "missing assets/h5p/$f"
done

export RUSTUP_TOOLCHAIN=$RUST
rustup target add --toolchain "$RUST" aarch64-apple-darwin x86_64-apple-darwin
npm --prefix ui ci
TAURI=$ROOT/ui/node_modules/.bin/tauri

APP="${CARGO_TARGET_DIR:-$ROOT/target}/$TARGET/release/bundle/macos/H5P Studio.app"
OUT=$ROOT/target/release-macos/$VERSION
rm -rf "$APP" "$OUT"
mkdir -p "$OUT"
# Tauri would archive the app before it is notarised, so its own updater archive is off.
(cd crates/app-tauri && "$TAURI" build --target "$TARGET" --bundles app --no-sign \
  --config '{"bundle":{"createUpdaterArtifacts":false}}')
[ "$(lipo -archs "$APP/Contents/MacOS/h5p-studio-app" | xargs -n1 | sort | xargs)" = "arm64 x86_64" ] || die "not a universal app"

WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT

notarize() { # <file to submit>
  xcrun notarytool submit "$1" --keychain-profile "$PROFILE" --wait | tee "$WORK/notary.txt"
  grep -q 'status: Accepted' "$WORK/notary.txt" || die "Apple did not accept $(basename "$1") (see: xcrun notarytool log <id>)"
}

codesign --force --options runtime --timestamp --sign "$IDENTITY" "$APP"
codesign --verify --deep --strict "$APP"
if [ "$NOTARIZE" = 1 ]; then
  ditto -c -k --keepParent "$APP" "$WORK/app.zip"
  notarize "$WORK/app.zip"
  xcrun stapler staple "$APP"
fi

ARCHIVE=$OUT/H5P.Studio.app.tar.gz
COPYFILE_DISABLE=1 tar --no-xattrs --no-mac-metadata -C "$(dirname "$APP")" -czf "$ARCHIVE" "$(basename "$APP")"
# --app-version puts the version into the signed comment, as `tauri build` does.
TAURI_SIGNING_PRIVATE_KEY_PASSWORD="${TAURI_SIGNING_PRIVATE_KEY_PASSWORD:-}" \
  "$TAURI" signer sign -f "$KEY" --app-version "$VERSION" "$ARCHIVE" >/dev/null
node scripts/verify-updater-signature.mjs "$ARCHIVE" "$VERSION"

DMG=$OUT/H5P.Studio_${VERSION}_universal.dmg
mkdir "$WORK/dmg"
ditto "$APP" "$WORK/dmg/H5P Studio.app"
ln -s /Applications "$WORK/dmg/Applications"
hdiutil create -quiet -volname "H5P Studio" -srcfolder "$WORK/dmg" -fs HFS+ -format UDZO "$DMG"
codesign --timestamp --sign "$IDENTITY" "$DMG"

# Check what users get: the app out of the updater archive, not the one in the build folder.
mkdir "$WORK/unpacked"
tar -xzf "$ARCHIVE" -C "$WORK/unpacked"
codesign --verify --deep --strict "$WORK/unpacked/H5P Studio.app"
scripts/check-notices.sh "$WORK/unpacked/H5P Studio.app"
if [ "$NOTARIZE" = 1 ]; then
  notarize "$DMG"
  xcrun stapler staple "$DMG"
  xcrun stapler validate "$WORK/unpacked/H5P Studio.app"
  spctl -a -vv -t exec "$WORK/unpacked/H5P Studio.app"
  spctl -a -vv -t open --context context:primary-signature "$DMG"
fi

printf 'version=%s\ncommit=%s\ntag=%s\nnotarized=%s\n' "$VERSION" "$(git rev-parse HEAD)" "$TAG" "$NOTARIZE" >"$OUT/build-info.txt"
echo
echo "Done: $OUT"
ls -lh "$OUT"
