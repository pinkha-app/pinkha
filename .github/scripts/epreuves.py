"""Les épreuves des scripts de livraison, sans toucher à App Store Connect.

## Pourquoi un faux client plutôt qu'un appel réel

Ces scripts ne peuvent pas être éprouvés contre l'API : il faudrait une clé en
CI, et une épreuve qui livre pour se vérifier n'est pas une épreuve. Le faux
client rend ce qu'Apple rend — la **forme** des réponses, relevée sur des
appels réels — et ce qu'on mesure est la branche, pas le réseau.

Ce qu'elles couvrent est donc étroit et il faut le dire : **le choix d'un objet
parmi plusieurs**. C'est là que les deux vrais défauts du 31 août 2026 se
tenaient, et c'est ce qu'aucun `py_compile` n'attrape.

    python3 -m unittest discover -s .github/scripts -p 'epreuves*.py'
"""

import contextlib
import io
import os
import sys
import types
import unittest
from datetime import datetime, timezone

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import asc
import beta
import bibliotheque
import fiche
import soumettre
import version_libre


class Reponse:
    """Ce que `requests` rend quand tout va bien."""
    status_code = 200

    def json(self):
        return {}


class FauxClient:
    """Un App Store Connect de papier.

    `reponses` associe un chemin — ou son suffixe — à ce que le vrai rendrait.
    Tout appel non prévu rend une collection vide plutôt que de lever : c'est ce
    que fait l'API pour une relation sans contenu, et une épreuve qui explose
    sur un chemin qu'elle n'a pas anticipé mesure sa propre incomplétude.
    """

    def __init__(self, reponses=None):
        self.reponses = reponses or {}
        self.demandes = []   # (chemin, paramètres)
        self.envois = []     # (chemin, corps)
        self.session = types.SimpleNamespace(patch=lambda *a, **k: Reponse())

    def _trouver(self, chemin):
        if chemin in self.reponses:
            return self.reponses[chemin]
        for cle, valeur in self.reponses.items():
            if chemin.endswith(cle):
                return valeur
        return {"data": []}

    def get(self, chemin, **params):
        self.demandes.append((chemin, params))
        return self._trouver(chemin)

    def post(self, chemin, corps, **k):
        self.envois.append((chemin, corps))
        return {"data": {"id": "cree", "attributes": {"state": "WAITING_FOR_REVIEW"}}}

    def patch(self, chemin, corps):
        self.envois.append((chemin, corps))
        return {"data": {"id": "modifie", "attributes": {"state": "WAITING_FOR_REVIEW"}}}


@contextlib.contextmanager
def env(**valeurs):
    """Les variables posées le temps d'une épreuve, et reprises après."""
    avant = {c: os.environ.get(c) for c in valeurs}
    os.environ.update({c: v for c, v in valeurs.items() if v is not None})
    try:
        yield
    finally:
        for c, v in avant.items():
            if v is None:
                os.environ.pop(c, None)
            else:
                os.environ[c] = v


def taire(fonction):
    """Ce que le script imprime, capté plutôt que déversé dans le rapport."""
    sortie = io.StringIO()
    with contextlib.redirect_stdout(sortie):
        fonction()
    return sortie.getvalue()


class LaRechercheDUnBuild(unittest.TestCase):
    """`attendre_le_build` — la plateforme doit être dans la requête."""

    def test_la_plateforme_est_demandee_a_apple(self):
        client = FauxClient({"builds": {"data": [
            {"id": "b-1", "attributes": {"processingState": "VALID"}}]}})

        asc.attendre_le_build(client, "app-1", "260831.1200", "MAC_OS")

        chemin, params = client.demandes[0]
        self.assertEqual(chemin, "builds")
        self.assertEqual(params.get("filter[preReleaseVersion.platform]"), "MAC_OS")

    def test_iOS_par_defaut(self):
        """Le défaut reconduit ce que faisait l'appel avant que le Mac existe.

        Un défaut qui change de comportement le jour où l'on ajoute un appelant
        est un défaut que personne ne relit.
        """
        client = FauxClient({"builds": {"data": [
            {"id": "b-1", "attributes": {"processingState": "VALID"}}]}})

        asc.attendre_le_build(client, "app-1", "260831.1200")

        self.assertEqual(
            client.demandes[0][1].get("filter[preReleaseVersion.platform]"), "IOS")


