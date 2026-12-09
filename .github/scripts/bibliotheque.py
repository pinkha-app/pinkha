#!/usr/bin/env python3
"""Poser les images de vitrine dans l'Asset Library d'Apple.

Porté depuis ONTBibleApp (`.github/scripts/bibliotheque.py`, origin/device du
2026-12-09), qui a découvert cette API en marchant le 8 décembre 2026. Les
noms de champs ci-dessous viennent des refus du serveur, pas de la
documentation : voir les commentaires de `poser`.

## Il ne se nomme pas `vitrine.py`

Ce fichier parle à la **bibliothèque** d'Apple. Les images, elles, sont
composées par `app/Captures/vitrine-app-store/composer.py`. Deux gestes, deux
noms.

## La vitrine n'est pas les captures

Depuis le 5 octobre 2026, une fiche App Store porte des images au-delà de ses
captures : un en-tête de page produit et une image de résultat de recherche.

    les captures   dans la VERSION, par taille d'appareil, avec empreinte MD5
    la vitrine     dans la BIBLIOTHÈQUE de l'app, sans empreinte

## Trois gestes, et le deuxième est celui qu'on oublie

    1. monter     POST appAssetLibraryImages, PUT des octets, PATCH uploaded
    2. placer     POST appAssetLibraryPlacements — sur une LOCALISATION DE VERSION
    3. soumettre  un reviewSubmissionItem par image, relation `appAssetLibraryImage`

  Une image dans la bibliothèque n'est pas une image sur la fiche. Il faut
  dire OÙ.

## Écart avec ONT : ce fichier ne soumet pas tout seul

Apple n'accepte **qu'une** soumission de revue ouverte par plateforme. La
vitrine part donc forcément avec la version. Chez ONT, ce script ouvrait et
envoyait sa propre soumission ; chez Pinkha, `fiche.yml` monte et place
(sans rien soumettre, comme le reste de la fiche), puis `soumettre.py` dépose
version **et** images dans la même soumission, et l'envoie une fois.

Décision de l'auteur, 2026-12-09 : la première soumission part avec sa
vitrine. `--soumettre` reste pour mettre à jour la vitrine seule, plus tard.

## Il ne fait jamais échouer une livraison

L'API est récente et mal documentée. Une vitrine manquante est une ligne
`::warning::` dans le journal, et deux glissés-déposés dans App Store
Connect → Asset Library ; un binaire retenu pour une image décorative serait
un échec.
"""

import argparse
import pathlib
import sys
import time

import requests

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
from asc import Client, application, localisation  # noqa: E402

RACINE = pathlib.Path(__file__).resolve().parents[2]
VITRINE = RACINE / "app" / "Captures" / "vitrine-app-store"

# Chaque image et l'emplacement qu'elle occupe, d'après
# `AppAssetLibraryPlacementType` (spec OpenAPI d'Apple 4.6.1, relevée par ONT).
# Les tailles sont dans le nom : Apple refuse une image mal dimensionnée avec
# son propre message, plus clair que le nôtre.
#
# Pas d'« universelle » 5244×2950 : aucune valeur de l'énumération ne la
# place, sinon des emplacements publicitaires. ONT la garde en bibliothèque
# sans placement ; Pinkha n'en a pas besoin.
PLACEMENTS = {
    "en-tete-3840x1646.png": "PRODUCT_PAGE_HEADER_ASSET",
    "recherche-3840x2560.png": "APP_STORE_SEARCH_RESULTS_ASSET",
}

# États d'une image déjà partie en revue, ou revenue : on ne la redépose pas.
# Les douze valeurs sont dans `AppAssetLibraryAssetState`.
PARTIES = {"READY_FOR_REVIEW", "WAITING_FOR_REVIEW", "IN_REVIEW",
           "ACCEPTED", "APPROVED", "ARCHIVED"}

