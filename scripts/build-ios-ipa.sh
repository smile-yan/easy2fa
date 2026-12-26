#!/usr/bin/env bash
# Build the easy2fa iOS app through Tauri mobile and copy the .ipa into dist/.
#
# The app is the Tauri 2 iOS project in src-tauri/gen/apple (create it once with
# `cargo tauri ios init`).
#
# Signing: when IOS_SIGN_IDENTITY is set (the release workflow imports the
# certificate and provisioning profile from its IOS_* secrets first and passes
# the team to `cargo tauri` as APPLE_DEVELOPMENT_TEAM) the archive is signed
# and exported through Xcode. Without it the build runs unsigned (`--no-sign`),
# which needs no certificate and lets CI prove the iOS build, but the resulting
# IPA cannot be installed on a device.
#
# Optional:
#   EASY2FA_BUILD=debug|release   (default: release)
#
# Requires: macOS with Xcode, CocoaPods, and `cargo tauri`.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
VERSION="${EASY2FA_VERSION:-$(sed -n 's/^version = "\(.*\)"/\1/p' "$ROOT/Cargo.toml" | head -1)}"
MODE="${EASY2FA_BUILD:-release}"

if [[ "$(uname -s)" != "Darwin" ]]; then
    echo "iOS builds require macOS with Xcode." >&2
    exit 1
fi
if [[ ! -d "$ROOT/src-tauri/gen/apple" ]]; then
    echo "src-tauri/gen/apple does not exist yet." >&2
    echo "Create the iOS project once with: cargo tauri ios init" >&2
    exit 1
fi
if ! command -v cargo >/dev/null 2>&1 || ! cargo tauri --version >/dev/null 2>&1; then
    echo "The Tauri CLI is required: cargo install tauri-cli --version \"^2\"" >&2
    exit 1
fi

# The subcommand stays in the array so it is never empty: macOS ships bash 3.2,
# where "${ARGS[@]}" on an empty array aborts under `set -u`.
ARGS=(ios build)
if [[ "$MODE" == "debug" ]]; then
    ARGS+=(--debug)
fi
if [[ -z "${IOS_SIGN_IDENTITY:-}" ]]; then
    ARGS+=(--no-sign)
    echo "==> No IOS_SIGN_IDENTITY set: building an unsigned IPA"
fi

echo "==> Building $MODE iOS app with Tauri"
(
    cd "$ROOT/src-tauri"
    cargo tauri "${ARGS[@]}"
)

# `cargo tauri ios build` writes gen/apple/build/<arch>/<app>.ipa for the default
# aarch64 device target. Look only in that directory so a stale IPA left there by
# another target is never picked; `find` exits non-zero when the directory is
# missing, so keep that from aborting silently.
BUILD_DIR="$ROOT/src-tauri/gen/apple/build/arm64"
IPA="$(find "$BUILD_DIR" -name '*.ipa' 2>/dev/null | tail -1 || true)"
if [[ -z "$IPA" ]]; then
    echo "Could not find the built .ipa under src-tauri/gen/apple/build/arm64" >&2
    exit 1
fi

mkdir -p "$ROOT/dist"
DEST="$ROOT/dist/easy2fa-${VERSION}-ios.ipa"
cp "$IPA" "$DEST"
echo "Created $DEST"