def groupe(nom, identifiant, interne=False):
    return {"id": identifiant,
            "attributes": {"name": nom, "isInternalGroup": interne}}


class LeChoixDUnGroupeDeTesteurs(unittest.TestCase):
    """`beta.py` — le groupe est cherché par son nom, qui peut être partagé."""

    def executer(self, groupes, plateforme="IOS"):
        client = FauxClient({"betaGroups": {"data": groupes}})
        beta.Client = lambda: client
        beta.application = lambda c: "app-1"
        beta.attendre_le_build = lambda c, a, n, p="IOS": "b-1"
        with env(BUILD="260831.1200", GROUPE_BETA="Dev",
                 NOTES_BETA="un sujet", PLATEFORME=plateforme):
            return taire(beta.main), client

    def test_un_seul_groupe_le_build_est_rattache(self):
        texte, client = self.executer([groupe("Dev", "g-1")])
        self.assertIn("rattaché", texte)
        self.assertTrue(
            any("relationships/builds" in c for c, _ in client.envois),
            "le build devrait être rattaché au groupe")

    def test_aucun_groupe_les_noms_existants_sont_nommes(self):
        with self.assertRaises(SystemExit) as bilan:
            self.executer([groupe("Beta", "g-2")])
        self.assertIn("Beta", str(bilan.exception))

    def test_deux_homonymes_le_script_refuse_de_choisir(self):
        """Le cas que l'achat universel rend possible.

        Si App Store Connect range ses groupes par plateforme, deux « Dev »
        coexistent. Prendre le premier rattacherait le build du Mac au groupe
        de l'iPhone — sans un mot, les deux étant valides.
        """
        with self.assertRaises(SystemExit) as bilan:
            self.executer([groupe("Dev", "g-ios"), groupe("Dev", "g-mac")])
        message = str(bilan.exception)
        self.assertIn("g-ios", message)
        self.assertIn("g-mac", message)


# L'état réel de la fiche « La Bible ONT » au 31 août 2026, une heure après que
# la plateforme macOS y a été ajoutée. C'est ce qui a armé le défaut ci-dessous.
FICHE_A_DEUX_PLATEFORMES = [
    {"id": "v-ios-104", "attributes": {"platform": "IOS", "versionString": "1.0.4",
                                       "appStoreState": "READY_FOR_SALE"}},
    {"id": "v-mac-10", "attributes": {"platform": "MAC_OS", "versionString": "1.0",
                                      "appStoreState": "PREPARE_FOR_SUBMISSION"}},
]


