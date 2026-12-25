#!/usr/bin/env bash
# Package already-built Linux (x86_64-unknown-linux-gnu) binaries into a .deb:
#   dist/easy2fa_<version>_amd64.deb
# Installs /usr/bin/easy2fa, /usr/bin/easy2fa-desktop and a desktop entry.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
VERSION="${1:-$(sed -n 's/^version = "\(.*\)"/\1/p' "$ROOT/Cargo.toml" | head -1)}"
TARGET="${2:-x86_64-unknown-linux-gnu}"
BIN_DIR="$ROOT/target/$TARGET/release"
# Accept a native `cargo build --release` too (outputs under target/release).
if [[ ! -x "$BIN_DIR/easy2fa" && "$TARGET" == "$(rustc -vV | awk '/^host:/ {print $2}')" ]]; then
  BIN_DIR="$ROOT/target/release"
fi

for bin in easy2fa easy2fa-desktop; do
  [[ -x "$BIN_DIR/$bin" ]] || { echo "Missing $BIN_DIR/$bin (build first)" >&2; exit 1; }
done

PKG="$ROOT/dist/deb/easy2fa_${VERSION}_amd64"
rm -rf "$PKG"
mkdir -p "$PKG/DEBIAN" "$PKG/usr/bin" "$PKG/usr/share/applications" "$PKG/usr/share/doc/easy2fa"

install -m 755 "$BIN_DIR/easy2fa" "$PKG/usr/bin/easy2fa"
install -m 755 "$BIN_DIR/easy2fa-desktop" "$PKG/usr/bin/easy2fa-desktop"
cp "$ROOT/README.md" "$PKG/usr/share/doc/easy2fa/README.md"

cat > "$PKG/usr/share/applications/easy2fa.desktop" <<'EOF'
[Desktop Entry]
Type=Application
Name=easy2fa
Comment=Two-factor authentication (TOTP / HOTP / Steam)
Exec=easy2fa-desktop
Terminal=false
Categories=Utility;Security;
EOF

cat > "$PKG/DEBIAN/control" <<EOF
Package: easy2fa
Version: ${VERSION}
Section: utils
Priority: optional
Architecture: amd64
Maintainer: easy2fa contributors <noreply@users.noreply.github.com>
Depends: libc6 (>= 2.35), libwebkit2gtk-4.1-0, libgtk-3-0, librsvg2-2
Description: Cross-platform 2FA authenticator (TOTP / HOTP / Steam)
 easy2fa stores TOTP, HOTP and Steam Guard accounts in a local vault file.
 This package provides the command-line/TUI tool easy2fa and the graphical
 desktop application easy2fa-desktop (Tauri 2).
EOF

mkdir -p "$ROOT/dist"
OUT="$ROOT/dist/easy2fa_${VERSION}_amd64.deb"
rm -f "$OUT"
dpkg-deb --build --root-owner-group "$PKG" "$OUT" >/dev/null
rm -rf "$ROOT/dist/deb"
echo "Created $OUT"
