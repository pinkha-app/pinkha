#!/usr/bin/env bash
#
# Un simulateur le temps d'un travail, puis plus rien.
#
#   udid=$(./utilities/scripts/simulateur-jetable.sh --prendre "Pinkha SIM")
#   ./utilities/scripts/simulateur-jetable.sh --rendre "Pinkha SIM"
#
# Porté de `scripts/simulateur-jetable.sh` d'ONTBibleApp (2026-12-09).
#
# ## Pourquoi
#
# Mot de l'auteur, le 9 décembre 2026 :
#
#     « en vrai je ne les utilise jamais moi-même les sim, donc il peut très
#       bien en rester zéro dès que les jobs sont terminés — comme ça ça
#       m'économise aussi de la place sur mon MacBook »
#
# Mesures d'ONT le même jour : créer 0,4 s, amorcer 17,5 s ; un simulateur
# neuf pèse 348 Mo, le même après des mois 4,4 Go — les apps installées et les
# caches qui s'empilent. Une vingtaine de secondes par travail, contre des
# gigaoctets rendus.
#
# > **Un simulateur ne grossit pas parce qu'il existe, mais parce qu'il dure.**
#
# Et **éteindre ne rend rien** : un simulateur éteint garde tout son poids.
# C'est la suppression qui rend la place.
#
# ## Trois garanties
#
# 1. **Le nom reste celui que les scripts attendent** (« Pinkha SIM »,
#    « Pinkha Pro Max »…), pour que rien d'autre n'ait à changer.
# 2. **On ne supprime que ce qu'on a créé.** Un simulateur qui porte déjà ce
#    nom est *emprunté* : pas de marque, donc `--rendre` n'y touche pas.
#    La marque retient l'UDID, pas le nom.
# 3. **Le rangement se pose avant le travail**, dans un `trap` de l'appelant
#    (voir `captures.sh`) : posé après, une interruption le manquerait — et
#    c'est justement le cas où l'on oublie de nettoyer.
#
# ## Le modèle et le runtime
#
# Le modèle est le second argument (iPhone 17 Pro par défaut). Le runtime est
# `PINKHA_SIM_RUNTIME`, sinon le **plus récent runtime iOS générique**
# installé — pas un numéro écrit en dur, qui casserait à la mise à jour
# d'Xcode. « Générique » écarte les runtimes propres à un appareil
# (`iOS-27-2-iPhone19-4`, celui de l'iPhone Duo).
#
# ## Les runtimes restent
#
# Ils ne partent pas avec les simulateurs, et c'est voulu : sans eux, créer
# demanderait de retélécharger des gigaoctets.

set -euo pipefail

readonly DEFAUT_MODELE="com.apple.CoreSimulator.SimDeviceType.iPhone-17-Pro"

# Hors du dépôt, par utilisateur et par nom : deux sessions qui travaillent en
# même temps ne rendent pas le simulateur l'une de l'autre.
marque() {
  local cle
  cle=$(printf '%s' "$1" | tr -c 'A-Za-z0-9' '_')
  printf '%s/pinkha-simulateur-jetable-%s-%s' "${TMPDIR:-/tmp}" "$(id -u)" "$cle"
}

runtime() {
  if [ -n "${PINKHA_SIM_RUNTIME:-}" ]; then
    printf '%s' "$PINKHA_SIM_RUNTIME"
    return
  fi
  xcrun simctl list runtimes available -j | python3 -I -c '
import json, re, sys
generiques = [
    r for r in json.load(sys.stdin)["runtimes"]
    if re.fullmatch(r"com\.apple\.CoreSimulator\.SimRuntime\.iOS-\d+-\d+", r["identifier"])
]
if not generiques:
    sys.exit("aucun runtime iOS installé")
def version(r):
    return tuple(int(p) for p in r["version"].split("."))
print(max(generiques, key=version)["identifier"])
'
}

udid_de() {
  xcrun simctl list devices available -j | python3 -I -c '
import json, sys
nom = sys.argv[1]
trouves = [d["udid"] for v in json.load(sys.stdin)["devices"].values() for d in v if d["name"] == nom]
print(trouves[0] if trouves else "")
' "$1"
}

prendre() {
  local nom="$1" modele="${2:-$DEFAUT_MODELE}"
  local existant
  existant=$(udid_de "$nom")
  if [ -n "$existant" ]; then
    echo "« $nom » existait déjà — emprunté, il ne sera pas supprimé." >&2
    printf '%s\n' "$existant"
    return 0
  fi
  local rt udid
  rt=$(runtime)
  udid=$(xcrun simctl create "$nom" "$modele" "$rt")
  printf '%s' "$udid" > "$(marque "$nom")"
  echo "« $nom » créé (${udid:0:8}, ${modele##*.} sur ${rt##*.}) — il sera rendu à la fin." >&2
  printf '%s\n' "$udid"
}

rendre() {
  local nom="$1" fichier udid
  fichier=$(marque "$nom")
  if [ ! -f "$fichier" ]; then
    echo "  « $nom » : rien à rendre — il n'avait pas été créé ici" >&2
    return 0
  fi
  udid=$(cat "$fichier")
  rm -f "$fichier"
  # Éteindre avant de supprimer : un simulateur amorcé garde ses fichiers
  # ouverts, et la place revient alors plus tard, ou pas du tout.
  xcrun simctl shutdown "$udid" 2>/dev/null || true
  if xcrun simctl delete "$udid" 2>/dev/null; then
    echo "  rendu : « $nom » (${udid:0:8})" >&2
  else
    echo "  « $nom » (${udid:0:8}) n'a pas pu être rendu" >&2
  fi
}

case "${1:-}" in
  --prendre) [ -n "${2:-}" ] || { echo "usage : $0 --prendre <nom> [modèle]" >&2; exit 64; }
             prendre "$2" "${3:-}" ;;
  --rendre)  [ -n "${2:-}" ] || { echo "usage : $0 --rendre <nom>" >&2; exit 64; }
             rendre "$2" ;;
  --runtime) runtime; echo ;;
  *)
    echo "usage : $0 --prendre <nom> [modèle] | --rendre <nom> | --runtime" >&2
    exit 64
    ;;
esac
