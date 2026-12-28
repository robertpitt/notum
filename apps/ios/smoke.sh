#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/../.."
mkdir -p build/ios
device=
binary=build/ios/simulator-smoke
if [[ ${1:-} == --build-simulator ]]; then
    device=build-only
    binary=${2:?Provide a smoke binary destination}
    shift 2
elif [[ ${1:-} == --simulator ]]; then
    device=${2:?Provide a booted simulator UDID}
    shift 2
fi
if (( $# != 0 && $# != 2 )); then
    echo "Usage: $0 [--simulator UDID] [input.notum-project output.notum-project]" >&2
    exit 2
fi
if [[ -n ${device:-} ]]; then
    apps/ios/build.sh simulator
    derived=build/ios/Build/Intermediates/Notum.build/Release-iphonesimulator/Notum.build/DerivedSources
    xcrun --sdk iphonesimulator swiftc -target arm64-apple-ios17.0-simulator \
        -sdk "$(xcrun --sdk iphonesimulator --show-sdk-path)" -import-objc-header apps/ios/Notum/Bridge.h \
        apps/ios/Notum/{Project,Compiler,Documents,Reader}.swift "$derived/SharedUI.swift" \
        apps/ios/{Smoke,Qualification}.swift target/aarch64-apple-ios-sim/release/libnotum_ios.a -o "$binary"
    if [[ "$device" == build-only ]]; then exit 0; fi
    exec xcrun simctl spawn "$device" "$PWD/build/ios/simulator-smoke" "$PWD" "$@"
fi
cargo build --locked --offline --release -p notum-ios --target-dir target
xcrun --sdk macosx swiftc -import-objc-header apps/ios/Notum/Bridge.h \
    apps/ios/Notum/Project.swift apps/ios/Notum/Compiler.swift apps/ios/Smoke.swift target/release/libnotum_ios.a \
    -o build/ios/smoke
build/ios/smoke "$@"
