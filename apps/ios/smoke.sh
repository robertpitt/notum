#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/../.."
mkdir -p build/ios
cargo build --locked --offline --release -p notum-ios --target-dir target
xcrun --sdk macosx swiftc -import-objc-header apps/ios/Notum/Bridge.h \
    apps/ios/Notum/Compiler.swift apps/ios/Smoke.swift target/release/libnotum_ios.a \
    -o build/ios/smoke
build/ios/smoke
