#!/bin/sh
# Install the layered icon and its fallback before signing the app.
set -eu
contents=${1:?usage: tools/build-icon.sh <app>/Contents}
plist="$contents/Info.plist"

# The Swift build can use the Command Line Tools even with Xcode installed.
DEVELOPER_DIR=${DEVELOPER_DIR:-$(xcode-select -p)}
case $DEVELOPER_DIR in
  */CommandLineTools) DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer ;;
  *.app) DEVELOPER_DIR=$DEVELOPER_DIR/Contents/Developer ;;
esac
export DEVELOPER_DIR
if [ ! -d "$DEVELOPER_DIR/../Applications/Icon Composer.app" ]; then
  cp mac/Firmob.icns "$contents/Resources/"
  plutil -insert CFBundleIconFile -string Firmob "$plist"
  exit 0
fi

# Rendering all the appearances takes several seconds. Reuse them between builds.
out=mac/build/icon
if [ ! -s "$out/Assets.car" ] || [ ! -s "$out/Firmob.icns" ] || [ ! -s "$out/Info.plist" ] ||
   [ -n "$(find mac/Firmob.icon mac/Info.plist "$0" "$DEVELOPER_DIR/usr/bin/actool" -newer "$out/Info.plist")" ]; then
  mkdir -p "$out"
  xcrun actool mac/Firmob.icon --compile "$out" --platform macosx --target-device mac \
    --minimum-deployment-target "$(plutil -extract LSMinimumSystemVersion raw "$plist")" \
    --app-icon Firmob --output-partial-info-plist "$out/partial.plist" \
    --output-format human-readable-text --warnings --notices
  mv "$out/partial.plist" "$out/Info.plist"
fi
cp "$out/Assets.car" "$out/Firmob.icns" "$contents/Resources/"
/usr/libexec/PlistBuddy -c "Merge $out/Info.plist" "$plist"