# Les versions où un placement peut encore se poser.
MODIFIABLES = ("PREPARE_FOR_SUBMISSION", "DEVELOPER_REJECTED", "REJECTED")

TOURS = 20
PAUSE = 6


def bibliotheque(c: Client, app: str) -> str:
    """L'identifiant de l'Asset Library de l'app."""
    return c.get(f"apps/{app}/assetLibrary")["data"]["id"]


def inventaire(c: Client, lib: str) -> dict[str, dict]:
    """Ce que la bibliothèque contient déjà, par nom de fichier.

    **L'idempotence est à ce prix.** Une image reposée à chaque passage
    s'empilerait en double, et Apple servirait l'une des deux sans dire
    laquelle.
    """
    return {
        i["attributes"].get("fileName", ""): {
            "id": i["id"],
            "etat": i["attributes"].get("state", "?"),
        }
        for i in c.get(f"appAssetLibraries/{lib}/images", limit=200)["data"]
    }


def corps_reservation(nom: str, taille: int, lib: str) -> dict:
    """La réservation d'une image.

    **`category` et `assetLibrary`, et c'est Apple qui les a nommés.** ONT est
    parti avec `assetCategory` et `appAssetLibrary`, devinés d'après des
    sources tierces ; le serveur a répondu le 8 décembre 2026 que ni l'un ni
    l'autre n'existait, et a donné les bons noms. La référence publique ne les
    porte pas.

    Pas de `sourceFileChecksum`, ni ici ni au `PATCH` : contrairement aux
    captures, cette API refuse la requête qui en porte un.
    """
    return {
        "data": {
            "type": "appAssetLibraryImages",
            "attributes": {
                "fileName": nom,
                "fileSize": taille,
                "category": "CREATIVE_ASSETS",
            },
            "relationships": {
                "assetLibrary": {"data": {"type": "appAssetLibraries", "id": lib}}
            },
        }
    }


def poser(c: Client, lib: str, chemin: pathlib.Path) -> str | None:
    """Monter une image, et attendre qu'Apple l'ait digérée."""
    octets = chemin.read_bytes()
    reserve = c.post(
        "appAssetLibraryImages", corps_reservation(chemin.name, len(octets), lib)
    )["data"]

    # **Le jeton d'API ne part PAS aux adresses de téléversement.** Elles sont
    # signées et temporaires ; y joindre l'en-tête d'autorisation ferait
    # refuser la requête. On n'emploie que les en-têtes rendus.
    for morceau in reserve["attributes"]["uploadOperations"]:
        requests.request(
            morceau["method"],
            morceau["url"],
            headers={h["name"]: h["value"] for h in morceau["requestHeaders"]},
            data=octets[morceau["offset"]: morceau["offset"] + morceau["length"]],
            timeout=180,
        ).raise_for_status()

    c.patch(
        f"appAssetLibraryImages/{reserve['id']}",
        {
            "data": {
                "type": "appAssetLibraryImages",
                "id": reserve["id"],
                "attributes": {"uploaded": True},
            }
        },
    )

    # **On attend l'état, on ne le suppose pas.** Une image restée en
    # `UPLOAD_COMPLETE` n'apparaît nulle part, et rien ne le dit.
    for _ in range(TOURS):
        etat = c.get(f"appAssetLibraryImages/{reserve['id']}")["data"][
            "attributes"].get("state", "?")
        if etat not in ("UPLOAD_COMPLETE", "AWAITING_UPLOAD"):
            print(f"  {chemin.name} → {etat}")
            return reserve["id"]
        time.sleep(PAUSE)
    print(f"  {chemin.name} : encore en UPLOAD_COMPLETE après {TOURS * PAUSE} s")
    return None


