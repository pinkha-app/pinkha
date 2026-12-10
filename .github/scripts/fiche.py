#!/usr/bin/env python3

"""Remplit la fiche App Store, et y téléverse les captures.

Porté depuis ONTBibleApp. Les écarts : le texte (un **brouillon** pour
Pinkha, à relire par l'auteur avant le premier lancement), la version lue dans
`Info.plist`, et l'import du compte du corpus, propre à ONT, retiré.

Se lance par le workflow **Fiche**, qui porte les clés :

    gh workflow run fiche.yml -f captures=true

ou à la main, si on les a sous le coude :

    ASC_KEY_ID=… ASC_ISSUER_ID=… ASC_PRIVATE_KEY="$(cat AuthKey_….p8)" \\
      ./.github/scripts/fiche.py --captures

Rejouable : il reprend la version en préparation, la crée si aucune n'attend,
et remplace les jeux de captures au lieu de les empiler.

## Pourquoi automatiser une fiche qu'on ne remplit qu'une fois

Parce qu'on ne la remplit pas une fois. Le sous-titre se retouche, les captures
se refont à chaque changement visuel, et la description se corrige. Chaque
retouche à la main est une occasion de laisser la fiche décrire une version qui
n'existe plus — c'est exactement le défaut que `scripts/captures.sh` évite du
côté des images.

## Ce qu'il fait, et ce qu'il ne peut pas faire

| | |
|---|---|
| sous-titre, description, mots-clés, adresses | ✅ |
| droits sur le contenu | ✅ |
| catégorie (Productivité) | ✅ |
| classement d'âge (questionnaire, 4+) | ✅ — absent jusqu'au 2026-12-09 malgré cette ligne |
| prix (gratuit) | ✅ |
| **captures d'écran** | ✅ — les huit, aux deux tailles |
| **confidentialité** (les étiquettes) | ❌ interface web seulement |
| **statut de commerçant** (DSA) | ❌ interface web seulement |

Les deux dernières ne sont pas exposées par l'API d'Apple. Elles restent à
faire à la main, et sans elles la soumission est refusée.
"""

import argparse
import hashlib
import os
import pathlib
import plistlib
import sys

import requests

from asc import API, Client, application, localisation

RACINE = pathlib.Path(__file__).resolve().parents[2]
CAPTURES = RACINE / "app" / "Captures"
# Chez Pinkha, la version publique vit dans l'Info.plist écrit à la main.
INFO_PLIST = RACINE / "app" / "Sources" / "Info.plist"

# Les états d'une version qu'on a encore le droit de modifier. Repris de
# `soumettre.py`, qui les tient pour la même raison.
MODIFIABLES = ("PREPARE_FOR_SUBMISSION", "DEVELOPER_REJECTED", "REJECTED")

# Les tailles qu'Apple exige, par plateforme, et le nom qu'il leur donne. Il
# redimensionne lui-même pour les écrans plus petits.
#
# **Le Mac n'a qu'un format**, `APP_DESKTOP`, et pas de simulateur : l'app y
# tourne nativement, donc la capture est celle de la vraie fenêtre. Une fenêtre
# de 1440 × 900 points capturée en Retina rend 2880 × 1800, l'une des quatre
# tailles acceptées.
FORMATS = {
    "IOS": {
        "iphone-6.9": "APP_IPHONE_67",
        "ipad-13": "APP_IPAD_PRO_3GEN_129",
    },
    "MAC_OS": {
        "mac": "APP_DESKTOP",
    },
}

