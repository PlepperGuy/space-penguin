#!/usr/bin/env bash
# Build a local AppImage of spacepenguin-gui (+ spacepenguin via `--cli`), same layout as the release CI.
#
# Needs appimagetool: either on PATH, or point APPIMAGETOOL at the downloaded
# appimagetool-x86_64.AppImage (https://github.com/AppImage/appimagetool/releases).
# Output: target/appimage/space-penguin-v<version>-x86_64.AppImage
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

TOOL="${APPIMAGETOOL:-$(command -v appimagetool || true)}"
if [[ -z "$TOOL" || ! -x "$TOOL" ]]; then
  echo "appimagetool not found. Install it (e.g. AUR appimagetool-bin) or set APPIMAGETOOL=/path/to/appimagetool-x86_64.AppImage" >&2
  exit 1
fi

VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n1)"
OUT_DIR="target/appimage"
APPDIR="$OUT_DIR/AppDir"

cargo build --release -p space-penguin-gui -p space-penguin-cli

rm -rf "$APPDIR"
install -Dm755 target/release/spacepenguin-gui "$APPDIR/usr/bin/spacepenguin-gui"
install -Dm755 target/release/spacepenguin "$APPDIR/usr/bin/spacepenguin"
install -Dm644 packaging/space-penguin.desktop "$APPDIR/space-penguin.desktop"
install -Dm644 packaging/space-penguin.svg "$APPDIR/space-penguin.svg"
ln -sf space-penguin.svg "$APPDIR/.DirIcon"

cat > "$APPDIR/AppRun" <<'EOF'
#!/bin/sh
HERE="$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)"
export PATH="$HERE/usr/bin:$PATH"
if [ "${1:-}" = "--cli" ]; then
  shift
  exec "$HERE/usr/bin/spacepenguin" "$@"
fi
exec "$HERE/usr/bin/spacepenguin-gui" "$@"
EOF
chmod 0755 "$APPDIR/AppRun"

OUT="$OUT_DIR/space-penguin-v${VERSION}-x86_64.AppImage"
ARCH=x86_64 "$TOOL" --appimage-extract-and-run "$APPDIR" "$OUT"
chmod 0755 "$OUT"
echo "Built $OUT"
