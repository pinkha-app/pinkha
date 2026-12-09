"""Livre le build au groupe de bêta **externe**, et le soumet à sa revue.

Porté depuis ONTBibleApp. Seul écart : la langue. Pinkha est développé en
anglais (`CFBundleDevelopmentRegion = en`), donc ses notes de test aussi.

## Ce que le téléversement ne fait pas

Envoyer un build à App Store Connect le rend disponible aux testeurs
**internes**, et à eux seuls : ils reçoivent tout nouveau build sans rien
demander. Un groupe **externe** — celui dont on partage le lien public — ne
reçoit rien tant que deux gestes n'ont pas été faits :

1. le build lui est **explicitement rattaché** ;
2. il passe la **revue de bêta** d'Apple.

C'est pour ça qu'un « No Compatible Build » s'affiche sur un groupe externe
alors que les builds sont bien montés. Ce script fait ces deux gestes.

## La revue de bêta n'a lieu qu'une fois par version

Apple la demande pour le premier build d'un numéro de version, puis laisse
passer les suivants. Redemander une revue déjà faite rend un 409 — que l'on
tolère, parce que ce n'est pas un échec mais un état déjà atteint.
"""

import os
import sys
import time

from asc import Client, application, attendre_le_build

# Ce que les testeurs lisent dans TestFlight avant d'installer.
NOTES_PAR_DEFAUT = "New development build."

# Apple refuse au-delà. La limite est ferme et l'erreur, un 409, arrive après
# que le build est monté — donc au pire moment.
LIMITE_WHATS_NEW = 4000


def resumer(message: str) -> str:
    """Le sujet du message, et lui seul.

    Un message de ce dépôt s'adresse à qui relit le code : il dit ce qui a été
    mesuré, ce qui a échoué avant, pourquoi telle valeur. Un testeur n'a que
    faire de tout cela — il veut savoir ce qu'il va installer.

    Le sujet le lui dit, et tient dans la limite. Ce n'est pas une troncature
    par dépit : c'est le bon niveau de détail pour ce lecteur-là.
    """
    sujet = message.strip().split("\n\n", 1)[0].strip()
    if not sujet:
        return NOTES_PAR_DEFAUT
    if len(sujet) > LIMITE_WHATS_NEW:
        sujet = sujet[: LIMITE_WHATS_NEW - 1].rstrip() + "…"
    return sujet


# Le rattachement peut précéder la propagation du build chez Apple.
# Dix minutes. Cinq ont suffi le 3 et le 9 décembre au matin ; le 9 au soir,
# le build 261209.1555 n'était toujours pas visible au neuvième essai.
TOURS_DE_RATTACHEMENT = 20
PAUSE_DE_RATTACHEMENT = 30  # secondes

# Le seul motif qu'on réessaie. Un 404 sur le **groupe**, ou toute autre
# erreur, échoue tout de suite : attendre ne les réparerait pas.
BUILD_PAS_ENCORE_PROPAGE = "There is no resource of type 'builds'"


def rattacher(client, groupe: str, build: str, numero: str,
              tours: int = TOURS_DE_RATTACHEMENT,
              pause: int = PAUSE_DE_RATTACHEMENT) -> None:
    """Rattacher le build au groupe externe, en attendant qu'Apple le voie.

    ## Le 404 d'un build pourtant valide

    `attendre_le_build` rend la main quand Apple dit le build `VALID`. Le
    rattachement qui suit a pourtant répondu, deux fois (2026-12-03 et
    2026-12-09) :

        404 sur betaGroups/…/relationships/builds :
          · There is no resource of type 'builds' with id '…'

    Le service qui a dit `VALID` et celui qui gère les groupes ne voient pas
    le build au même moment. Relancer le job à la main quelques minutes plus
    tard suffisait chaque fois, sans retéléverser. Ce sont ces minutes qu'on
    attend ici, plutôt que d'attendre qu'un humain le remarque.

    409 toléré : le build est déjà dans le groupe, ce qui est le but.
    """
    for tour in range(1, tours + 1):
        try:
            client.post(
                f"betaGroups/{groupe}/relationships/builds",
                {"data": [{"type": "builds", "id": build}]},
                tolerer=(409,),
            )
            return
        except SystemExit as e:
            if BUILD_PAS_ENCORE_PROPAGE not in str(e) or tour == tours:
                raise
            print(f"  build {numero} pas encore visible du groupe"
                  f" ({tour}/{tours}), nouvel essai dans {pause} s")
            time.sleep(pause)