# Le texte de la fiche. Ici et non dans un formulaire : il se relit en diff,
# il se corrige en pull request, et il ne se perd pas.
#
# Écrit le 2026-12-01, relu et validé par l'auteur le 2026-12-03.
#
# **Aucun nom d'app concurrente dans les mots-clés** (règle 2.3.7 d'Apple, motif
# de rejet courant). Les nommer dans la description reste permis quand on décrit
# une vraie fonction, ici l'import.
FICHE = {
    "subtitle": "Notes, books and shelves",
    "description": (
        "Pinkha is a calm place to write, and a structured place to keep what "
        "you write.\n\n"
        "LEAVES\n"
        "Rich-text notes with headings, quotes, callouts, to-dos, code and "
        "embeds. Bold, italic, colours, and Markdown shortcuts as you type.\n\n"
        "BOOKS\n"
        "Databases in the spirit of Notion: properties, filters, sorts, and "
        "table, board, gallery and calendar views. Every row can open as a "
        "leaf.\n\n"
        "SHELVES\n"
        "Folders that hold leaves and books together.\n\n"
        "YOURS, ON YOUR DEVICE\n"
        "No account. Your library lives on your device, with automatic "
        "snapshots in your own iCloud Drive that you can restore from inside "
        "the app.\n\n"
        "BRING YOUR NOTES\n"
        "Import from Notion, Bear and Craft."
    ),
    "keywords": "notes,notebook,writing,database,journal,markdown,diary,planner,tasks,wiki,outline",
    "supportUrl": "https://pinkha.app",
    "marketingUrl": "https://pinkha.app",
}

# En ligne et vérifiée le 2026-12-01 (`pinkha.app/privacy` → `/fr/privacy`, 200).
POLITIQUE_DE_CONFIDENTIALITE = "https://pinkha.app/privacy"

# La catégorie : un identifiant d'Apple, pas un libellé.
CATEGORIE = "PRODUCTIVITY"

# Le questionnaire d'âge, tel que l'API le nomme (ageRatingDeclarations, relu
# le 2026-12-09). Pinkha est un carnet personnel : rien n'y est montré que
# l'utilisateur n'ait écrit ou importé lui-même, rien n'est partagé avec
# d'autres, aucune publicité, aucun achat. Les liens s'ouvrent dans Safari,
# hors de l'app (`UIApplication.open`, `openURL`) : il n'y a pas de navigateur
# intégré, donc pas d'accès web illimité au sens d'Apple. Contenu des
# utilisateurs : au sens d'Apple, celui que d'autres voient ; personne ne voit
# les notes d'un autre. Toutes les réponses à « aucun » donnent 4+.
AGE = {
    "alcoholTobaccoOrDrugUseOrReferences": "NONE",
    "contests": "NONE",
    "gamblingSimulated": "NONE",
    "gunsOrOtherWeapons": "NONE",
    "horrorOrFearThemes": "NONE",
    "matureOrSuggestiveThemes": "NONE",
    "medicalOrTreatmentInformation": "NONE",
    "profanityOrCrudeHumor": "NONE",
    "sexualContentGraphicAndNudity": "NONE",
    "sexualContentOrNudity": "NONE",
    "violenceCartoonOrFantasy": "NONE",
    "violenceRealistic": "NONE",
    "violenceRealisticProlongedGraphicOrSadistic": "NONE",
    "advertising": False,
    "ageAssurance": False,
    "datingAndRelationships": False,
    "gambling": False,
    "healthOrWellnessTopics": False,
    "lootBox": False,
    "messagingAndChat": False,
    "parentalControls": False,
    "sharedLocation": False,
    "socialMedia": False,
    "socialMediaAgeRestricted": False,
    "unrestrictedWebAccess": False,
    "userGeneratedContent": False,
}

# Le territoire de référence du prix. Pour une app gratuite il ne change rien
# au montant ; c'est celui de l'auteur.
TERRITOIRE = "FRA"


def numero_du_projet() -> str:
    """La version publique, lue là où elle fait déjà foi.

    `CFBundleShortVersionString` de l'`Info.plist` est le numéro que porte le
    binaire ; c'est lui qu'App Store Connect doit trouver en face. L'écrire une
    seconde fois ici, c'est se garantir qu'un jour la fiche préparera une
    version que personne ne construit.
    """
    with open(INFO_PLIST, "rb") as f:
        numero = plistlib.load(f).get("CFBundleShortVersionString")
    if not numero:
        raise SystemExit(f"CFBundleShortVersionString introuvable dans {INFO_PLIST}")
    return numero


