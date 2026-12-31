#!/bin/bash
# Build and open Pinkha on this Mac (Mac Catalyst).
#
#   run-on-mac.sh [--behind] [launch arguments…]
#
# --behind opens it without taking the screen. The app is put in
# /Applications, where Spotlight finds it.
#
# Signed with the team's development certificate, so that it holds the iCloud
# rights: without them it cannot see the shared library. Needs the Apple
# account signed in to Xcode (Settings > Accounts). Its library is its own, in
# ~/Library/Application Support/Pinkha, until it joins the one in iCloud
# (Settings > Advanced > Library in files).
set -euo pipefail
cd "$(dirname "$0")/../.."

BEHIND=()
if [ "${1:-}" = "--behind" ]; then BEHIND=(-g); shift; fi

# Automatic signing would create a certificate where none is: the team's quota
# is shared with the ONT apps.
IDENTITIES="$(security find-identity -v -p codesigning)"
if [[ "$IDENTITIES" != *'"Apple Development: '* ]]; then
    echo "✗ No Apple Development certificate in the keychain." >&2
    exit 1
fi

./utilities/scripts/ensure-ffi-fresh.sh
[ -f app/Config/Secrets.xcconfig ] || cp app/Config/Secrets.xcconfig.example app/Config/Secrets.xcconfig
(cd app && xcodegen generate >/dev/null)
./utilities/scripts/patch-app-icon.rb >/dev/null

BUILD=(-project app/Pinkha.xcodeproj -scheme Pinkha
       -destination 'platform=macOS,arch=arm64,variant=Mac Catalyst'
       CODE_SIGN_STYLE=Automatic)

LOG="$(mktemp -t pinkha-mac)"
echo "→ Build…"
if ! xcodebuild build "${BUILD[@]}" -allowProvisioningUpdates -allowProvisioningDeviceRegistration \
    > "$LOG" 2>&1; then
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
SIGNATURE="$(codesign -dvv "$APP" 2>&1 || true)"
if [ -d "$APP" ] && [[ "$SIGNATURE" != *"Signature=adhoc"* ]] \
    && [[ "$SIGNATURE" != *"Authority=Apple Development: "* ]]; then
    echo "✗ $APP was not put there by this script — left as it is." >&2
    exit 1
fi
# One Pinkha on this Mac, the newest: the others are closed, then removed.
# A simulator's Pinkha has no Contents/MacOS, and is left alone.
RUNNING='Pinkha\.app/Contents/MacOS/Pinkha( |$)'
if pkill -f "$RUNNING"; then
    while pgrep -f "$RUNNING" >/dev/null; do sleep 0.2; done
fi
rm -rf "$APP"
ditto "$PRODUCTS/Pinkha.app" "$APP"
# The copies left among build products, this one's included: all of them
# answer to the same name, and Xcode makes them again at will.
LSREGISTER=/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister
for copy in "$PRODUCTS/Pinkha.app" \
    "$HOME"/Library/Developer/Xcode/DerivedData/Pinkha-*/Build/Products/*-maccatalyst/Pinkha.app; do
    [ -d "$copy" ] || continue
    "$LSREGISTER" -u "$copy" 2>/dev/null || true
    rm -rf "$copy"
done

# `ditto` keeps the build's old folder date, and macOS keeps drawing the icon it
# cached under that date.
touch "$APP"
"$LSREGISTER" -f "$APP"

open ${BEHIND[@]+"${BEHIND[@]}"} "$APP" --args "$@"
echo "✓ Pinkha is open."
