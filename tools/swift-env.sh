# Sourced by the scripts that run SwiftPM. Without Xcode, only the Command Line Tools:
# - SwiftPM's default build system rebuilds everything at random there, so use the native one.
# - Swift Testing is in a folder SwiftPM doesn't search.
[ -f .toolchain/env.sh ] && . .toolchain/env.sh
SWIFT_FLAGS="--build-system native"
SWIFT_TEST_FLAGS=
developer=$(xcode-select -p 2>/dev/null || true)
developer=${DEVELOPER_DIR:-$developer}
case $developer in
  */CommandLineTools)
    f=$developer/Library/Developer/Frameworks l=$developer/Library/Developer/usr/lib
    SWIFT_TEST_FLAGS="-Xswiftc -F -Xswiftc $f -Xlinker -F -Xlinker $f -Xlinker -rpath -Xlinker $f -Xlinker -rpath -Xlinker $l" ;;
esac
