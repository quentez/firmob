#!/bin/sh
# Builds a release in dist/release/<version>: Firmob.app zipped, and appcast.xml, the feed that
# installed copies check when they launch. Also leaves the app in dist/Firmob.app.
#
#   tools/release.sh 0.2.0             builds it
#   tools/release.sh 0.2.0 --publish   and puts it on GitHub, which offers it to everyone
#
# Needs .secrets/sparkle-private-key. Installed copies refuse an update it didn't sign, so keep a backup.
set -eu
cd "$(dirname "$0")/.."
version=${1:?usage: tools/release.sh <version> [--publish]}
[ -f .toolchain/env.sh ] && . .toolchain/env.sh
[ -f .secrets/sparkle-private-key ] || { echo "Missing .secrets/sparkle-private-key" >&2; exit 1; }
if [ "${2:-}" = --publish ] && [ -n "$(git status --porcelain)" ]; then
  echo "Commit your changes first" >&2; exit 1
fi

tools/build-native.sh
# Sparkle compares build numbers: the commit count only grows.
export EXACT_VERSION=$version EXACT_BUILD_NUMBER=${BUILD:-$(git rev-list --count HEAD)}
(cd app && bun exact.mjs mac --distribution --unsigned)

built=$(find app/target/clients -maxdepth 8 -type d -path '*production/unsigned/Firmob.app')
rm -rf dist/Firmob.app; mkdir -p dist; ditto "$built" dist/Firmob.app
codesign --verify --deep --strict dist/Firmob.app
test -x dist/Firmob.app/Contents/Helpers/firmob/firmob-flash

out=dist/release/$version
rm -rf "$out"; mkdir -p "$out"
ditto -c -k --sequesterRsrc --keepParent dist/Firmob.app "$out/Firmob-$version.zip"
sparkle=$(find app/.exact/swift-packages -path '*/Sparkle/bin/generate_appcast' | head -1)
"$sparkle" --ed-key-file .secrets/sparkle-private-key \
  --download-url-prefix "${FEED:-https://github.com/quentez/firmob/releases/download/v$version}/" "$out"

if [ "${2:-}" = --publish ]; then
  git push
  gh release create "v$version" "$out/Firmob-$version.zip" "$out/appcast.xml" --title "Firmob $version" --generate-notes
fi
