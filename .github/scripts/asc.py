"""Ce que les livraisons partagent avec App Store Connect.

Porté depuis ONTBibleApp (`.github/scripts/asc.py`), dont la chaîne livre
réellement depuis août 2026. Les écarts avec l'original sont nommés là où ils
sont : l'identifiant de l'app, et la clé, que Pinkha garde en base 64.


Deux scripts parlent à cette API — `beta.py` pour la bêta externe, et
`soumettre.py` pour la revue de l'App Store. Ils ont en commun l'authentification,
la lecture des erreurs d'Apple et l'attente du build. Recopier ces trois choses
dans les deux fichiers les ferait diverger à la première correction, et une
divergence sur la signature d'un jeton ne se voit qu'en production.
"""

import base64
import os
import time
from datetime import datetime, timedelta, timezone

import jwt
import requests

API = "https://api.appstoreconnect.apple.com/v1"
BUNDLE = "com.gloiiire.pinkha"


def cle_privee() -> str:
    """La clé `.p8`, en clair.

    **Écart avec ONT.** Le secret de Pinkha, `APP_STORE_CONNECT_API_KEY_CONTENT`,
    porte la clé en base 64 — c'était le format qu'attendait fastlane, qui
    livrait avant cette chaîne. On accepte les deux formes plutôt que de
    réécrire le secret : `ASC_PRIVATE_KEY` en clair d'abord, comme chez ONT,
    puis `ASC_PRIVATE_KEY_BASE64`.

    Décodée ici, en mémoire, plutôt que dans une étape du workflow : une clé
    décodée par le shell devient une valeur que GitHub ne sait plus masquer
    dans les journaux, puisqu'il ne masque que le secret tel qu'il l'a reçu.
    """
    if os.environ.get("ASC_PRIVATE_KEY", "").strip():
        return os.environ["ASC_PRIVATE_KEY"]
    encodee = os.environ.get("ASC_PRIVATE_KEY_BASE64", "").strip()
    if not encodee:
        raise SystemExit("Ni ASC_PRIVATE_KEY ni ASC_PRIVATE_KEY_BASE64 : pas de clé d'API.")
    return base64.b64decode(encodee).decode("utf-8")


#: La durée de vie d'un jeton, **imposée par Apple** et non choisie : l'API
#: refuse un `exp` à plus de vingt minutes. Ce n'est pas un réglage qu'on peut
#: monter pour couvrir une attente plus longue, c'est le plafond.
VIE_DU_JETON = timedelta(minutes=20)

#: On reforge avec cette avance, pour qu'une requête partie juste avant
#: l'échéance n'arrive pas après.
MARGE = timedelta(minutes=2)


def jeton() -> str:
    """Le jeton JWT qu'attend App Store Connect.

    Vingt minutes de validité, le maximum qu'Apple accepte. Voir
    `VIE_DU_JETON`, et `Client.entetes` pour ce que cette limite impose.
    """
    maintenant = datetime.now(timezone.utc)
    return jwt.encode(
        {
            "iss": os.environ["ASC_ISSUER_ID"],
            "iat": int(maintenant.timestamp()),
            "exp": int((maintenant + VIE_DU_JETON).timestamp()),
            "aud": "appstoreconnect-v1",
        },
        cle_privee(),
        algorithm="ES256",
        headers={"kid": os.environ["ASC_KEY_ID"]},
    )


def detailler(reponse) -> str:
    """Les erreurs d'Apple, lisibles.

    Elles arrivent en JSON et portent le champ fautif dans `source.pointer` —
    la seule information qui dise quoi corriger. Rendre `r.text` brut oblige à
    le déchiffrer à l'œil dans un journal de CI.
    """
    try:
        erreurs = reponse.json().get("errors", [])
    except ValueError:
        return reponse.text
    lignes = []
    for e in erreurs:
        champ = (e.get("source") or {}).get("pointer", "")
        lignes.append(f"  · {e.get('title')} — {e.get('detail')}"
                      + (f"  [{champ}]" if champ else ""))
    return "\n".join(lignes) or reponse.text


