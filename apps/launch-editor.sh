#!/bin/sh
# Keep the application identity stable between builds. Execute the bundled binary
# directly so relative manuscript paths, arguments and exit status are preserved.
set -eu
root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
target=${CARGO_TARGET_DIR:-"$root/target"}
case "$target" in /*) ;; *) target="$PWD/$target" ;; esac
bin=notum-editor
# Select the workspace toolchain without changing how the editor resolves input paths.
(cd "$root" && cargo build --quiet --locked --release --target-dir "$target" --bin "$bin")
executable="$target/release/$bin"
if [ "$(uname -s)" != Darwin ]; then
    exec "$executable" "$@"
fi
contents="$root/build/Notum.app/Contents"
mkdir -p "$contents/MacOS" "$contents/Resources"
install_if_changed() {
    if ! cmp -s "$1" "$2"; then
        staged=$(mktemp "$2.XXXXXX")
        trap 'rm -f "$staged"' EXIT
        install -m "$3" "$1" "$staged"
        mv -f "$staged" "$2"
        trap - EXIT
    fi
}
install_if_changed "$root/apps/editor/macos/Info.plist" "$contents/Info.plist" 644
for icon in notum.icns text-x-notum.icns; do
    install_if_changed "$root/apps/editor/packaging/icons/$icon" "$contents/Resources/$icon" 644
done
install_if_changed "$executable" "$contents/MacOS/$bin" 755
exec "$contents/MacOS/$bin" "$@"
