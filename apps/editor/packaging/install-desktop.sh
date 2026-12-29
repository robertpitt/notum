#!/bin/sh
# Register this extracted package for the current desktop user.
set -eu
package=$(CDPATH= cd -P -- "$(dirname -- "$0")" && pwd)
data=${XDG_DATA_HOME:-"$HOME/.local/share"}
desktop="$data/applications/dev.notum.editor.desktop"
mime="$data/mime/packages/dev.notum.editor.xml"
icons="$data/icons/hicolor/scalable"
case "$data" in
    /*) ;;
    *) echo 'XDG_DATA_HOME must be an absolute path.' >&2; exit 1 ;;
esac
case "$package" in
    *[[:cntrl:]]*) echo 'Move the package to a path without control characters.' >&2; exit 1 ;;
esac
# A desktop entry first unescapes backslashes, then parses quoted arguments
# and field codes. Never pass filenames through a shell.
binary=$(printf '%s' "$package/notum-editor" | sed 's/[\\`"$]/\\&/g; s/\\/\\\\/g; s/%/%%/g')
launch="Exec=\"$binary\" -- %F"
for tool in update-mime-database update-desktop-database; do
    if ! command -v "$tool" >/dev/null; then
        echo "Missing $tool. Install shared-mime-info and desktop-file-utils." >&2
        exit 1
    fi
done
case "${1:-}" in
    '')
        test -x "$package/notum-editor"
        mkdir -p "$data/applications" "$data/mime/packages" "$icons/apps" "$icons/mimetypes"
        install -m 644 "$package/desktop/notum.xml" "$mime"
        install -m 644 "$package/desktop/notum.svg" "$icons/apps/dev.notum.editor.svg"
        install -m 644 "$package/desktop/text-x-notum.svg" "$icons/mimetypes/text-x-notum.svg"
        cat > "$desktop" <<ENTRY
[Desktop Entry]
Type=Application
Name=Notum
Comment=Edit and typeset Notum manuscripts
$launch
Icon=dev.notum.editor
Terminal=false
Categories=Office;TextEditor;
MimeType=text/x-notum;
ENTRY
        ;;
    --uninstall)
        # Running an older package must not unregister a newer install.
        if ! grep -Fqx "$launch" "$desktop"; then
            echo 'This package is not the registered copy.' >&2
            exit 1
        fi
        rm -f "$desktop" "$mime" "$icons/apps/dev.notum.editor.svg" "$icons/mimetypes/text-x-notum.svg"
        ;;
    *) echo 'Usage: ./install-desktop.sh [--uninstall]' >&2; exit 2 ;;
esac
update-mime-database "$data/mime"
update-desktop-database "$data/applications"
touch "$data/icons/hicolor"