class LeChoixDUneVersionDeLaFiche(unittest.TestCase):
    """`soumettre.py` — une fiche en achat universel porte deux plateformes."""

    def executer(self, versions, plateforme):
        client = FauxClient({
            "appStoreVersions": {"data": versions},
            "appStoreReviewDetail": {"data": {"id": "d-1",
                                              "attributes": {"notes": "déjà écrites"}}},
            # **Une capture, pour franchir la garde du 12 septembre 2026.**
            #
            # Ces quatre épreuves ont rougi quand elle a été posée : leur faux
            # client ne portait aucune capture, la garde arrêtait donc `main`
            # avant le choix de version — ce qu'elles mesurent.
            #
            # Le signe est bon : une garde neuve qui fait rougir les épreuves
            # d'avant mord quelque part. Mais elles n'éprouvent pas les
            # captures, donc on leur en donne une et on ne touche pas à ce
            # qu'elles disent. `LesCapturesAvantDeSoumettre` s'en charge à part.
            "appStoreVersionLocalizations": {
                "data": [{"id": "loc-1",
                          "attributes": {"locale": "fr-FR",
                                         "whatsNew": "déjà écrites"}}]},
            "appScreenshotSets": {"data": [{"id": "jeu-1"}]},
            "appScreenshots": {"data": [{"id": "cap-1"}]},
        })
        soumettre.Client = lambda: client
        soumettre.application = lambda c: "app-1"
        soumettre.attendre_le_build = lambda c, a, n, p="IOS": "b-1"
        soumettre.numero_de_version = lambda c, b: "1.0.5"
        with env(BUILD="260831.1200", PLATEFORME=plateforme,
                 ASC_CONTACT_EMAIL="x@exemple.fr",
                 ASC_CONTACT_TELEPHONE="+33 6 00 00 00 00"):
            return taire(soumettre.main), client

    def test_une_livraison_iphone_ne_reprend_pas_la_version_du_mac(self):
        """Le défaut du 31 août 2026, et la raison d'être de ce fichier.

        La version macOS `1.0` est `PREPARE_FOR_SUBMISSION`, donc modifiable ;
        l'iOS `1.0.4` est `READY_FOR_SALE` et ne l'est plus. « La première
        modifiable » rendait donc celle du Mac à une livraison iPhone, qui y
        aurait écrit ses informations de revue et rattaché son binaire.
        """
        texte, client = self.executer(FICHE_A_DEUX_PLATEFORMES, "IOS")

        self.assertNotIn("version 1.0 reprise", texte)
        creees = [c for c, _ in client.envois if c == "appStoreVersions"]
        self.assertEqual(len(creees), 1, "une version iOS aurait dû être créée")
        corps = next(b for c, b in client.envois if c == "appStoreVersions")
        self.assertEqual(corps["data"]["attributes"]["platform"], "IOS")

    def test_une_livraison_mac_reprend_bien_la_sienne(self):
        texte, _ = self.executer(FICHE_A_DEUX_PLATEFORMES, "MAC_OS")
        self.assertIn("version 1.0 reprise", texte)

    def test_la_soumission_de_revue_porte_la_plateforme(self):
        _, client = self.executer(FICHE_A_DEUX_PLATEFORMES, "MAC_OS")
        corps = next(b for c, b in client.envois if c == "reviewSubmissions")
        self.assertEqual(corps["data"]["attributes"]["platform"], "MAC_OS")

    def test_sans_le_champ_plateforme_rien_n_est_ecarte(self):
        """Le filtre dégrade vers « ne rien faire », pas vers « tout rejeter ».

        Si Apple cessait de rendre `platform`, un filtre écrit « garder ce qui
        correspond » viderait la liste, et la chaîne créerait une version de
        plus à chaque passage — sans rien dire. Écrit « garder ce qui ne
        contredit pas », il se contente de ne plus filtrer.
        """
        muette = [{"id": "v-muette",
                   "attributes": {"versionString": "1.0.5",
                                  "appStoreState": "PREPARE_FOR_SUBMISSION"}}]
        texte, client = self.executer(muette, "MAC_OS")

        self.assertIn("version 1.0.5 reprise", texte)
        self.assertFalse([c for c, _ in client.envois if c == "appStoreVersions"],
                         "aucune version ne devrait être créée en double")


class LesCapturesAvantDeSoumettre(unittest.TestCase):
    """`compter_les_captures` — poser la question avant de dépenser.

    Apple refuse une version sans captures, **et le refus arrive au bout** :
    compilation, signature, téléversement, puis le dernier appel casse. Même
    forme que le numéro déjà approuvé, donc même remède — demander d'abord.

    Le cas s'est ouvert le 12 septembre 2026 en ajoutant macOS à la matrice de
    soumission : iOS avait ses captures depuis longtemps, la plateforme neuve
    pouvait n'en avoir aucune, et seule la revue l'aurait dit.
    """

    def _client(self, captures_par_jeu):
        """Une fiche d'une langue, un jeu, et autant de captures qu'on veut."""
        return FauxClient({
            "appStoreVersions/v-1/appStoreVersionLocalizations": {
                "data": [{"id": "loc-1", "attributes": {"locale": "fr-FR"}}]},
            "appStoreVersionLocalizations/loc-1/appScreenshotSets": {
                "data": [{"id": "jeu-1"}]},
            "appScreenshotSets/jeu-1/appScreenshots": {
                "data": [{"id": f"cap-{i}"} for i in range(captures_par_jeu)]},
        })

    def test_une_fiche_garnie_laisse_passer(self):
        self.assertEqual(soumettre.compter_les_captures(self._client(4), "v-1"), 4)

    def test_une_fiche_vide_rend_zero_et_non_none(self):
        """**Zéro et « non mesurable » ne disent pas la même chose**, et tout
        l'intérêt de la garde est là : un jeu présent mais vide est un défaut de
        la fiche ; une question sans réponse est un défaut de transport. Les
        confondre ferait soit bloquer une soumission valide, soit laisser
        passer celle qu'Apple refusera."""
        self.assertEqual(soumettre.compter_les_captures(self._client(0), "v-1"), 0)

    def test_une_panne_rend_none_et_ne_bloque_pas(self):
        class Casse:
            def get(self, *a, **k):
                raise RuntimeError("502 depuis le bord")

        self.assertIsNone(soumettre.compter_les_captures(Casse(), "v-1"))

    def test_aucune_localisation_rend_zero(self):
        """Une version sans localisation n'a pas de captures non plus — et ce
        n'est pas une panne : l'API a répondu, elle a répondu vide."""
        self.assertEqual(soumettre.compter_les_captures(FauxClient(), "v-1"), 0)