class Client:
    """Le client d'App Store Connect, et son jeton qui se renouvelle.

    ## Ce que le renouvellement répare

    Le jeton était forgé **une fois**, à la construction, et vit vingt minutes.
    `attendre_le_build` attend jusqu'à **trente** minutes : toute attente plus
    longue que le jeton mourait donc en `401 Unauthorized`, et son message de
    fin (« pas prêt après trente minutes ») ne pouvait jamais s'afficher. Du
    code mort qui a la forme d'une garde.

    Le coût réel tient à **qui le 401 accuse** : les identifiants, qui sont
    valides. Celui qui déboguera ira fouiller le secret ASC et n'y trouvera rien.

    Raccourcir l'attente aurait fait taire le 401, mais Apple met parfois plus
    de vingt minutes à traiter un build, et abandonner coûte une place de
    quota. On répare l'authentification, pas l'horloge.

    Mesuré chez ONT le 2026-12-01 (run 46656397690, 401 après vingt-deux
    minutes), corrigé par ONTBibleApp#359 ; porté ici le 2026-12-03.
    """

    def __init__(self) -> None:
        self.session = requests.Session()
        self._forge()

    def _forge(self) -> None:
        self._echeance = datetime.now(timezone.utc) + VIE_DU_JETON
        self.session.headers["Authorization"] = f"Bearer {jeton()}"

    def entetes(self) -> None:
        """Reforge le jeton si son échéance approche.

        Appelée avant **chaque** requête, pas seulement dans la boucle
        d'attente : `soumettre.py` enchaîne aussi des `post`, qui peuvent tomber
        de l'autre côté de l'échéance.
        """
        if datetime.now(timezone.utc) + MARGE >= self._echeance:
            print("  jeton renouvelé")
            self._forge()

    def get(self, chemin: str, **params) -> dict:
        self.entetes()
        r = self.session.get(f"{API}/{chemin}", params=params, timeout=30)
        r.raise_for_status()
        return r.json()

    def post(
        self,
        chemin: str,
        corps: dict,
        tolerer: tuple[int, ...] = (),
        tolerer_si: tuple[str, ...] = (),
    ) -> dict:
        """`tolerer` nomme les codes d'échec qui ne sont pas des échecs.

        Apple rend 409 quand on redemande ce qu'il a déjà — une soumission de
        bêta pour un build qu'il a déjà vu, par exemple. Ce n'est pas une
        erreur : c'est l'état voulu, atteint plus tôt. Sans cette porte, une
        relance du workflow échouerait pour avoir réussi.

        `tolerer_si` fait la même chose, mais **sur le motif** : le code seul ne
        suffit pas toujours à distinguer une file d'attente d'une vraie
        malfaçon. Un 422 dit aussi bien « un autre build est déjà en revue »,
        qui se résout tout seul, que « il manque une information de test », qui
        ne se résout jamais. Tolérer le code entier masquerait la seconde.
        """
        self.entetes()
        r = self.session.post(f"{API}/{chemin}", json=corps, timeout=30)
        if r.status_code in tolerer:
            return {}
        if r.status_code >= 400:
            motif = detailler(r)
            if any(m in motif for m in tolerer_si):
                print(f"  toléré — {motif.strip()}")
                return {}
            raise SystemExit(f"{r.status_code} sur {chemin} :\n{motif}")
        # Une relation créée rend 204 : appeler `.json()` dessus lèverait.
        return r.json() if r.content else {}

    def patch(self, chemin: str, corps: dict) -> dict:
        self.entetes()
        r = self.session.patch(f"{API}/{chemin}", json=corps, timeout=30)
        if r.status_code >= 400:
            raise SystemExit(f"{r.status_code} sur {chemin} :\n{detailler(r)}")
        return r.json() if r.content else {}

    def delete(self, chemin: str) -> None:
        """404 est toléré : l'objet qu'on voulait absent l'est déjà."""
        self.entetes()
        r = self.session.delete(f"{API}/{chemin}", timeout=30)
        if r.status_code == 404:
            return
        if r.status_code >= 400:
            raise SystemExit(f"{r.status_code} sur {chemin} :\n{detailler(r)}")


