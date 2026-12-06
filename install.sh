#!/bin/sh
set -eu

INSTALL_DIR="${HOME}/.local/bin"
ASSET="slate-x86_64-unknown-linux-gnu.tar.gz"
RELEASE_URL="https://github.com/flessan/slate-script/releases/latest/download"

if [ "$(uname -s)" != "Linux" ] || [ "$(uname -m)" != "x86_64" ]; then
    echo "Slate currently provides prebuilt binaries for x86_64 Linux." >&2
    exit 1
fi

if [ "$(id -u)" -eq 0 ]; then
    echo "Do not run this installer as root. It installs into your user directory." >&2
    exit 1
fi

for tool in curl tar sha256sum install grep; do
    if ! command -v "$tool" >/dev/null 2>&1; then
        echo "Required command not found: $tool" >&2
        exit 1
    fi
done

temporary="$(mktemp -d)"
trap 'rm -rf "$temporary"' EXIT HUP INT TERM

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

mkdir -p "$INSTALL_DIR"
tar -xzf "$temporary/$ASSET" -C "$temporary"
install -m 0755 "$temporary/slate" "$INSTALL_DIR/slate"

echo "Installed Slate to $INSTALL_DIR/slate"

append_path_line() {
    config_file="$1"
    path_line="$2"
    mkdir -p "$(dirname "$config_file")"
    touch "$config_file"
    if ! grep -Fq "$path_line" "$config_file"; then
        printf '\n# Added by Slate Script installer\n%s\n' "$path_line" >> "$config_file"
    fi
}

shell_name=$(basename "\${SHELL:-sh}")
case "$shell_name" in
    fish)
        config_file="\${XDG_CONFIG_HOME:-$HOME/.config}/fish/conf.d/slate-path.fish"
        path_line='fish_add_path --global "$HOME/.local/bin"'
        reload_command="source \"$config_file\""
        ;;
    bash)
        config_file="$HOME/.bashrc"
        path_line='case ":$PATH:" in *":$HOME/.local/bin:"*) ;; *) export PATH="$HOME/.local/bin:$PATH" ;; esac'
        reload_command="source \"$config_file\""
        ;;
    zsh)
        config_file="$HOME/.zshrc"
        path_line='case ":$PATH:" in *":$HOME/.local/bin:"*) ;; *) export PATH="$HOME/.local/bin:$PATH" ;; esac'
        reload_command="source \"$config_file\""
        ;;
    *)
        config_file="$HOME/.profile"
        path_line='case ":$PATH:" in *":$HOME/.local/bin:"*) ;; *) export PATH="$HOME/.local/bin:$PATH" ;; esac'
        reload_command="source \"$config_file\""
        ;;
esac

append_path_line "$config_file" "$path_line"
echo "Added $INSTALL_DIR to PATH in $config_file"

case ":$PATH:" in
    *":$INSTALL_DIR:"*) ;;
    *) echo "For this terminal, run: $reload_command" ;;
esac
echo "Then run: slate --help"