class LaFicheDesMagasins(unittest.TestCase):
    """`fiche.py` — le texte et les captures vont sur la bonne plateforme."""

    def choisir(self, versions, plateforme):
        client = FauxClient({"appStoreVersions": {"data": versions}})
        return fiche.version_a_remplir(client, "app-1", plateforme), client

    def test_la_fiche_de_l_iphone_ne_va_pas_sur_la_version_du_mac(self):
        """Le même défaut que `soumettre.py` portait, et qui n'a jamais tiré.

        `fiche.yml` est manuel et n'avait jamais tourné quand on l'a trouvé.
        Une exécution après l'ajout de la plateforme macOS aurait écrit la
        description, les mots-clés et les captures de l'iPhone sur la version
        du Mac — la seule modifiable.
        """
        _, client = self.choisir(FICHE_A_DEUX_PLATEFORMES, "IOS")
        creees = [b for c, b in client.envois if c == "appStoreVersions"]
        self.assertEqual(len(creees), 1, "une version iOS aurait dû être créée")
        self.assertEqual(creees[0]["data"]["attributes"]["platform"], "IOS")

    def test_la_fiche_du_mac_reprend_la_sienne(self):
        version, _ = self.choisir(FICHE_A_DEUX_PLATEFORMES, "MAC_OS")
        self.assertEqual(version, "v-mac-10")

    def test_chaque_plateforme_a_ses_formats_de_capture(self):
        """Le Mac n'a qu'un format, et ce n'est pas celui de l'iPhone."""
        self.assertIn("APP_DESKTOP", fiche.FORMATS["MAC_OS"].values())
        self.assertNotIn("APP_DESKTOP", fiche.FORMATS["IOS"].values())



class LaCategorieLAgeEtLePrix(unittest.TestCase):
    """`fiche.py` — les trois réglages que l'API permet, posés par elle."""

    def test_le_palier_gratuit_se_reconnait_a_sa_valeur(self):
        """Apple écrit `"0.0"` ou `"0"` : c'est le nombre qui compte."""
        points = [
            {"id": "p-099", "attributes": {"customerPrice": "0.99"}},
            {"id": "p-0", "attributes": {"customerPrice": "0.0"}},
        ]
        self.assertEqual(fiche.point_gratuit(points), "p-0")

    def test_sans_palier_gratuit_on_s_arrete(self):
        """Mieux vaut ne rien poser qu'un prix au hasard."""
        with self.assertRaises(SystemExit):
            fiche.point_gratuit([{"id": "p", "attributes": {"customerPrice": "1.99"}}])

    def test_la_grille_relie_le_prix_au_palier(self):
        corps = fiche.corps_gratuit("app-1", "p-0")
        reference = corps["data"]["relationships"]["manualPrices"]["data"][0]["id"]
        inclus = corps["included"][0]
        self.assertEqual(inclus["id"], reference, "le prix inclus doit être celui référencé")
        self.assertEqual(inclus["relationships"]["appPricePoint"]["data"]["id"], "p-0")

    def test_le_questionnaire_ne_declare_rien(self):
        """Toutes les réponses à « aucun » : chaîne NONE ou booléen faux."""
        for cle, valeur in fiche.AGE.items():
            self.assertIn(valeur, ("NONE", False), cle)

    def test_categorie_et_age_vont_sur_la_fiche_modifiable(self):
        client = FauxClient({"appInfos/info-1/ageRatingDeclaration": {"data": {"id": "age-1"}}})
        taire(lambda: fiche.poser_categorie_et_age(client, "info-1"))
        chemins = [c for c, _ in client.envois]
        self.assertEqual(chemins, ["appInfos/info-1", "ageRatingDeclarations/age-1"])
        categorie = client.envois[0][1]["data"]["relationships"]["primaryCategory"]
        self.assertEqual(categorie["data"]["id"], "PRODUCTIVITY")


