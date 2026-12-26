#!/usr/bin/env bash
# Build the easy2fa iOS app through Tauri mobile and copy the .ipa into dist/.
#
# The app is the Tauri 2 iOS project in src-tauri/gen/apple (create it once with
# `cargo tauri ios init`). Signing uses the DEVELOPMENT_TEAM baked into the
# generated Xcode project; re-run `cargo tauri ios init` to change the team.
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

ARGS=()
if [[ "$MODE" == "debug" ]]; then
    ARGS+=(--debug)
fi

echo "==> Building $MODE iOS app with Tauri"
(
    cd "$ROOT/src-tauri"
    cargo tauri ios build "${ARGS[@]}"
)

IPA="$(find "$ROOT/src-tauri/gen/apple" "$ROOT/src-tauri/target" -name '*.ipa' 2>/dev/null | sort | tail -1)"
if [[ -z "$IPA" ]]; then
    echo "Could not find the built .ipa under src-tauri/gen/apple or src-tauri/target" >&2
    exit 1
fi

mkdir -p "$ROOT/dist"
DEST="$ROOT/dist/easy2fa-${VERSION}-ios.ipa"
cp "$IPA" "$DEST"
echo "Created $DEST"
