#!/usr/bin/env bash
# Build the Android native library for easy2fa-app and place it in the Gradle project.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"

if [[ -z "${ANDROID_NDK_HOME:-}" ]]; then
  echo "Set ANDROID_NDK_HOME to your Android NDK directory first." >&2
  exit 1
fi
if ! command -v cargo-ndk >/dev/null 2>&1; then
  echo "cargo-ndk is required: cargo install cargo-ndk" >&2
  exit 1
fi

ABIS=(${ANDROID_ABIS:-arm64-v8a armeabi-v7a x86_64})
OUT="$ROOT/mobile/android/app/src/main/jniLibs"
mkdir -p "$OUT"

ARGS=()
for abi in "${ABIS[@]}"; do
  ARGS+=(-t "$abi")
done

cargo ndk -P 24 "${ARGS[@]}" -o "$OUT" build --release \
  --manifest-path "$ROOT/Cargo.toml" \
  -p easy2fa-app --no-default-features --features android

echo "Native libraries written to $OUT"
echo "Now open $ROOT/mobile/android in Android Studio and run 'assembleDebug'."