class LaVitrine(unittest.TestCase):
    """`bibliotheque.py` — les pièges qu'ONT a payés le 8 décembre 2026."""

    def test_la_reservation_porte_les_noms_qu_apple_a_donnes(self):
        """`category` et `assetLibrary`, pas `assetCategory` ni `appAssetLibrary`."""
        corps = bibliotheque.corps_reservation("en-tete-3840x1646.png", 42, "lib-1")
        donnees = corps["data"]
        self.assertEqual(donnees["attributes"]["category"], "CREATIVE_ASSETS")
        self.assertNotIn("assetCategory", donnees["attributes"])
        self.assertIn("assetLibrary", donnees["relationships"])
        self.assertNotIn("appAssetLibrary", donnees["relationships"])

    def test_aucune_empreinte(self):
        """Les captures exigent une empreinte ; cette API refuse celle qu'on lui donne."""
        corps = bibliotheque.corps_reservation("x.png", 1, "lib-1")
        self.assertNotIn("sourceFileChecksum", corps["data"]["attributes"])

    def test_le_placement_dit_ou(self):
        """Une image sans localisation de version n'est posée nulle part."""
        corps = bibliotheque.corps_placement("img-1", "PRODUCT_PAGE_HEADER_ASSET", "loc-1")
        relations = corps["data"]["relationships"]
        self.assertEqual(relations["appStoreVersionLocalization"]["data"]["id"], "loc-1")
        self.assertEqual(relations["image"]["data"]["id"], "img-1")

    def test_chaque_image_a_un_emplacement(self):
        self.assertEqual(
            set(bibliotheque.PLACEMENTS.values()),
            {"PRODUCT_PAGE_HEADER_ASSET", "APP_STORE_SEARCH_RESULTS_ASSET"},
        )

    def test_une_image_deja_partie_ne_repart_pas(self):
        connues = {
            "a": {"id": "neuve", "etat": "PREPARE_FOR_SUBMISSION"},
            "b": {"id": "en-revue", "etat": "WAITING_FOR_REVIEW"},
            "c": {"id": "approuvee", "etat": "APPROVED"},
        }
        self.assertEqual(bibliotheque.a_soumettre(connues), ["neuve"])

    def test_la_relation_est_au_singulier_et_sans_doublon(self):
        deja = [{"relationships": {"appAssetLibraryImage": {"data": {"id": "img-1"}}}}]
        items = bibliotheque.items_d_images("sub-1", ["img-1", "img-2"], deja)
        self.assertEqual(len(items), 1)
        relations = items[0]["data"]["relationships"]
        self.assertEqual(relations["appAssetLibraryImage"]["data"]["id"], "img-2")
        self.assertNotIn("appStoreVersion", relations)

    def test_une_bibliotheque_en_panne_ne_retient_pas_la_version(self):
        """`SystemExit` compris : c'est ce que lève `asc.Client` sur une erreur."""
        class EnPanne(FauxClient):
            def get(self, chemin, **params):
                raise SystemExit("500 sur apps/app-1/assetLibrary")
        images = []
        taire(lambda: images.extend(bibliotheque.images_en_attente(EnPanne(), "app-1")))
        self.assertEqual(images, [])

    def test_seules_les_images_de_la_vitrine_sont_jointes(self):
        """Une image étrangère de la bibliothèque ne part pas avec la version."""
        client = FauxClient({
            "apps/app-1/assetLibrary": {"data": {"id": "lib-1"}},
            "appAssetLibraries/lib-1/images": {"data": [
                {"id": "img-tete", "attributes": {
                    "fileName": "en-tete-3840x1646.png", "state": "PREPARE_FOR_SUBMISSION"}},
                {"id": "img-autre", "attributes": {
                    "fileName": "autre.png", "state": "PREPARE_FOR_SUBMISSION"}},
            ]},
        })
        self.assertEqual(bibliotheque.images_en_attente(client, "app-1"), ["img-tete"])



