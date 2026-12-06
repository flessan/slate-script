#!/bin/sh
set -eu

SYSTEM_INSTALL_DIR="/usr/local/bin"
USER_INSTALL_DIR="$HOME/.local/bin"
MODE="install"
UPDATE_TARGET=""
if [ "$#" -gt 0 ]; then
    if [ "$1" = "--update" ] && [ "$#" -eq 2 ]; then
        MODE="update"
        UPDATE_TARGET="$2"
        case "$UPDATE_TARGET" in
            /*) ;;
            *)
                echo "Update target must be an absolute path." >&2
                exit 1
                ;;
        esac
    else
        echo "Usage: install.sh [--update /absolute/path/to/slate]" >&2
        exit 1
    fi
fi

ASSET="slate-x86_64-unknown-linux-gnu.tar.gz"
RELEASE_URL="https://github.com/flessan/slate-script/releases/latest/download"

if [ "$(uname -s)" != "Linux" ] || [ "$(uname -m)" != "x86_64" ]; then
    echo "Slate currently provides prebuilt binaries for x86_64 Linux." >&2
    exit 1
fi

if [ "$(id -u)" -eq 0 ]; then
    echo "Run this installer as your regular user. It uses sudo only for the final system install." >&2
    exit 1
fi

for tool in curl tar sha256sum install grep sed basename mv; do
    if ! command -v "$tool" >/dev/null 2>&1; then
        echo "Required command not found: $tool" >&2
        exit 1
    fi
done

temporary="$(mktemp -d)"
STAGED_TARGET=""
cleanup() {
    rm -rf "$temporary"
    if [ -n "$STAGED_TARGET" ]; then
        rm -f "$STAGED_TARGET" 2>/dev/null || {
            if command -v sudo >/dev/null 2>&1; then
                sudo rm -f "$STAGED_TARGET" 2>/dev/null || true
            fi
        }
    fi
}
trap cleanup EXIT HUP INT TERM

download_asset() {
    url="$1"
    output="$2"
    if ! curl --fail --location --retry 3 "$url" -o "$output"; then
        echo "Could not download a Slate release asset." >&2
        echo "Check that the latest GitHub Release includes the Linux x86_64 archive and its SHA-256 file." >&2
        exit 1
    fi
}

download_asset "$RELEASE_URL/$ASSET" "$temporary/$ASSET"
download_asset "$RELEASE_URL/$ASSET.sha256" "$temporary/$ASSET.sha256"

(
    cd "$temporary"
    sha256sum -c "$ASSET.sha256"
)

tar -xzf "$temporary/$ASSET" -C "$temporary"

if [ "$MODE" = "update" ]; then
    target_directory="$(dirname "$UPDATE_TARGET")"
    staged_target="$target_directory/.slate-update-$"
    STAGED_TARGET="$staged_target"
    echo "Updating Slate at $UPDATE_TARGET."
    if [ -w "$target_directory" ]; then
        install -m 0755 "$temporary/slate" "$staged_target"
        mv -f "$staged_target" "$UPDATE_TARGET"
    elif command -v sudo >/dev/null 2>&1; then
        sudo install -D -m 0755 "$temporary/slate" "$staged_target"
        sudo mv -f "$staged_target" "$UPDATE_TARGET"
    else
        echo "Cannot write to $target_directory and sudo is unavailable." >&2
        exit 1
    fi
    STAGED_TARGET=""
    echo "Update installed successfully."
    exit 0
fi

ensure_path() {
    directory="$1"
    case ":$PATH:" in
        *":$directory:"*) return 0 ;;
    esac

    shell_path="$(env | sed -n 's/^SHELL=//p')"
    [ -n "$shell_path" ] || shell_path="/bin/sh"
    shell_name="$(basename "$shell_path")"

    case "$shell_name" in
        fish)
            config_file="$HOME/.config/fish/conf.d/slate-path.fish"
            path_line="fish_add_path --global $directory"
            ;;
        bash)
            config_file="$HOME/.bashrc"
            path_line="export PATH=\"$directory:\$PATH\""
            ;;
        zsh)
            config_file="$HOME/.zshrc"
            path_line="export PATH=\"$directory:\$PATH\""
            ;;
        *)
            config_file="$HOME/.profile"
            path_line="export PATH=\"$directory:\$PATH\""
            ;;
    esac

    mkdir -p "$(dirname "$config_file")"
    touch "$config_file"
    if ! grep -Fqx "$path_line" "$config_file"; then
        printf '\n# Added by Slate Script installer\n%s\n' "$path_line" >> "$config_file"
    fi
    echo "Added $directory to PATH in $config_file"
}

if command -v sudo >/dev/null 2>&1; then
    echo "Installing Slate system-wide to $SYSTEM_INSTALL_DIR."
    echo "sudo is used only to place the verified executable in the system PATH."
    sudo install -D -m 0755 "$temporary/slate" "$SYSTEM_INSTALL_DIR/slate"
    ensure_path "$SYSTEM_INSTALL_DIR"
    echo "Slate is installed. Run: slate"
else
    echo "sudo was not found; installing Slate for this user only."
    mkdir -p "$USER_INSTALL_DIR"
    install -m 0755 "$temporary/slate" "$USER_INSTALL_DIR/slate"
    ensure_path "$USER_INSTALL_DIR"
    echo "Slate is installed at $USER_INSTALL_DIR/slate"
    echo "Open a new terminal, then run: slate"
fi
