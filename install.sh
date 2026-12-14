#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$SCRIPT_DIR"

echo "Building release binary for chant..."
cargo build --release --bin chant

BIN_SRC="${SCRIPT_DIR}/target/release/chant"
if command -v strip >/dev/null 2>&1; then
    strip "$BIN_SRC"
fi

INSTALL_DIR="${HOME}/.local/bin"
mkdir -p "$INSTALL_DIR"
install -m 755 "$BIN_SRC" "${INSTALL_DIR}/chant"

BYTES="$(wc -c < "${INSTALL_DIR}/chant")"
KB="$(awk -v b="$BYTES" 'BEGIN { printf "%.2f", b / 1024 }')"
echo "Installed ${INSTALL_DIR}/chant (${KB} KB / ${BYTES} bytes)"

case ":${PATH}:" in
    *":${INSTALL_DIR}:"*) ;;
    *)
        echo "Note: ${INSTALL_DIR} is not currently in your PATH."
        echo "Add it with: export PATH=\"\$HOME/.local/bin:\$PATH\""
        ;;
esac
