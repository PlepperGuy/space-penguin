#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BIN_DIR="${HOME}/.local/bin"

echo "==> Building release binaries (spacepenguin CLI & spacepenguin-gui)..."
cargo build --release --manifest-path "${ROOT_DIR}/Cargo.toml" -p space-penguin-cli -p space-penguin-gui

mkdir -p "${BIN_DIR}"
install -m 0755 "${ROOT_DIR}/target/release/spacepenguin" "${BIN_DIR}/spacepenguin"
install -m 0755 "${ROOT_DIR}/target/release/spacepenguin-gui" "${BIN_DIR}/spacepenguin-gui"

echo "==> Installed binaries to ${BIN_DIR}:"
echo "    - ${BIN_DIR}/spacepenguin"
echo "    - ${BIN_DIR}/spacepenguin-gui"

echo ""
echo "==> Optional: install udev rules for non-root USB/dongle access:"
echo "    sudo install -m 0644 \"${ROOT_DIR}/udev/99-space-penguin.rules\" /etc/udev/rules.d/"
echo "    sudo udevadm control --reload-rules && sudo udevadm trigger"
echo ""
if [[ "${1:-}" == "--install-udev" ]]; then
  echo "==> Installing udev rules via sudo..."
  sudo install -m 0644 "${ROOT_DIR}/udev/99-space-penguin.rules" /etc/udev/rules.d/
  sudo udevadm control --reload-rules
  sudo udevadm trigger
  echo "Done. Replug your controller or 2.4 GHz dongle if it was already connected."
fi
