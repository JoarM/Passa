#!/usr/bin/env bash
# Builds passa_ffi for Apple platforms and generates the Swift bindings
# (roadmap.md, Milestone 6). Runs on macOS with Xcode. Writes into
# platforms/apple/PassaCore/:
#
#   generated/PassaFFI.xcframework           the static library for each
#                                            platform, with the C header
#   Sources/PassaCore/generated/PassaCore.swift   the Swift bindings
#   generated/passa-cli-path.txt             the passa-cli binary the tests
#                                            run as a peer
#
# Generated files are never committed (architecture.md §7). Run this again
# after any change to the Rust code.
#
# Usage: scripts/build-apple.sh [--release] [--platform <platform>]...
#   --release    optimized build (for apps)
#   --platform   macos, ios or ios-sim; repeatable. Default: all three.
#                Each one is built for both of its architectures (arm64
#                and x86_64), except iOS devices, which are arm64 only.
set -euo pipefail

release=false
platforms=()
while [ $# -gt 0 ]; do
    case "$1" in
        --release) release=true ;;
        --platform) platforms+=("$2"); shift ;;
        -h|--help) sed -n '2,23p' "$0"; exit 0 ;;
        *) echo "unknown option: $1" >&2; exit 2 ;;
    esac
    shift
done
[ ${#platforms[@]} -eq 0 ] && platforms=(macos ios ios-sim)

if [ "$(uname -s)" != Darwin ]; then
    echo "Apple builds need macOS with Xcode." >&2
    exit 1
fi

root="$(cd "$(dirname "$0")/.." && pwd)"
package="$root/platforms/apple/PassaCore"
out="$package/generated"
swift_out="$package/Sources/PassaCore/generated"
cd "$root"

profile_flag=()
profile_dir=debug
if $release; then
    profile_flag=(--release)
    profile_dir=release
fi

# Must match `platforms` in platforms/apple/PassaCore/Package.swift.
export MACOSX_DEPLOYMENT_TARGET=13.0
export IPHONEOS_DEPLOYMENT_TARGET=16.0

rm -rf "$out" "$swift_out"
mkdir -p "$out/headers" "$swift_out"

# 1. The host library and passa-cli. The bindings are generated from the
#    host library; the metadata is the same for every target.
cargo build -p passa-ffi -p passa-cli --locked ${profile_flag[@]+"${profile_flag[@]}"}
cargo run -q -p passa-ffi --features cli --bin uniffi-bindgen --locked -- \
    generate --library "target/$profile_dir/libpassa_ffi.dylib" \
    --language swift --out-dir "$out/swift" --no-format
mv "$out/swift/PassaCore.swift" "$swift_out/"
mv "$out/swift/PassaFFI.h" "$out/headers/"
# An XCFramework's headers need the module map under this exact name.
mv "$out/swift/PassaFFI.modulemap" "$out/headers/module.modulemap"
rm -rf "$out/swift"
printf '%s\n' "$root/target/$profile_dir/passa-cli" > "$out/passa-cli-path.txt"

# 2. A static library for each platform. Platforms with two architectures
#    get one "fat" library made with lipo.
build_platform() {
    local name="$1"; shift
    local libs=()
    for target in "$@"; do
        rustup target add "$target"
        cargo build -p passa-ffi --lib --locked --target "$target" ${profile_flag[@]+"${profile_flag[@]}"}
        libs+=("target/$target/$profile_dir/libpassa_ffi.a")
    done
    mkdir -p "$out/$name"
    lipo -create "${libs[@]}" -output "$out/$name/libpassa_ffi.a"
}

xcframework_args=()
for platform in "${platforms[@]}"; do
    case "$platform" in
        macos) build_platform macos aarch64-apple-darwin x86_64-apple-darwin ;;
        ios) build_platform ios aarch64-apple-ios ;;
        ios-sim) build_platform ios-sim aarch64-apple-ios-sim x86_64-apple-ios ;;
        *) echo "unknown platform: $platform" >&2; exit 2 ;;
    esac
    xcframework_args+=(-library "$out/$platform/libpassa_ffi.a" -headers "$out/headers")
done

xcodebuild -create-xcframework "${xcframework_args[@]}" -output "$out/PassaFFI.xcframework"
for platform in "${platforms[@]}"; do rm -rf "${out:?}/$platform"; done
rm -rf "$out/headers"

echo "Swift bindings and PassaFFI.xcframework written to $out"