# La langue dans laquelle la fiche est écrite : le texte de `fiche.py`, les
# captures et la vitrine sont en anglais.
LANGUE_DE_LA_FICHE = "en-US"


def localisation(localisations: list[dict], langue: str = LANGUE_DE_LA_FICHE) -> dict:
    """La localisation de cette langue, choisie par son **code**, jamais par sa place.

    Le code prenait `["data"][0]` à quatre endroits — captures, texte,
    sous-titre, vitrine. Avec une seule langue sur la fiche, c'est la bonne ;
    le jour où une seconde arrive, `[0]` peut être celle-là, et le texte
    anglais part sur la fiche française sans que rien ne le dise. Relevé par
    la manageuse ONT le 2026-12-09 : chez ONT, une docstring annonçait « la
    localisation française » au-dessus d'un `[0]`.

    Absente : on s'arrête plutôt que d'écrire dans une autre langue.
    """
    for loc in localisations:
        if loc.get("attributes", {}).get("locale") == langue:
            return loc
    presentes = ", ".join(l.get("attributes", {}).get("locale", "?") for l in localisations)
    raise SystemExit(f"Aucune localisation {langue} sur la fiche (présentes : {presentes or 'aucune'}).")


def application(client: Client) -> str:
    """L'identifiant de l'app, depuis son bundle."""
    apps = client.get("apps", **{"filter[bundleId]": BUNDLE})["data"]
    if not apps:
        raise SystemExit(
            f"Aucune app pour {BUNDLE}. La fiche doit exister dans App Store "
            "Connect — c'est l'étape zéro, et elle se fait à la main."
        )
    return apps[0]["id"]


def attendre_le_build(
    client: Client, app: str, numero: str, plateforme: str = "IOS"
) -> str:
    """Le build, attendu jusqu'à ce qu'Apple l'ait traité.

    Le téléversement ne suffit pas : Apple le déchiffre, le valide et l'indexe,
    ce qui prend de cinq à trente minutes. Tant qu'il n'est pas `VALID`, on ne
    peut ni le rattacher à un groupe ni le soumettre.

    ## Pourquoi la plateforme est un filtre et non un détail

    Chez ONT, l'app est en **achat universel** : le même identifiant sur
    l'iPhone et sur le Mac, donc une seule fiche App Store Connect porte les
    builds des deux. Pinkha ne livre aujourd'hui que l'iPhone et l'iPad, mais
    `pinkha.xcframework` porte déjà une tranche macOS : le filtre reste, pour
    que le jour où le Mac arrive ne réveille pas ce défaut-là. Et le numéro de build est **daté à la
    minute** — `250831.1430`. Les deux livraisons partant du même push, elles
    tombent dans la même minute dès que les deux chaînes vont à la même vitesse.

    Sans ce filtre, `filter[version]` rendrait alors deux builds et `limit: 1`
    en choisirait un au hasard : on attendrait l'iPhone en croyant attendre le
    Mac, on rattacherait le mauvais au groupe, et rien ne le dirait — les deux
    réponses sont `VALID`.

    `IOS` ou `MAC_OS`, les valeurs d'Apple.
    """
    for _ in range(60):  # trente minutes, à trente secondes près
        builds = client.get(
            "builds",
            **{
                "filter[app]": app,
                "filter[version]": numero,
                "filter[preReleaseVersion.platform]": plateforme,
                "limit": 1,
            },
        )["data"]
        if builds:
            etat = builds[0]["attributes"]["processingState"]
            print(f"  build {numero} : {etat}")
            if etat == "VALID":
                return builds[0]["id"]
            if etat in ("FAILED", "INVALID"):
                raise SystemExit(f"Apple a rejeté le build {numero} : {etat}")
        else:
            print(f"  build {numero} : pas encore reçu")
        time.sleep(30)

    raise SystemExit(
        f"Le build {numero} n'était pas prêt après trente minutes. "
        "Il n'est pas perdu : relancer ce workflow le reprendra."
    )
