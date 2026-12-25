#!/bin/bash
# Build + install + launch Pinkha on the connected iPhone.
# Equivalent of pressing Cmd+R in Xcode but driven from the CLI so an agent
# can run it without IDE focus. Use after any change that touches Swift or
# the XCFramework — the Rust-only `cargo test` doesn't tell you whether the
# app actually launches.
#
# Two device IDs in play (one for Xcode, one for devicectl) — both extracted
# automatically. Override with $DEVICE_ID / $XCODE_DEVICE_ID env vars when
# more than one iPhone is connected.
set -euo pipefail

cd "$(dirname "$0")/../.."   # → repo root (utilities/scripts/.. = utilities, ../.. = repo)

# ── Fraîcheur du FFI — AVANT de chercher l'iPhone ─────────────────────────
# Un xcframework désaccordé des bindings tue l'app au lancement
# (`uniffiEnsurePinkhaInitialized` → fatalError). Vu en prod : Sentry
# APPLE-IOS-1S. Cf. ensure-ffi-fresh.sh pour le détail.
#
# Et il doit précéder la détection : `xcodebuild -showdestinations` résout
# les paquets SwiftPM, dont PinkhaFFI qui pointe sur `pinkha.xcframework`.
# Dans un worktree neuf ce dossier n'existe pas encore, la résolution échoue,
# et la détection concluait « iPhone introuvable — déverrouille-le » alors
# que l'iPhone était là. Vu le 2026-12-15 : deux sessions trompées.
./utilities/scripts/ensure-ffi-fresh.sh

# ── DEVELOPER_DIR sanity ──────────────────────────────────────────────────
# If the caller's shell has DEVELOPER_DIR pointing somewhere that doesn't
# exist (Xcode-beta uninstalled, agents inheriting a stale value from a
# parent process), every `xcrun` call crashes with `missing DEVELOPER_DIR
# path` and the script silently falls back to "no device found". Detect
# + recover so the script works regardless of the calling env.
if [[ -n "${DEVELOPER_DIR:-}" && ! -d "$DEVELOPER_DIR" ]]; then
    echo "⚠ DEVELOPER_DIR=$DEVELOPER_DIR does not exist — falling back to /Applications/Xcode.app." >&2
    unset DEVELOPER_DIR
fi
if [[ -z "${DEVELOPER_DIR:-}" && -d /Applications/Xcode.app/Contents/Developer ]]; then
    export DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer
fi

# ── Project — BEFORE looking for the iPhone ───────────────────────────────
# `xcodebuild -showdestinations` reads the project: with an unreadable
# project.pbxproj it lists nothing, and the search below blamed the iPhone.
# Seen on 2026-12-25.

# Prune iCloud Drive conflict copies before regenerating — repo lives
# in iCloud which auto-creates "Foo 2.swift", "Pinkha 3.xcodeproj" etc.
# on sync conflicts. They confuse Xcode and bloat the tree.
# `|| true` : `find -delete` renvoie non-zero des qu'il ne peut pas parcourir
# un dossier, et `set -e` tuait alors le script en silence — juste apres avoir
# resolu l'appareil, donc sans le moindre message. Meme piege que la detection
# de destination plus haut. Un menage optionnel ne doit pas couler le lancement.
find app -name "* [2-9].swift" -delete 2>/dev/null || true
find app -name "* [2-9].xcodeproj" -type d -exec rm -rf {} + 2>/dev/null || true
find utilities/scripts -name "* [2-9].sh" -delete 2>/dev/null || true

echo "→ Regenerating Pinkha.xcodeproj (xcodegen)…"
(cd app && xcodegen generate >/dev/null)

# xcodegen doesn't register the .icon bundle with the wrapper.icon file
# type that actool expects. The Ruby patch redoes that step idempotently.
# Le patch d'icone tourne desormais en `options.postGenCommand` dans
# app/project.yml — xcodegen l'a donc deja execute juste au-dessus. On garde
# l'appel explicite en filet, au bon chemin (il a demenage dans utilities/).
if [ -f "utilities/scripts/patch-app-icon.rb" ]; then
    ./utilities/scripts/patch-app-icon.rb >/dev/null
fi

# ── Device discovery ──────────────────────────────────────────────────────────
# devicectl uses CoreDevice UUIDs; xcodebuild needs the Apple Mobile Device ID
# (hardware-serial-derived). They look identical at a glance but aren't
# interchangeable.

