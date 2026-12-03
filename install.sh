#!/bin/sh
set -eu

REPOSITORY="flessan/slate-script"
INSTALL_DIR="$HOME/.local/bin"
ASSET="slate-x86_64-unknown-linux-gnu.tar.gz"
BASE_URL="https://github.com/flessan/slate-script/releases/latest/download"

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

curl --fail --location --retry 3 "$BASE_URL/$ASSET" -o "$temporary/$ASSET"
curl --fail --location --retry 3 "$BASE_URL/$ASSET.sha256" -o "$temporary/$ASSET.sha256"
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
