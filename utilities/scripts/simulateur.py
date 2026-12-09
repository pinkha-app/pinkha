#!/usr/bin/env python3

"""Le simulateur des captures, démarré et vérifié.

    ./utilities/scripts/simulateur.py "Pinkha Pro Max" 1320x2868
    ./utilities/scripts/simulateur.py "Pinkha iPadOS" 2064x2752 2048x2732

Rend l'identifiant du simulateur nommé, après l'avoir démarré s'il dormait et
s'être assuré que sa dalle rend une taille que l'App Store accepte.

Porté de `scripts/simulateur.py` d'ONTBibleApp (PRO-164), qui a payé chacune
de ses gardes. Un seul écart : un emplacement de l'App Store accepte parfois
**plusieurs** tailles — l'iPad 13″ prend 2064 × 2752 (iPad Pro) comme
2048 × 2732 (iPad Air) — d'où une liste au lieu d'une paire.

## Des simulateurs nommés, et jetables

« Pinkha Pro Max » et « Pinkha iPadOS » sont créés pour la série par
`simulateur-jetable.sh` et supprimés après (`captures.sh`), depuis la décision
de l'auteur du 2026-12-09 : aucun simulateur ne reste entre deux travaux. Ce
script les retrouve **par leur nom**, comme avant ; un simulateur que
quelqu'un aurait créé sous ce nom est emprunté, pas remplacé.

## Pourquoi on vérifie quand même la taille

Un nom ne dit pas une résolution. Un iPhone « Pro » non Max rend
1206 × 2622, que l'emplacement 6,9″ refuse. La mesure est prise sur une
**vraie capture**, la seule qui ne puisse pas mentir, et **avant** de rien
construire : ce qui n'est pas vérifié tôt se découvre à la fin d'une chaîne de
plusieurs minutes.
"""

import json
import os
import subprocess
import sys
import tempfile


def simctl(*args):
    return subprocess.run(["xcrun", "simctl", *args], capture_output=True, text=True)


def mesurer(udid: str) -> tuple[int, int] | None:
    """La taille de la dalle, relevée sur une vraie capture."""
    with tempfile.TemporaryDirectory() as dossier:
        essai = os.path.join(dossier, "essai.png")
        simctl("io", udid, "screenshot", essai)
        if not os.path.exists(essai):
            return None
        sortie = subprocess.run(
            ["sips", "-g", "pixelWidth", "-g", "pixelHeight", essai],
            capture_output=True,
            text=True,
        ).stdout
    valeurs = [int(l.split(":")[1]) for l in sortie.splitlines() if "pixel" in l]
    return (valeurs[0], valeurs[1]) if len(valeurs) == 2 else None


def demarrer(udid: str) -> None:
    simctl("boot", udid)
    simctl("bootstatus", udid, "-b")


def main() -> None:
    if len(sys.argv) < 3:
        sys.exit(f"usage : {sys.argv[0]} <nom> <LxH> [<LxH>…]")
    nom = sys.argv[1]
    tailles = [tuple(int(v) for v in t.split("x")) for t in sys.argv[2:]]

    appareils = json.loads(simctl("list", "devices", "-j").stdout)["devices"]
    trouves = [
        (d["udid"], d["state"])
        for liste in appareils.values()
        for d in liste
        if d["name"] == nom and d.get("isAvailable", True)
    ]
    if not trouves:
        sys.exit(
            f"le simulateur « {nom} » n'existe pas.\n"
            f"  Créez-le, ou renommez celui qui doit servir : "
            f"xcrun simctl rename <udid> \"{nom}\""
        )
    if len(trouves) > 1:
        sys.exit(f"{len(trouves)} simulateurs s'appellent « {nom} » — renommez les autres.")
    udid, etat = trouves[0]

    if etat != "Booted":
        demarrer(udid)

    vue = mesurer(udid)
    if vue is None:
        sys.exit(f"« {nom} » n'a rendu aucune capture — a-t-il démarré ?")

    # Le paysage, rattrapé par un redémarrage : `simctl` ne sait pas tourner
    # un appareil, et redémarrer rend l'orientation par défaut sans interface
    # ni permission. Seulement sur l'échange exact — une autre taille n'est
    # pas une rotation, c'est le mauvais appareil.
    if (vue[1], vue[0]) in tailles:
        print(f"  « {nom} » était en paysage — redémarrage", file=sys.stderr)
        simctl("shutdown", udid)
        demarrer(udid)
        vue = mesurer(udid)

    if vue not in tailles:
        attendues = " ou ".join(f"{l} × {h}" for l, h in tailles)
        sys.exit(
            f"« {nom} » rend du {vue[0]} × {vue[1]}, or l'App Store attend {attendues}.\n"
            f"  Donnez ce nom à un simulateur qui a la bonne dalle."
        )

    print(udid)


if __name__ == "__main__":
    main()