class LeRattachementAttendLaPropagation(unittest.TestCase):
    """`beta.py` — le 404 d'un build VALID se réessaie ; le reste non."""

    PAS_PROPAGE = ("404 sur betaGroups/g/relationships/builds :\n"
                   "  · The specified resource does not exist — There is no "
                   "resource of type 'builds' with id 'b'")

    def client(self, erreurs):
        """Un client dont les premiers rattachements échouent."""
        restantes = list(erreurs)
        appels = []

        class Client(FauxClient):
            def post(self, chemin, corps, **k):
                appels.append(chemin)
                if restantes:
                    raise SystemExit(restantes.pop(0))
                return {}
        return Client(), appels

    def test_le_build_pas_encore_propage_est_reessaye(self):
        client, appels = self.client([self.PAS_PROPAGE, self.PAS_PROPAGE])
        taire(lambda: beta.rattacher(client, "g", "b", "1", tours=5, pause=0))
        self.assertEqual(len(appels), 3)

    def test_une_autre_erreur_echoue_tout_de_suite(self):
        """Un 404 sur le groupe, un 403 : attendre ne les réparerait pas."""
        client, appels = self.client(["404 sur betaGroups/g : group not found"])
        with self.assertRaises(SystemExit):
            taire(lambda: beta.rattacher(client, "g", "b", "1", tours=5, pause=0))
        self.assertEqual(len(appels), 1)

    def test_l_attente_a_une_fin(self):
        client, appels = self.client([self.PAS_PROPAGE] * 10)
        with self.assertRaises(SystemExit):
            taire(lambda: beta.rattacher(client, "g", "b", "1", tours=3, pause=0))
        self.assertEqual(len(appels), 3)



class LaLangueDeLaFiche(unittest.TestCase):
    """`asc.localisation` — par le code de langue, jamais par la place."""

    def loc(self, ident, langue):
        return {"id": ident, "attributes": {"locale": langue}}

    def test_la_langue_est_choisie_par_son_code(self):
        """Le français en premier ne doit pas recevoir le texte anglais."""
        locs = [self.loc("fr", "fr-FR"), self.loc("en", "en-US")]
        self.assertEqual(asc.localisation(locs)["id"], "en")

    def test_une_langue_absente_arrete_plutot_que_deviner(self):
        with self.assertRaises(SystemExit) as e:
            asc.localisation([self.loc("fr", "fr-FR")])
        self.assertIn("fr-FR", str(e.exception))

    def test_la_vitrine_remet_a_plus_tard_sans_echouer(self):
        """Sans en-US, pas de placement — et pas d'exception non plus."""
        client = FauxClient({
            "apps/app-1/appStoreVersions": {"data": [
                {"id": "v1", "attributes": {"platform": "IOS", "appStoreState": "PREPARE_FOR_SUBMISSION"}}]},
            "appStoreVersions/v1/appStoreVersionLocalizations": {"data": [self.loc("fr", "fr-FR")]},
        })
        resultat = []
        taire(lambda: resultat.append(bibliotheque.localisation_a_garnir(client, "app-1")))
        self.assertEqual(resultat, [None])


def version(numero, etat):
    return {"id": f"v-{numero}", "attributes":
            {"versionString": numero, "appStoreState": etat}}


