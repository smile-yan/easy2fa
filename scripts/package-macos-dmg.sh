#!/usr/bin/env bash
# Package already-built macOS binaries into a .dmg installer:
#   dist/easy2fa-<version>-macos-<arch>.dmg
# containing easy2fa.app (Tauri desktop bundle), the `easy2fa` CLI and an /Applications symlink.
#
# Usage: scripts/package-macos-dmg.sh <target-triple> <arch-label> [version]
#   e.g. scripts/package-macos-dmg.sh aarch64-apple-darwin arm64 0.1.0
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
TARGET="${1:?target triple required (e.g. aarch64-apple-darwin)}"
ARCH_LABEL="${2:?arch label required (arm64 or x86_64)}"
VERSION="${3:-$(sed -n 's/^version = "\(.*\)"/\1/p' "$ROOT/Cargo.toml" | head -1)}"
BIN_DIR="$ROOT/target/$TARGET/release"

if [[ "$(uname -s)" != "Darwin" ]]; then
  echo "Building a macOS .dmg requires macOS." >&2
  exit 1
fi
for bin in easy2fa easy2fa-desktop; do
  [[ -x "$BIN_DIR/$bin" ]] || { echo "Missing $BIN_DIR/$bin (build first)" >&2; exit 1; }
done

WORK="$ROOT/dist/dmg-$TARGET"
rm -rf "$WORK"
APP="$WORK/easy2fa.app"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"

cp "$BIN_DIR/easy2fa-desktop" "$APP/Contents/MacOS/easy2fa-desktop"
cp "$ROOT/src-tauri/icons/icon.icns" "$APP/Contents/Resources/icon.icns"
cat > "$APP/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key><string>en</string>
  <key>CFBundleDisplayName</key><string>easy2fa</string>
  <key>CFBundleExecutable</key><string>easy2fa-desktop</string>
  <key>CFBundleIdentifier</key><string>com.easy2fa.desktop</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>CFBundleName</key><string>easy2fa</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleIconFile</key><string>icon.icns</string>
  <key>CFBundleShortVersionString</key><string>${VERSION}</string>
  <key>CFBundleVersion</key><string>${VERSION}</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSCameraUsageDescription</key><string>easy2fa uses the camera to scan QR codes when adding two-factor accounts.</string>
</dict>
</plist>
EOF

cp "$BIN_DIR/easy2fa" "$WORK/easy2fa"
ln -s /Applications "$WORK/Applications"

# Ad-hoc signature so Gatekeeper/AMFI accept the bundle on Apple Silicon
# (no Developer ID without a paid Apple account).
codesign --force --sign - --timestamp=none "$APP" >/dev/null 2>&1 || true
codesign --force --sign - --timestamp=none "$WORK/easy2fa" >/dev/null 2>&1 || true

OUT="$ROOT/dist/easy2fa-${VERSION}-macos-${ARCH_LABEL}.dmg"
rm -f "$OUT"
hdiutil create -quiet -volname "easy2fa ${VERSION}" -srcfolder "$WORK" -ov -format UDZO "$OUT"
rm -rf "$WORK"
echo "Created $OUT"
