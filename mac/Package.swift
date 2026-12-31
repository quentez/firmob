// swift-tools-version: 6.0
// Firmob's Mac app: SwiftUI screens over the Rust engine in ../native. tools/build-app.sh builds
// the engine, then this, and assembles Firmob.app.
import PackageDescription
import Foundation

/// Where tools/build-native.sh leaves libfirmob_core.a.
let rust = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
    .appendingPathComponent("../.toolchain/native-target/release").standardized.path

let package = Package(
    name: "Firmob",
    platforms: [.macOS(.v14)],
    dependencies: [
        .package(url: "https://github.com/sparkle-project/Sparkle", exact: "2.10.1"),
    ],
    targets: [
        // The Rust engine's C interface (native/core/src/ffi.rs).
        .target(
            name: "CFirmob",
            linkerSettings: [
                // By path: a libfirmob_core.dylib beside it would otherwise win, and not ship.
                .unsafeFlags([rust + "/libfirmob_core.a"]),
                .linkedLibrary("iconv"),
                .linkedFramework("CoreFoundation"),
                .linkedFramework("IOKit"),
                .linkedFramework("Security"),
            ]
        ),
        .target(
            name: "FirmobKit",
            dependencies: ["CFirmob", .product(name: "Sparkle", package: "Sparkle")]
        ),
        .executableTarget(
            name: "Firmob",
            dependencies: ["FirmobKit"],
            linkerSettings: [.unsafeFlags(["-Xlinker", "-rpath", "-Xlinker", "@executable_path/../Frameworks"])]
        ),
        .executableTarget(name: "FirmobScreens", dependencies: ["FirmobKit"]),
        .testTarget(name: "FirmobKitTests", dependencies: ["FirmobKit"]),
    ]
)
