#!/bin/sh
# Builds a release in dist/release/<version>: Firmob.app zipped, and appcast.xml, the feed that
# installed copies check when they launch. Also leaves the app in dist/Firmob.app.
#
#   tools/release.sh 0.2.0            for this Mac
#   tools/release.sh 0.2.0 --signed   for everyone: signed with a Developer ID, notarized, with a
#                                     disk image. GitHub runs this for each version tag.
#
# Needs .secrets/sparkle-private-key. Installed copies refuse an update it didn't sign, so keep a backup.
set -eu
cd "$(dirname "$0")/.."
version=${1:?usage: tools/release.sh <version> [--signed]}
[ -f .toolchain/env.sh ] && . .toolchain/env.sh
[ -f .secrets/sparkle-private-key ] || { echo "Missing .secrets/sparkle-private-key" >&2; exit 1; }

tools/build-native.sh
# Sparkle compares build numbers: the commit count only grows.
export EXACT_VERSION=$version EXACT_BUILD_NUMBER=${BUILD:-$(git rev-list --count HEAD)}
out=dist/release/$version
rm -rf dist/Firmob.app "$out"; mkdir -p "$out"

if [ "${2:-}" = --signed ]; then
  # `release` signs, notarizes and staples. An app's exact.mjs lacks that verb, so it's Exact's own.
  app=$PWD/app
  (cd app && bun exact.mjs --help > /dev/null && cd ../.toolchain/exact && EXACT_APP_DIR=$app bun scripts/exact.mjs release "$app")
  built=$(find app/target/dist -maxdepth 2 -type d -name Firmob.app)
  cp "$(dirname "$built")/Firmob.dmg" "$out/Firmob-$version.dmg"
  xcrun stapler validate "$built"
else
  (cd app && bun exact.mjs mac --distribution --unsigned)
  built=$(find app/target/clients -maxdepth 8 -type d -path '*production/unsigned/Firmob.app')
fi
ditto "$built" dist/Firmob.app
codesign --verify --deep --strict dist/Firmob.app
test -x dist/Firmob.app/Contents/Helpers/firmob/firmob-flash

feed=$(mktemp -d) # The zip alone: generate_appcast would list the disk image too.
ditto -c -k --sequesterRsrc --keepParent dist/Firmob.app "$feed/Firmob-$version.zip"
sparkle=$(find app/.exact/swift-packages -path '*/Sparkle/bin/generate_appcast' | head -1)
"$sparkle" --ed-key-file .secrets/sparkle-private-key \
  --download-url-prefix "${FEED:-https://github.com/quentez/firmob/releases/download/v$version}/" "$feed"
mv "$feed"/* "$out"
