# Pinkha en fichiers — un vault Markdown, iCloud Drive, et le serveur en option

> Plan d'ensemble, réécrit le 2026-12-16 après le changement de cap de Gloire
> (cadrage validé par lui, relayé par **Pinkha Manager**). Il remplace la
> première version (comptes + synchro serveur + CRDT), qui reste dans
> l'historique de cette branche.
> Sources lues le même jour : l'aide Obsidian (Bases, Propriétés, Callouts,
> Liens, Syntaxe, Pièces jointes), la spec d'autorisation MCP 2025-06-18 et
> l'article d'aide Anthropic sur les connecteurs personnalisés. Infra :
> inventaire de Pinkha Manager. Rien n'est construit.

## 0. Le cap

**Pinkha devient un éditeur et un lecteur soignés d'un dossier de fichiers
Markdown**, comme Obsidian, et cesse d'être une base propriétaire.

- **Source de vérité** : un *vault*, c'est-à-dire un dossier de `.md` dans le
  conteneur iCloud Drive de l'app, visible dans l'app Fichiers.
- **Sync entre appareils** : iCloud Drive, sans serveur Pinkha.
- **Le rendu soigné** de l'app ne change pas : thèmes, typographie, images,
  versets, livres…
- **Partir est facile** : les fichiers sont à l'utilisateur, lisibles dans
  Obsidian, un éditeur de texte, un autre outil.
- **Partager** : un dossier iCloud partagé, ou une feuille **publiée en site**.
  L'écriture à plusieurs en temps réel (CRDT) **sort du périmètre**.

```
 iPhone / iPad / Mac                         iCloud Drive
 ┌──────────────────────────────┐            ┌────────────────────────┐
 │ SwiftUI ─ UniFFI ─ cœur Rust │  fichiers  │ Pinkha/                │
 │   MarkdownVaultStore ◄──────────────────► │   Étagère/Feuille.md   │
 │   SQLite = INDEX (jetable)   │            │   Livre/…  _assets/…   │
 └──────────────────────────────┘            │   .trash/ (Compost)    │
        │ publier (optionnel)                └────────────────────────┘
        ▼
  serveur Pinkha : pages publiées, puis MCP pour claude.ai
```

## 1. Le format du vault — la phase 0 tranche ces points

