#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
case "${1:-}" in
    ""|--build) ;;
    *) echo "usage: ./notum web [--build]" >&2; exit 2 ;;
esac
bindgen=build/wasm-tools/bin/wasm-bindgen
if [ ! -x "$bindgen" ]; then bindgen=wasm-bindgen; fi
version=$(awk '/^name = "wasm-bindgen"$/ {getline; gsub(/"/,"",$3); print $3; exit}' Cargo.lock)
if [ "$("$bindgen" --version)" != "wasm-bindgen $version" ]; then
    echo "Run cargo install wasm-bindgen-cli --version $version --locked --root build/wasm-tools" >&2
    exit 1
fi
cargo build --locked --profile web --target wasm32-unknown-unknown -p notum-editor
out=build/web
mkdir -p "$out"
"$bindgen" --target web --no-typescript --out-dir "$out" target/wasm32-unknown-unknown/web/notum-editor.wasm
cp apps/editor/web/index.html apps/editor/web/compiler.js apps/editor/web/raster.js apps/editor/web/tex-worker.js "$out/"
python3 apps/editor/web/offline.py "$out" "$out"
mkdir -p "$out/notices"
cp apps/editor/web/fonts/*-LICENSE apps/editor/web/LICENSE-LUCIDE crates/notum-fonts/assets/*.txt crates/notum-fonts/assets/*.TXT "$out/notices/"
if [ "${1:-}" != "--build" ]; then
    exec python3 -m http.server "${PORT:-8080}" --bind 127.0.0.1 --directory "$out"
fi