class LeNumeroPublic(unittest.TestCase):
    """`version_libre` — ce qui arrête la livraison, et ce qui la laisse passer.

    Trois livraisons sont mortes en quinze jours faute de ce contrôle, et chaque
    fois après la compilation et la signature de l'archive. Ce qui se mesure ici
    est le **choix de la branche** : un état trop large bloquerait la correction
    qu'un rejet appelle, un état trop étroit laisserait repartir la dépense.
    """

    def test_une_version_approuvee_arrete_tout(self):
        client = FauxClient({"appStoreVersions": {
            "data": [version("1.0.5", "READY_FOR_SALE")]}})

        with self.assertRaises(SystemExit) as leve:
            taire(lambda: version_libre.verifier(client, "app-1", "1.0.5", "IOS"))

        self.assertIn("1.0.5", str(leve.exception))
        self.assertIn("READY_FOR_SALE", str(leve.exception))

    def test_en_attente_de_mise_en_vente_arrete_aussi(self):
        """Le cas de l'auteur : Apple a validé, la version n'est pas encore en
        vente. Le numéro est acquis quand même — c'est précisément l'état où
        l'approbation « arrive sans prévenir »."""
        client = FauxClient({"appStoreVersions": {
            "data": [version("1.0.5", "PENDING_DEVELOPER_RELEASE")]}})

        with self.assertRaises(SystemExit):
            taire(lambda: version_libre.verifier(client, "app-1", "1.0.5", "IOS"))

    def test_une_version_rejetee_laisse_passer(self):
        """**Le défaut inverse, et il coûterait plus cher.** Un rejet appelle un
        build de correction sous le même numéro public. Bloquer là empêcherait
        exactement le geste qui répare — et c'est ce que ferait un contrôle
        appuyé sur les releases GitHub, qui existent dès la soumission."""
        for etat in ("PREPARE_FOR_SUBMISSION", "REJECTED", "DEVELOPER_REJECTED",
                     "METADATA_REJECTED", "WAITING_FOR_REVIEW", "IN_REVIEW"):
            with self.subTest(etat=etat):
                client = FauxClient({"appStoreVersions": {
                    "data": [version("1.0.6", etat)]}})
                taire(lambda: version_libre.verifier(client, "app-1", "1.0.6", "IOS"))

    def test_un_numero_inconnu_dApple_laisse_passer(self):
        client = FauxClient()
        taire(lambda: version_libre.verifier(client, "app-1", "9.9.9", "IOS"))

    def test_la_plateforme_est_dans_la_requete(self):
        """Le Mac et l'iOS portent des versions distinctes chez Apple. Sans ce
        filtre, la livraison macOS s'arrêterait sur une version iOS approuvée —
        un instrument exact qui répond à une autre question."""
        client = FauxClient()
        taire(lambda: version_libre.verifier(client, "app-1", "1.0.6", "MAC_OS"))

        chemin, params = client.demandes[0]
        self.assertEqual(chemin, "apps/app-1/appStoreVersions")
        self.assertEqual(params.get("filter[platform]"), "MAC_OS")
        self.assertEqual(params.get("filter[versionString]"), "1.0.6")

    def test_la_version_se_lit_dans_l_info_plist(self):
        """Chez Pinkha, la version publique vit dans `app/Sources/Info.plist` —
        pas dans `project.yml` comme chez ONT. Lue pour de vrai, sur le
        fichier du dépôt."""
        racine = os.path.join(
            os.path.dirname(os.path.abspath(__file__)), "..", "..")
        lue = version_libre.version_du_projet(
            os.path.join(racine, "app", "Sources", "Info.plist"))

        self.assertRegex(lue, r"^\d+\.\d+(\.\d+)?$")


class LaCleDAPI(unittest.TestCase):
    """`asc.cle_privee` — écart avec ONT : Pinkha garde sa clé en base 64."""

    PEM = "-----BEGIN PRIVATE KEY-----\nabc\n-----END PRIVATE KEY-----\n"

    def test_la_cle_en_clair_passe_d_abord(self):
        with env(ASC_PRIVATE_KEY=self.PEM, ASC_PRIVATE_KEY_BASE64="ignorée"):
            self.assertEqual(asc.cle_privee(), self.PEM)

    def test_la_cle_en_base_64_est_decodee(self):
        import base64
        encodee = base64.b64encode(self.PEM.encode()).decode()
        avant = os.environ.pop("ASC_PRIVATE_KEY", None)
        try:
            with env(ASC_PRIVATE_KEY_BASE64=encodee):
                self.assertEqual(asc.cle_privee(), self.PEM)
        finally:
            if avant is not None:
                os.environ["ASC_PRIVATE_KEY"] = avant

    def test_sans_cle_on_s_arrete_en_le_disant(self):
        avant = {c: os.environ.pop(c, None)
                 for c in ("ASC_PRIVATE_KEY", "ASC_PRIVATE_KEY_BASE64")}
        try:
            with self.assertRaises(SystemExit):
                asc.cle_privee()
        finally:
            for c, v in avant.items():
                if v is not None:
                    os.environ[c] = v


