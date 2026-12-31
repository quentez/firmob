#!/bin/sh
# Builds Firmob.app in mac/build: the Rust half (tools/build-native.sh), then the SwiftUI app
# (mac/), with firmob-flash, the device photos and Sparkle inside. Signed for this Mac only;
# tools/release.sh signs for everyone.
#
#   tools/build-app.sh             a debug build, in seconds
#   tools/build-app.sh --release   optimized
#   tools/build-app.sh --demo      with a pretend device in the real engine (plugins/demo); never ship it
#
# VERSION gives the version. The build number is the commit count, which only grows: Sparkle
# compares it to decide what is newer.
set -eu
cd "$(dirname "$0")/.."
config=debug demo=
for arg in "$@"; do
  case $arg in --release) config=release ;; --demo) demo=--demo ;; *) echo "unknown: $arg" >&2; exit 1 ;; esac
done
. tools/swift-env.sh
tools/build-native.sh $demo

(cd mac && swift build $SWIFT_FLAGS -c $config --product Firmob)
bin=$(cd mac && swift build $SWIFT_FLAGS -c $config --show-bin-path)
version=$(tr -d '[:space:]' < VERSION)
build=${BUILD:-$(git rev-list --count HEAD)}

app=mac/build/Firmob.app
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Frameworks" "$app/Contents/Helpers/firmob" "$app/Contents/Resources/devices"
cp "$bin/Firmob" "$app/Contents/MacOS/"
ditto "$bin/Sparkle.framework" "$app/Contents/Frameworks/Sparkle.framework"
install -m 755 .toolchain/native-target/release/firmob-flash "$app/Contents/Helpers/firmob/"
for photo in plugins/*/image.png; do
  id=$(basename "$(dirname "$photo")")
  cp "$photo" "$app/Contents/Resources/devices/$id.png"
done
sed -e "s/@VERSION@/$version/" -e "s/@BUILD@/$build/" mac/Info.plist > "$app/Contents/Info.plist"
tools/build-icon.sh "$app/Contents"
plutil -lint -s "$app/Contents/Info.plist"
codesign --force --deep --sign - "$app"
echo "Built $app ($version, build $build)"
