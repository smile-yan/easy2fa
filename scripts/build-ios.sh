#!/usr/bin/env bash
# Generate and open an Xcode project for easy2fa-app (iOS).
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"

if [[ "$(uname -s)" != "Darwin" ]]; then
  echo "iOS builds require macOS with Xcode." >&2
  exit 1
fi
rustup target add aarch64-apple-ios aarch64-apple-ios-sim

# Verify the Rust code compiles for iOS before generating the Xcode project.
cargo check --manifest-path "$ROOT/Cargo.toml" -p easy2fa-app --target aarch64-apple-ios

if ! command -v cargo-xcode >/dev/null 2>&1; then
  echo "cargo-xcode is required: cargo install cargo-xcode" >&2
  exit 1
fi

(cd "$ROOT" && cargo xcode -p easy2fa-app)
echo "Generated easy2fa-app.xcodeproj"
echo "Open it in Xcode, select your signing team, and Run on an iOS device or simulator."
echo "For a command-line build: xcodebuild -project easy2fa-app.xcodeproj -scheme easy2fa-app -configuration Release -sdk iphoneos build"
