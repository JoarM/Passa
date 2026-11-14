#!/usr/bin/env bash
# Builds passa_ffi for Android and generates the Kotlin bindings
# (roadmap.md, Milestone 6). Writes into platforms/android/core/generated/:
#
#   kotlin/              the Kotlin bindings (package app.passa.core)
#   jniLibs/<abi>/       libpassa_ffi.so for each Android ABI, via cargo-ndk
#   host/                the library built for this computer, which the JVM
#                        unit tests load instead of an Android device
#   passa-cli-path.txt   the passa-cli binary the unit tests run as a peer
#
# Generated files are never committed (architecture.md §7). Run this again
# after any change to the Rust code.
#
# Usage: scripts/build-android.sh [--release] [--host-only] [--abi <abi>]...
#   --release     optimized build (for apps)
#   --host-only   skip the Android libraries: enough for the unit tests
#   --abi         an Android ABI to build; repeatable. Default: arm64-v8a,
#                 armeabi-v7a and x86_64 (the emulator)
#
# Android builds need cargo-ndk (`cargo install cargo-ndk --locked`) and the
# NDK, found through ANDROID_NDK_HOME or ANDROID_HOME.
set -euo pipefail

# Must match minSdk in platforms/android/core/build.gradle.kts.
MIN_SDK=26

release=false
host_only=false
abis=()
while [ $# -gt 0 ]; do
    case "$1" in
        --release) release=true ;;
        --host-only) host_only=true ;;
        --abi) abis+=("$2"); shift ;;
        -h|--help) sed -n '2,25p' "$0"; exit 0 ;;
        *) echo "unknown option: $1" >&2; exit 2 ;;
    esac
    shift
done
[ ${#abis[@]} -eq 0 ] && abis=(arm64-v8a armeabi-v7a x86_64)

root="$(cd "$(dirname "$0")/.." && pwd)"
out="$root/platforms/android/core/generated"
cd "$root"

profile_flag=()
profile_dir=debug
if $release; then
    profile_flag=(--release)
    profile_dir=release
fi

case "$(uname -s)" in
    MINGW*|MSYS*|CYGWIN*) host_lib=passa_ffi.dll; cli=passa-cli.exe ;;
    Darwin) host_lib=libpassa_ffi.dylib; cli=passa-cli ;;
    *) host_lib=libpassa_ffi.so; cli=passa-cli ;;
esac

rm -rf "$out"
mkdir -p "$out/kotlin" "$out/jniLibs" "$out/host"

# 1. The host library and passa-cli. The bindings are generated from the
#    host library; the metadata is the same for every target.
cargo build -p passa-ffi -p passa-cli --locked ${profile_flag[@]+"${profile_flag[@]}"}
cargo run -q -p passa-ffi --features cli --bin uniffi-bindgen --locked -- \
    generate --library "target/$profile_dir/$host_lib" \
    --language kotlin --out-dir "$out/kotlin" --no-format
cp "target/$profile_dir/$host_lib" "$out/host/"
cli_path="$root/target/$profile_dir/$cli"
# Git Bash paths (/c/...) mean nothing to Java on Windows.
if command -v cygpath > /dev/null; then cli_path="$(cygpath -m "$cli_path")"; fi
printf '%s\n' "$cli_path" > "$out/passa-cli-path.txt"

# 2. The Android libraries.
if ! $host_only; then
    if ! command -v cargo-ndk > /dev/null; then
        echo "cargo-ndk isn't installed: cargo install cargo-ndk --locked" >&2
        exit 1
    fi
    # Without ANDROID_NDK_HOME, use the newest NDK installed with the SDK.
    if [ -z "${ANDROID_NDK_HOME:-}" ]; then
        unset ANDROID_NDK_HOME # an empty value makes cargo-ndk fail
        sdk="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-}}"
        ndk="${ANDROID_NDK_LATEST_HOME:-}"
        if [ -z "$ndk" ] && [ -n "$sdk" ] && [ -d "$sdk/ndk" ]; then
            ndk="$(ls -d "$sdk"/ndk/*/ 2> /dev/null | sort -V | tail -n 1)"
        fi
        if [ -z "$ndk" ]; then
            echo "No Android NDK found: set ANDROID_NDK_HOME, or ANDROID_HOME with an NDK installed." >&2
            exit 1
        fi
        export ANDROID_NDK_HOME="${ndk%/}"
    fi
    echo "Using the NDK in $ANDROID_NDK_HOME"
    targets=()
    for abi in "${abis[@]}"; do
        case "$abi" in
            arm64-v8a) rustup target add aarch64-linux-android ;;
            armeabi-v7a) rustup target add armv7-linux-androideabi ;;
            x86_64) rustup target add x86_64-linux-android ;;
            x86) rustup target add i686-linux-android ;;
            *) echo "unknown ABI: $abi" >&2; exit 2 ;;
        esac
        targets+=(-t "$abi")
    done
    cargo ndk "${targets[@]}" --platform "$MIN_SDK" -o "$out/jniLibs" \
        build -p passa-ffi --locked ${profile_flag[@]+"${profile_flag[@]}"}
fi

echo "Kotlin bindings and libraries written to $out"