def localisation_a_garnir(c: Client, app: str) -> str | None:
    """La localisation d'une version iOS en préparation, s'il y en a une.

    Un en-tête de page produit n'est pas une propriété de l'app : c'est une
    propriété d'une VERSION, dans une LANGUE. Sans version modifiable, il n'y
    a nulle part où le poser. Envoyer l'image seule fait répondre à Apple
    « missing a required combination of fields », sans dire laquelle.
    """
    versions = [
        v for v in c.get(f"apps/{app}/appStoreVersions", limit=50)["data"]
        if v["attributes"].get("platform") == "IOS"
        and v["attributes"].get("appStoreState") in MODIFIABLES
    ]
    if not versions:
        return None
    locs = c.get(
        f"appStoreVersions/{versions[0]['id']}/appStoreVersionLocalizations"
    )["data"]
    # La vitrine est en anglais : sur la localisation en-US, choisie par son
    # code (voir `asc.localisation`). Absente, le placement est remis à plus
    # tard plutôt que posé sur une autre langue — ce script n'échoue jamais.
    try:
        return localisation(locs)["id"]
    except SystemExit as e:
        print(f"  {e}")
        return None


def corps_placement(image: str, type_de_place: str, loc: str) -> dict:
    return {
        "data": {
            "type": "appAssetLibraryPlacements",
            "attributes": {"placementType": type_de_place},
            "relationships": {
                "image": {"data": {"type": "appAssetLibraryImages", "id": image}},
                "appStoreVersionLocalization": {
                    "data": {"type": "appStoreVersionLocalizations", "id": loc}
                },
            },
        }
    }


def a_soumettre(connues: dict[str, dict]) -> list[str]:
    """Les images qui n'ont pas encore pris le chemin de la revue."""
    return [f["id"] for f in connues.values() if f["etat"] not in PARTIES]


def items_d_images(soumission: str, images: list[str], deja: list[dict]) -> list[dict]:
    """Les `reviewSubmissionItems` à créer, sans redéposer ce qui y est.

    La relation s'appelle `appAssetLibraryImage`, au **singulier**, et non
    `appStoreVersion` : une seule des dix-sept relations possibles d'un item
    vaut ici.
    """
    presentes = {
        (i.get("relationships", {}).get("appAssetLibraryImage", {}).get("data") or {})
        .get("id")
        for i in deja
    }
    return [
        {
            "data": {
                "type": "reviewSubmissionItems",
                "relationships": {
                    "reviewSubmission": {
                        "data": {"type": "reviewSubmissions", "id": soumission}
                    },
                    "appAssetLibraryImage": {
                        "data": {"type": "appAssetLibraryImages", "id": image}
                    },
                },
            }
        }
        for image in images
        if image not in presentes
    ]


def images_en_attente(c: Client, app: str) -> list[str]:
    """Pour `soumettre.py` : les images de la vitrine à joindre à la soumission.

    Ne lève jamais : une liste vide veut dire « rien à joindre », et la
    version part seule plutôt que pas du tout.
    """
    try:
        presentes = inventaire(c, bibliotheque(c, app))
        connues = {n: presentes[n] for n in PLACEMENTS if n in presentes}
        # **Dire l'état de chaque image, jointe ou non.** Le 2026-12-09, la
        # soumission de la 1.0 a écrit « rien à joindre » sans dire pourquoi :
        # les deux images étaient placées sur la version (App Store Connect
        # les montrait sur sa page), donc revues avec elle, mais le journal ne
        # permettait pas de le savoir. Un état tu est une question de plus.
        for nom in PLACEMENTS:
            fiche = connues.get(nom)
            print(f"  vitrine : {nom} — {fiche['etat'] if fiche else 'absente de la bibliothèque'}")
        return a_soumettre(connues)
    except BaseException as e:  # noqa: BLE001 — SystemExit compris, voir main
        print(f"::warning::Vitrine illisible, la version part sans elle : {e}")
        return []