> **Spécification détaillée : `VAULT-FORMAT.md`** (phase 0, #412) — chaque
> champ, chaque bloc, les options de chaque point ouvert, et le vault
> d'exemple `vault-samples/` à ouvrir dans Obsidian.

L'invariant de tout le chantier, à vérifier par **property testing** :

> **`parse(write(f)) ≅ f`** — le format du vault ne perd rien, **modulo les
> identifiants des blocs non référencés**. L'égalité est définie ainsi : même
> arbre de blocs, mêmes contenus et styles, mêmes propriétés, même `id` de
> feuille ; seuls les UUID des blocs que rien ne référence peuvent être
> retirés au tour suivant. Sans cette définition, le property testing
> échouerait à tort. (L'export « Partager en texte » actuel, lui, perd
> volontairement ; ce sont deux fonctions distinctes.)

**Un identifiant stable par feuille — le point le plus important.** Tout
Pinkha désigne une feuille par son **UUID** : `Entry.leaf_id`, les blocs
`Leaf { id }`, `pinkha://leaf/<uuid>`, les récents, les onglets, les versets.
Un chemin de fichier, lui, change à chaque renommage ou déplacement — y
compris **hors de l'app** (Fichiers, Obsidian). Donc :

- chaque feuille porte une propriété **`id`** (UUID) dans son frontmatter ;
  l'index tient `id → chemin`, et retrouve un fichier renommé ailleurs à la
  réindexation ;
- dans le fichier, les liens restent des **wikiliens `[[Nom]]`**, lisibles par
  Obsidian ; Pinkha les résout par l'index et, quand il renomme une feuille,
  **réécrit les liens** qui la visent, comme Obsidian ;
- les **identifiants de bloc** ne s'écrivent (`^court`) **que sur les blocs
  référencés** (focus, lien profond) : un `^<uuid>` de 37 caractères sur
  chaque paragraphe rendrait le fichier illisible.

| Pinkha | Fichier | Statut |
|---|---|---|
| Étagère | un dossier | sûr |
| Feuille | un fichier `.md` + propriété **`id`** (UUID) ; le titre = le nom du fichier, et/ou une propriété `title` | à trancher : caractères interdits dans un nom de fichier ; **deux titres identiques dans un dossier** → suffixe |
| Icône, couverture, thème, accent, `published_at`, épinglée, ordre manuel, réglages de rendu | **Propriétés** (frontmatter YAML) | sûr (Obsidian : texte, liste, nombre, case, date, date-heure ; pas d'imbrication) — les réglages de rendu, qui sont un bloc structuré, iront en clés plates (`reader_line_spacing`…) |
| Texte, titres, listes, citations, code, séparateur | Markdown standard | sûr |
| Gras, italique, barré, lien | Markdown standard | sûr ; **souligné** n'existe pas en Markdown → balise HTML `<u>` |
| Couleur de texte, surlignage coloré | `==texte==` ; Obsidian n'offre que **6 couleurs** (emoji après `==`) | **à trancher** : Pinkha en a 9 → `<span style="color:…">`, mais le rendu HTML inline par Obsidian n'est **pas confirmé** par sa doc |
| Case à cocher | `- [ ]` / `- [x]` | sûr |
| Encadré (callout) avec icône emoji | `> [!type]` | **à trancher** : Obsidian n'a pas d'emoji comme icône (seulement via CSS) ; pistes : emoji en tête du titre (`> [!note] 💡`), ou type personnalisé (repli sur `note` ailleurs) |
| Identifiant de bloc (focus, liens profonds, recherche) | `^id` (lettres, chiffres, tirets ; fin de ligne, ou ligne seule pour listes/citations) | sûr pour l'essentiel ; Obsidian refuse de lier l'intérieur d'une citation |
| Lien vers une autre feuille | `[[Feuille]]` (wikilien, défaut d'Obsidian), résolu par l'`id` via l'index | décidé : wikiliens ; un renommage dans l'app réécrit les liens |
| Sous-page | lien + dossier ou propriété `parent` | à trancher |
| Image | fichier dans un dossier de pièces jointes, `![[img.heic]]` | sûr ; largeur et légende → `![[img.heic\|200]]` + ligne de légende, à valider |
| Bloc verset ONT, embed | bloc de code typé (` ```pinkha-verse `) ou HTML commenté | à trancher ; Obsidian l'affiche en code, Pinkha en rendu |
| **Livre** (base de données) | les feuilles d'un dossier, leurs colonnes en **propriétés** ; le schéma et les vues dans un fichier **`.base`** (YAML : `filters`, `formulas`, `properties`, `summaries`, `views`) | **à valider** : Bases a table, liste, cartes, kanban ; groupement et ordre des colonnes oui ; **aucune clé de tri n'apparaît dans la syntaxe documentée** — le tri par vue de Pinkha (manuel, création…) devra aller dans une extension `pinkha_*` si Obsidian la tolère. **Coût à connaître** : les valeurs sont aujourd'hui indexées par UUID de colonne, le frontmatter par **nom** — renommer une colonne réécrit toutes les feuilles du livre |
| Compost | dossier `.trash/`, partagé avec la corbeille d'Obsidian | décidé (§ 3) |

**Où vit le vault — décidé par Gloire (2026-12-16) : un dossier choisi.**
Au premier lancement, Pinkha propose **son** dossier iCloud ; l'utilisateur
peut en choisir un autre, **y compris son vault Obsidian**, et le même vault
doit s'ouvrir dans les deux apps, sur iPhone comme sur Mac.

Ce que dit la doc d'Obsidian (« Sync your notes across devices », lue le
2026-12-16) :

- sur iOS, les vaults « doivent être dans le dossier **Obsidian** d'iCloud
  Drive » ; ailleurs, on « peut rencontrer des problèmes de synchronisation »
  (impossible ou seulement fragile : **non précisé**) ;
- sur Mac : `iCloud Drive/Obsidian/<nom du vault>`, et le dossier « Obsidian »
  doit rester téléchargé (« Keep Downloaded » sur macOS 15+).

Donc, pour partager un vault avec Obsidian **sur iPhone**, c'est **Pinkha qui
va dans le dossier d'Obsidian**, jamais l'inverse : l'utilisateur choisit
`iCloud Drive/Obsidian/<vault>` dans le sélecteur. Le dossier propre à Pinkha
reste le défaut pour qui n'utilise pas Obsidian.

Ce que ça engage (phase 2) :

- **sélecteur de dossier** + **security-scoped bookmark persistant**, résolu à
  chaque lancement, **redemandé s'il est périmé** (dossier déplacé, accès
  révoqué) ;
- **coexistence dans le même dossier** : ne jamais toucher `.obsidian/` ;
  `.trash/` est **le Compost, partagé avec la corbeille d'Obsidian** (§ 3) ;
  ne pas indexer `.obsidian/`, ni `.trash/` comme feuilles vivantes ;
- **les `.md` écrits par Obsidian n'ont pas d'`id`** : Pinkha leur en attribue
  un **à la première écriture, jamais à la simple lecture** — ouvrir un vault ne
  doit pas réécrire des milliers de fichiers. D'ici là, l'index les tient par
  leur chemin ;
- un vault Obsidian peut contenir ce que Pinkha ne sait pas rendre (plugins,
  syntaxes tierces) : **le préserver tel quel** au réenregistrement (le bloc
  inconnu est un bloc brut, rendu en texte).

## 2. Le cœur Rust

- **Rust-first, inchangé** : lire et écrire le Markdown se fait en Rust. Le
  parseur inline de `chaqaq` sert de base ; un parseur de blocs s'y ajoute.
- **Nouvel adapter `MarkdownVaultStore`** derrière les ports existants
  (`LeafRepository`, `BookRepository`, `ShelfRepository`) : **les use cases ne
  changent pas**. C'est exactement ce que l'architecture hexagonale promettait.
- **SQLite devient un index** reconstructible depuis les fichiers : recherche,
  `library_snapshot`, tris. Le perdre ne perd rien. La règle du projet sur la
  dénormalisation (colonne + blob) devient « fichier + index ».
- Le journal d'opérations et l'horloge hybride de la version précédente
  **disparaissent** : iCloud transporte des fichiers, pas des opérations.

## 3. iCloud Drive et la perte de données

- **Fichiers fantômes** (pas encore téléchargés) : `NSMetadataQuery` pour les
  voir, `startDownloadingUbiquitousItem` pour les ramener.
- **Écritures** : `NSFileCoordinator` ; **changements venus d'ailleurs** :
  `NSFilePresenter`, qui réindexe le fichier.
- **Conflits** : `NSFileVersion`, montrés dans l'app (garder l'une, l'autre,
  les deux).
- **Perte de données** (base iPhone vidée trois fois, cause inconnue) : le
  risque change de nature — l'index se reconstruit, et les fichiers sont
  visibles dans Fichiers. Mais iCloud **propage une vraie suppression** à tous
  les appareils. Donc :
  - **l'app ne supprime jamais un fichier en masse** ;
  - le Compost est le **dossier `.trash/`**, celui où Obsidian jette aussi
    (« Déplacer vers la corbeille d'Obsidian ») : jeter, c'est déplacer, dans
    Pinkha comme dans Obsidian, et chacun voit ce que l'autre a jeté. Le
    point initial le **cache dans Fichiers** et dans Obsidian — c'est voulu.
    Obsidian y range à plat (**non vérifié**) : Pinkha lit tout ce qui s'y
    trouve (VAULT-FORMAT § 20.6) ;
  - **Pinkha ne supprime jamais un fichier, même à la purge** (décision du
    2026-12-16) : vider le Compost **déplace vers la corbeille du système**
    (`FileManager.trashItem`, iOS 11+ / macOS 10.8+ : Corbeille du Finder,
    ou « Supprimés récemment » d'iCloud Drive). Si le système refuse,
    l'élément reste dans `.trash/` et l'app le dit ; jamais de repli sur une
    suppression. **À vérifier sur l'appareil en phase 2, par un test
    instrumenté** : sur iOS, un élément d'un dossier iCloud Drive arrive-t-il
    dans « Supprimés récemment » ? Rien ne le suppose d'ici là ;
  - les instantanés automatiques continuent (une archive du vault).
- **Sans iCloud** : le même vault, en local dans le conteneur de l'app.

## 4. La migration

La bibliothèque de Gloire (sept ans d'écrits) passe de SQLite au vault :
**instantané d'abord** (`snapshot_library`), écriture du vault, relecture du
vault, **comparaison feuille par feuille** avec la base (l'invariant du § 1,
sur données réelles), et seulement alors bascule. La base reste conservée tant
qu'il le veut.

> **Construit (#485)** — `VAULT-FORMAT.md` § 21 : le use case, le rapport
> (sans contenu), la reprise après un arrêt, l'outil `pinkha-migrate` pour
> les essais à blanc sur Mac, et « Convertir ma bibliothèque en fichiers »
> dans Réglages › Avancé › Bibliothèque en fichiers. Essai à blanc sur une
> copie du dernier instantané iCloud : 268 feuilles, 8 livres, **0 écart**.
> La migration sur l'iPhone reste la décision de Gloire, depuis l'app.

## 5. Claude

| Client | Comment | À construire |
|---|---|---|
| **Claude Code** | lit le vault directement (des fichiers) — sur Mac, `~/Library/Mobile Documents/iCloud~com~gloiiire~pinkha/Documents/Library/` (dossier de Pinkha), ou `~/Library/Mobile Documents/iCloud~md~obsidian/Documents/<vault>/` si le vault est partagé avec Obsidian | rien |
| **Claude Desktop** | `crates/pinkha-mcp` en **stdio**, branché sur le vault | **fait** (phase 4, #486) — ci-dessous |
| **claude.ai** (web et mobile) | connecteur MCP **distant** | un serveur — **optionnel, en dernier** (§ 6) |

### Claude Desktop — `pinkha-mcp` (phase 4, livrée le 2026-12-16)

Mode d'emploi, configuration de Claude Desktop et liste des outils :
**`crates/pinkha-mcp/README.md`**.

```
Claude Desktop ──stdio──► pinkha-mcp ── rmcp (SDK officiel)
                              │
                          Library ── use cases (super_search, query_with_rollups…)
                              │
                   MarkdownVaultStore ── index SQLite dans ~/Library/Caches/pinkha-mcp/
                              │
                   StdFileSystem (lecture seule par défaut) ── le vault
```

- **Le vault en argument** : `pinkha-mcp <dossier> [--allow-writes]
  [--cache-dir <dossier>]` — le dossier de Pinkha ou un vault Obsidian.
  L'index vit **hors du vault** (un sous-dossier par vault), et un cache placé
  dedans est refusé.
- **Lecture seule par défaut, tenue au port** : sans `--allow-writes`, les
  fichiers passent par `ReadOnlyFileSystem`, qui refuse toute écriture,
  déplacement ou mise à la corbeille — quel que soit le chemin pris par un
  use case. Les outils d'écriture ne sont alors même pas listés.
- **Outils** : `search` (`super_search`), `list_shelves`, `list_books`,
  `list_leaves`, `recent_leaves`, `read_leaf` (le fichier **tel qu'il est
  sur disque**, avec son empreinte SHA-256), `query_book` (lignes d'une vue,
  valeurs par nom de colonne, relations résolues en titres). Avec
  `--allow-writes` : `create_leaf` et `append_to_leaf`.
- **Écrire, sans jamais supprimer** : `append_to_leaf` redemande l'empreinte
  donnée par `read_leaf` et n'écrit rien si le fichier a changé depuis ; puis
  il passe par la garde du store (`load_for_editing` : la sauvegarde refuse
  si le fichier change pendant l'écriture). Le Markdown ajouté est écrit tel
  quel (bloc brut) et relu à l'appel suivant comme n'importe quel texte tapé
  dans Obsidian. Aucun outil ne supprime, ne jette ni ne purge.
- **Fraîcheur** : chaque appel commence par `refresh(None)` (incrémental) —
  une modification faite dans Obsidian ou l'app est visible à l'appel suivant
  (test E2E `e2e_disk_edits.rs`).
- **Protocole** : `rmcp` 3.15 (SDK Rust officiel, sans les fonctions `chrono`
  et `skill-digest`), qui sert la révision sans état **2026-07-28**
  (`server/discover`, métadonnées par requête) **et** la poignée de main
  `initialize` des révisions antérieures. L'ancien serveur, écrit à la main,
  ne parlait que `2024-11-05` et ouvrait `pinkha.db` (SQLite), que le Mac ne
  voit pas sur l'iPhone ; il exposait ~65 outils, dont des suppressions.

Sources lues le 2026-12-16 : transport stdio
(<https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/stdio>),
outils (<https://modelcontextprotocol.io/specification/2025-11-25/server/tools>),
`rmcp` (<https://docs.rs/rmcp>, <https://github.com/modelcontextprotocol/rust-sdk>),
configuration de Claude Desktop
(<https://modelcontextprotocol.io/docs/develop/connect-local-servers>).

## 6. Le serveur — réduit à l'optionnel

**Publier une feuille en site** est désormais **le** mécanisme de partage :
c'est la première fonction serveur.

- L'app **rend le HTML en Rust** (le même rendu que la lecture) et l'envoie,
  sans aucune synchro ; images par **URL présignée S3**, jamais à travers la
  Lambda (~6 Mo de réponse max). Le rendu (`application/page/`), ses règles
  bloc par bloc, son assainisseur et sa table de contraste :
  [`PAGES.md`](PAGES.md).
- **Les pages vivent sur `pages.pinkha.app`** (décision de Gloire,
  2026-12-16 — pas de domaine à acheter). Ce qui compense le risque d'un
  sous-domaine du domaine principal :
  - le HTML rendu par Rust ne contient **aucun JavaScript**, et la CSP le dit :
    `script-src 'none'` ;
  - tout HTML passé tel quel (`<span style>`, blocs bruts de plugins) est
    **assaini** par liste blanche de balises et d'attributs, rien d'autre ;
  - **aucun cookie** sur `.pinkha.app` ; en phase 6, les cookies d'OAuth
    prendront le préfixe `__Host-` (liés à leur seul hôte) ;
  - **risque résiduel, assumé** : une page d'hameçonnage hébergée pourrait
    faire signaler tout `pinkha.app` par Safe Browsing — d'où App Attest,
    limite de débit et lien « signaler » ci-dessous.
- **Sans compte** (tranché par Pinkha Manager, Gloire peut redresser) : un
  **jeton de capacité par page**. Le serveur le rend à la publication, l'app le
  garde dans le Trousseau **synchronisé** (iCloud Keychain,
  `kSecAttrSynchronizable`) ; le présenter vaut droit de mettre à jour ou de
  dépublier. Pas de Sign in with Apple, pas de `DELETE /me`, pas de donnée
  personnelle côté serveur, pas d'obligation Apple 5.1.1(v).
- **Le revers, et sa parade** : une publication anonyme invite l'abus
  (hameçonnage hébergé sur notre domaine) → **App Attest** (la requête vient de
  l'app authentique), limite de débit, lien « signaler » sur chaque page.

**Puis le MCP pour claude.ai** (spec lue le 2026-12-16) :

- OAuth 2.1, **PKCE** obligatoire, **Protected Resource Metadata** (RFC 9728),
  métadonnées RFC 8414, paramètre `resource` (RFC 8707), `401` +
  `WWW-Authenticate`, HTTPS port **443**.
- Côté Claude : **CIMD** ou **DCR** ; retour `https://claude.ai/api/mcp/auth_callback`.
- **Les comptes arrivent ici**, où l'OAuth les exige vraiment : Sign in with
  Apple **dans un navigateur** (la page OAuth) exige un **Services ID** et un
  domaine de retour — l'inverse du flux natif porté d'ONT ; supprimer le compte
  **révoque** aussi le jeton Apple (API *revoke*, absente du backend ONT).
- Réponses **JSON non streamées** (Streamable HTTP le permet) : le streaming
  Lambda passe par les Function URLs, bloquées sur ce compte AWS.
- **Le serveur doit avoir une copie** : iCloud Drive n'offre aucune API pour
  qu'un serveur tiers lise les fichiers d'un utilisateur (CloudKit Web
  Services ne voit pas iCloud Drive), et « seulement les pages publiées »
  rendrait le connecteur presque inutile. Proposition : un **miroir à sens
  unique, optionnel et explicite** (« Rendre ma bibliothèque lisible par
  Claude ») — l'app envoie sur S3 les fichiers modifiés (repérés par leur
  empreinte) **et son index SQLite** ; la Lambda MCP lit l'index en lecture
  seule ; tout s'efface d'un geste. **Décision de vie privée** de Gloire (§ 8).

**Infra** (Pinkha Manager ; décisions de Gloire du 2026-12-16) : **compte AWS
partagé avec ONT**, ressources étiquetées `project=pinkha` ; **alerte budget à
5 €/mois** filtrée sur cette étiquette ; pages servies par CloudFront au plan
**flat-rate Free** (0 $/mois, 1 M requêtes, 100 Go, sans dépassement facturé —
un plafond dur) ; API de publication bornée par le throttling d'API Gateway ;
code serveur **dans ce dépôt** (`server/api`, son propre workspace Cargo pour tenir le SDK AWS hors du cœur ; il dépend du crate `crates/publish-api`), pour que le
contrat app ↔ serveur évolue dans la même PR — sans la double synchro qu'on
subit avec `notion-proxy`. Région **eu-west-3** (RGPD) ; certificats ACM
d'`api.`/`mcp.` dans cette région, ceux des pages (CloudFront) en us-east-1 ;
DNS Cloudflare en **DNS seul** ; **Terraform** avec état distant (S3 + verrou)
— le gabarit d'`ONTBibleWebapp/infra/`, sans recopier son état sur disque ;
`notion-proxy` ne bouge pas (son URL est dans l'app 1.0 publiée).

## 7. Phases

| # | Phase | Livre | Qui |
|---|---|---|---|
| 0 | **Spécification du format** (§ 1, les « à trancher ») | un document + des fichiers d'exemple ouverts dans Obsidian | Pinkha |
| 1 | **Rust** : écriture/lecture sans perte, `MarkdownVaultStore`, SQLite en index | l'invariant tenu sur toute la bibliothèque de test | Pinkha |
| 2 | **Vault iCloud** : coordination, fantômes, conflits, `.trash/` et la corbeille du système (`trashItem` derrière le FFI, test instrumenté de « Supprimés récemment ») | l'app tourne sur des fichiers | Pinkha |
| 3 | **Migration** de la bibliothèque existante | les sept ans d'écrits, en fichiers | Pinkha |
| 4 | **Claude en local** (Code : rien ; Desktop : MCP stdio) — **fait** (#486, § 5) | Claude lit Pinkha | Pinkha |
| 5 | **Publication** (jeton de capacité, sans compte) | une feuille → une page web | Pinkha Manager (infra), Pinkha (app) |
| 6 | **Comptes + miroir + MCP pour claude.ai** | Claude web et mobile lisent Pinkha | Pinkha Manager |

## 8. Décisions qui restent à Gloire

1. **L'ordre des phases** (proposé ci-dessus ; il ne l'a pas encore tranché).
2. ~~Où vit le vault~~ — **décidé** : un dossier choisi, le dossier de Pinkha
   par défaut (§ 1).
3. Les points « à trancher » du § 1, présentés avec des exemples à la fin de
   la phase 0 — surtout : **couleurs** (6 d'Obsidian ou 9 de Pinkha en HTML),
   **icône des encadrés**, **wikiliens ou liens Markdown**.
4. ~~Phases 5–6 : compte AWS, domaine des pages, budget~~ — **décidé** : compte
   partagé avec ONT (`project=pinkha`), `pages.pinkha.app`, alerte à 5 €/mois,
   CloudFront flat-rate Free. Reste : les droits IAM, avant tout `apply`.
5. **Phase 6, vie privée** : accepter (ou non) le **miroir** de la bibliothèque
   sur un serveur pour que claude.ai puisse la lire — optionnel, explicite,
   effaçable d'un geste.
