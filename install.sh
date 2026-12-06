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

for tool in curl tar sha256sum install; do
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
        echo "The first binary release may not have been published yet." >&2
        echo "Open GitHub Actions > Release > Run workflow, then try again." >&2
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
case ":$PATH:" in
    *":$INSTALL_DIR:"*) ;;
    *) echo "Add $INSTALL_DIR to PATH before running slate." ;;
esac
