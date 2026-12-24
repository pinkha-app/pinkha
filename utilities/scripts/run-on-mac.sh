#!/bin/bash
# Build and open Pinkha on this Mac (Mac Catalyst).
#
#   run-on-mac.sh [--behind] [launch arguments…]
#
# --behind opens it without taking the screen. The app is put in
# /Applications, where Spotlight finds it.
#
# Signed for this Mac alone, without entitlements: no profile to create. Its
# library is its own, in ~/Library/Application Support/Pinkha, until it joins
# the one in iCloud (Settings > Advanced > Library in files).
set -euo pipefail
cd "$(dirname "$0")/../.."

BEHIND=()
if [ "${1:-}" = "--behind" ]; then BEHIND=(-g); shift; fi

./utilities/scripts/ensure-ffi-fresh.sh
[ -f app/Config/Secrets.xcconfig ] || cp app/Config/Secrets.xcconfig.example app/Config/Secrets.xcconfig
(cd app && xcodegen generate >/dev/null)
./utilities/scripts/patch-app-icon.rb >/dev/null

BUILD=(-project app/Pinkha.xcodeproj -scheme Pinkha
       -destination 'platform=macOS,arch=arm64,variant=Mac Catalyst'
       CODE_SIGN_IDENTITY=- CODE_SIGN_STYLE=Manual CODE_SIGN_ENTITLEMENTS= DEVELOPMENT_TEAM=)

LOG="$(mktemp -t pinkha-mac)"
echo "→ Build…"
if ! xcodebuild build "${BUILD[@]}" > "$LOG" 2>&1; then
    grep -E "error:" "$LOG" | sort -u
    echo "✗ Build failed — full log: $LOG" >&2
    exit 1
fi
PRODUCTS="$(xcodebuild -showBuildSettings "${BUILD[@]}" 2>/dev/null | awk -F' = ' '/ BUILT_PRODUCTS_DIR = /{print $2; exit}')"
rm -f "$LOG"

# Spotlight does not look among the build products: the app goes where it does.
APP="/Applications/Pinkha.app"
# Read whole before searching: `grep -q` closes the pipe at its first match,
# and `pipefail` then reports codesign's broken pipe as a failure.
SIGNATURE="$(codesign -dv "$APP" 2>&1 || true)"
if [ -d "$APP" ] && [[ "$SIGNATURE" != *"Signature=adhoc"* ]]; then
    echo "✗ $APP was not put there by this script — left as it is." >&2
    exit 1
fi
rm -rf "$APP"
ditto "$PRODUCTS/Pinkha.app" "$APP"

open -n ${BEHIND[@]+"${BEHIND[@]}"} "$APP" --args "$@"
echo "✓ Pinkha is open."
