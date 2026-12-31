#!/bin/sh
# Run the complete script in a subshell, including when piped into sh.
(
set -eu
fail() { printf 'Notum: %s\n' "$*" >&2; exit 1; }
download() { curl -qfsSL --proto '=https' --proto-redir '=https' --retry 2 "$@"; }

os=$(uname -s)
arch=$(uname -m)
if [ "$os" = Darwin ] && [ "$arch" = x86_64 ] && [ "$(sysctl -n hw.optional.arm64 2>/dev/null || :)" = 1 ]; then
    arch=arm64  # A translated shell on Apple Silicon
fi
case "$os/$arch" in
    Darwin/arm64|Darwin/aarch64) host=aarch64-apple-darwin ;;
    Linux/x86_64|Linux/amd64) host=x86_64-unknown-linux-gnu ;;
    Linux/arm64|Linux/aarch64) host=aarch64-unknown-linux-gnu ;;
    *) fail "No desktop build for $os $arch. See https://github.com/robertpitt/notum/releases" ;;
esac
if [ "$os" = Linux ]; then
    getconf GNU_LIBC_VERSION >/dev/null 2>&1 || fail "The Linux build requires glibc."
fi
prefix=${NOTUM_PREFIX:-"$HOME/.local"}
case "$prefix" in /*) ;; *) fail "NOTUM_PREFIX must be an absolute path." ;; esac
bin="$prefix/bin"
store="$prefix/share/notum"
launcher="$bin/notum"
marker='# Managed by the Notum installer'
if [ -e "$launcher" ] || [ -L "$launcher" ]; then
    [ ! -L "$launcher" ] && [ -f "$launcher" ] && grep -Fxq "$marker" "$launcher" ||
        fail "Refusing to replace $launcher. Choose another NOTUM_PREFIX."
    # The bootstrap path is only for new installations and pre-updater releases.
    # Never fall back to an unsigned download if a signed update fails.
    help=$("$launcher" --help)
    if printf '%s\n' "$help" | grep -q '^  update '; then
        exec "$launcher" update
    fi
fi

# Resolve Latest once so an intervening release cannot mix versions.
releases=https://github.com/robertpitt/notum/releases
latest=$(download -I -o /dev/null -w '%{url_effective}' "$releases/latest")
tag=${latest##*/}
printf '%s\n' "$tag" | grep -Eq '^v[0-9]+\.[0-9]+\.[0-9]+$' || fail "Invalid release tag."
[ "$latest" = "$releases/tag/$tag" ] || fail "Unexpected release URL."
version=${tag#v}
name="notum-$version-$host"
dest="$store/$name"
mkdir -p "$store" "$bin"
work=$(mktemp -d "$store/.install.XXXXXXXX")
trap 'rm -rf "$work"' EXIT
trap 'exit 1' HUP INT TERM

check_install() {
    [ -x "$1/notum-editor" ] && [ "$("$1/notum" --version)" = "notum $version" ] &&
        "$1/notum" fonts >/dev/null || fail "Cannot run $name. Check system compatibility and the packaged fonts."
}

if [ -e "$dest" ]; then
    check_install "$dest"
else
    printf 'Downloading %s...\n' "$name"
    file="$name.tar.gz"
    url="$releases/download/$tag/$file"
    download -o "$work/checksum" "$url.sha256"
    download -o "$work/$file" "$url"
    (
        cd "$work"
        if command -v sha256sum >/dev/null; then
            actual=$(sha256sum "$file")
        else
            actual=$(shasum -a 256 "$file")
        fi
        [ "$actual" = "$(cat checksum)" ] || fail "SHA-256 mismatch for $file."
        tar -xzf "$file"
    )
    check_install "$work/$name"
    mv "$work/$name" "$dest"
fi

# macOS resolves packaged fonts relative to the invoked executable.
# A shell launcher preserves this adjacency even when the prefix has spaces.
printf '%s\n' '#!/bin/sh' "$marker" 'exec "$(dirname "$0")/../share/notum/'"$name"'/notum" "$@"' > "$work/notum"
chmod 755 "$work/notum"
mv -f "$work/notum" "$launcher"
printf 'Installed Notum %s at %s\n' "$version" "$launcher"

case ":${PATH:-}:" in
    *":$bin:"*) ;;
    *)
        if [ -z "${NOTUM_PREFIX:-}" ]; then
            line='export PATH="$HOME/.local/bin:$PATH"'
            case "${SHELL:-}" in
                */zsh) profile="${ZDOTDIR:-$HOME}/.zshrc" ;;
                */bash)
                    profile="$HOME/.bashrc"
                    if [ "$os" = Darwin ]; then
                        for file in .bash_profile .bash_login .profile; do
                            profile="$HOME/$file"
                            if [ -f "$profile" ]; then break; fi
                        done
                    fi ;;
                */sh) profile="$HOME/.profile" ;;
                *) profile='' ;;
            esac
            if [ -n "$profile" ] && ! grep -Fxq "$line" "$profile" 2>/dev/null; then
                printf '\n%s\n' "$line" >> "$profile"
                printf 'Added %s to PATH in %s. Open a new terminal.\n' "$bin" "$profile"
            fi
        fi
        printf 'For this terminal, use "%s" directly.\n' "$launcher" ;;
esac
)
