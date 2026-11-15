#!/usr/bin/env bash
# Builds Passa for macOS (roadmap.md, Milestone 8). Runs on macOS with Xcode
# and XcodeGen (`brew install xcodegen`).
#
#   1. scripts/build-apple.sh for macOS: the core library and Swift bindings
#   2. XcodeGen: platforms/apple/Passa.xcodeproj from project.yml
#   3. xcodebuild: Passa.app, for Apple silicon and Intel
#
# The app lands in target/xcode/Build/Products/<Debug|Release>/Passa.app,
# signed to run locally (no Apple Developer ID yet, Milestone 12).
#
# Usage: scripts/build-macos-app.sh [--release] [--skip-core]
#   --release     optimized build
#   --skip-core   reuse the library from an earlier build-apple.sh run
set -euo pipefail

release=false
skip_core=false
while [ $# -gt 0 ]; do
    case "$1" in
        --release) release=true ;;
        --skip-core) skip_core=true ;;
        -h|--help) sed -n '2,16p' "$0"; exit 0 ;;
        *) echo "unknown option: $1" >&2; exit 2 ;;
    esac
    shift
done

if [ "$(uname -s)" != Darwin ]; then
    echo "The macOS app needs macOS with Xcode." >&2
    exit 1
fi
if ! command -v xcodegen >/dev/null; then
    echo "XcodeGen is missing: brew install xcodegen" >&2
    exit 1
fi

root="$(cd "$(dirname "$0")/.." && pwd)"
configuration=Debug
core_flags=(--platform macos)
if $release; then
    configuration=Release
    core_flags+=(--release)
fi

if ! $skip_core; then
    "$root/scripts/build-apple.sh" "${core_flags[@]}"
fi

cd "$root/platforms/apple"
xcodegen generate --quiet
xcodebuild \
    -project Passa.xcodeproj \
    -scheme Passa-macOS \
    -configuration "$configuration" \
    -destination 'generic/platform=macOS' \
    -derivedDataPath "$root/target/xcode" \
    build

echo "Passa.app written to $root/target/xcode/Build/Products/$configuration/Passa.app"