def version_a_remplir(c: Client, app: str, plateforme: str) -> str:
    """La version en préparation — reprise si elle existe, créée sinon.

    Une version déjà en vente n'est plus modifiable. Tant que la suivante
    n'existe pas, la fiche n'a nulle part où se poser, et la chaîne s'arrêtait
    ici sur un message demandant d'aller cliquer dans l'interface web.
    `soumettre.py` avait déjà tranché dans l'autre sens pour la même raison.
    """
    # **Filtré par plateforme, et le filtre est écrit à l'envers.**
    #
    # L'achat universel range les versions des deux plateformes dans la même
    # collection. Le 31 août 2026, l'ajout de la plateforme macOS a créé une
    # version « 1.0 » en `PREPARE_FOR_SUBMISSION` — donc modifiable — pendant
    # que l'iOS était `READY_FOR_SALE` et ne l'était plus. Sans ce filtre, la
    # fiche de l'iPhone se serait écrite sur la version du Mac : description,
    # mots-clés et captures.
    #
    # « Garder ce qui ne contredit pas » plutôt que « garder ce qui
    # correspond » : si Apple cessait de rendre `platform`, la seconde forme
    # viderait la liste et l'on créerait une version de plus à chaque passage.
    toutes = [
        v for v in c.get(f"apps/{app}/appStoreVersions", limit=50)["data"]
        if v["attributes"].get("platform", plateforme) == plateforme
    ]
    for v in toutes:
        if v["attributes"]["appStoreState"] in MODIFIABLES:
            print(
                f"  version {v['attributes']['versionString']} reprise "
                f"({v['attributes']['appStoreState']})"
            )
            return v["id"]

    numero = numero_du_projet()
    cree = c.post(
        "appStoreVersions",
        {
            "data": {
                "type": "appStoreVersions",
                "attributes": {
                    "platform": plateforme,
                    "versionString": numero,
                    "releaseType": "AFTER_APPROVAL",
                },
                "relationships": {"app": {"data": {"type": "apps", "id": app}}},
            }
        },
    )
    print(f"  version {numero} créée")
    return cree["data"]["id"]