class LeContactDeRevue(unittest.TestCase):
    """`soumettre.contact_de_revue` — écart avec ONT : vérifié avant la dépense.

    Sans courriel ni téléphone, Apple refuse par un 409 muet. ONT ne le
    découvrait qu'après avoir attendu le build. Ici, rien n'est appelé.
    """

    def test_sans_telephone_rien_n_est_demande_a_apple(self):
        appels = []
        soumettre.Client = lambda: appels.append("client") or FauxClient()
        avant = os.environ.pop("ASC_CONTACT_TELEPHONE", None)
        try:
            with env(ASC_CONTACT_EMAIL="x@exemple.fr", BUILD="261201.1200"):
                with self.assertRaises(SystemExit) as leve:
                    taire(soumettre.main)
        finally:
            if avant is not None:
                os.environ["ASC_CONTACT_TELEPHONE"] = avant
        self.assertIn("ASC_CONTACT_TELEPHONE", str(leve.exception))
        self.assertEqual(appels, [], "aucun client ne devait être créé")

    def test_avec_les_deux_le_contact_est_rendu(self):
        with env(ASC_CONTACT_EMAIL="x@exemple.fr",
                 ASC_CONTACT_TELEPHONE="+33 6 00 00 00 00"):
            self.assertEqual(soumettre.contact_de_revue(),
                             ("x@exemple.fr", "+33 6 00 00 00 00"))


class LeJetonSeRenouvelle(unittest.TestCase):
    """Le jeton ne doit pas expirer pendant l'attente qu'il garde.

    Porté d'ONTBibleApp#359. Une différence : la classe vit **avant** le
    `unittest.main()` final. Placée après, comme chez ONT, elle n'est pas encore
    définie quand le script lancé directement exécute ses épreuves.
    """

    def setUp(self) -> None:
        # Une clé ES256 jetable : l'épreuve ne dépend d'aucun secret.
        from cryptography.hazmat.primitives import serialization
        from cryptography.hazmat.primitives.asymmetric import ec

        pem = ec.generate_private_key(ec.SECP256R1()).private_bytes(
            encoding=serialization.Encoding.PEM,
            format=serialization.PrivateFormat.PKCS8,
            encryption_algorithm=serialization.NoEncryption(),
        ).decode()
        self._env = env(ASC_ISSUER_ID="issuer-d-epreuve", ASC_KEY_ID="kid-d-epreuve",
                        ASC_PRIVATE_KEY=pem)
        self._env.__enter__()

    def tearDown(self) -> None:
        self._env.__exit__(None, None, None)

    def test_l_attente_depasse_la_vie_du_jeton(self):
        """Si l'attente tenait dans le jeton, l'épreuve suivante ne mesurerait plus rien."""
        import inspect
        import re

        source = inspect.getsource(asc.attendre_le_build)
        tours = int(re.search(r"range\((\d+)\)", source).group(1))
        pause = int(re.search(r"time\.sleep\((\d+)\)", source).group(1))
        self.assertGreater(tours * pause, asc.VIE_DU_JETON.total_seconds())

    def test_le_jeton_se_reforge_quand_l_echeance_approche(self):
        """On recule l'échéance à la main : on mesure la décision, pas l'horloge."""
        client = asc.Client.__new__(asc.Client)
        client.session = types.SimpleNamespace(headers={})
        client._forge()
        premier = client.session.headers["Authorization"]

        client.entetes()
        self.assertEqual(premier, client.session.headers["Authorization"])

        client._echeance = datetime.now(timezone.utc) + asc.MARGE / 2
        with contextlib.redirect_stdout(io.StringIO()):
            client.entetes()
        self.assertNotEqual(premier, client.session.headers["Authorization"],
                            "jeton non reforgé : une attente de plus de vingt "
                            "minutes mourra en 401.")

    def test_les_quatre_verbes_renouvellent(self):
        import inspect

        for verbe in ("get", "post", "patch", "delete"):
            self.assertIn("self.entetes()", inspect.getsource(getattr(asc.Client, verbe)),
                          f"Client.{verbe} ne renouvelle pas le jeton")


if __name__ == "__main__":
    unittest.main(verbosity=2)