def deposer(c: Client, soumission: str, images: list[str]) -> int:
    """Joindre les images à une soumission ouverte. Rend le nombre déposé."""
    deja = c.get(f"reviewSubmissions/{soumission}/items")["data"]
    corps = items_d_images(soumission, images, deja)
    for item in corps:
        c.post("reviewSubmissionItems", item)
    return len(corps)


def monter_et_placer(c: Client, app: str) -> dict[str, dict]:
    """Gestes 1 et 2. Rend les images connues d'Apple, par nom."""
    images = [VITRINE / n for n in PLACEMENTS if (VITRINE / n).is_file()]
    if not images:
        print(f"  aucune image de vitrine dans {VITRINE.relative_to(RACINE)}")
        return {}

    lib = bibliotheque(c, app)
    presentes = inventaire(c, lib)

    connues: dict[str, dict] = {}
    for chemin in images:
        if chemin.name in presentes:
            connues[chemin.name] = presentes[chemin.name]
            print(f"  {chemin.name} déjà là ({presentes[chemin.name]['etat']})")
            continue
        neuf = poser(c, lib, chemin)
        if neuf:
            connues[chemin.name] = {"id": neuf, "etat": "PREPARE_FOR_SUBMISSION"}

    loc = localisation_a_garnir(c, app)
    if loc is None:
        print("  placements : aucune version iOS en préparation, remis à plus tard")
        return connues

    for nom, type_de_place in PLACEMENTS.items():
        fiche = connues.get(nom)
        if not fiche:
            continue
        # Un placement déjà posé rend 409 : c'est l'état voulu, atteint plus
        # tôt. Le motif d'erreur est imprimé **en entier** — ONT a perdu une
        # journée sur un message tronqué juste avant le nom du champ fautif.
        try:
            c.post("appAssetLibraryPlacements",
                   corps_placement(fiche["id"], type_de_place, loc))
            print(f"  {nom} → {type_de_place}")
        except BaseException as e:  # noqa: BLE001
            print(f"  {nom} : placement non posé")
            for ligne in str(e).splitlines():
                print(f"      {ligne}")
    return connues


def main() -> int:
    arguments = argparse.ArgumentParser()
    arguments.add_argument(
        "--soumettre", action="store_true",
        help="envoyer aussi la vitrine en revue, seule (mise à jour ultérieure)")
    options = arguments.parse_args()

    print("Vitrine")
    try:
        c = Client()
        app = application(c)
        connues = monter_et_placer(c, app)
        if not options.soumettre:
            print("  revue : laissée à soumettre.py, avec la version")
            return 0

        images = a_soumettre(connues)
        if not images:
            print("  revue : rien de neuf à envoyer")
            return 0
        ouvertes = [
            s for s in c.get(f"apps/{app}/reviewSubmissions", limit=50)["data"]
            if s["attributes"].get("state") == "READY_FOR_REVIEW"
            and s["attributes"].get("platform") == "IOS"
        ]
        if ouvertes:
            soumission = ouvertes[0]["id"]
        else:
            soumission = c.post("reviewSubmissions", {"data": {
                "type": "reviewSubmissions",
                "attributes": {"platform": "IOS"},
                "relationships": {"app": {"data": {"type": "apps", "id": app}}}}})["data"]["id"]
        print(f"  {deposer(c, soumission, images)} image(s) déposée(s)")
        etat = c.patch(f"reviewSubmissions/{soumission}", {"data": {
            "type": "reviewSubmissions", "id": soumission,
            "attributes": {"submitted": True}}})
        print(f"  envoyé à Apple — {etat['data']['attributes']['state']}")
    except BaseException as e:  # noqa: BLE001
        # **`BaseException`, pas `Exception`.** `asc.Client` lève `SystemExit`
        # sur une réponse d'erreur, qui n'hérite pas d'`Exception` : chez ONT,
        # un 409 a traversé le filet et fait tomber le job.
        print(f"\n::warning::Vitrine non posée : {str(e)[:400]}")
        print("  À faire à la main : App Store Connect → Asset Library.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