def televerser_captures(c: Client, version: str, plateforme: str) -> None:
    """Les captures, réservées puis poussées puis validées.

    Apple ne prend pas un fichier d'un coup : on **réserve** une place en
    annonçant le nom et la taille, il rend une adresse et une méthode, on y
    pousse les octets, puis on **valide** avec l'empreinte MD5. Sans cette
    dernière étape, l'image reste en attente et n'apparaît nulle part — sans
    qu'aucune erreur ne le dise.

    ## Pourquoi on supprime avant d'envoyer

    Une version en préparation **hérite des captures de la précédente**. Créer
    un jeu pour un format qui en a déjà un ne le remplace pas : selon les cas
    Apple refuse, ou empile un second jeu et sert l'ancien. Le script partait
    du cas de la 1.0, où la fiche était vierge, et ne pouvait donc pas
    fonctionner deux fois — ce qui est précisément ce qu'on lui demande, les
    captures se refaisant à chaque changement visuel.
    """
    localisations = c.get(f"appStoreVersions/{version}/appStoreVersionLocalizations")
    loc = localisation(localisations["data"])["id"]

    existants = c.get(f"appStoreVersionLocalizations/{loc}/appScreenshotSets")["data"]

    for dossier, format_apple in FORMATS[plateforme].items():
        images = sorted((CAPTURES / dossier).glob("*.png"))
        if not images:
            print(f"  {dossier} : aucune capture, sauté")
            continue

        for ancien in existants:
            if ancien["attributes"]["screenshotDisplayType"] == format_apple:
                c.delete(f"appScreenshotSets/{ancien['id']}")
                print(f"  {dossier} : ancien jeu supprimé")

        jeu = c.post(
            "appScreenshotSets",
            {
                "data": {
                    "type": "appScreenshotSets",
                    "attributes": {"screenshotDisplayType": format_apple},
                    "relationships": {
                        "appStoreVersionLocalization": {
                            "data": {
                                "type": "appStoreVersionLocalizations",
                                "id": loc,
                            }
                        }
                    },
                }
            },
        )["data"]["id"]

        for image in images:
            octets = image.read_bytes()
            reserve = c.post(
                "appScreenshots",
                {
                    "data": {
                        "type": "appScreenshots",
                        "attributes": {
                            "fileName": image.name,
                            "fileSize": len(octets),
                        },
                        "relationships": {
                            "appScreenshotSet": {
                                "data": {"type": "appScreenshotSets", "id": jeu}
                            }
                        },
                    }
                },
            )["data"]

            for morceau in reserve["attributes"]["uploadOperations"]:
                requests.request(
                    morceau["method"],
                    morceau["url"],
                    headers={h["name"]: h["value"] for h in morceau["requestHeaders"]},
                    data=octets[morceau["offset"] : morceau["offset"] + morceau["length"]],
                    timeout=120,
                ).raise_for_status()

            c.patch(
                f"appScreenshots/{reserve['id']}",
                {
                    "data": {
                        "type": "appScreenshots",
                        "id": reserve["id"],
                        "attributes": {
                            "uploaded": True,
                            "sourceFileChecksum": hashlib.md5(octets).hexdigest(),
                        },
                    }
                },
            )
            print(f"  {dossier}/{image.name} téléversée")


def point_gratuit(points: list[dict]) -> str:
    """L'identifiant du palier à zéro, parmi les paliers d'un territoire.

    Apple écrit le prix en texte (`"0.0"`, `"0"`) : on compare la valeur, pas
    la chaîne. Aucun palier à zéro, c'est une réponse inattendue : on
    s'arrête plutôt que de poser un prix au hasard.
    """
    for p in points:
        try:
            if float(p["attributes"]["customerPrice"]) == 0:
                return p["id"]
        except (KeyError, TypeError, ValueError):
            continue
    raise SystemExit("Aucun palier de prix à zéro : impossible de rendre l'app gratuite.")


def corps_gratuit(app: str, point: str) -> dict:
    """La grille de prix d'une app gratuite, de maintenant à toujours."""
    prix = "${prix-gratuit}"
    return {
        "data": {
            "type": "appPriceSchedules",
            "relationships": {
                "app": {"data": {"type": "apps", "id": app}},
                "baseTerritory": {"data": {"type": "territories", "id": TERRITOIRE}},
                "manualPrices": {"data": [{"type": "appPrices", "id": prix}]},
            },
        },
        "included": [
            {
                "type": "appPrices",
                "id": prix,
                "attributes": {"startDate": None},
                "relationships": {
                    "appPricePoint": {"data": {"type": "appPricePoints", "id": point}}
                },
            }
        ],
    }


def poser_categorie_et_age(c: Client, info: str) -> None:
    """Catégorie et questionnaire d'âge vivent sur la fiche (`appInfos`)."""
    c.patch(
        f"appInfos/{info}",
        {
            "data": {
                "type": "appInfos",
                "id": info,
                "relationships": {
                    "primaryCategory": {"data": {"type": "appCategories", "id": CATEGORIE}}
                },
            }
        },
    )
    print(f"  catégorie {CATEGORIE} posée")

    declaration = c.get(f"appInfos/{info}/ageRatingDeclaration")["data"]
    c.patch(
        f"ageRatingDeclarations/{declaration['id']}",
        {
            "data": {
                "type": "ageRatingDeclarations",
                "id": declaration["id"],
                "attributes": AGE,
            }
        },
    )
    print("  questionnaire d'âge posé (tout à « aucun », soit 4+)")


