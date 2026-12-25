#!/usr/bin/env bash
# Build the Android APK (Rust native libraries for all ABIs + Gradle release
# build) and copy the installable APK into dist/.
#
# Requires: ANDROID_NDK_HOME, Android SDK (ANDROID_HOME or ANDROID_SDK_ROOT),
# JDK 17+, and `cargo install cargo-ndk`.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
VERSION="${EASY2FA_VERSION:-$(sed -n 's/^version = "\(.*\)"/\1/p' "$ROOT/Cargo.toml" | head -1)}"
ABIS=(${ANDROID_ABIS:-arm64-v8a armeabi-v7a x86_64})
OUT="$ROOT/mobile/android/app/src/main/jniLibs"

if [[ -z "${ANDROID_NDK_HOME:-}" ]]; then
  echo "Set ANDROID_NDK_HOME to your Android NDK directory first." >&2
  exit 1
fi
if [[ -z "${ANDROID_HOME:-${ANDROID_SDK_ROOT:-}}" ]]; then
  echo "Set ANDROID_HOME (Android SDK) first." >&2
  exit 1
fi
if ! command -v cargo-ndk >/dev/null 2>&1; then
  echo "cargo-ndk is required: cargo install cargo-ndk" >&2
  exit 1
fi

rm -rf "$OUT"
mkdir -p "$OUT"

ARGS=()
for abi in "${ABIS[@]}"; do
  ARGS+=(-t "$abi")
done

echo "==> Building native libraries for: ${ABIS[*]}"
cargo ndk -P 24 "${ARGS[@]}" -o "$OUT" build --release --locked \
  --manifest-path "$ROOT/Cargo.toml" \
  -p easy2fa-app --no-default-features --features android

if [[ -z "${ANDROID_KEYSTORE_PATH:-}" ]]; then
  unset ANDROID_KEYSTORE_PATH
fi

echo "==> Building APK with Gradle"
(
  cd "$ROOT/mobile/android"
  EASY2FA_VERSION_NAME="$VERSION" \
  EASY2FA_VERSION_CODE="${EASY2FA_VERSION_CODE:-1}" \
    ./gradlew --no-daemon assembleRelease
)

APK="$ROOT/mobile/android/app/build/outputs/apk/release/app-release.apk"
if [[ -n "${ANDROID_KEYSTORE_PATH:-}" ]]; then
  echo "Signed with release keystore from ANDROID_KEYSTORE_PATH"
else
  echo "Note: signed with the Android debug key (no ANDROID_KEYSTORE_PATH provided)"
fi

mkdir -p "$ROOT/dist"
DEST="$ROOT/dist/easy2fa-${VERSION}-android.apk"
cp "$APK" "$DEST"
echo "Created $DEST"