# Le filtre `reality == "physical"` n'est pas cosmétique : devicectl liste
# AUSSI les simulateurs, et un simulateur d'iPhone a un `productType` qui
# commence par "iPhone" comme un vrai téléphone. Sans lui, `head -1` peut
# rendre un simulateur — au hasard de l'ordre JSON — et l'installation
# échoue sur un message trompeur :
#
#   ERROR: The capability "Install Application" is not supported by this device
#
# qui laisse croire à un problème d'appairage ou de provisioning alors que
# la cible n'est simplement pas un appareil. Vu pour de vrai le 2026-08-10 :
# un simulateur nommé "CoAsso" masquait l'iPhone.
# One record, both ids: `identifier` (CoreDevice, for devicectl) and
# `hardwareProperties.udid` (for xcodebuild) of the SAME iPhone.
IPHONE="$(xcrun devicectl list devices --json-output - 2>/dev/null \
    | jq -r '.result.devices[]
        | select((.connectionProperties.tunnelState == "connected"
                  or .connectionProperties.tunnelState == "disconnected")
                 and (.hardwareProperties.reality == "physical")
                 and (.hardwareProperties.productType // "" | startswith("iPhone")))
        | "\(.identifier) \(.hardwareProperties.udid // "")"' \
    | head -1 || true)"
DEVICE_ID="${DEVICE_ID:-${IPHONE%% *}}"
IPHONE_UDID="${IPHONE#* }"
if [[ -z "$DEVICE_ID" ]]; then
    echo "✗ No connected iPhone found (xcrun devicectl)." >&2
    exit 1
fi

# xcodebuild needs the hardware UDID, which devicectl already gave us for the
# iPhone it found. It used to take the FIRST non-simulator iOS line of
# `xcodebuild -showdestinations` instead — a rank where a name was meant: on
# 2026-12-15 that line was a locked iPad, and the build waited on the iPad
# until it timed out ("needs to be unlocked") while the iPhone sat unlocked.
#
# Listing is still awaited, for THAT id: xcodebuild lists a connected iPhone
# only intermittently (eligibility lags behind `devicectl`, notably right
# after unlocking). One miss is not an absent device.
#
# `|| true` is load-bearing, not defensive noise. Under `set -euo pipefail`,
# a substitution whose pipeline finds nothing exits non-zero and kills the
# script AT THE ASSIGNMENT — so the explicit error below was unreachable and
# the script died in total silence. It cost a debugging session.
find_xcode_device_id() {
    [[ -n "$IPHONE_UDID" ]] || return 0
    xcodebuild -project app/Pinkha.xcodeproj -scheme Pinkha -showdestinations 2>/dev/null \
        | grep 'platform:iOS,' \
        | grep -F "id:$IPHONE_UDID" \
        | head -1 \
        | sed -nE 's/.*id:([0-9A-Fa-f-]+).*/\1/p' || true
}

XCODE_DEVICE_ID="${XCODE_DEVICE_ID:-}"
if [[ -z "$XCODE_DEVICE_ID" ]]; then
    for attempt in 1 2 3; do
        XCODE_DEVICE_ID="$(find_xcode_device_id)"
        [[ -n "$XCODE_DEVICE_ID" ]] && break
        [[ $attempt -lt 3 ]] && { echo "… device not listed yet, retrying ($attempt/3)"; sleep 2; }
    done
fi
if [[ -z "$XCODE_DEVICE_ID" ]]; then
    echo "✗ No xcodebuild-side iPhone destination found after 3 attempts." >&2
    echo "  devicectl sees: ${DEVICE_ID:-none}" >&2
    echo "  Unlock the iPhone, keep it connected, and retry." >&2
    echo "  Override with: XCODE_DEVICE_ID=<hardware-udid> $0" >&2
    exit 1
fi

echo "→ Building for device ${XCODE_DEVICE_ID}…"
xcodebuild build -quiet \
    -project app/Pinkha.xcodeproj \
    -scheme Pinkha \
    -destination "id=$XCODE_DEVICE_ID" \
    -allowProvisioningUpdates

# ── Résolution du .app ────────────────────────────────────────────────────
# Demander le chemin à xcodebuild plutôt que de fouiller DerivedData.
#
# `find DerivedData/Pinkha-*/... | head -1` paraît inoffensif tant qu'il n'y a
# qu'un dossier. Dès qu'il y en a deux — ce qui arrive dès qu'un chemin de
# projet change, y compris via une resync iCloud — `find` rend l'ordre du
# système de fichiers, pas le plus récent. On installe alors silencieusement
# un binaire périmé : le build réussit, l'app se lance, et le code qu'on vient
# d'écrire n'est pas dedans. Le symptôme est indiscernable d'un changement qui
# ne fonctionne pas, et fait conclure faux.
resolve_app_path() {
    local destination="$1" products_dir
    products_dir=$(xcodebuild -project app/Pinkha.xcodeproj -scheme Pinkha \
        -destination "$destination" -showBuildSettings 2>/dev/null \
        | awk -F' = ' '/ BUILT_PRODUCTS_DIR /{print $2; exit}')
    [ -n "$products_dir" ] && [ -d "$products_dir/Pinkha.app" ] || return 1
    printf '%s\n' "$products_dir/Pinkha.app"
}

APP_PATH=$(resolve_app_path "id=$DEVICE_ID" || true)
if [[ -z "$APP_PATH" ]]; then
    echo "✗ Build succeeded but Pinkha.app not found in DerivedData." >&2
    exit 1
fi

echo "→ Installing on device ${DEVICE_ID}…"
xcrun devicectl device install app --device "$DEVICE_ID" "$APP_PATH" >/dev/null

echo "→ Launching com.gloiiire.pinkha…"
xcrun devicectl device process launch --device "$DEVICE_ID" com.gloiiire.pinkha >/dev/null

echo "✓ Pinkha lancée sur l'iPhone."
