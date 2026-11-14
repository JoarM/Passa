// swift-tools-version:5.9
// The Swift bindings for passa_ffi, used by the macOS and iOS apps.
// Build them first with scripts/build-apple.sh.

import PackageDescription

let package = Package(
    name: "PassaCore",
    // Must match the deployment targets in scripts/build-apple.sh.
    platforms: [.macOS(.v13), .iOS(.v16)],
    products: [
        .library(name: "PassaCore", targets: ["PassaCore"]),
    ],
    targets: [
        // The Rust static library and its C header, for each platform.
        .binaryTarget(name: "PassaFFI", path: "generated/PassaFFI.xcframework"),
        // The generated Swift bindings (Sources/PassaCore/generated).
        .target(name: "PassaCore", dependencies: ["PassaFFI"]),
        .testTarget(name: "PassaCoreTests", dependencies: ["PassaCore"]),
    ],
    // The generated code isn't written for Swift 6's strict concurrency
    // checking yet.
    swiftLanguageVersions: [.v5]
)
