// swift-tools-version:5.9
// The app logic shared by Passa's macOS and iOS apps: the model fed by the
// core's events, the wording, formatting and the Keychain secret store.
// The SwiftUI apps (platforms/apple/project.yml) are thin views on top.
//
// Build the core first with scripts/build-apple.sh.

import PackageDescription

let package = Package(
    name: "PassaKit",
    // Must match PassaCore and the apps.
    platforms: [.macOS(.v13), .iOS(.v16)],
    products: [
        .library(name: "PassaKit", targets: ["PassaKit"]),
    ],
    dependencies: [
        .package(path: "../PassaCore"),
    ],
    targets: [
        .target(name: "PassaKit", dependencies: [.product(name: "PassaCore", package: "PassaCore")]),
        .testTarget(name: "PassaKitTests", dependencies: ["PassaKit"]),
    ],
    // Like PassaCore: the generated bindings aren't written for Swift 6's
    // strict concurrency checking yet.
    swiftLanguageVersions: [.v5]
)
