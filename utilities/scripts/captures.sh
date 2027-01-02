#!/usr/bin/env bash

# Les captures d'écran pour l'App Store.
#
#     ./utilities/scripts/captures.sh
#
# Porté de `scripts/captures.sh` d'ONTBibleApp (PRO-164). Chaque garde y a été
# payée par une vraie fiche ratée ; les commentaires gardent la raison.
#
# ## Pourquoi un script et pas quelques captures à la main
#
# Une capture reprise à la main après chaque changement visuel finit par montrer
# une version qui n'existe plus : on refait celle qui saute aux yeux, on oublie
# les autres, et la fiche devient un collage de plusieurs époques. Ici, une
# commande les refait toutes.
#
# ## Jamais la bibliothèque de l'auteur
#
# L'app est lancée avec `--store-screenshots` : base **éphémère**, remplie par
# `seed_demo_library` (Rust) d'un contenu inventé. `seed_demo_library` refuse
# d'ailleurs une bibliothèque qui contient déjà quelque chose.
#
# ## Les deux tailles qu'Apple exige
#
# | simulateur | taille | pourquoi |
# |---|---|---|
# | `Pinkha Pro Max` | 1320 × 2868 | 6,9″, obligatoire ; Apple réduit pour les autres |
# | `Pinkha iPadOS` | 2064 × 2752 ou 2048 × 2732 | 13″, obligatoire : l'app tourne sur iPad |
#
# `utilities/scripts/simulateur.py` le vérifie sur une vraie capture avant que
# rien ne soit construit.
#
# ## Comment l'app est conduite
#
# Par l'argument de lancement `--screen`, pas par `simctl openurl` : un lien
# ouvert de l'extérieur déclenche une confirmation système qui se retrouve au
# milieu de la capture, et qui survit aux relancements.
#
# Sortie : `app/Captures/iphone-6.9/` et `app/Captures/ipad-13/`, ce que lit
# `.github/scripts/fiche.py`.

set -euo pipefail

cd "$(dirname "$0")/../.."

SORTIE="app/Captures"
BUNDLE="com.gloiiire.pinkha"
DD="${TMPDIR:-/tmp}/pinkha-captures-dd"

# Ce que montre chaque affiche, dans l'ordre de la fiche.
ECRANS=(
  "library"   # la bibliothèque : récents, épinglés, étagères
  "leaf"      # une feuille ouverte : couverture, icône, blocs
  "book"      # un book ouvert, en table
  "recents"   # le Bureau : les cartes des feuilles lues
)

etape() { printf '\n\033[1m── %s\033[0m\n' "$1"; }

# Une capture presque uniforme est une app qui n'avait pas fini de charger.
#
# Ce qu'on mesure, c'est du **contenu**, pas de la lumière : un écran vide est
# uniforme quelle que soit sa couleur, un écran rendu porte du texte, des
# cartes, des bords. ONT mesurait la luminance moyenne et a refusé une capture
# parfaite en thème sombre ; l'écart-type sépare les deux sans rien supposer du
# thème. Bibliothèque standard seulement (pas de numpy sur la machine) : la
# capture passe en BMP par `sips`, plus simple à lire qu'un PNG compressé.
verifier() {
  local png="$1" bmp
  bmp="$(mktemp -t pinkha-capture).bmp"
  sips -s format bmp "$png" --out "$bmp" >/dev/null
  python3 - "$png" "$bmp" <<'PY'
import statistics, struct, sys

png, bmp = sys.argv[1], sys.argv[2]
data = open(bmp, "rb").read()
debut = struct.unpack_from("<I", data, 10)[0]
largeur, hauteur = struct.unpack_from("<ii", data, 18)
bits = struct.unpack_from("<H", data, 28)[0]
pas = bits // 8
ligne = (largeur * pas + 3) & ~3
gris = []
for y in range(0, abs(hauteur), 8):
    base = debut + y * ligne
    for x in range(0, largeur, 8):
        b, g, r = data[base + x * pas : base + x * pas + 3]
        gris.append(0.299 * r + 0.587 * g + 0.114 * b)
contraste = statistics.pstdev(gris)
assez = contraste > 12
print(f"  {png}  {largeur}×{abs(hauteur)}  {'✓' if assez else '✗ ÉCRAN VIDE'}"
      f"  (contraste {contraste:.1f})")
sys.exit(0 if assez else 1)
PY
  local statut=$?
  rm -f "$bmp"
  return $statut
}

