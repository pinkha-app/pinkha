#!/usr/bin/env bash
#
# Draws the clay pot of PinkhaClayPot on the Mac, off screen, with the very
# sources the app uses.
#
#   render-clay-pot.sh logo  <file.png>   transparent, at the size of bol.png
#   render-clay-pot.sh still <file.png>   what the splash shows with Reduce Motion
#   render-clay-pot.sh glyph <file.png>   the pot as an icon, at the size of an emoji
#   render-clay-pot.sh opening <file.png> the opening of the app, in twelve images
#   render-clay-pot.sh icon  <folder>     a candidate icon next to the current one
#   render-clay-pot.sh sheet <folder>     the pot from eight sides
#
# It never writes in app/Pinkha.icon: the icon ships to testers, so putting a
# candidate there is a decision, not the end of a script.

set -euo pipefail

root="$(cd "$(dirname "$0")/../.." && pwd)"
icon="$root/app/Pinkha.icon"
sources="$root/app/Packages/PinkhaClayPot/Sources/PinkhaClayPot"

if [ $# -ne 2 ]; then
  sed -n '3,15p' "$0" | sed 's/^# \{0,1\}//' >&2
  exit 2
fi
what="$1"
case "$2" in /*) out="$2" ;; *) out="$PWD/$2" ;; esac

work="$(mktemp -d "${TMPDIR:-/tmp}/clay-pot.XXXXXX")"
trap 'rm -rf "$work"' EXIT

xcrun swiftc -O -swift-version 5 -target arm64-apple-macos15.0 \
  "$sources"/Pot{Profile,Mesh,ClayShader,Clay,Studio,Motion,Opening}.swift \
  "$root/utilities/scripts/clay-pot/main.swift" -o "$work/render"

export_icon() {  # <document.icon> <Default|Dark> <file.png>
  "$(xcode-select -p)/../Applications/Icon Composer.app/Contents/Executables/ictool" \
    "$1" --export-image --output-file "$3" --platform iOS --rendition "$2" \
    --width 1024 --height 1024 --scale 2 >/dev/null
}

case "$what" in
  logo)
    mkdir -p "$(dirname "$out")"
    "$work/render" logo "$icon/Assets/bol.png" "$out"
    ;;
  still)
    mkdir -p "$(dirname "$out")"
    # 220 points, at three pixels each: `SplashView`.
    "$work/render" still 660 "$out"
    ;;
  glyph)
    mkdir -p "$(dirname "$out")"
    # The page icon is the largest, about 70 points at three pixels each.
    "$work/render" glyph 240 "$out"
    ;;
  opening)
    mkdir -p "$(dirname "$out")"
    "$work/render" opening "$out"
    ;;
  sheet)
    mkdir -p "$out"
    "$work/render" sheet "$out"
    ;;
  icon)
    mkdir -p "$out"
    rm -rf "$out/Pinkha-candidate.icon"
    cp -R "$icon" "$out/Pinkha-candidate.icon"
    "$work/render" logo "$icon/Assets/bol.png" "$work/bol.png"
    cp "$work/bol.png" "$out/Pinkha-candidate.icon/Assets/bol.png"
    cp "$work/bol.png" "$out/pot-candidate.png"
    for rendition in Default Dark; do
      name="$(printf '%s' "$rendition" | tr '[:upper:]' '[:lower:]')"
      export_icon "$icon" "$rendition" "$out/icon-current-$name.png"
      export_icon "$out/Pinkha-candidate.icon" "$rendition" "$out/icon-candidate-$name.png"
    done
    # Left the current icon, right the candidate.
    "$work/render" compare "$out/comparison-pot.png" "$icon/Assets/bol.png" "$out/pot-candidate.png"
    "$work/render" compare "$out/comparison-icon.png" \
      "$out/icon-current-default.png" "$out/icon-candidate-default.png" \
      "$out/icon-current-dark.png" "$out/icon-candidate-dark.png"
    ;;
  *) echo "unknown: $what" >&2; exit 2 ;;
esac
