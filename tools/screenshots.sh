#!/bin/sh
# Capture the app with fixture data. No hardware or update server is involved.
set -eu
cd "$(dirname "$0")/.."
. tools/swift-env.sh
tools/build-native.sh
(cd mac && swift build $SWIFT_FLAGS --product FirmobScreens)
bin=$(cd mac && swift build $SWIFT_FLAGS --show-bin-path)
out=${1:-mac/build/screens}
mkdir -p "$out" mac/build
work=$(mktemp -d mac/build/screens.XXXXXX)
trap 'rm -rf "$work"' EXIT
app=$work/FirmobScreens.app/Contents
mkdir -p "$app/MacOS" "$app/Resources/devices"
cp "$bin/FirmobScreens" "$app/MacOS/FirmobScreens"
cp plugins/creative-xf1/image.png "$app/Resources/devices/creative-xf1.png"
cp mac/Firmob.icns "$app/Resources/"
plutil -create xml1 "$app/Info.plist"
plutil -insert CFBundleIdentifier -string com.quentez.firmob.screens "$app/Info.plist"
plutil -insert CFBundleExecutable -string FirmobScreens "$app/Info.plist"
plutil -insert CFBundleIconFile -string Firmob "$app/Info.plist"
plutil -insert CFBundleName -string Firmob "$app/Info.plist"
plutil -insert CFBundlePackageType -string APPL "$app/Info.plist"
plutil -insert NSPrincipalClass -string NSApplication "$app/Info.plist"
FIRMOB_SCREENSHOTS="$(cd "$out" && pwd)" DYLD_FRAMEWORK_PATH="$bin" "$app/MacOS/FirmobScreens"