serie() {
  local sim="$1" dossier="$2"
  mkdir -p "$SORTIE/$dossier"
  rm -f "$SORTIE/$dossier"/*.png

  xcrun simctl bootstatus "$sim" -b >/dev/null 2>&1

  # La langue, imposée : la fiche est en anglais (en-US), et un simulateur
  # garde celle de sa dernière séance — l'iPad affichait chez ONT une date
  # dans une autre langue que l'app. Relue au démarrage seulement.
  xcrun simctl spawn "$sim" defaults write "Apple Global Domain" \
    AppleLanguages -array en-US >/dev/null 2>&1 || true
  xcrun simctl spawn "$sim" defaults write "Apple Global Domain" \
    AppleLocale -string en_US >/dev/null 2>&1 || true
  xcrun simctl shutdown "$sim" >/dev/null 2>&1 || true
  xcrun simctl bootstatus "$sim" -b >/dev/null 2>&1

  # **Désinstaller avant d'installer** : `install` par-dessus garde le
  # conteneur, donc les réglages de la dernière séance (thème, accent…).
  # ONT a eu une fiche dans deux thèmes à cause de ça.
  xcrun simctl uninstall "$sim" "$BUNDLE" >/dev/null 2>&1 || true
  xcrun simctl install "$sim" "$APP"

  # **L'apparence, imposée** : le parchemin de Pinkha, choix de l'auteur du
  # 2027-01-02 (le clair avant lui). Il est posé au lancement, plus bas ;
  # le simulateur, lui, reste en clair, comme le parchemin.
  xcrun simctl ui "$sim" appearance light >/dev/null 2>&1 || true

  # La barre d'état, figée : 9:41, réseau plein, pile pleine. `discharging` et
  # non `charged`, qui peint une pile verte avec un éclair — la seule tache de
  # couleur vive de l'affiche.
  xcrun simctl status_bar "$sim" override \
    --time "9:41" \
    --dataNetwork wifi --wifiMode active --wifiBars 3 \
    --cellularMode active --cellularBars 4 \
    --batteryState discharging --batteryLevel 100 >/dev/null 2>&1 || true

  local i=1
  for ecran in "${ECRANS[@]}"; do
    # Sur iPad, la Library seule est un volet vide : la feuille ouverte la
    # montre déjà à côté d'elle.
    [ "$dossier" = ipad-13 ] && [ "$ecran" = library ] && continue
    xcrun simctl terminate "$sim" "$BUNDLE" >/dev/null 2>&1 || true
    sleep 2
    # Un Bureau vide ne montre rien : ses cartes sont posées d'avance.
    local bureau=(); [ "$ecran" = recents ] && bureau=(--ui-test-recents)
    xcrun simctl launch "$sim" "$BUNDLE" --store-screenshots --screen "$ecran" \
      -pinkha.settings.appearance parchment ${bureau[@]+"${bureau[@]}"} >/dev/null
    # Écran d'ouverture, base remplie, navigation : une capture prise trop
    # tôt rend l'écran d'ouverture.
    sleep 8
    local f="$SORTIE/$dossier/$(printf '%02d' $i)-$ecran.png"
    # Écart avec ONT : la capture passe par un dossier temporaire. Le dépôt
    # vit sur un SSD externe, et le service des simulateurs n'a pas le droit
    # d'y écrire (« Operation not permitted », protection des volumes
    # amovibles de macOS). ONT, sur le disque interne, ne le voit pas.
    local brut="${TMPDIR:-/tmp}/pinkha-capture-$$.png"
    xcrun simctl io "$sim" screenshot "$brut" >/dev/null 2>&1
    mv "$brut" "$f"
    verifier "$f"
    i=$((i + 1))
  done

  xcrun simctl status_bar "$sim" clear >/dev/null 2>&1 || true
}

etape "Les simulateurs"
# **Éphémères** (décision de l'auteur, 2026-12-09) : créés pour la série,
# supprimés après, quoi qu'il arrive. Le rangement est posé AVANT de les
# prendre : posé après, une interruption entre les deux le manquerait.
# `--rendre` ne supprime que ce que `--prendre` a créé — un « Pinkha Pro Max »
# qui existait déjà est emprunté et laissé en place.
JETABLE=./utilities/scripts/simulateur-jetable.sh
rendre_les_simulateurs() {
  "$JETABLE" --rendre "Pinkha Pro Max" || true
  "$JETABLE" --rendre "Pinkha iPadOS" || true
}
trap rendre_les_simulateurs EXIT INT TERM
"$JETABLE" --prendre "Pinkha Pro Max" com.apple.CoreSimulator.SimDeviceType.iPhone-17-Pro-Max >/dev/null
"$JETABLE" --prendre "Pinkha iPadOS" com.apple.CoreSimulator.SimDeviceType.iPad-Air-13-inch-M4 >/dev/null
# Mesurés AVANT de construire : un mauvais appareil se dit en dix secondes.
IPHONE=$(./utilities/scripts/simulateur.py "Pinkha Pro Max" 1320x2868)
IPAD=$(./utilities/scripts/simulateur.py "Pinkha iPadOS" 2064x2752 2048x2732)

etape "Le cœur Rust et le projet"
./utilities/scripts/ensure-ffi-fresh.sh
(cd app && xcodegen generate >/dev/null && ../utilities/scripts/patch-app-icon.rb >/dev/null)

etape "L'app"
xcodebuild -quiet -project app/Pinkha.xcodeproj -scheme Pinkha \
  -configuration Debug \
  -destination 'generic/platform=iOS Simulator' \
  -derivedDataPath "$DD" build
# `-print -quit` plutôt que `| head -1` : sous `pipefail`, `find` tué en
# écrivant dans un tuyau fermé rend 141 et abandonne le script (leçon d'ONT).
APP=$(find "$DD/Build/Products" -maxdepth 3 -name "Pinkha.app" -print -quit)
[ -n "$APP" ] || { echo "Pinkha.app introuvable dans $DD" >&2; exit 1; }

etape "iPhone 6,9″"
serie "$IPHONE" "iphone-6.9"

etape "iPad 13″"
serie "$IPAD" "ipad-13"

printf '\n\033[1m%s\033[0m\n' "→ $SORTIE"