def poser_gratuit(c: Client, app: str) -> None:
    points = c.get(
        f"apps/{app}/appPricePoints", **{"filter[territory]": TERRITOIRE, "limit": 200}
    )["data"]
    c.post("appPriceSchedules", corps_gratuit(app, point_gratuit(points)))
    print("  prix : gratuit")


def main() -> None:
    arguments = argparse.ArgumentParser()
    arguments.add_argument("--captures", action="store_true", help="téléverser les captures")
    arguments.add_argument("--plateforme", default=os.environ.get("PLATEFORME", "IOS"),
                           choices=sorted(FORMATS), help="IOS ou MAC_OS")
    options = arguments.parse_args()
    plateforme = options.plateforme
    print(f"  plateforme {plateforme}")

    c = Client()
    app = application(c)
    print(f"  app {app}")

    # Le texte, sur la localisation française de la version en préparation.
    version = version_a_remplir(c, app, plateforme)

    loc = localisation(c.get(f"appStoreVersions/{version}/appStoreVersionLocalizations")["data"])
    c.patch(
        f"appStoreVersionLocalizations/{loc['id']}",
        {
            "data": {
                "type": "appStoreVersionLocalizations",
                "id": loc["id"],
                "attributes": {
                    k: v for k, v in FICHE.items() if k != "subtitle"
                },
            }
        },
    )
    print("  description, mots-clés et adresses posés")

    # Le sous-titre vit sur `appInfoLocalizations`, pas sur la version : il ne
    # change pas d'une version à l'autre.
    #
    # **On ne le pose que sur une fiche modifiable.** Le script prenait la
    # première venue à défaut d'en trouver une en préparation — c'est-à-dire
    # celle de la version *en vente*, qu'Apple verrouille. Il rendait alors
    # 409 « The field 'subtitle' can not be modified in the current state », et
    # mourait là : avant de téléverser les captures, qui sont pourtant la
    # raison d'être de l'appel. Une étape facultative ne doit pas emporter
    # celles qui la suivent.
    infos = c.get(f"apps/{app}/appInfos")["data"]
    modifiable = next(
        (i for i in infos if i["attributes"]["appStoreState"] in MODIFIABLES), None
    )
    if modifiable is None:
        print("  sous-titre, catégorie et âge : aucune fiche modifiable, sautés")
    else:
        info_loc = localisation(c.get(f"appInfos/{modifiable['id']}/appInfoLocalizations")["data"])
        c.patch(
            f"appInfoLocalizations/{info_loc['id']}",
            {
                "data": {
                    "type": "appInfoLocalizations",
                    "id": info_loc["id"],
                    "attributes": {
                        "subtitle": FICHE["subtitle"],
                        "privacyPolicyUrl": POLITIQUE_DE_CONFIDENTIALITE,
                    },
                }
            },
        )
        print("  sous-titre et politique de confidentialité posés")
        poser_categorie_et_age(c, modifiable["id"])

    # Les droits sur le contenu. Pinkha ne montre que ce que l'utilisateur
    # écrit ou importe de ses propres comptes : aucun contenu de tiers.
    c.patch(
        f"apps/{app}",
        {
            "data": {
                "type": "apps",
                "id": app,
                "attributes": {
                    "contentRightsDeclaration": "DOES_NOT_USE_THIRD_PARTY_CONTENT"
                },
            }
        },
    )
    print("  droits sur le contenu déclarés")

    poser_gratuit(c, app)

    if options.captures:
        televerser_captures(c, version, plateforme)

    print(
        "\n  Restent à faire à la main, l'API d'Apple ne les expose pas :\n"
        "    · les étiquettes de confidentialité (Trust & Safety → App Privacy)\n"
        "    · le statut de commerçant (Business → Trader Status)"
    )


if __name__ == "__main__":
    sys.exit(main())
