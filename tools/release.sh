#!/bin/sh
# Builds a release in dist/release/<version>: Firmob.app zipped, and appcast.xml, the feed that
# installed copies check when they launch. Also leaves the app in dist/Firmob.app.
#
#   tools/release.sh 0.2.0            for this Mac: signed for it only
#   tools/release.sh 0.2.0 --signed   for everyone: signed with a Developer ID, notarized, with a
#                                     disk image. GitHub runs this for release-stable.
#
# --signed needs a "Developer ID Application" certificate in the keychain and notarytool
# credentials saved as "firmob-notary" (.github/workflows/build.yml sets both up).
# Needs .secrets/sparkle-private-key. Installed copies refuse an update it didn't sign, so keep a backup.
set -eu
cd "$(dirname "$0")/.."
version=${1:?usage: tools/release.sh <version> [--signed]}
[ -f .secrets/sparkle-private-key ] || { echo "Missing .secrets/sparkle-private-key" >&2; exit 1; }
[ "$(tr -d '[:space:]' < VERSION)" = "$version" ] || { echo "VERSION says $(cat VERSION), not $version" >&2; exit 1; }

tools/build-app.sh --release
out=dist/release/$version
rm -rf dist/Firmob.app "$out"; mkdir -p "$out"
ditto mac/build/Firmob.app dist/Firmob.app
app=dist/Firmob.app

if [ "${2:-}" = --signed ]; then
  identity=$(security find-identity -v -p codesigning | sed -n 's/.*"\(Developer ID Application: .*\)"/\1/p' | head -1)
  [ -n "$identity" ] || { echo "No Developer ID Application certificate in the keychain" >&2; exit 1; }
  sign() { codesign --force --timestamp --options runtime --sign "$identity" "$@"; }
  # Inside out, as Sparkle's documentation says: its helpers, the framework, ours, then the app.
  sparkle=$app/Contents/Frameworks/Sparkle.framework/Versions/B
  sign "$sparkle/XPCServices/Installer.xpc"
  sign --preserve-metadata=entitlements "$sparkle/XPCServices/Downloader.xpc"
  sign "$sparkle/Autoupdate" "$sparkle/Updater.app"
  sign "$app/Contents/Frameworks/Sparkle.framework"
  sign "$app/Contents/Helpers/firmob/firmob-flash"
  sign "$app"
  codesign --verify --deep --strict "$app"

  dmg=$out/Firmob-$version.dmg stage=$(mktemp -d)
  ditto "$app" "$stage/Firmob.app"
  ln -s /Applications "$stage/Applications"
  hdiutil create -quiet -volname Firmob -srcfolder "$stage" -format UDZO "$dmg"
  sign "$dmg"
  xcrun notarytool submit "$dmg" --keychain-profile firmob-notary --wait
  xcrun stapler staple "$dmg"
  xcrun stapler staple "$app" # The update zip carries its own ticket too.
  xcrun stapler validate "$app"
fi
codesign --verify --deep --strict "$app"
test -x "$app/Contents/Helpers/firmob/firmob-flash"

feed=$(mktemp -d) # The zip alone: generate_appcast would list the disk image too.
ditto -c -k --sequesterRsrc --keepParent "$app" "$feed/Firmob-$version.zip"
mac/.build/artifacts/sparkle/Sparkle/bin/generate_appcast --ed-key-file .secrets/sparkle-private-key \
  --download-url-prefix "${FEED:-https://github.com/quentez/firmob/releases/download/v$version}/" "$feed"
mv "$feed"/* "$out"
echo "Released $out"