def main() -> None:
    client = Client()
    numero = os.environ["BUILD"]
    # Le groupe externe de Pinkha s'appelle « Beta-test » dans App Store Connect.
    nom_du_groupe = os.environ.get("GROUPE_BETA", "Beta-test")
    notes = resumer(os.environ.get("NOTES_BETA") or "")

    app = application(client)
    # `IOS` par défaut : c'est ce que faisait cette ligne avant que le Mac
    # existe, et un défaut qui change de comportement au moment où l'on ajoute
    # un appelant est un défaut qu'on ne relit pas.
    plateforme = os.environ.get("PLATEFORME", "IOS")
    build = attendre_le_build(client, app, numero, plateforme)

    # ── Le groupe ────────────────────────────────────────────────────────────
    #
    # Cherché par son nom plutôt que par un identifiant en dur : un identifiant
    # dans un fichier de CI est une donnée qui ne se relit pas, et qui devient
    # fausse le jour où le groupe est recréé.
    groupes = client.get("betaGroups", **{"filter[app]": app, "limit": 200})["data"]
    homonymes = [g for g in groupes if g["attributes"].get("name") == nom_du_groupe]
    if not homonymes:
        connus = ", ".join(g["attributes"].get("name", "?") for g in groupes) or "aucun"
        raise SystemExit(
            f"Aucun groupe nommé « {nom_du_groupe} ». Groupes existants : {connus}.\n"
            "Le groupe se crée à la main dans App Store Connect — c'est là qu'on "
            "décide s'il est public et qui peut s'y inscrire."
        )

    # ── Un homonyme n'est pas une variante, c'est une ambiguïté ──────────────
    #
    # Je ne sais pas, en écrivant ceci, si App Store Connect porte ses groupes de
    # testeurs **par plateforme** ou pour la fiche entière — la clé n'était pas
    # sur la machine pour le mesurer, et l'affirmer sans mesure serait exactement
    # la faute que ce fichier vient de corriger un cran plus haut.
    #
    # S'ils sont par plateforme, deux groupes « Dev » coexistent, et `next()`
    # aurait pris le premier venu : le build du Mac rattaché au groupe de
    # l'iPhone, sans un mot. On refuse plutôt de choisir. S'ils ne le sont pas,
    # il n'y a qu'un objet et cette porte ne s'ouvre jamais.
    if len(homonymes) > 1:
        detail = "\n".join(
            f"  · {g['id']} — " + ", ".join(
                f"{c} = {g['attributes'][c]}" for c in sorted(g["attributes"])
                if c != "name"
            )
            for g in homonymes
        )
        raise SystemExit(
            f"{len(homonymes)} groupes portent le nom « {nom_du_groupe} » :\n{detail}\n"
            "Lequel doit recevoir ce build ne se devine pas. Les renommer par "
            "plateforme — « Dev macOS », par exemple — lève l'ambiguïté pour de "
            "bon, et GROUPE_BETA suit."
        )
    groupe = homonymes[0]
    externe = groupe["attributes"].get("isInternalGroup") is False
    print(f"  groupe « {nom_du_groupe} » trouvé ({'externe' if externe else 'interne'})")

    # ── Ce que les testeurs liront ───────────────────────────────────────────
    #
    # Posé **avant** le rattachement : un testeur peut recevoir la notification
    # dans la seconde qui suit, et un « Nouvelle version » vide ne lui apprend
    # rien.
    localisations = client.get(
        "betaBuildLocalizations", **{"filter[build]": build}
    )["data"]
    if localisations:
        for locale in localisations:
            client.patch(
                f"betaBuildLocalizations/{locale['id']}",
                {"data": {"type": "betaBuildLocalizations", "id": locale["id"],
                          "attributes": {"whatsNew": notes}}},
            )
        print(f"  notes de test posées ({len(localisations)} langue(s))")
    else:
        client.post("betaBuildLocalizations", {"data": {
            "type": "betaBuildLocalizations",
            "attributes": {"locale": "en-US", "whatsNew": notes},
            "relationships": {"build": {"data": {"type": "builds", "id": build}}}}})
        print("  notes de test créées (en-US)")

    # ── Le rattachement, pour les groupes externes seulement ─────────────────
    #
    # Un groupe **interne** n'accepte pas qu'on lui assigne un build : Apple
    # répond 422, « Cannot add internal group to a build ». Ce n'est pas une
    # restriction arbitraire — les testeurs internes reçoivent **tout** build
    # dès qu'il est traité, il n'y a donc rien à leur attribuer.
    #
    # C'est aussi ce qui distingue les deux canaux, et pourquoi l'un est
    # immédiat quand l'autre demande une revue : livrer aux siens ne regarde
    # qu'Apple techniquement, livrer à des tiers l'engage.
    if not externe:
        print(f"  groupe interne : les testeurs reçoivent le build {numero} sans"
              " qu'on l'attribue, et sans revue")
        return

    rattacher(client, groupe["id"], build, numero)
    print(f"  build {numero} rattaché à « {nom_du_groupe} »")

    # ── La revue de bêta ─────────────────────────────────────────────────────
    deja = client.get(
        "betaAppReviewSubmissions", **{"filter[build]": build, "limit": 1}
    )["data"]
    if deja:
        print("  revue de bêta déjà demandée —", deja[0]["attributes"].get("betaReviewState"))
        return

    reponse = client.post(
        "betaAppReviewSubmissions",
        {"data": {"type": "betaAppReviewSubmissions",
                  "relationships": {"build": {"data": {"type": "builds", "id": build}}}}},
        # 409 : Apple juge la revue inutile — le numéro de version a déjà été
        # revu. Le build partira quand même aux testeurs.
        #
        # « Another build in the same train is already in beta review. » Deux
        # promotions vers `staging` dans la même journée suffisent à le
        # produire. Ce n'est pas un échec de la livraison : le build **est**
        # rattaché au groupe, c'est la ligne au-dessus qui compte. Apple revoit
        # le premier, et le second en hérite.
        #
        # Le laisser échouer peignait tout le job en rouge pour une file
        # d'attente chez Apple, et masquait les vraies pannes de distribution.
        # On tolère le **motif** et non le code : un 422 dit aussi qu'il manque
        # une information de test, ce qui ne se résout pas tout seul.
        tolerer=(409,),
        tolerer_si=("already in beta review",),
    )
    etat = (reponse.get("data", {}).get("attributes") or {}).get("betaReviewState")
    print("  revue de bêta demandée —", etat or "déjà couverte par la version")


if __name__ == "__main__":
    sys.exit(main())
