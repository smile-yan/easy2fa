#!/usr/bin/env bash
# Build easy2fa-app for iOS and package an .ipa into dist/.
# Thin wrapper kept for backwards compatibility; see build-ios-ipa.sh for details.
set -euo pipefail
exec "$(dirname "$0")/build-ios-ipa.sh" "$@"
