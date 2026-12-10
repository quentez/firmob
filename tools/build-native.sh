#!/bin/sh
# Builds the Rust half: the engine the app links, and firmob-flash.
# --demo adds a pretend device (plugins/demo). Never ship that.
set -eu
cd "$(dirname "$0")/.."
features=; [ "${1:-}" = --demo ] && features="--features firmob-core/demo,firmob-flash/demo"
export MACOSX_DEPLOYMENT_TARGET=14.0 CARGO_TARGET_DIR="$PWD/.toolchain/native-target"
[ -f .toolchain/env.sh ] && . .toolchain/env.sh
(cd native && cargo build --locked --release -p firmob-core -p firmob-flash $features)
built=$CARGO_TARGET_DIR/release

rm -rf app/flash-bin; mkdir -p app/flash-bin
install -m 755 "$built/firmob-flash" app/flash-bin/

stage=$(mktemp -d)
framework=$stage/macos-arm64/FirmobCore.framework
mkdir -p "$framework/Versions/A/Resources"
cp "$built/libfirmob_core.dylib" "$framework/Versions/A/FirmobCore"
install_name_tool -id @rpath/FirmobCore.framework/Versions/A/FirmobCore "$framework/Versions/A/FirmobCore"
cat > "$framework/Versions/A/Resources/Info.plist" <<'P'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>com.quentez.firmob.core</string>
<key>CFBundleName</key><string>FirmobCore</string>
<key>CFBundleExecutable</key><string>FirmobCore</string>
<key>CFBundlePackageType</key><string>FMWK</string>
<key>CFBundleShortVersionString</key><string>0.1.0</string>
<key>CFBundleVersion</key><string>1</string>
<key>LSMinimumSystemVersion</key><string>14.0</string>
</dict></plist>
P
ln -s A "$framework/Versions/Current"
ln -s Versions/Current/FirmobCore "$framework/FirmobCore"
ln -s Versions/Current/Resources "$framework/Resources"
codesign --force --sign - "$framework"
cat > "$stage/Info.plist" <<'P'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>AvailableLibraries</key><array><dict>
<key>LibraryIdentifier</key><string>macos-arm64</string>
<key>LibraryPath</key><string>FirmobCore.framework</string>
<key>SupportedArchitectures</key><array><string>arm64</string></array>
<key>SupportedPlatform</key><string>macos</string>
</dict></array>
<key>CFBundlePackageType</key><string>XFWK</string>
<key>XCFrameworkFormatVersion</key><string>1.0</string>
</dict></plist>
P
mkdir -p app/modules/apple
rm -rf app/modules/apple/FirmobCore.xcframework
mv "$stage" app/modules/apple/FirmobCore.xcframework
chmod 755 app/modules/apple/FirmobCore.xcframework
