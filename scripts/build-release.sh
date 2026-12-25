#!/usr/bin/env bash
# Cross-compile release binaries for desktop platforms into dist/.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
DIST="$ROOT/dist"
mkdir -p "$DIST"

build_musl() {
  local target="$1"
  if [[ "$(uname -s)" == "Darwin" ]]; then
    # Apple's ld does not accept GNU linker flags; use rustc's bundled lld.
    local host lld
    host="$(rustc -vV | awk '/^host:/ {print $2}')"
    lld="$(rustc --print sysroot)/lib/rustlib/$host/bin/rust-lld"
    RUSTFLAGS="-C link-self-contained=yes -C linker=$lld" \
      cargo build --release --manifest-path "$ROOT/Cargo.toml" --target "$target" -p easy2fa
  else
    cargo build --release --manifest-path "$ROOT/Cargo.toml" --target "$target" -p easy2fa
  fi
}

echo "==> macOS arm64 (CLI + GUI)"
cargo build --release --manifest-path "$ROOT/Cargo.toml" --target aarch64-apple-darwin -p easy2fa -p easy2fa-desktop
mkdir -p "$DIST/macos-aarch64"
cp "$ROOT/target/aarch64-apple-darwin/release/easy2fa" "$DIST/macos-aarch64/"
cp "$ROOT/target/aarch64-apple-darwin/release/easy2fa-desktop" "$DIST/macos-aarch64/"

echo "==> macOS x86_64 (CLI + GUI)"
cargo build --release --manifest-path "$ROOT/Cargo.toml" --target x86_64-apple-darwin -p easy2fa -p easy2fa-desktop
mkdir -p "$DIST/macos-x86_64"
cp "$ROOT/target/x86_64-apple-darwin/release/easy2fa" "$DIST/macos-x86_64/"
cp "$ROOT/target/x86_64-apple-darwin/release/easy2fa-desktop" "$DIST/macos-x86_64/"

echo "==> Linux x86_64 musl static (CLI)"
build_musl x86_64-unknown-linux-musl
cp "$ROOT/target/x86_64-unknown-linux-musl/release/easy2fa" "$DIST/easy2fa-linux-x86_64-musl"

echo "==> Linux aarch64 musl static (CLI)"
build_musl aarch64-unknown-linux-musl
cp "$ROOT/target/aarch64-unknown-linux-musl/release/easy2fa" "$DIST/easy2fa-linux-aarch64-musl"

echo "==> Windows x86_64 GNU (CLI, requires mingw-w64 when cross-compiling)"
cargo build --release --manifest-path "$ROOT/Cargo.toml" --target x86_64-pc-windows-gnu -p easy2fa
cp "$ROOT/target/x86_64-pc-windows-gnu/release/easy2fa.exe" "$DIST/easy2fa-windows-x86_64.exe"

echo "Done. Artifacts in $DIST"
