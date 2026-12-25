#!/usr/bin/env bash
# Build the easy2fa Android APK through Tauri mobile and copy it into dist/.
#
# The app is the Tauri 2 Android project in src-tauri/gen/android; the APK is
# signed with the Android debug key unless release-keystore variables are set:
#
#   ANDROID_KEYSTORE_PATH / ANDROID_KEYSTORE_PASSWORD /
#   ANDROID_KEY_ALIAS / ANDROID_KEY_PASSWORD
#
# Optional:
#   EASY2FA_BUILD=debug|release   (default: release)
#   ANDROID_ABIS="arm64-v8a x86_64"   (default: all four)
#
# Requires: ANDROID_HOME, Android NDK, JDK 17+, and `cargo tauri`.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
VERSION="${EASY2FA_VERSION:-$(sed -n 's/^version = "\(.*\)"/\1/p' "$ROOT/Cargo.toml" | head -1)}"
MODE="${EASY2FA_BUILD:-release}"
ABIS="${ANDROID_ABIS:-arm64-v8a armeabi-v7a x86_64 x86}"

if [[ -z "${ANDROID_HOME:-${ANDROID_SDK_ROOT:-}}" ]]; then
    echo "Set ANDROID_HOME (Android SDK) first." >&2
    exit 1
fi
if ! command -v cargo >/dev/null 2>&1 || ! cargo tauri --version >/dev/null 2>&1; then
    echo "The Tauri CLI is required: cargo install tauri-cli --version \"^2\"" >&2
    exit 1
fi

# Map ABIs to tauri --target flags.
TARGETS=()
for abi in $ABIS; do
    case "$abi" in
        arm64-v8a) TARGETS+=(aarch64) ;;
        armeabi-v7a) TARGETS+=(armv7) ;;
        x86_64) TARGETS+=(x86_64) ;;
        x86) TARGETS+=(i686) ;;
        *) echo "Unknown ABI: $abi" >&2; exit 1 ;;
    esac
done

# Release signing: inject a signing config into the generated Gradle project
# when keystore secrets are provided (debug builds use the debug key
# automatically). The block is managed between markers and skipped when the
# keystore env vars are absent.
GRADLE_FILE="$ROOT/src-tauri/gen/android/app/build.gradle.kts"
BEGIN="# BEGIN easy2fa release signing (managed by scripts/build-android-apk.sh)"
END="# END easy2fa release signing"
if [[ -n "${ANDROID_KEYSTORE_PATH:-}" ]]; then
    if ! grep -q "$BEGIN" "$GRADLE_FILE"; then
        cat >> "$GRADLE_FILE" <<EOF

$BEGIN
android {
    signingConfigs {
        create("releaseKeystore") {
            storeFile = file(System.getenv("ANDROID_KEYSTORE_PATH"))
            storePassword = System.getenv("ANDROID_KEYSTORE_PASSWORD")
            keyAlias = System.getenv("ANDROID_KEY_ALIAS")
            keyPassword = System.getenv("ANDROID_KEY_PASSWORD")
        }
    }
    buildTypes {
        getByName("release") {
            signingConfig = signingConfigs.getByName("releaseKeystore")
        }
    }
}
$END
EOF
    fi
    echo "==> Release builds will sign with the keystore from ANDROID_KEYSTORE_PATH"
else
    # Drop a previously injected block when signing secrets are gone.
    if grep -q "$BEGIN" "$GRADLE_FILE" 2>/dev/null; then
        perl -0777 -i -pe "s/\n\n\Q$BEGIN\E.*?\Q$END\E\n//s" "$GRADLE_FILE"
    fi
fi

ARGS=(--apk)
if [[ "$MODE" == "debug" ]]; then
    ARGS+=(--debug)
fi
for t in "${TARGETS[@]}"; do
    ARGS+=(--target "$t")
done

echo "==> Building $MODE APK for: $ABIS"
(
    cd "$ROOT/src-tauri"
    cargo tauri android build "${ARGS[@]}"
)

# The universal APK lands in the generated Android project's outputs.
SRC="$ROOT/src-tauri/gen/android/app/build/outputs/apk"
APK="$(find "$SRC" -name 'app-universal-*.apk' -o -name 'app-*.apk' | sort | tail -1)"
if [[ -z "$APK" ]]; then
    echo "Could not find the built APK under $SRC" >&2
    exit 1
fi

mkdir -p "$ROOT/dist"
DEST="$ROOT/dist/easy2fa-${VERSION}-android.apk"
cp "$APK" "$DEST"
echo "Created $DEST"
