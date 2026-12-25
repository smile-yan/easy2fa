#!/usr/bin/env bash
# Build easy2fa-app for iOS (arm64 device) and package an .ipa into dist/.
#
# Without signing credentials the IPA is unsigned (needs re-signing with a
# developer certificate, e.g. via Xcode / Sideloadly / AltStore) — but it is a
# complete .app bundle ready to sign.
#
# Optional signing environment variables:
#   IOS_SIGN_IDENTITY         codesign identity (e.g. "Apple Distribution: ...")
#   IOS_PROVISIONING_PROFILE  path to the .mobileprovision to embed
#   IOS_TEAM_ID               Apple team ID (used for the application-identifier entitlement)
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
VERSION="${EASY2FA_VERSION:-$(sed -n 's/^version = "\(.*\)"/\1/p' "$ROOT/Cargo.toml" | head -1)}"
BUILD="${EASY2FA_BUILD:-1}"
TARGET="aarch64-apple-ios"

if [[ "$(uname -s)" != "Darwin" ]]; then
  echo "iOS builds require macOS with Xcode." >&2
  exit 1
fi

echo "==> Building easy2fa-app for $TARGET"
cargo build --manifest-path "$ROOT/Cargo.toml" --release --locked --target "$TARGET" -p easy2fa-app --bin easy2fa-app

WORK="$ROOT/dist/ios"
rm -rf "$WORK"
APP="$WORK/Payload/easy2fa.app"
mkdir -p "$APP"

cp "$ROOT/target/$TARGET/release/easy2fa-app" "$APP/easy2fa-app"
chmod +x "$APP/easy2fa-app"

cat > "$APP/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key><string>en</string>
  <key>CFBundleDisplayName</key><string>easy2fa</string>
  <key>CFBundleExecutable</key><string>easy2fa-app</string>
  <key>CFBundleIdentifier</key><string>com.easy2fa.app</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>CFBundleName</key><string>easy2fa</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>${VERSION}</string>
  <key>CFBundleVersion</key><string>${BUILD}</string>
  <key>CFBundleSupportedPlatforms</key><array><string>iPhoneOS</string></array>
  <key>LSRequiresIPhoneOS</key><true/>
  <key>MinimumOSVersion</key><string>13.0</string>
  <key>UIDeviceFamily</key><array><integer>1</integer><integer>2</integer></array>
  <key>UIRequiredDeviceCapabilities</key><array><string>arm64</string></array>
  <key>NSCameraUsageDescription</key><string>easy2fa uses the camera to scan QR codes when adding two-factor accounts.</string>
  <key>UILaunchScreen</key><dict/>
  <key>UISupportedInterfaceOrientations</key>
  <array>
    <string>UIInterfaceOrientationPortrait</string>
    <string>UIInterfaceOrientationLandscapeLeft</string>
    <string>UIInterfaceOrientationLandscapeRight</string>
  </array>
  <key>UISupportedInterfaceOrientations~ipad</key>
  <array>
    <string>UIInterfaceOrientationPortrait</string>
    <string>UIInterfaceOrientationPortraitUpsideDown</string>
    <string>UIInterfaceOrientationLandscapeLeft</string>
    <string>UIInterfaceOrientationLandscapeRight</string>
  </array>
</dict>
</plist>
EOF

if [[ -n "${IOS_SIGN_IDENTITY:-}" && -n "${IOS_PROVISIONING_PROFILE:-}" && -n "${IOS_TEAM_ID:-}" ]]; then
  echo "==> Signing with identity: $IOS_SIGN_IDENTITY"
  cp "$IOS_PROVISIONING_PROFILE" "$APP/embedded.mobileprovision"
  ENT="$WORK/entitlements.plist"
  cat > "$ENT" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>application-identifier</key><string>${IOS_TEAM_ID}.com.easy2fa.app</string>
  <key>com.apple.developer.team-identifier</key><string>${IOS_TEAM_ID}</string>
  <key>get-task-allow</key><false/>
</dict>
</plist>
EOF
  codesign --force --timestamp=none --sign "$IOS_SIGN_IDENTITY" --entitlements "$ENT" "$APP"
  codesign --verify --deep --strict "$APP"
  IPA_NAME="easy2fa-${VERSION}-ios.ipa"
else
  echo "==> No iOS signing credentials provided; producing unsigned IPA"
  IPA_NAME="easy2fa-${VERSION}-ios-unsigned.ipa"
fi

cat > "$WORK/README.txt" <<'EOF'
easy2fa for iOS (arm64 device, iOS 13+)

If this package is named "-unsigned", it contains a complete easy2fa.app
bundle that has not been code-signed. Install it by re-signing with your own
Apple developer certificate, e.g. with Xcode, Sideloadly or AltStore.

Signed builds require an Apple Developer account: set the repository secrets
IOS_CERT_P12_BASE64 / IOS_CERT_PASSWORD / IOS_PROVISIONING_PROFILE_BASE64 /
IOS_TEAM_ID so the Release workflow embeds the profile and signs the app.
EOF

(cd "$WORK" && zip -qry "$ROOT/dist/$IPA_NAME" Payload README.txt)
echo "Created dist/$IPA_NAME"
