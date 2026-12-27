#!/bin/bash
set -euo pipefail
export PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$PATH"
cd "$SRCROOT/../.."
# Keep Xcode's SDK and compiler flags out of Cargo's host build scripts.
unset SDKROOT CC CXX CFLAGS CXXFLAGS LDFLAGS
cargo build --locked --release -p notum-ios --target "$RUST_TARGET" --target-dir target
rustc --edition=2024 apps/ios/shared-ui.rs -o "$DERIVED_FILE_DIR/shared-ui"
"$DERIVED_FILE_DIR/shared-ui" > "$DERIVED_FILE_DIR/SharedUI.swift"
