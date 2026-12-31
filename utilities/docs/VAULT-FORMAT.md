# Format du vault Pinkha — spécification (phase 0)

> Phase 0 du plan `PINKHA-CLOUD.md` (#409), issue #412. Écrit le 2026-12-16.
> Aucun code : ce document fixe **l'encodage exact** de chaque champ et de
> chaque bloc, avant que la phase 1 écrive le lecteur et l'écrivain Rust.
>
> Sources lues le même jour : l'aide d'Obsidian (Syntaxe, Liens, Propriétés,
> Encadrés, Intégrations, Pièces jointes, Formats acceptés, Bases, Syntaxe des
> Bases, Vues des Bases) et le modèle Rust de Pinkha (`src/domain/leaf.rs`,
> `src/domain/book/`, `src/domain/shelf.rs`, `src/domain/verse.rs`,
> `crates/chaqaq/src/document.rs`). Les exemples vivent dans
> `utilities/docs/vault-samples/`, un vault qui s'ouvre dans Obsidian.
>
> Ce qui n'est **pas** dans la doc d'Obsidian est marqué **« non documenté »**,
> et repris dans la checklist du § 14.

## Sommaire

0. Vocabulaire
1. Les invariants
2. L'arborescence du vault
3. Les noms de fichiers
4. Le frontmatter d'une feuille
5. Identité et liens
6. Les blocs
7. Le texte riche
8. Les identifiants de bloc
9. Les livres
10. Les points ouverts — options et recommandations
11. Ce que la phase 1 change dans le modèle
12. Les normalisations faites une fois, à la migration
13. Les fichiers d'exemple
14. Checklist de vérification dans Obsidian 1.15.1
15–20. Résultats, décisions, phases 1–2
21. Phase 3 — la migration
22. L'ordre de l'onglet Livres
23. Livre suivant, livre précédent
24. Tout Markdown, modifiable — l'audit et la cible
25. Les extras d'Obsidian

---

## 0. Vocabulaire

| Mot | Ce qu'il désigne ici |
|---|---|
| **vault** | le dossier racine qui contient toutes les feuilles (mot d'Obsidian, « coffre ») |
| **frontmatter** | le bloc YAML entre deux lignes `---` en tête d'un `.md` ; Obsidian l'appelle **Propriétés** |
| **wikilien** | un lien `[[Nom]]` ; Obsidian le résout par nom de fichier |
| **référence de bloc** | un suffixe `^abc123` qui donne un nom à un bloc, visé par `[[Note#^abc123]]` |
| **bloc brut** | un bloc que Pinkha ne sait pas interpréter : il garde son texte Markdown d'origine, octet pour octet, et le rend en texte |
| **marqueur Pinkha** | un commentaire HTML `<!-- pinkha:… -->` ; invisible dans Obsidian (mode lecture), sur GitHub, partout où le Markdown est rendu |
| **index** | la base SQLite, devenue jetable : elle se reconstruit en relisant le vault |
| **`≅`** | « équivalent » : l'égalité du § 1.1, plus large que l'égalité octet par octet |

---

## 1. Les invariants

### 1.1 `parse(write(f)) ≅ f` — l'aller-retour du modèle

Pour toute bibliothèque `f` (feuilles, étagères, livres) du **domaine** de
Pinkha, écrire le vault puis le relire rend une bibliothèque équivalente.

`≅` est l'égalité **après** les normalisations ci-dessous, et **seulement**
celles-ci. Chacune est une classe d'équivalence voulue, pas une perte
tolérée : elle réunit deux valeurs que Pinkha affiche de la même façon.

| # | Normalisation | Pourquoi elle est sûre |
|---|---|---|
| N1 | **Identifiants de bloc** : seuls ceux des blocs *référencés* (§ 8) sont comparés | un bloc non référencé n'est visé par rien |
| N2 | **Texte riche** : on fusionne deux segments voisins qui portent le même ensemble de styles ; on retire les segments vides ; l'ordre des styles d'un segment ne compte pas, ni leurs doublons | `[a](B) + [b](B)` et `[ab](B)` s'affichent pareil |
| N3 | **Styles sur les blancs de bord** : un espace en tête ou en queue d'un segment perd gras, italique et barré | Markdown interdit `** x**` ; ces styles ne se voient pas sur un espace |
| N4 | **Couleurs** : comparées par **nom canonique** (`rouge` ≡ `red`, `menthe` ≡ `cyan`…, § 7.2) | `uiColorFromName` les rend identiques aujourd'hui |
| N5 | **Absent ≡ vide** : `None` ≡ `Some("")` pour `icon`, `cover`, `accent_color`, `theme`, `text_direction`, `notion_id` ; `Quote { icon: Some("") }` ≡ `icon: None` | l'app traite déjà le vide comme l'absence |
| N6 | **Date de publication** : `published_at == ""` ≡ `published_at == created` | « vide » veut déjà dire « suit `created_at` » |
| N7 | **Cellule vide** : `PropertyValue::Empty` ≡ clé absente ≡ `Text("")`, `Url("")`, `Date("")`, `Selection(None)`, `SelectionMultiple([])`, `Relation([])` | les vues les affichent toutes vides ; `Checkbox(false)` n'est **pas** vide |
| N8 | **Ordre** : les feuilles, les étagères et les lignes d'un livre sont des **ensembles** (indexés par `id`) ; l'ordre visible vient de `manual_order`, des tris et de `created` | un dossier n'a pas d'ordre |
| N9 | **Horodatages techniques** : `updated_at` n'est pas comparé (c'est la date de modification du fichier) | l'écrire dans le fichier ferait une écriture de plus à chaque frappe |
| N10 | **Fins de ligne** : `\r\n` et `\r` dans un texte deviennent `\n` | le domaine ne contient pas `\r` (voir ci-dessous) |
| N11 | **Dates-heures** comparées comme **instants à la seconde** : `+00:00` ≡ `Z`, les fractions de seconde ignorées | `Utc::now().to_rfc3339()` écrit des microsecondes qu'aucun écran ne montre ; le fichier garde la forme courte |
| N12 | **Saut de ligne dans du code en ligne** : il sort du style ; `a⏎b` en code ≡ deux segments de code séparés d'un saut | un *code span* ne tient pas de saut : Markdown le lit comme une espace |
| N13 | **Une source brute vaut sa lecture** : un bloc `Raw` ≡ le bloc que son Markdown donne aujourd'hui | une bibliothèque peut garder brut ce qu'une version récente sait lire ; le fichier, relu, donne le vrai bloc |
| N14 | **Début de liste** : `list_start: 1` sur le premier élément d'une liste ≡ absent ; un début sur un bloc non numéroté ne compte pas | une liste commence à 1 toute seule |
| N15 | **Titre sans lien ni image** : ne compte pas | rien ne le montrerait |
| N16 | **Adresse nue** : `https://…`, `www.…` ou `a@b.org` dans un texte ≡ un lien vers elle-même | GFM en fait un lien, sans rien autour |
| N17 | **`\#mot`** ≡ `#mot` quand le mot fait un tag | un tag est du texte (§ 25.2), et Pinkha a longtemps échappé ceux qu'on y tapait |
| N18 | **`[!note] 💡`** est l'encadré à icône de Pinkha ; un encadré `note` *titré* 💡 s'écrit `[!NOTE] 💡` ; la casse d'un type ne compte pas | les deux ont la même écriture |
| N19 | deux **formules** qui se touchent n'en font qu'une, un blanc entre les deux ; dans une cellule, `\|` s'écrit `\Vert` ; dans le nom d'un lien, un crochet seul, `<` et l'accent grave s'écrivent `\lbrack`, `\rbrack`, `\lt`, `\lq` ; `$$x$$` au milieu d'un texte est `$x$` | `$a$$b$` ne se relit pas, et la barre, le crochet et le `<` appartiennent d'abord à Markdown (§ 25.4) |
| N20 | un **commentaire** ne contient pas `%%` : il s'y écrit `% %` ; dans un texte il tient sur une ligne et perd tout autre style ; dans une cellule, `\|` y devient `\ |` | rien ne s'échappe dans `%%…%%` (§ 25.6) |
| N21 | deux **notes** ou deux **commentaires** qui se touchent n'en font qu'un, séparés par « ; » ou une espace | dans le modèle, deux segments de même style qui se touchent n'en font qu'un (§ 25.7) |

**Le domaine** (ce que le générateur du *property testing* produit) exclut :
`\r`, les caractères de contrôle autres que `\n` et `\t`, `NaN` et l'infini
dans un `Number`, les noms de couleur hors palette, un niveau de titre hors
1–6. Le reste — emoji, RTL, hébreu, `*`, `[`, `|`, `#` en début de texte, `---`
seul sur une ligne, `]]` dans un lien — est **dans** le domaine : l'écrivain
doit l'échapper (§ 7.4).

### 1.2 `write(parse(s)) = s` — l'aller-retour du fichier

Pour un fichier `s` que Pinkha **n'a pas modifié**, relire puis réécrire rend
le même fichier, **octet pour octet**.

Le moyen : à la lecture, chaque bloc garde **sa source** (l'extrait exact du
fichier). À l'écriture, un bloc inchangé ressort par sa source ; seul un bloc
modifié est réencodé. Le frontmatter suit la même règle, clé par clé.

C'est ce qui rend la cohabitation avec Obsidian possible : une note écrite
dans Obsidian, ouverte puis modifiée d'un mot dans Pinkha, ne voit changer
**que** le paragraphe touché — ni ses tableaux, ni ses `#tags`, ni ses
guillemets YAML.

### 1.3 Lire n'écrit jamais

Ouvrir, indexer, réindexer, rendre une feuille : **aucune écriture**. Pinkha
écrit un fichier seulement quand l'utilisateur change quelque chose **dans ce
fichier**. Ouvrir un vault Obsidian de 3 000 notes ne réécrit rien.

---

## 2. L'arborescence du vault

```
<vault>/
├── Journal.md                     une feuille volante (loose leaf) à la racine
├── Recettes/                      une ÉTAGÈRE = un dossier
│   ├── .pinkha.yaml               ses métadonnées (id, icône, ordre)
│   ├── Pain.md                    une feuille de l'étagère
│   └── Pain/                      les SOUS-PAGES de Pain.md
│       └── Levain.md
├── Lectures/                      un LIVRE = un dossier + un .base
│   ├── Lectures.base              schéma, vues, données Pinkha du livre
│   ├── Dune.md                    une ligne = une feuille reliée (bound leaf)
│   └── Les Dépossédés.md
├── _assets/                       PIÈCES JOINTES : images, couvertures
│   └── 3202ea4c-….png
├── .trash/                        le COMPOST, partagé avec la corbeille d'Obsidian (§ 2.5)
│   └── Recettes/Ancienne recette.md
├── _sync/                         le MIROIR entre appareils (§ 2.8)
│   └── <appareil>.json
├── .pinkha/                       caches de Pinkha, reconstructibles
│   └── passages/…json
└── .obsidian/                     à Obsidian — jamais lu, jamais écrit
```

### 2.1 Étagères (Shelf)

- **Une étagère = un dossier.** Son nom est le nom du dossier.
- `parent_id` = le dossier parent (une étagère dans une étagère = un dossier
  dans un dossier).
- Le reste vit dans **`<dossier>/.pinkha.yaml`**, un fichier caché qui
  **voyage avec le dossier** quand on le déplace dans Fichiers ou Obsidian :

```yaml
kind: shelf
id: 9cf40adb-cfe5-4883-b832-0b02d97529e6
icon: "🍞"
order: 2
created: 2026-03-04T09:12:00Z
name: "Recettes: hiver"   # seulement si le nom contient un caractère interdit (§ 3)
```

- Un dossier **sans** `.pinkha.yaml` (fait dans Obsidian ou Fichiers) est une
  étagère quand même ; il reçoit son `.pinkha.yaml` à la **première écriture**
  de Pinkha qui le concerne (§ 1.3). D'ici là son identifiant est provisoire
  (§ 5.2).
- `updated_at` : date de modification du dossier, non stockée (N9).

### 2.2 Sous-pages (`parent_leaf_id`)

- Les sous-pages de `X.md` vivent dans le dossier **`X/`** placé **à côté**
  de `X.md`. Une sous-page de sous-page : `X/Y.md` + `X/Y/Z.md`.
- **Règle de lecture** : un dossier `X/` qui a un frère `X.md` est le dossier
  des sous-pages de `X.md` ; tout autre dossier est une étagère (ou un livre,
  § 9). La comparaison des noms suit le § 3.4 (casse et normalisation
  ignorées).
- **Collision** : une étagère et une feuille de même nom au même niveau
  (`Projets/` et `Projets.md`). L'écrivain ne la produit jamais : c'est
  l'étagère qui prend le suffixe (`Projets 2/`, son vrai nom dans
  `.pinkha.yaml`). À la lecture d'un vault fait ailleurs, la règle ci-dessus
  tranche : `Projets/` devient le dossier de sous-pages de `Projets.md`.
- Le bloc `Leaf { id }` qui place la sous-page dans la page parente est un
  wikilien seul sur sa ligne (§ 6).
- **Déplacée hors de son dossier** (dans Obsidian) : la feuille perd son
  parent ; le bloc `Leaf` du parent reste un lien vers elle. Pinkha ne
  « répare » rien.

### 2.3 Livres (Book)

Un dossier qui contient **un** fichier `.base` portant une clé `pinkha:` (ou
un `.pinkha.yaml` de `kind: book`, selon l'option retenue au **O8**). Détail
au § 9.

### 2.4 Pièces jointes

- **Un seul dossier, `_assets/`, à la racine du vault.** Images des blocs et
  couvertures, **à plat**, nommées `<uuid>.<ext>` comme aujourd'hui.
- Pourquoi la racine et un nom à tiret bas : il trie en tête dans Fichiers et
  dans Obsidian, ne ressemble à aucune étagère, et Obsidian sait l'adopter
  (réglage « Default location for new attachments » → « In the folder
  specified below » → `_assets`). Pinkha **ne règle pas** Obsidian à la place
  de l'utilisateur (`.obsidian/` est intouchable) ; l'app le lui suggère.
- Une image collée dans Obsidian peut atterrir ailleurs : Pinkha la lit **où
  qu'elle soit** (le lien la désigne) et ne la déplace pas.
- **Format** : Obsidian n'accepte pas le **HEIC** (formats d'image listés :
  AVIF, BMP, GIF, JPEG, PNG, SVG, WebP). Voir **O6**.

### 2.5 Compost (`.trash/`, partagé avec Obsidian)

> Décision de Gloire du 2026-12-16 : le Compost **est** le dossier `.trash/`
> d'Obsidian (Réglages → Fichiers et liens → Fichiers supprimés → « Déplacer
> vers la corbeille d'Obsidian »). Il s'appelait `.compost/` jusque-là ; rien
> n'a été livré avec ce nom, seuls les exemples et les tests ont été renommés.
> Détail au § 20.6.

- **Jeter, c'est déplacer** vers `.trash/`, **en reproduisant le chemin
  d'origine** : `Recettes/Pain.md` → `.trash/Recettes/Pain.md`. Le dossier
  de sous-pages suit sa page.
- Obsidian, d'après ce qu'on en sait, y range ses fichiers **à plat**, sans
  le chemin d'origine — **non vérifié**. Pinkha lit donc **tout** ce qui est
  dans `.trash/`, quelle qu'en soit la disposition.
- La feuille reçoit `pinkha_deleted: <date-heure>` dans son frontmatter (la
  seule écriture que fait le geste).
- **Restaurer** = le déplacement inverse ; si la place est prise, suffixe
  (§ 3.3). Le frontmatter perd `pinkha_deleted`.
- **Vider le compost** (ou purger un élément) **déplace vers la corbeille du
  système** — la Corbeille du Finder, ou « Supprimés récemment » d'iCloud
  Drive. Pinkha ne supprime **jamais** lui-même un fichier de
  l'utilisateur, même à la purge. Si le système refuse, l'élément reste dans
  `.trash/` et la purge échoue avec une erreur que l'app montre (décision du
  2026-12-16, § 20.6). Les fichiers qu'Obsidian a mis dans `.trash/` se
  vident de la même façon.
- Une **ligne de livre** supprimée (`Entry.deleted_at`) : sa feuille va dans
  `.trash/<Livre>/`.
- Un **livre** ou une **étagère** jetés : le dossier entier.
- **⚠️ Changement de comportement à décider (O13)** : aujourd'hui, composter
  une étagère **ne** composte **pas** ses feuilles — elles remontent à la
  racine de la Library (cf. « Root-ness », `CLAUDE.md`). Déplacer le dossier
  emporte les feuilles avec lui. Voir O13.
- Le point initial cache `.trash/` dans Fichiers et dans Obsidian. C'est
  voulu. Ce qu'Obsidian y jette apparaît dans le Compost de Pinkha, et
  inversement.

### 2.6 `.pinkha/` — caches

> **Phase 2 (R5)** : dans l'app, ces caches vivent hors du vault, dans le
> dossier de caches de l'app (S7). Le vault n'a plus de `.pinkha/` ; s'il en
> a un (écrit par une version antérieure), il est ignoré comme avant.

Ce que Pinkha peut **refabriquer** sans perte : aujourd'hui, les passages de
versets mis en cache (O4). Rien d'autre n'y entre. Le supprimer ne perd rien
sauf la lecture hors ligne d'un verset jusqu'au prochain réseau.

### 2.7 Cohabitation avec Obsidian

| Règle | Détail |
|---|---|
| `.obsidian/` | jamais lu, jamais écrit, jamais indexé |
| `.trash/` | **le Compost**, partagé avec Obsidian : lu (quelle que soit sa disposition), jamais vivant, jamais dans la recherche |
| `.pinkha/` | non indexé |
| `_sync/` (à la racine) | non indexé : ce n'est pas une étagère (§ 2.8) |
| tout autre chemin commençant par `.` | ignoré |
| une note sans `id` | identifiant **provisoire** (§ 5.2) ; l'`id` s'écrit à la **première écriture** de Pinkha dans ce fichier, jamais à la lecture |
| syntaxe inconnue | bloc brut, réécrit à l'identique (§ 6.8) |
| clés de frontmatter inconnues | gardées telles quelles, dans leur ordre |
| `.canvas`, `.pdf`, autres fichiers | ignorés (pas des feuilles), jamais déplacés |
| un `.base` sans clé `pinkha:` | une base d'Obsidian : ignorée, jamais réécrite |

### 2.8 `_sync/` — le miroir entre appareils

> Décision de Gloire du 2026-12-31 : l'app du Mac est **un miroir de l'app
> iOS**. Desk, position de lecture, tris, réglages, couleur d'accent, bande
> Recent suivent d'un appareil à l'autre.

- **Un fichier par appareil**, `<uuid de l'appareil>.json`, écrit par lui
  seul : iCloud n'a jamais deux versions d'un même fichier à départager.
  Écrit seulement quand son contenu change.
- Des **valeurs nommées** (`desk`, `place:<carte>:<feuille>`,
  `preference:<clé UserDefaults>`), chacune datée. Par nom, **le dernier
  changement gagne** (`domain/mirror.rs`).
- **L'iPhone est la référence.** À la première rencontre, le Mac prend tout
  ce qu'il a, oublie ce que l'iPhone n'a jamais réglé (retour à la valeur par
  défaut), et garde son ancien Desk dans `<uuid>.set-aside.json`. L'iPhone
  n'accepte rien d'un appareil qui ne l'a pas encore lu.
- Ce qui voyage : les clés `pinkha.settings.`, `leaves.`, `pinned.`,
  `shelves.`, `books.`, les emojis récents, le papier des PDF, la bande
  Recent. Ce qui reste : l'emplacement de la bibliothèque et `pinkha.mac.*`
  (largeur de la liste).
- Visible, et non caché : iCloud ne signale rien des fichiers cachés.

---

## 3. Les noms de fichiers

Le nom d'un fichier se **dérive** du titre ; le titre exact est gardé selon
l'option retenue au **O7**.

### 3.1 Caractères remplacés

| Caractère | Pourquoi | Remplacé par |
|---|---|---|
| `/` | séparateur de chemin | `-` |
| `\` | séparateur Windows (Obsidian y tourne) | `-` |
| `:` | Finder l'affiche comme `/` ; interdit sous Windows | `-` |
| `* ? " < > \|` | interdits sous Windows | `-` (et `"` → `'`) |
| `[ ]` | casseraient `[[…]]` | `(` `)` |
| `#` | coupe le wikilien (`[[Note#Titre]]`) | `-` |
| `^` | coupe le wikilien (`[[Note#^bloc]]`) | `-` |
| contrôles `U+0000–U+001F`, `U+007F` | invisibles, interdits par endroits | supprimés |

Puis : les tirets consécutifs créés par ces remplacements se fusionnent en un
seul ; les blancs de tête et de queue sont retirés.

### 3.2 Formes interdites

| Cas | Règle |
|---|---|
| nom vide (titre vide ou fait de caractères retirés) | `Sans titre` |
| commence par `.` | précédé de `_` (sinon le fichier serait caché) |
| finit par `.` ou par un blanc | retirés (Windows) |
| plus de **200 octets** UTF-8 avant `.md` | tronqué à la frontière de caractère (APFS : 255 octets par composant ; on garde la place du suffixe ` 99` et de `.md`) |
| noms réservés Windows (`CON`, `PRN`, `AUX`, `NUL`, `COM1`…`LPT9`) | suffixe `_` |

### 3.3 Titres en double

Deux feuilles de même titre **dans le même dossier** : la seconde reçoit le
suffixe ` 2`, puis ` 3`… (`Note.md`, `Note 2.md`) — la convention d'Obsidian.
Le suffixe ne fait pas partie du titre (O7). Deux dossiers différents peuvent
avoir chacun leur `Note.md`.

### 3.4 Casse et normalisation Unicode

iCloud relie des volumes **insensibles à la casse** (macOS), et Obsidian
résout les liens sans tenir compte de la casse. Donc :

- deux noms sont **en collision** s'ils sont égaux après **NFC** puis
  **repliement de casse Unicode** (`Été.md` ≡ `été.md`, et `Été` précomposé, NFC ≡ `E` + accent combinant, NFD) ;
- l'écrivain écrit les noms en **NFC** ;
- un renommage qui ne change que la casse (`note` → `Note`) passe par un nom
  temporaire (`Note.md` → `.pinkha-rename-<uuid>` → `Note.md`), sinon le
  système le prend pour un non-changement.

### 3.5 Renommer

Changer le titre renomme le fichier (et le dossier de sous-pages, s'il
existe), puis **réécrit les liens** qui le visent (§ 5.4). Pendant la frappe,
le renommage attend la fin de l'édition du titre (phase 2) : un renommage par
lettre ferait autant de transferts iCloud.

---

## 4. Le frontmatter d'une feuille

### 4.1 Les clés

Ordre d'écriture fixe : celui du tableau. Une clé n'est écrite que si sa
colonne « Écrite quand » le dit ; **absente = la valeur par défaut**.

| Champ de `Leaf` | Clé | Type Obsidian | Écrite quand | Exemple |
|---|---|---|---|---|
| `id` | `id` | texte | **toujours** (dès la première écriture) | `id: 01859c1b-7f0f-4025-af35-b6ef2e213f06` |
| `title` | `title` | texte | selon **O7** | `title: "Le **grand** jour"` |
| `icon` | `icon` | texte | non vide | `icon: "📕"` · `icon: "sf:book.closed.fill"` · `icon: "[[_assets/<uuid>.png]]"` |
| `cover` | `cover` | texte | non vide | `cover: "cover.aurora"` (préréglage) · `cover: "[[_assets/<uuid>.jpg]]"` (fichier) · `cover: "https://…"` |
| `created_at` (la date de création du store) | `created` | date-heure | toujours | `created: 2026-12-16T09:30:00Z` |
| `published_at` | `published` | date-heure | non vide **et** ≠ `created` (N6) | `published: 2025-01-01T00:00:00Z` |
| `pinned_at` | `pinkha_pinned` | date-heure | épinglée | `pinkha_pinned: 2026-12-01T18:00:00Z` |
| `manual_order` | `pinkha_order` | nombre | `Some` | `pinkha_order: 3` |
| `locked` | `pinkha_locked` | case | `true` | `pinkha_locked: true` |
| `theme` | `pinkha_theme` | texte | `Some` | `pinkha_theme: tranquille` |
| `accent_color` | `pinkha_accent` | texte | `Some` | `pinkha_accent: purple` |
| `text_direction` | `pinkha_direction` | texte | `Some` | `pinkha_direction: rtl` |
| `notion_id` | `pinkha_notion_id` | texte | `Some` | `pinkha_notion_id: 1a2b…` |
| `reader_settings` | `pinkha_reader_*` (12 clés, § 4.2) | nombre / case / texte | `Some` | — |
| *(compost)* | `pinkha_deleted` | date-heure | dans `.trash/` | — |
| `shelf_id` | — | — | **le dossier** | — |
| `parent_leaf_id` | — | — | **le dossier** (§ 2.2) | — |
| `blocks` | — | — | **le corps** du fichier | — |
| *(livre)* valeurs des colonnes | **nom de la colonne** | selon le type (§ 9.3) | — | `Statut: Lu` |

**Pourquoi `id`, `title`, `icon`, `cover`, `created`, `published` sans
préfixe** : ce sont des notions universelles, que d'autres outils lisent déjà
(`cover` est une propriété d'Obsidian Publish ; `created` une convention
répandue). **Pourquoi `pinkha_` pour le reste** : ces clés ne veulent rien
dire hors de Pinkha, et le préfixe les empêche d'entrer en collision avec une
colonne de livre (§ 9.6).

> Remplacé par le § 16 (heure murale + `pinkha_created`), ordre exact des
> clés au § 19.2.

**Dates-heures** : RFC 3339 en **UTC** (`Z`), à la seconde (N11). La doc d'Obsidian montre `2020-08-21T10:30:00` (sans fuseau) ; qu'il
reconnaisse le `Z` comme date-heure est **non documenté** → checklist.

### 4.2 Les réglages de lecture (`ReaderSettings`)

Pas d'imbrication dans les propriétés d'Obsidian : le bloc s'aplatit. Quand
`reader_settings` est `Some`, **les 12 clés sont écrites**, même à leur
valeur par défaut — sinon `Some(défaut)` et `None` se confondraient.

| Champ | Clé | Type | Défaut |
|---|---|---|---|
| `font_scale` (f32) | `pinkha_reader_font_scale` | nombre | 1 |
| `font_family` | `pinkha_reader_font_family` | texte | *(absente = `None`)* |
| `bold` | `pinkha_reader_bold` | case | false |
| `line_spacing` | `pinkha_reader_line_spacing` | nombre | 1.4 |
| `paragraph_spacing` | `pinkha_reader_paragraph_spacing` | nombre | 0.6 |
| `letter_spacing` | `pinkha_reader_letter_spacing` | nombre | 0 |
| `word_spacing` | `pinkha_reader_word_spacing` | nombre | 0 |
| `margin_scale` | `pinkha_reader_margin_scale` | nombre | 0 |
| `justify` | `pinkha_reader_justify` | case | false |
| `theme_dark_variant` | `pinkha_reader_dark_variant` | case | false |
| `theme_appearance` | `pinkha_reader_appearance` | texte | `settings` |
| `custom_layout_enabled` | `pinkha_reader_custom_layout` | case | false |

Nombres : la **plus courte écriture décimale qui relit la même valeur** (ce
que fait l'affichage `{}` de Rust pour `f32`/`f64`) — `1.4`, jamais
`1.399999976158142`. `font_family` est la seule clé facultative du groupe
(`None` = clé absente) ; elle ne sert pas à détecter le groupe.

### 4.3 Règles YAML

- **À l'écriture, tout le frontmatter prend la forme normalisée
  d'Obsidian** (§ 18.1) — clés de Pinkha **et** valeurs de colonnes d'un
  livre (§ 9.3), par un seul émetteur (`vault/yaml.rs`). Une chaîne est
  **nue** sauf si la forme nue la changerait ; alors entre guillemets
  doubles, ou simples si elle contient `"` sans `'`. Elle est donc entre
  guillemets quand le schéma *core* de YAML 1.2 la lirait comme autre chose
  qu'un texte (`"true"`, `"12"`, `"1.5"`, `"null"`, `"~"`, `""`), quand elle
  commence par un indicateur (`"#tag"`, `"- x"`, `"[[Dune]]"`, `"@x"`), ou
  quand elle contient `: ` ou ` #`. Nus : `Lu`, `À lire`, `📚 Livres`,
  `2026-01-01` (même dans une colonne Texte : le schéma *core* n'a pas de
  type date), `yes`, `a:b`, `<<`. Sur plusieurs lignes : bloc littéral
  (`|-`). Nombres comme `String(nombre)` en JavaScript (`412`, `1.4`,
  `1e+21`), cases `true` / `false`. `id` nu (un UUID n'est jamais ambigu).
- **Pourquoi** : Obsidian réécrit **tout** le frontmatter dès qu'on modifie
  une propriété dans son interface. Lu dans son paquet (1.15.1,
  `obsidian.asar`, `app.js`) : la vue Propriétés (`MetadataEditor.save` →
  `serialize()` → `saveFrontmatter`) et l'API `processFrontMatter`
  reconstruisent le frontmatter entier par `stringifyYaml(propriétés)`, soit
  `stringify(o, null, {nullStr: "", lineWidth: 0, aliasDuplicateObjects:
  false})` du paquet npm `yaml` — **le même appel que pour un `.base`**
  (§ 18.1). Une autre forme reviendrait en bruit de guillemets sur chaque
  clé à chaque modification, transporté par iCloud, et casserait
  l'aller-retour octet pour octet des clés non touchées. L'émetteur est
  vérifié contre ce paquet (`yaml` 2.7.1, la version qu'Obsidian embarque
  à une mineure près) sur ~1 500 valeurs :
  `tests/fixtures/vault_book/obsidian/row-values.json`.
- La vue Propriétés passe le résultat par `.trim()` (`processFrontMatter`,
  non) : une **dernière** clé dont la valeur est un bloc `|+` (texte
  finissant par deux sauts de ligne ou plus) y perd ses sauts de ligne
  finaux. Cas limite, côté Obsidian.
- À la lecture : **tout YAML valide** est accepté (Obsidian réécrit le
  frontmatter à sa façon quand on modifie une propriété ; il accepte aussi un
  frontmatter JSON qu'il convertit). Une ligne écrite par Pinkha **avant** le
  2026-12-16 (chaînes toujours entre guillemets doubles, `Statut: "Lu"`) se
  lit à la même valeur ; tant que sa valeur ne change pas, elle garde son
  texte exact, guillemets compris (§ 1.2, § 19.2). Seule une clé dont la
  valeur change est réécrite, dans la forme nouvelle.
- Une clé inconnue (`tags`, `aliases`, une propriété de l'utilisateur) est
  **gardée**, à sa place, avec sa source exacte (§ 1.2).
- Une note **sans frontmatter** (écrite par Obsidian) n'en reçoit un qu'à la
  première écriture de Pinkha.
- Une **valeur imbriquée** (non supportée par Obsidian, mais possible à la
  main) : gardée telle quelle, ignorée par Pinkha.

---

## 5. Identité et liens

### 5.1 L'identifiant de feuille

Chaque feuille porte `id: <UUID v4>` dans son frontmatter. L'index tient
`id → chemin`. Un fichier renommé ou déplacé **hors de l'app** est retrouvé à
la réindexation par son `id`.

**Deux fichiers avec le même `id`** (une copie faite dans Fichiers) : le plus
ancien (`created`, puis chemin) garde l'`id` ; l'autre reçoit un identifiant
provisoire et un **nouvel `id` à sa première écriture**. L'app signale la
copie.

### 5.2 L'identifiant provisoire (fichier sans `id`)

`UUID v5(espace Pinkha, chemin relatif au vault au moment où l'index le
voit)`. Déterministe : deux réindexations du même fichier non déplacé donnent
le même identifiant.

**Règle : référencer, c'est écrire l'`id`.** Toute opération de Pinkha qui
**stocke** une référence à une feuille sans `id` (la relier à un livre, la
viser par un lien, l'épingler…) écrit d'abord l'`id` provisoire dans ce
fichier. Le seul cas où une identité se perd : un fichier jamais touché par
Pinkha, renommé ailleurs — rien ne le référençait.

### 5.3 Les liens vers une feuille

| Ce que Pinkha a | Ce qu'on écrit |
|---|---|
| lien `pinkha://leaf/<uuid>`, texte = titre de la cible | `[[Cible]]` |
| même lien, autre texte | `[[Cible\|texte]]` |
| texte qui contient `]]` ou `\|` | lien Markdown : `[texte](Chemin%20encod%C3%A9.md)` |
| cible introuvable (lien cassé) | `[texte](pinkha://leaf/<uuid>)` — lisible, et le lien survit |
| lien vers un **endroit** d'une feuille, `pinkha://leaf/<uuid>#<endroit>` | `[[Cible#Titre]]`, `[[Cible#^id\|texte]]` ; dans la feuille même, § 25.9 |
| lien externe `https://…` | `[texte](https://…)` |
| texte = l'URL, lien externe | `[https://…](https://…)` (pas `<https://…>`, réservé à O5) |

- **Chemin le plus court** : `[[Cible]]` si le nom est unique dans le vault
  (§ 3.4), sinon `[[Dossier/Cible]]` (chemin depuis la racine, barres
  obliques, sans `.md`) — le défaut d'Obsidian.
- **Résolution** : wikilien → chemin (règles d'Obsidian : nom, puis chemin) →
  `id` par l'index. Le modèle garde `pinkha://leaf/<uuid>` ; le fichier garde
  le nom.
- **Style sur un lien** : les styles **entourent** le lien (`**[[Cible]]**`).
  Un lien dont le texte mêle plusieurs styles devient plusieurs liens voisins
  vers la même cible ; N2 les refusionne.

### 5.4 Renommer réécrit les liens

Quand Pinkha renomme ou déplace une feuille, il réécrit chaque fichier qui la
vise (l'index connaît les rétroliens), comme Obsidian le fait de son côté.
Coût : une écriture par fichier qui pointe vers elle. Un renommage fait
**dans Obsidian** est réécrit par Obsidian ; Pinkha retrouve la feuille par
son `id`.

---

## 6. Les blocs

### 6.1 Règles de mise en page

- Le corps commence après le frontmatter et une ligne vide.
- **Le titre n'est pas répété en `# Titre`** dans le corps (Obsidian affiche
  le nom du fichier en titre). Un `# Heading` du corps est donc un **vrai**
  titre de niveau 1.
- Une **ligne vide** sépare deux blocs, **sauf** entre deux éléments de liste
  (puce, numéro, case) consécutifs de même profondeur — sinon Markdown
  couperait la liste en deux ou rattacherait le paragraphe suivant à
  l'élément.
- **Saut de ligne dans un bloc** (`\n`, Maj+Entrée) : un retour à la ligne
  simple. Obsidian l'affiche comme un saut (réglage « Strict line breaks »
  désactivé par défaut). Dans une citation ou un encadré, la ligne suivante
  reprend `> `. Dans un titre, où Markdown n'en admet pas : `<br>`.
- **Paragraphe vide** (un bloc `Text` sans texte, très courant) : une ligne
  `&nbsp;`. Markdown fusionne les lignes vides ; Obsidian documente `&nbsp;`
  pour garder un espace vertical.

### 6.2 Table des blocs

| `BlockContent` | Encodage | Note |
|---|---|---|
| `Text(runs)` | le texte riche (§ 7) | |
| `Heading { level 1–3 }` | `#`, `##`, `###` + texte | niveaux 4–6 : § 11 |
| `Quote { icon: None }` | `> texte` | |
| `Quote { icon: Some(i) }` (encadré) | **O3** | |
| `Divider` | `---` | toujours précédé d'une ligne vide (sinon `texte` + `---` serait un titre) |
| `Todo { done }` | `- [ ] texte` · `- [x] texte` | lecture : `[X]` = fait ; `- [/]`, `- [-]`… → `Block.task_mark` (§ 25.8) |
| `BulletedListItem` | `- texte` | lecture : `*` et `+` aussi |
| `NumberedListItem` | `1. texte`, `2. texte`… | l'écrivain numérote la série, et réécrit un élément recopié dont la place a changé ; le lecteur ignore les numéros |
| `Code { language, text }` | ` ```langage ` … ` ``` ` | clôture plus longue que la plus longue suite de `` ` `` du code ; langage vide = ` ``` ` seul ; les langages `pinkha-*` sont réservés |
| `Breadcrumb` | `<!-- pinkha:breadcrumb -->` | invisible ailleurs, et c'est juste : il ne montre que la position |
| `Book { id }` | `![[<Livre>.base]]` | Obsidian intègre la base (à vérifier) ; Pinkha la rend en livre |
| `Leaf { id }` (sous-page) | `[[Sous-page]]` **seul sur sa ligne** | voir 6.3 |
| `Embed { url }` | **O5** | |
| `Image { file, caption, width }` | **O6** | |
| `Pdf { file, page, height }` | `![[_assets/nom.pdf#page=3&height=400]]` | § 25.9 |
| `Video { file, width }` | `![[_assets/nom.mp4]]`, `![[_assets/nom.mp4\|480]]` | § 25.9 |
| `Verse { reference, passage }` | **O4** | |
| `Comment { text }` | `%%` … `%%`, chacun sur sa ligne | § 25.6 |
| *(inconnu)* | bloc brut | § 6.8 |

### 6.3 Sous-page contre paragraphe-lien

Un paragraphe peut ne contenir qu'un lien vers une sous-page ; le bloc
`Leaf` aussi. Pour ne pas les confondre :

- **bloc `Leaf`** : la ligne est **exactement** `[[Cible]]` (pas d'alias, rien
  d'autre), et `Cible` est une sous-page de cette feuille (§ 2.2) ;
- **paragraphe** qui ne contient que ce lien : l'écrivain met **toujours un
  alias**, `[[Cible|Cible]]`. Obsidian l'affiche pareil ; Pinkha relit un
  paragraphe.

Un `[[X]]` seul sur sa ligne vers une feuille qui **n'est pas** une
sous-page : un paragraphe.

### 6.4 Enfants (`Block.children`)

- **Sous un élément de liste ou une case** : liste imbriquée, **indentée
  d'une tabulation** par niveau (le défaut d'Obsidian, « Use tabs »). Un enfant
  non-liste sous un élément de liste (un paragraphe dans une puce) : indenté
  d'une tabulation aussi, c'est du Markdown standard.
- **Sous une citation ou un encadré** : les enfants suivent, dans la même
  citation, après une ligne `>` vide.
- **Sous un paragraphe, un titre, un code, une image…** : Markdown n'a pas
  d'imbrication. Voir **O12**.

### 6.5 Attributs de bloc (`color`, `background_color`, `text_direction`)

Markdown n'a pas d'attribut de bloc. Un **marqueur sur la ligne qui précède
le bloc** :

```markdown
<!-- pinkha:block color="red" background="yellow" dir="rtl" -->
Un paragraphe rouge sur fond jaune, de droite à gauche.
```

- Seuls les attributs non vides sont écrits ; pas d'attribut, pas de marqueur.
- Les couleurs suivent les noms canoniques (§ 7.2).
- Obsidian ne montre ni la couleur ni le fond du bloc ; il ne montre pas non
  plus le marqueur (commentaire HTML). Les **couleurs en ligne** (O1), elles,
  se voient.
- Le marqueur vise le bloc qui le suit immédiatement, enfants compris.
- **Exception, les éléments de liste et les cases** : une ligne de
  commentaire entre deux éléments couperait la liste ou s'accrocherait à
  l'élément précédent. Le marqueur va donc **en fin de ligne de l'élément**,
  avant un éventuel `^id` :
  `- un élément rouge <!-- pinkha:block color="red" --> ^k3x9qa`.

### 6.6 Marqueurs Pinkha — grammaire

```
marqueur   = "<!-- pinkha:" directive *( " " attribut ) " -->"
directive  = "block" | "breadcrumb" | "children" | "/children" | …
attribut   = nom "=\"" valeur "\""      ; valeur échappée : &quot; &amp;
```

Un marqueur inconnu (version future) est gardé tel quel.

### 6.7 Échappements de début de bloc

Un paragraphe dont le texte commencerait comme une autre syntaxe est échappé
par une barre oblique inverse : `\#`, `\>`, `\-`, `\+`, `\*`, `1\.`, `\---`,
`\<!--`, `\%%`, `\|`. Espaces de tête (Markdown en retire jusqu'à 3, et 4 font
un bloc de code) : le premier devient `&#32;`. Même chose pour un blanc en
fin de bloc (les éditeurs les rognent).

### 6.8 Les blocs bruts

Tout ce que Pinkha ne sait pas interpréter devient un bloc brut — sa source
est gardée et réécrite **octet pour octet** :

- blocs HTML, maths `$$`, commentaires `%% %%` en bloc ;
- intégrations `![[…]]` d'une cible ni image, ni note, ni `.base` ;
- cases à statut d'extension (`- [/]`).

Pinkha les rend en texte (police normale, sans interprétation). Ils
s'éditent comme du texte ; modifiés, ils restent bruts.

**En ligne**, la même idée : `#tag`, `[^1]`, `^[note]`, `$x$`, `%%…%%`,
`==surligné==` (s'il n'est pas l'option O1 retenue), HTML inconnu → un
segment **brut** qui garde sa source. Pinkha l'affiche tel quel et ne
l'échappe pas à la réécriture (sinon `#tag` deviendrait `\#tag` et Obsidian
perdrait le tag).

---

## 7. Le texte riche

### 7.1 Les styles (`InlineStyle`, crate `chaqaq`)

| Style | Écrit | Lu aussi |
|---|---|---|
| `Bold` | `**texte**` | `__texte__` (c'est du gras en CommonMark) |
| `Italic` | `*texte*` | `_texte_` |
| `Strikethrough` | `~~texte~~` | |
| `Underline` | **O2** | |
| `Color(nom)` | **O1** | |
| `Link(url)` | § 5.3 | |
| `Code` | `` `texte` `` ; clôture plus longue que la plus longue suite de `` ` `` du texte, une espace de chaque côté si le texte touche la clôture | `` ``texte`` `` |

⚠️ Le parseur actuel de `chaqaq` (`parse_inline`) lit `__x__` comme
**souligné** et `{couleur:texte}` comme couleur : c'est une syntaxe maison,
incompatible avec CommonMark. Le vault a besoin d'un **autre** lecteur en
ligne (phase 1) ; `parse_inline` reste pour ce qu'il sert aujourd'hui.

**Imbrication à l'écriture**, de l'extérieur vers l'intérieur : lien, couleur,
souligné, barré, gras, italique, code. Ordre arbitraire mais **fixe**, pour que la
même entrée donne toujours les mêmes octets.

### 7.2 Les couleurs — noms canoniques

La palette réelle compte **10** couleurs, pas 9 : le gris s'y ajoute. Et deux
jeux de noms coexistent dans les données : la barre d'outils du texte écrit
**en français** (`rouge`…, `RichTextEditorCoordinator+Menus.swift`), les
couleurs de bloc et d'accent **en anglais** (`PinkhaAccentPalette`).

| Canonique (écrit) | Aussi lu | Obsidian (variable CSS, O1-B) |
|---|---|---|
| `red` | `rouge` | `var(--color-red)` |
| `pink` | `rose` | `var(--color-pink)` |
| `orange` | — | `var(--color-orange)` |
| `yellow` | `jaune` | `var(--color-yellow)` |
| `green` | `vert` | `var(--color-green)` |
| `cyan` | `menthe`, `mint` | `var(--color-cyan)` |
| `blue` | `bleu` | `var(--color-blue)` |
| `purple` | `violet` | `var(--color-purple)` |
| `brown` | `marron` | `#a2845e` (pas de variable brune chez Obsidian) |
| `gray` | `gris` | `var(--text-muted)` |

L'écrivain écrit le nom **canonique anglais** ; N4 rend l'aller-retour exact.

### 7.3 Normalisation (rappel de N2–N3)

Avant d'écrire, l'écrivain fusionne les segments voisins de mêmes styles,
retire les vides, et sort les blancs de bord hors de `**`, `*`, `~~` (que
Markdown n'ouvre ni ne ferme contre un espace). Le souligné et la couleur,
eux, gardent leurs blancs (une balise HTML les accepte).

### 7.4 Échappements dans le texte

Une barre oblique inverse devant un caractère qui **ouvrirait** une syntaxe à
cet endroit — et seulement là, pour que le fichier reste lisible :

- `*`, `_`, `~`, `` ` ``, `[`, `]`, `<`, `>`, `|`, `#` (en début de mot),
  `\` ;
- `==` → `\=\=` (surlignage d'Obsidian) ; `%%` → `\%\%` (commentaire) ;
- `^` suivi de lettres en fin de ligne → `\^` (sinon une référence de bloc) ;
- `&` suivi de lettres et de `;` → `&amp;` (sinon une entité HTML).

Un segment **brut** (§ 6.8) n'est jamais échappé.

---

## 8. Les identifiants de bloc

### 8.1 Quels blocs sont « référencés »

Un bloc porte un `^id` dans le fichier **si et seulement si** :

1. un fichier du vault le vise (`[[Note#^id]]` ou `![[Note#^id]]`) ; **ou**
2. il portait déjà un `^id` à la lecture — Pinkha **ne retire jamais** un
   `^id` existant (un lien extérieur au vault, une extension, une autre app
   peuvent le viser) ; **ou**
3. Pinkha crée un lien profond vers lui (à venir).

Aujourd'hui l'app ne crée de lien que vers un **titre** (§ 25.9), jamais vers
un bloc : un vault écrit par Pinkha seul n'a donc **aucun** `^id`.

### 8.2 Génération

- **6 caractères `[a-z0-9]`** tirés au hasard (`^k3x9qa`) — la forme que
  semble produire Obsidian (**non documenté**, checklist R5) ; 36⁶ ≈ 2
  milliards de valeurs, unique **dans le fichier** (nouveau tirage en cas de
  collision).
- Un `^id` existant est gardé tel quel, quelle que soit sa forme dans
  `[A-Za-z0-9-]`.
- **Correspondance avec `Block.id`** (UUID) : `Block.id = UUID v5(id de la
  feuille, "^" + id court)`. Stable d'une lecture à l'autre, sans rien
  stocker de plus.
- **Blocs non référencés** : `Block.id = UUID v5(id de la feuille, chemin du
  bloc)`, où le chemin est la suite des positions (`2.0.1`). Stable tant que
  la structure ne bouge pas — de quoi garder un onglet ou un résultat de
  recherche entre deux réindexations ; c'est ce que N1 autorise à changer.

### 8.3 Placement (règles d'Obsidian)

| Bloc | Où va `^id` |
|---|---|
| paragraphe, titre | en fin de ligne, après un espace : `Texte ^k3x9qa` |
| élément de liste, case | en fin de ligne de l'élément |
| citation, encadré, code, bloc brut (tableau…) | sur **sa propre ligne**, après le bloc, entourée de lignes vides |

Obsidian **ne permet pas** de viser l'intérieur d'une citation, d'un encadré
ou d'un tableau. Un bloc enfant d'un encadré ne peut donc pas être référencé
seul : Pinkha référence l'**encadré entier** (limite assumée).

---

## 9. Les livres

### 9.1 Le dossier

```
Lectures/
├── Lectures.base        schéma + vues (+ données Pinkha selon O8)
├── Dune.md              une ligne
├── Les Dépossédés.md    une ligne
└── Dune/                les sous-pages de Dune.md (pas des lignes)
```

- **Les lignes** sont les `.md` **directement** dans le dossier. Pas ses
  sous-dossiers : le filtre du `.base` est donc `file.folder == "Lectures"`,
  **pas** `file.inFolder("Lectures")`, qui descendrait dans `Dune/`.
- **Une ligne = une feuille.** Dans le vault, `Entry.id` = `Leaf.id` (un seul
  `id` dans le frontmatter). Une ligne **sans** feuille (tableau pur)
  aujourd'hui devient, à la migration, une feuille au corps vide (§ 12).
- La colonne cachée `__pinkha_page__` (`PAGE_LINK_PROPERTY`) **disparaît** :
  la ligne *est* la page.
- `Entry.created_at` / `published_at` = `created` / `published` de la note.
- Titre, icône, couverture, description, `locked`, `published_at_source`,
  `created_at`, `notion_id` du livre : clé `pinkha:` du `.base` (O8-A) ou
  `.pinkha.yaml` (O8-B).

### 9.2 La colonne Titre

La colonne `Title` **est** le titre de la feuille : le nom du fichier (et
`title` selon O7). Dans le `.base`, elle s'appelle `file.name`, et son nom
affiché vient de `properties: file.name: displayName: <nom de la colonne>`.

### 9.3 Les valeurs — une propriété par colonne, **par nom**

| `PropertyType` | Type Obsidian | Exemple | Lecture d'une valeur écrite par Obsidian |
|---|---|---|---|
| `Title` | *(le nom du fichier)* | — | — |
| `Text` | texte | `Résumé: Un monde de sable` · `Résumé: "12"` | |
| `Number` | nombre | `Pages: 412` | texte numérique → nombre |
| `Selection(options)` | texte | `Statut: Lu` | une option inconnue est gardée (la liste d'options s'étend) |
| `SelectionMultiple(options)` | liste | `Genres:` + `  - SF` | un texte seul → liste d'un élément |
| `Date` | date ou date-heure | `Lu le: 2026-11-02` | écrit tel que stocké (date seule ou RFC 3339) |
| `Checkbox` | case | `Prêté: true` | |
| `Url` | texte | `Lien: https://…` | |
| `Relation { book_id }` | liste de wikiliens | `Auteur:` + `  - "[[Ursula K. Le Guin]]"` | **O10** |
| `Rollup { … }` | *(rien dans la note)* | — | **O11** |

Valeurs vides : N7, la clé n'est pas écrite. `Checkbox(false)` est écrit.
Guillemets : ceux d'Obsidian (§ 4.3) — un wikilien en a toujours (`[` en
tête), un texte qui se lirait comme un nombre aussi (`"12"`).

### 9.4 Le `.base`

Le squelette, en clés **documentées** par Obsidian :

```yaml
filters:
  and:
    - file.folder == "Lectures"
    - file.ext == "md"
formulas:
  pinkha_publication: 'if(note["Lu le"], note["Lu le"], note.created)'   # ManualThenCreated (§ 9.5)
properties:
  file.name:
    displayName: Titre
views:
  - type: table
    name: Tous
    order:
      - file.name
      - Auteur
      - Statut
      - Lu le
```

| Pinkha (`View`) | `.base` |
|---|---|
| `name` | `name` |
| `type_` : `List` / `Table` / `Gallery` | `type: list` / `table` / `cards` |
| `Kanban { group_by }` | `type: kanban` + `groupBy: { property: note.<Nom>, direction: ASC }` |
| `Calendar { property_id }` | **O9** |
| `filters` | `filters:` de la vue (ci-dessous) |
| `sorts` | **O8** |
| `date_grouping` | Pinkha seul : `pinkha_date_grouping` (selon O8) |
| `id` | `pinkha_id` (selon O8) |
| ordre des colonnes (`Book.properties`) | `order:` de chaque vue |

**Filtres** (`FilterCondition`) — les formes que Pinkha écrit et sait relire :

| Pinkha | Expression Bases |
|---|---|
| `Equal(Text/Selection "Lu")` | `note.Statut == "Lu"` |
| `Equal(Number 3)` | `note.Note == 3` |
| `Equal(Checkbox true)` | `note.Prêté == true` |
| `Contains("sable")` | `note.Résumé.contains("sable")` |
| `IsEmpty` | `note.Statut.isEmpty()` |
| `IsFilled` | `!note.Statut.isEmpty()` |

Un nom de colonne avec espace ou ponctuation s'écrit `note["Lu le"]`. Les
noms de fonctions (`contains`, `isEmpty`) sont à **vérifier** dans la
référence des fonctions de Bases (checklist). Une expression écrite dans
Obsidian que Pinkha ne reconnaît pas est gardée **brute** dans le `.base` et
affichée « filtre Obsidian » dans l'app, non modifiable.

**Attention au YAML** : une expression qui commence par `!` (une négation)
doit être **entre guillemets simples** (`'!note.Statut.isEmpty()'`), sinon
YAML y lit une étiquette de type.

### 9.4 bis La clé `pinkha:` (si O8-A)

Ce que le `.base` documenté ne sait pas porter. Les colonnes y sont
désignées par **nom** (le fichier reste lisible) ; le schéma fait le pont
avec les UUID du modèle.

```yaml
pinkha:
  id: a6bb40cb-…                  # Book.id
  title: "Mes **lectures**"       # seulement si le nom du dossier ne peut pas le porter (O7)
  icon: "📚"
  cover: "cover.forest"
  description: "Texte *riche*, en Markdown en ligne."
  locked: true                    # seulement si vrai
  created: 2026-01-10T08:00:00Z
  published_from: Lu le           # published_at_source, par nom de colonne
  notion_id: "…"
  order: 2                        # manual_order : l'ordre Manuel de l'onglet Livres (§ 22)
  next_book: d741d561-…           # next_book_id : le livre suivant, par id (§ 23)
  hides_properties_in_leaves: true  # seulement si vrai : les feuilles du livre ne montrent aucune propriété (#673)
  schema:                         # Book.properties, dans l'ordre des colonnes
    - id: 9cf40adb-…
      name: Statut
      type: selection             # title | text | number | selection | selection_multiple
      options: [À lire, En cours, Lu]   #   | date | checkbox | url | relation | rollup
      in_leaf: always             # always | never ; absent = quand la case est remplie (#673)
    - id: b16c2704-…
      name: Auteur
      type: relation
      book: d741d561-…            # Relation.book_id
    - id: cb2a0565-…
      name: Nombre d'auteurs
      type: rollup
      relation: Auteur            # relation_prop_id, par nom
      target: Nom                 # target_prop_id, par nom (dans le livre cible)
      aggregate: count            # count | sum | average | min | max
      formula: nombre_auteurs     # O11-B, si une formule existe
      renamed_from: Statut        # pendant un renommage seulement (§ 9.7)
```

Par vue, à côté des clés d'Obsidian :

```yaml
    pinkha_id: fb0ab416-…         # View.id
    pinkha_sort:                  # View.sorts, dans l'ordre de priorité (O8-A)
      - property: Lu le
        source: manual_then_created   # property | created | published | manual_then_created
        order: descending             # ascending | descending
    pinkha_date_grouping:         # View.date_grouping
      source: published           # created | published | <nom de colonne>
      granularity: year_month     # year | month | year_month | day
      ascending: false
    pinkha_view: calendar         # O9-A
    pinkha_date: Lu le            # O9-A : la colonne Date du calendrier
```

### 9.5 Les tris — tout se ramène à une propriété

| `SortSource` | Propriété triée |
|---|---|
| `Property` | `note.<Nom>` |
| `Created` | `note.created` (pas `file.ctime` : la date du fichier change avec une copie ou un transfert iCloud) |
| `Published` | `note.published`, à défaut `note.created` → formule `if(note.published, note.published, note.created)` |
| `ManualThenCreated` | formule `if(note.<Nom>, note.<Nom>, note.created)` |

Où s'écrit la liste des tris d'une vue : **O8**.

### 9.6 Noms de colonne réservés et types globaux

- Une colonne **ne peut pas** s'appeler `id`, `title`, `icon`, `cover`,
  `created`, `published`, `tags`, `aliases`, `cssclasses`, ni commencer par
  `pinkha_` (comparaison insensible à la casse). Pinkha refuse à la création
  et propose un autre nom ; la migration renomme les colonnes existantes en
  conflit (une colonne `created` devient `created (colonne)` ; `Créé le` ne
  change pas) et le signale.
- **Obsidian donne un type par nom, pour tout le vault.** Deux livres avec une
  colonne `Tags` l'une en sélection simple (texte), l'autre multiple (liste) :
  Obsidian les affichera avec un seul type. Pinkha **prévient** à la création
  d'une colonne dont le nom existe ailleurs avec un autre type.

### 9.7 Le coût d'un renommage de colonne

Les valeurs sont aujourd'hui indexées par **UUID** de colonne : renommer coûte
une écriture. Dans le vault, la clé **est** le nom. Renommer la colonne
`Statut` en `État` d'un livre de **N** lignes, c'est :

| Écriture | Nombre |
|---|---|
| chaque note du livre qui a une valeur (clé renommée dans son frontmatter) | jusqu'à **N** |
| le `.base` (schéma, `order`, filtres, formules) | 1 |
| les `.base` d'**autres** livres dont un rollup vise cette colonne | 0 à quelques-uns |

- **N transferts iCloud**, et autant de risques de conflit si un autre
  appareil modifie une ligne pendant ce temps (§ 3 du plan : `NSFileVersion`).
- **Non atomique** : une coupure au milieu laisse des notes à l'ancien nom.
  Parade — le `.base` est écrit **d'abord** avec `renamed_from: Statut` sur la
  colonne ; à la réindexation, toute note qui porte encore `Statut` est
  renommée ; `renamed_from` s'efface quand plus aucune note ne la porte.
- **Renommée dans Obsidian** (qui réécrit lui-même les notes — comportement
  non vérifié dans l'aide lue) : Pinkha voit une colonne du schéma disparaître
  de toutes les lignes et une clé inconnue apparaître sur les mêmes lignes. Il
  **propose** de les relier (« `Statut` est-elle devenue `État` ? ») plutôt
  que de deviner ; d'ici là, la nouvelle clé est gardée comme clé inconnue.

Un renommage de **livre** (dossier) : le `.base` (son filtre de dossier) +
les liens qui passaient par un chemin (rares : le chemin le plus court suffit
d'habitude).

### 9.8 Feuilles reliées : contraintes du format

- **Une feuille n'est que dans un livre** (un fichier n'est que dans un
  dossier). Aujourd'hui plusieurs `Entry` peuvent viser la même feuille ; la
  migration le signale (§ 12).
- Une feuille reliée n'est **pas** dans une étagère (son dossier est le
  livre). La migration retire `shelf_id` aux feuilles reliées et le signale.
- Un livre n'a pas d'étagère dans le modèle actuel ; dans le vault, son
  dossier peut être n'importe où. Pinkha crée les nouveaux livres **à la
  racine**.

---

## 10. Les points ouverts — options et recommandations

### Résumé

| # | Point | Recommandation |
|---|---|---|
| O1 | Couleur du texte | **B** — `<span style="color: var(--color-red)">`, repli **C** si Obsidian retire `style` |
| O2 | Souligné | **A** — `<u>texte</u>` |
| O3 | Icône d'encadré | **A** — `> [!note] 💡` (l'icône en titre) |
| O4 | Bloc verset | **B** — encadré `> [!verse]` + lien vers le site |
| O5 | Embed (carte de lien) | **A** — `<https://…>` seul sur sa ligne ; interne : `![[Feuille]]` |
| O6 | Image : largeur, légende, HEIC | **A** — `![[_assets/x.png\|240]]` + légende sur la ligne suivante ; JPEG au lieu de HEIC |
| O7 | Source du titre | **C** — le nom du fichier, et `title` seulement s'il ne peut pas le porter |
| O8 | Tris des vues et données Pinkha du livre | **C** (clé native d'Obsidian) si la checklist la trouve, sinon **A** (`pinkha_*` dans le `.base`) ; **B** (fichier à côté) si Obsidian efface les clés inconnues |
| O9 | Vue Calendrier | **A** — `type: table` + `pinkha_view: calendar` |
| O10 | Relation | **A** — liste de wikiliens |
| O11 | Rollup | **A** (calculé par Pinkha) + **B** pour `Count` (formule) |
| O12 | Enfants d'un bloc non-liste *(ajouté)* | **A** — marqueurs `pinkha:children` |
| O13 | Composter une étagère *(ajouté)* | **A** — l'étagère part avec ses feuilles |

Chaque option a son fichier dans `vault-samples/` (§ 13), pour comparer côte
à côte dans Obsidian.

### O1 — Couleur du texte (10 couleurs)

Rappel : `InlineStyle::Color` colore **le texte** (premier plan), même si le
bouton de la barre d'outils montre un surligneur. Obsidian n'a qu'un
**surlignage** (fond) en 6 couleurs : `==🔴texte==`, `🟠`, `🟡`, `🟢`, `🔵`,
`🟣`.

| | Syntaxe | Obsidian montre | Pinkha garde |
|---|---|---|---|
| **A** | `==🔴texte==` | un **surlignage** rouge (fond, pas le texte) | **perd** rose, cyan, marron, gris (pas d'emoji) et le sens « couleur du texte » — viole l'invariant, sauf à **changer Pinkha** pour adopter 6 surlignages |
| **B** | `<span style="color: var(--color-red)">texte</span>` | du texte rouge, **qui suit le thème** clair/sombre (variables d'Obsidian) — si son assainisseur HTML garde `style` : **non documenté** | tout, exactement |
| **C** | `<span class="pinkha-red">texte</span>` | rien sans une feuille CSS que l'utilisateur installe lui-même (`.obsidian/snippets/` — Pinkha n'y touche pas) | tout, exactement |

**Recommandation : B.** Seule option sans perte *et* visible. Le suivi du
thème sombre compte (un rouge fixe pâlit sur fond noir). Si la checklist
montre qu'Obsidian retire l'attribut `style`, repli sur **C**, en fournissant
la feuille CSS à copier. Le marron n'a pas de variable : `#a2845e` (le
`systemBrown` clair d'Apple), lisible sur les deux fonds.

À la lecture, Pinkha accepte B et C, et garde `==🔴…==` comme segment **brut**
(un surlignage n'est pas une couleur de texte).

### O2 — Souligné

| | Syntaxe | Obsidian montre | Pinkha garde |
|---|---|---|---|
| **A** | `<u>texte</u>` | souligné (balise HTML standard ; rendu **non documenté**) | tout |
| **B** | `__texte__` (la syntaxe de `chaqaq`) | du **gras** (CommonMark) | tout pour Pinkha, mais **lit faux** le `__gras__` d'un vault Obsidian |
| **C** | `<span style="text-decoration: underline">texte</span>` | souligné si `style` passe (comme O1-B) | tout |

**Recommandation : A.** Courte, standard, sans ambiguïté. B est écartée : elle
transformerait le gras des notes d'Obsidian en souligné.

### O3 — Icône d'un encadré (`Quote { icon }`)

Un encadré Pinkha = une icône + un texte, **sans titre**. Obsidian n'a pas
d'icône emoji (seulement par CSS, `--callout-icon`, des icônes Lucide). Un type
inconnu prend l'allure de `note`.

| | Syntaxe | Obsidian montre | Pinkha garde |
|---|---|---|---|
| **A** | `> [!note] 💡` puis `> texte` | un encadré « note », **titré 💡** | tout (y compris `sf:lightbulb`, affiché en clair) |
| **B** | `> [!💡]` puis `> texte` | si un emoji est accepté comme type (**non documenté**) : allure `note`, titre « 💡 » ; sinon une citation | tout |
| **C** | `> [!note\|💡]` puis `> texte` | un encadré « Note » ; l'icône **invisible** (métadonnée après `\|` : **non documentée** dans l'aide) | tout |

**Recommandation : A.** Documentée, l'icône se voit, et la lecture est sans
ambiguïté : un encadré `[!note]` dont le titre est **exactement une icône**
(un emoji, ou `sf:<nom>`) est un encadré Pinkha ; tout autre encadré (titre
en mots, autre type, pliable) est un **bloc brut** — il revient intact dans
Obsidian.

### O4 — Bloc verset ONT (`Verse { reference, passage }`)

`passage` est le texte **mis en cache** (pour lire hors ligne), structuré :
versets, hébreu + translittération, gloses, tons (terme, nom, renvoi). Le
Markdown ne porte pas cette structure sans la défigurer. Pour les trois
options : la **structure complète** va dans le cache
`.pinkha/passages/<empreinte>.json` (§ 2.6), clé = `fingerprint` +
référence ; le fichier porte la **référence** et le **texte lisible**.

| | Syntaxe | Obsidian montre | Pinkha garde |
|---|---|---|---|
| **A** | ` ```pinkha-verse ` + `bereshit/bereshit-1?v=1-3` + le texte | un **bloc de code** (police à chasse fixe) | tout |
| **B** | `> [!verse] Bereshit 1:1-3 — La Bible ONT` + `> 1 …le texte du verset…` + `> [Lire sur ontbible.com](https://ontbible.com/fr/lire/bereshit/bereshit-1?v=1-3)` | un **encadré** (allure `note`), le texte, un lien cliquable | tout ; la référence se relit dans l'URL |
| **C** | `<!-- pinkha:verse ref="bereshit/bereshit-1?v=1-3" -->` + une citation `> …` (l'export « Partager en texte » actuel) | une **citation** simple ; le marqueur invisible | tout |

**Recommandation : B.** La plus lisible dans Obsidian, dans Fichiers et pour
Claude ; le lien mène au passage ; le type `verse` signe le bloc sans
commentaire caché. Si le cache manque (vault copié sans `.pinkha/`), Pinkha
affiche le texte de l'encadré et recharge la structure au prochain réseau.

`≅` pour un verset : même `reference`, et même `passage` **une fois le cache
relu** ; le cache fait partie du vault écrit.

### O5 — Embed (carte d'aperçu d'une URL)

| | Syntaxe | Obsidian montre | Pinkha garde |
|---|---|---|---|
| **A** | `<https://exemple.org>` seul sur sa ligne | un lien cliquable | tout |
| **B** | `![](https://exemple.org)` | YouTube et X : une **intégration** ; une page ordinaire : une **image cassée** probable (**non documenté**) | tout |
| **C** | ` ```pinkha-embed ` + l'URL | un bloc de code | tout |

**Recommandation : A.** Jamais d'image cassée, toujours cliquable. Un
paragraphe qui ne contient qu'un lien s'écrit `[url](url)` (§ 5.3) : pas de
confusion. **Embed interne** (`pinkha://leaf/<uuid>`) : `![[Feuille]]` —
Obsidian intègre la note, Pinkha montre sa carte (titre + icône). Les trois
`![[…]]` se distinguent par la cible : une image, une note, un `.base` (bloc
`Book`).

### O6 — Image : largeur, légende, format

`width` vaut `Small` (⅓ de la colonne), `Medium` (⅔), `Full`, ou **une largeur
libre** depuis #539. Obsidian dimensionne en **pixels** (`![[img.png|240]]`) :
une largeur libre se compte donc en pixels, sur une colonne de **720**
(`|300` = 300/720 de la colonne, sur tous les écrans).

| | Syntaxe | Obsidian montre | Pinkha garde |
|---|---|---|---|
| **A** | `![[_assets/x.png\|240]]` puis, **même paragraphe**, la légende | l'image à 240 px, la légende dessous | tout : `240` = Small, `480` = Medium, rien = Full, tout autre nombre = lui-même |
| **B** | `![[_assets/x.png\|small]]` puis `*légende*` | l'image en **pleine largeur** (un `\|texte` non numérique n'est pas une taille) | tout |
| **C** | `<figure><img src="_assets/x.png" width="33%"><figcaption>légende</figcaption></figure>` | **incertain** : un `src` relatif en HTML n'est pas résolu comme un lien du vault ; pas de suivi au renommage | tout, en pourcentage exact |

**Recommandation : A.** Une largeur en pixels, que Pinkha relit exactement.
Une largeur écrite dans Obsidian (`|300`) s'affiche à 300/720 et se réécrit
`|300`, bloc modifié ou non ; à partir de `|720`, c'est `Full`, réécrit sans
nombre si le bloc est modifié. (Jusqu'au 2026-12-23, elle était arrondie à
*small* ou *medium*, et perdue à la première modification.)

En JSON (base, `.pinkha`), une largeur libre est `"width": "Small",
"pixels": 300` : le palier le plus proche reste écrit pour un Pinkha
antérieur, qui ignore `pixels`. Légende = texte riche, sur les lignes qui suivent
l'image dans le même paragraphe (sans ligne vide).

**Format.** Obsidian **ne lit pas le HEIC**, que le sélecteur de photos de
Pinkha produisait jusqu'au 2026-12-16.

| | Choix | Coût |
|---|---|---|
| 1 | garder le HEIC | Obsidian affiche un lien mort |
| 2 | **écrire en JPEG** (qualité 0,9) les nouvelles photos ; la migration convertit une fois les HEIC existants | ~2× la taille d'un HEIC ; une recompression |
| 3 | HEIC + copie JPEG | deux fichiers à garder d'accord |

**Recommandation : 2.** Le vault est fait pour être lu ailleurs.

**En place depuis #489 et #498 (2026-12-16), pour les nouvelles images et
couvertures.** `VaultImageEncoder` (PinkhaCore, ImageIO) s'applique à
l'insertion d'une image (Photos, appareil photo, Fichiers, Coller) **et** à
tout enregistrement de couverture, de feuille comme de livre
(`CoverImageStorage.save`), hors du fil principal.

**Règle 1 — le format.**

| entrée | stockée |
|---|---|
| JPEG, PNG, GIF, WebP, AVIF, BMP, SVG (ce qu'Obsidian affiche) **sans lieu** | **octets inchangés** ; l'extension suit les octets, pas l'étiquette |
| HEIC, HEIF, TIFF… (tout autre format qu'ImageIO décode) | **JPEG** qualité 0,9 → `<uuid>.jpg` |
| idem **avec transparence** | **PNG** (le JPEG n'a pas d'alpha : fond noir sinon) |
| illisible par ImageIO (SVG…) | inchangée (jamais perdue ; ses métadonnées ne sont pas lues) |
| appareil photo | JPEG 0,9 directement (une seule compression avec perte) |

Le réencodage garde les dimensions en pixels, l'orientation (étiquette, pas
pixels tournés) et le profil colorimétrique (Display P3).

**Règle 2 — jamais de lieu.** Une feuille voyage en `.pinkha` et sera
**publiée en page web** (phase 5) : aucune image ne doit dire où elle a été
prise. « Lieu » = le GPS EXIF et son miroir XMP (`exif:GPS*`), plus les champs
textuels IPTC/XMP (`photoshop:City/State/Country`,
`Iptc4xmpCore:Location/CountryCode`, `Iptc4xmpExt:LocationCreated/Shown`).
Hors d'atteinte, comme Apple le dit pour `kCGImageMetadataShouldExcludeGPS` :
une MakerNote de fabricant ou un espace XMP propriétaire.

| format gardé, **avec** lieu | traitement | pixels |
|---|---|---|
| **JPEG** | réécrit **sans recompression** : `CGImageDestinationCopyImageSource` + `kCGImageDestinationMetadata` (métadonnées de la source moins le lieu) + `kCGImageMetadataShouldExcludeGPS` | **identiques**, même flux compressé |
| **PNG** | la copie en place « réussit » mais laisse le GPS du bloc `eXIf` (mesuré) → **réécrit en PNG** | identiques (PNG est sans perte) |
| **GIF, WebP, AVIF, BMP** | la copie en place est refusée (« not supported for lossless metadata modification ») → **PNG** ; une animation devient un APNG, chaque image et son délai gardés, sans métadonnées | identiques ; le fichier grossit pour un WebP/AVIF avec perte |
| impossible à nettoyer | **refusée** avec un message, jamais gardée en silence | — |

Le reste des métadonnées (orientation, profil, mots-clés, date) est gardé.
Une image **sans** lieu garde ses octets, métadonnées comprises.

Formats acceptés par la copie sans recompression : Apple (QA1895) cite
**JPEG, PNG, PSD, TIFF** ; HEIC aussi (mesuré). Pinkha s'en sert pour le
JPEG ; PNG ne retire pas son GPS par ce chemin, et TIFF/HEIC/PSD sont de
toute façon réencodés (règle 1). Chaque sortie est relue : un lieu restant
fait échouer l'enregistrement.

Reste en suite : la conversion des HEIC **existants** (§ 21) ; les images et
couvertures **importées** (Notion, paquet `.pinkha` reçu) passent par Rust et
non par cet encodeur.

### O7 — D'où vient le titre

`Leaf.title` est du **texte riche** ; un nom de fichier, du texte simple aux
caractères limités (§ 3).

| | Règle | Obsidian montre | Pinkha garde |
|---|---|---|---|
| **A** | le nom du fichier, seul | le nom en titre | **perd** les styles, les caractères remplacés (`:` → `-`), et confond le suffixe ` 2` avec le titre |
| **B** | `title` **toujours** écrit, le nom en dérive | le nom en titre **et** la propriété `title` (doublon visible) ; renommer dans Obsidian ne change pas `title` | tout |
| **C** | le nom du fichier ; `title` **seulement** si le nom ne peut pas porter le titre (styles, caractère remplacé, suffixe, troncature) | le nom en titre ; `title` sur les rares cas | tout |

**Recommandation : C.** Le cas courant n'a pas de doublon. **Désaccord**
(renommé dans Obsidian, `title` resté) : si `nom(title)` ≠ nom du fichier
(suffixe retiré), **le nom du fichier gagne** — l'utilisateur vient de
renommer — et `title` s'efface à la prochaine écriture. Un titre stylé
s'écrit en Markdown dans `title` : `title: "Le **grand** jour"`.

### O8 — Où vivent les tris des vues (et les données Pinkha du livre)

L'aide des Bases dit qu'une vue a des tris (plusieurs, par priorité) mais
**ne documente aucune clé** pour les stocker. Les données propres à Pinkha
(`pinkha_id` des vues, `date_grouping`, le schéma avec les UUID de colonnes,
l'icône, la couverture, `published_at_source`…) ont le même problème.

| | Où | Obsidian montre | Pinkha garde |
|---|---|---|---|
| **A** | clés `pinkha_*` dans le `.base` : `pinkha_sort` par vue, `pinkha:` en tête | la base normale ; les clés inconnues ignorées — **si** Obsidian les **garde** quand il réécrit le fichier (**non documenté** ; l'aide demande seulement aux extensions de ne pas réutiliser les clés du cœur) | tout, si elles survivent |
| **B** | fichier caché `Lectures/.pinkha.yaml` (`kind: book`) ; le `.base` ne contient que du documenté | la base, sans les tris de Pinkha | tout, toujours — mais deux vérités : une vue modifiée dans Obsidian n'est pas vue par le fichier caché |
| **C** | la clé de tri **native** d'Obsidian (à lire dans un `.base` après un tri fait dans son interface), et `pinkha_*` seulement pour le reste | les **mêmes tris** que Pinkha (§ 9.5 : tout tri devient une propriété ou une formule) | tout |

**Recommandation : C dès que la checklist a lu la clé native ; d'ici là A.
B seulement si Obsidian efface les clés inconnues** en réécrivant un `.base`.
Le fichier d'exemple porte les deux : `pinkha_sort` (A) et une vue d'essai
avec une clé `sort` devinée (marquée « essai »).

### O9 — Vue Calendrier

Les Bases ont table, liste, cartes, kanban et carte (map) ; **pas de
calendrier**.

| | Syntaxe | Obsidian montre | Pinkha garde |
|---|---|---|---|
| **A** | `type: table` + `pinkha_view: calendar` + `pinkha_date: "Lu le"` | un **tableau** (trié sur la date si O8-C) | tout |
| **B** | `type: calendar` | **inconnu** : erreur, vue vide, ou rendu par une extension calendrier si l'utilisateur en a une | tout |
| **C** | la vue n'existe que dans `.pinkha.yaml` | rien | tout |

**Recommandation : A.** Le calendrier dégrade en tableau, l'information reste
visible. Le fichier d'exemple met B dans un `.base` **séparé**, pour qu'une
erreur sur un type inconnu ne casse pas la base principale.

### O10 — Relation

| | Syntaxe | Obsidian montre | Pinkha garde |
|---|---|---|---|
| **A** | `Auteur:` + `  - "[[Ursula K. Le Guin]]"` | des **liens cliquables** dans la note et la base ; mis à jour par Obsidian au renommage | tout (lien → `id` par l'index) |
| **B** | `Auteur:` + `  - 01859c1b-…` (UUID) | des identifiants illisibles | tout, sans index |
| **C** | A + `pinkha_auteur_ids` parallèle | A + une liste d'UUID | tout, en double |

**Recommandation : A.** Les liens se lisent et suivent les renommages ; le
livre cible est dans le schéma (`Relation { book_id }`). Un lien vers une
note qui n'est pas dans le livre cible : gardé, signalé « hors du livre ».

### O11 — Rollup

Un rollup est **calculé** (`evaluate_rollups`, jamais persisté) : il ne va
dans aucune note.

| | Où | Obsidian montre | Pinkha garde |
|---|---|---|---|
| **A** | seulement dans le schéma (`pinkha:`) | rien | tout |
| **B** | A + une **formule** Bases quand elle existe : `Count` → `Auteur.length` | une colonne calculée pour `Count` ; Sum/Average/Min/Max d'une propriété d'**autres** notes n'ont pas de formule documentée | tout |
| **C** | la valeur calculée écrite dans chaque note | une valeur **périmée** dès qu'une ligne liée change | tout, mais N écritures à chaque changement |

**Recommandation : A, plus B pour `Count`.** C est écartée : un cache écrit
dans N fichiers synchronisés, c'est N conflits en puissance.

### O12 — Enfants d'un bloc non-liste *(point ajouté)*

Pinkha permet d'indenter n'importe quel bloc sous n'importe quel autre
(bouton « Indent ») ; les imports Notion en sont pleins. Markdown n'imbrique
que sous une liste ou une citation.

| | Syntaxe | Obsidian montre | Pinkha garde |
|---|---|---|---|
| **A** | `<!-- pinkha:children -->` … enfants … `<!-- /pinkha:children -->` après le parent | les enfants **à plat**, sous le parent | tout |
| **B** | enfants indentés d'une tabulation | un **bloc de code** (4 espaces ou 1 tabulation = code en Markdown) | tout, mais illisible ailleurs |
| **C** | le parent réécrit en élément de liste | une liste | **perd** le type du parent |

**Recommandation : A.** Lisible partout, sans perte.

### O13 — Composter une étagère *(point ajouté)*

| | Comportement | Conséquence |
|---|---|---|
| **A** | le dossier part entier dans `.trash/` (`.compost/` à l'époque), feuilles comprises ; restaurer ramène tout | ce qu'attend quiconque supprime un dossier dans Fichiers ou Obsidian ; **change** le comportement actuel |
| **B** | les feuilles remontent au parent, le dossier vide part au compost ; elles gardent `pinkha_from_shelf: <id>` pour revenir à la restauration | reproduit le comportement actuel ; une clé de plus et un déplacement par feuille |

**Recommandation : A**, en disant dans la confirmation « et ses N feuilles ».

---

## 11. Ce que la phase 1 change dans le modèle

Le format exige quelques ajouts au domaine ; aucun ne touche les use cases.

| Ajout | Pourquoi |
|---|---|
| `BlockContent::Raw { markdown }` | les blocs bruts (§ 6.8) |
| segment en ligne brut (style `Raw` ou équivalent) | `#tag`, `[^1]`, `$x$`… (§ 6.8) |
| `Leaf.extra_frontmatter` (clés inconnues, dans l'ordre, avec leur source) | § 4.3 |
| source par bloc (côté adapter, pas domaine) | § 1.2 |
| `Heading.level` 4–6 accepté (rendu comme 3) | un `####` d'Obsidian n'est pas un bloc brut |
| `Image.file` = chemin relatif au vault | une image peut vivre hors de `_assets/` |
| filtre de vue brut | § 9.4 |
| `Entry.id` = `Leaf.id` | § 9.1 |

---

## 12. Les normalisations faites une fois, à la migration

Ce que la migration (phase 3 du plan) transforme **avant** d'écrire, et
signale dans son rapport — l'invariant du § 1.1 se vérifie **après**.
Complété par le § 21.3 (ce que la phase 3 a trouvé en plus) :

| Avant | Après |
|---|---|
| couleurs en français (`rouge`) | noms canoniques (`red`) |
| ligne de livre sans feuille | une feuille au corps vide, `id` = `Entry.id` |
| `Entry.id` ≠ `Leaf.id` | `Entry.id` := `Leaf.id` ; les `Relation` sont remappées |
| `Entry.published_at` ≠ `Leaf.published_at` | celle de l'`Entry` (celle que les vues trient) |
| feuille reliée à plusieurs livres | reliée au plus ancien ; les autres lignes deviennent des feuilles qui la lient |
| feuille reliée **et** dans une étagère | dans le dossier du livre |
| colonne au nom réservé (§ 9.6) | renommée `<nom> (colonne)` |
| images HEIC | copiées telles quelles + avertissement nommé (§ 21) ; les nouvelles sont en JPEG (O6) |
| `__pinkha_page__` | supprimée |

---

## 13. Les fichiers d'exemple

`utilities/docs/vault-samples/` — un vault complet, **sans** `.obsidian/`.

| Fichier | Montre |
|---|---|
| `Tous les blocs.md` (+ `Tous les blocs/Une sous-page.md`) | chaque bloc avec la syntaxe **recommandée**, frontmatter complet, réf. de bloc `^p4k9x2` |
| `Références de blocs.md` | liens et intégration vers `^p4k9x2` |
| `Couleurs — option A.md` · `B` · `C` | O1, + marqueur d'attributs de bloc |
| `Souligné — option A.md` · `B` · `C` | O2 |
| `Encadrés — option A.md` · `B` · `C` | O3 |
| `Versets — option A.md` · `B` · `C` | O4 |
| `Embeds — option A.md` · `B` · `C` | O5 |
| `Images — option A.md` · `B` · `C` | O6 |
| `Titre — option A.md` · `B` · `C` (+ `Titre - option C, cas rare.md`) | O7 |
| `Enfants — option A.md` · `B` | O12 |
| `Note écrite par Obsidian.md` | une note sans `id`, avec tableau et note de bas de page (lus), `#tag`, `%%commentaire%%`, encadré titré (bruts) |
| `Recettes/` (`.pinkha.yaml`, `Pain.md`, `Pain/Levain.md`) | étagère + sous-page |
| `Lectures/` (`Lectures.base` + 3 lignes) | livre : O8 (`pinkha_sort` + essai `sort`), O9-A, O10, O11 |
| `Lectures/Lectures — calendrier option B.base` | O9-B isolé |
| `Auteurs/` (`Auteurs.base` + 2 lignes) | cible de la relation |
| `_assets/3202ea4c-….png` | une image de 48 × 32 px |
| `.trash/Recettes/Ancienne recette.md` | le compost (`.compost/` jusqu'au § 20.6) |
| `.gitignore` | garde `.obsidian/` hors du dépôt si on ouvre le dossier sur place |

---

## 14. Checklist de vérification dans Obsidian 1.15.1

**Préparer** : copier le dossier hors du dépôt
(`cp -R utilities/docs/vault-samples ~/Desktop/vault-samples`), puis
Obsidian → « Open folder as vault ». Mode **lecture** sauf mention contraire ;
répéter les lignes marquées 🌓 en thème **sombre**. Pour chaque ligne :
noter **oui / non / autre (décrire)**.

### Général

| # | Vérifier | Attendu |
|---|---|---|
| G1 | l'arbre des fichiers | `Recettes`, `Lectures`, `Auteurs`, `_assets` visibles ; **ni** `.trash` **ni** `.pinkha.yaml` |
| G2 | `Tous les blocs.md` → panneau Propriétés | `id`, `icon`, `cover`, `created`, `pinkha_theme`… listés ; `created` reconnu comme **date-heure** (icône calendrier-horloge) malgré le `Z` |
| G3 | même note, `pinkha_reader_font_scale` | type **nombre** |
| G4 | juste après la copie : `touch /tmp/repere-vault` ; ouvrir puis fermer chaque note **sans rien taper** ; puis, dans la copie, `find . -type f -newer /tmp/repere-vault -not -path './.obsidian/*'` | **rien** : Obsidian n'a réécrit aucun fichier |

### Blocs (`Tous les blocs.md`)

| # | Vérifier | Attendu |
|---|---|---|
| B1 | titres, listes, cases, code, séparateur, citation | rendus standard ; le séparateur n'avale pas le paragraphe d'avant |
| B2 | ligne `&nbsp;` | une ligne vide visible |
| B3 | les marqueurs `<!-- pinkha:… -->` | **invisibles** en lecture **et** en Live Preview (curseur ailleurs) |
| B4 | `![[Lectures.base]]` | la base intégrée (tableau) |
| B5 | `[[Une sous-page]]` seul sur sa ligne (bloc `Leaf`) et `[[Une sous-page\|Une sous-page]]` (paragraphe) | deux liens identiques à l'œil, qui ouvrent `Tous les blocs/Une sous-page.md` |
| B6 | `![[Pain]]` (embed interne ; `![[Recettes/Pain]]` jusqu'au § 19) | la note intégrée |
| B9 | `<https://obsidian.md>` seul sur sa ligne (embed externe) | un lien cliquable |
| B10 | l'image `\|240` suivie de sa légende | image à 240 px, légende dessous |
| B7 | saut de ligne simple dans un paragraphe | affiché comme un saut |
| B8 | `<br>` dans le titre de niveau 2 | un saut dans le titre |

### Références de blocs

| # | Vérifier | Attendu |
|---|---|---|
| R1 | `Tous les blocs.md` : le `^p4k9x2` en fin de paragraphe | invisible en lecture |
| R2 | `Références de blocs.md` : clic sur le lien | ouvre la note **et** met le paragraphe en évidence |
| R3 | l'intégration `![[Tous les blocs#^p4k9x2]]` | le seul paragraphe intégré |
| R4 | le `^callout1` placé après l'encadré | le lien vise tout l'encadré |
| R5 | dans une note quelconque, menu d'un paragraphe → « Copy link to block » ; regarder le `^…` ajouté | **recopier sa forme** (longueur, alphabet) : c'est celle que § 8.2 imite |

### Couleurs (O1) 🌓

| # | Fichier | Attendu |
|---|---|---|
| C1 | option A | 6 surlignages colorés ; les 4 autres couleurs ne sont **pas** représentables (texte du fichier) |
| C2 | option B | texte **coloré** pour les 10 ; en sombre, les couleurs changent de teinte avec le thème (variables) ; **noter si un `style` est ignoré** (texte non coloré = l'attribut est retiré) |
| C3 | option C | texte **non coloré** (attendu sans feuille CSS) ; aucune balise visible |
| C4 | les trois : un mot **gras** dans un span coloré | gras **et** coloré (le Markdown est lu dans le span) |
| C5 | marqueur `pinkha:block` avant un paragraphe | invisible ; le paragraphe s'affiche normalement |
| C6 | option B : la puce dont le marqueur est **en fin de ligne** | une seule liste, sans coupure ; marqueur invisible |

### Souligné (O2)

| # | Fichier | Attendu |
|---|---|---|
| U1 | option A | souligné |
| U2 | option B | **gras** (attendu : c'est pourquoi B est écartée) |
| U3 | option C | souligné si `style` passe (même verdict que C2) |

### Encadrés (O3) 🌓

| # | Fichier | Attendu |
|---|---|---|
| E1 | option A | encadré « note » titré 💡 ; le second titré `sf:lightbulb` |
| E2 | option B | **noter** : encadré titré 💡, ou simple citation, ou `[!💡]` en clair |
| E3 | option C | encadré titré « Note », **sans** emoji visible ; le `\|💡` invisible |

### Versets (O4) 🌓

| # | Fichier | Attendu |
|---|---|---|
| V1 | option A | bloc de code avec la référence et le texte |
| V2 | option B | encadré (allure `note`) titré « Bereshit 1:1-3 — La Bible ONT », texte, lien cliquable vers ontbible.com |
| V3 | option C | citation simple ; marqueur invisible |
| V4 | option B, hébreu `בְּרֵאשִׁית` | affiché de droite à gauche, sans casser la ligne |

### Embeds (O5)

| # | Fichier | Attendu |
|---|---|---|
| M1 | option A | lien cliquable seul sur sa ligne |
| M2 | option B | **noter** pour chaque URL : intégration (YouTube), image cassée, ou lien |
| M3 | option C | bloc de code |

### Images (O6)

| # | Fichier | Attendu |
|---|---|---|
| I1 | option A | trois images : 240 px, 480 px, pleine largeur ; légende sous chacune |
| I2 | option B | **noter** : `\|small` est-il ignoré (pleine largeur) ou pris comme texte alternatif ? légende en italique |
| I3 | option C | **noter** : l'image `<img src>` s'affiche-t-elle ? à 33 % ? légende ? |
| I4 | renommer `_assets/3202…png` dans Obsidian, puis rouvrir A et C | A mis à jour par Obsidian ; C cassé (attendu) |
| I5 | `cover` de `Tous les blocs.md` dans le panneau Propriétés | un lien vers l'image |

### Titres (O7)

| # | Fichier | Attendu |
|---|---|---|
| T1 | option A | titre affiché = nom du fichier |
| T2 | option B | titre = nom du fichier **et** une propriété `title` identique visible (le doublon) |
| T3 | `Titre — option C.md` | titre = nom du fichier, **pas** de propriété `title` (le cas courant) |
| T4 | `Titre - option C, cas rare.md` | titre affiché = nom du fichier (`-` à la place de `:`) ; propriété `title` = `Titre : option C, cas **rare**` |

### Enfants (O12)

| # | Fichier | Attendu |
|---|---|---|
| K1 | option A | parent puis enfants à plat ; marqueurs invisibles |
| K2 | option B | les enfants en **bloc de code** (attendu : pourquoi B est écartée) |

### Note écrite par Obsidian

| # | Vérifier | Attendu |
|---|---|---|
| W1 | tableau, note de bas de page, `#tag`, encadré titré, `%%commentaire%%` | rendus normalement (c'est la référence de ce que Pinkha doit préserver) |

### Étagère et sous-page

| # | Vérifier | Attendu |
|---|---|---|
| S1 | `Recettes/Pain.md` → lien `[[Levain]]` | ouvre `Recettes/Pain/Levain.md` |
| S2 | `.pinkha.yaml` | absent de l'arbre et de la recherche |

### Livres (O8–O11)

| # | Vérifier | Attendu |
|---|---|---|
| L1 | ouvrir `Lectures/Lectures.base` | la base s'ouvre **sans erreur** malgré `pinkha:` et `pinkha_*` |
| L2 | vue « Tous » | **3** lignes (Dune, Les Dépossédés, La Main gauche de la nuit) ; **pas** `Dune/Notes de lecture` (filtre `file.folder`) |
| L3 | colonne Titre | en-tête « Titre » (`displayName`) |
| L4 | colonne `Auteur` | des liens cliquables (O10-A) |
| L5 | colonne formule `nombre_auteurs` | `1` sur chaque ligne (O11-B : `Auteur.length`) — sinon noter l'erreur |
| L6 | vue « Par statut » | **kanban** groupé par `Statut` — noter si `kanban` est inconnu |
| L7 | vue « Calendrier (option A) » | un **tableau** |
| L8 | vue « Essai : clé sort » | **noter** : les lignes sont-elles triées par `Lu le` décroissant ? (sinon la clé `sort` devinée est fausse) |
| L9 | dans la vue « Tous », **ajouter un tri** par `Pages` via l'interface ; puis ouvrir `Lectures.base` dans un éditeur de texte | **recopier la clé** écrite par Obsidian (c'est la clé native de O8-C) ; vérifier que `pinkha:`, `pinkha_sort`, `pinkha_id`, `pinkha_view`, `pinkha_date_grouping` sont **toujours là** (sinon O8-B) |
| L10 | même relecture | `formulas` intact ; `filters` intact |
| L11 | ouvrir `Lectures — calendrier option B.base` | **noter** : erreur, vue vide, ou autre |
| L12 | les filtres `contains`/`isEmpty` de la vue « À lire » | 1 ligne (`Statut == "À lire"`) ; noter toute erreur d'expression |
| L13 | panneau Propriétés d'une ligne : `Lu le`, `Pages`, `Prêté`, `Genres` | date, nombre, case, liste |

### Compost

| # | Vérifier | Attendu |
|---|---|---|
| X1 | recherche « Ancienne recette » | **aucun** résultat (`.trash/` est caché) |

## 15. Résultats de la vérification — Obsidian 1.15.1, 2026-12-16

Vérifié dans une VM macOS (`pinkha-obsidian`), thème **sombre**, mode lecture,
vault d'exemple ouvert tel quel. Captures conservées hors dépôt.

### Ce qui tient

| Point | Résultat |
|---|---|
| **C2** `<span style="color: var(--color-…)">` | **rendu**, les 10 couleurs ; elles suivent le thème sombre |
| **C4** gras dans un span | gras **et** coloré |
| **C3** `<span class>` sans CSS | texte neutre, aucune balise visible |
| **C5, C6, B3** marqueurs `<!-- pinkha:… -->` | invisibles ; la liste à marqueur en fin de ligne reste une seule liste |
| **U1, U3** `<u>` et `<span style>` souligné | soulignés |
| **U2** `__x__` | **gras** — option B écartée, comme prévu |
| **E1** `> [!note] 💡` | encadré « note » titré par l'emoji |
| **E2** `> [!💡]` | encadré titré par l'emoji, **mais** `[!sf:…]` devient « Sf lightbulb fill » |
| **E3** `> [!note\|💡]` | encadré titré « Note », emoji **invisible** |
| **V1–V4** versets | A : bloc de code ; **B : encadré titré, texte, lien cliquable, hébreu RTL correct** ; C : citation à plat (versets collés sur une ligne) |
| **M1** `<url>` | lien cliquable ; **M2** `![](url)` : vidéo YouTube intégrée, mais image cassée pour une page ordinaire |
| **I1** `![[img\|240]]` + légende | taille respectée, légende dessous ; **I2** `\|small` : ignoré (miniature à la taille native) ; **I3** `<figure>` : rendu, indenté |
| **R1, R3** `^id` | invisible ; l'intégration `![[…#^id]]` montre le seul paragraphe |
| **G3** nombres, cases | reconnus comme **nombre** et **case à cocher** |
| **Livres** | table, relations en liens, formule `Auteur.length`, filtre `file.folder` qui exclut la sous-page `Dune/` — tout correct |
| **L9 tri natif** | **`sort: [{property: Pages, direction: ASC}]` est appliqué** (304 → 387 → 412, contre l'ordre alphabétique par défaut) |
| **Enfants A** | marqueurs invisibles, enfants affichés à plat |
| **G4 notes** | **aucune** note `.md` réécrite à l'ouverture |

### Ce qui ne tient pas — et ce que ça change

1. **Obsidian réécrit les `.base` à la simple ouverture.** Les clés
   inconnues **survivent** (`pinkha:`, `pinkha_*`), mais il **réordonne** les
   clés (le bloc `pinkha:` passe en tête), **change les guillemets** et
   **normalise** les chemins (`groupBy: note.Statut` → `Statut`).
   → L'invariant octet pour octet **ne vaut pas** pour les `.base` : Pinkha les
   lit et les compare **sémantiquement** (YAML), jamais au texte. Et un `.base`
   modifié par Obsidian ne doit pas déclencher de conflit de synchro.
2. **`created` avec `Z` reste du texte** (G2), pas une date-heure — alors que
   `Lu le: 2026-02-20` est reconnue comme date. → écrire les dates-heures
   **sans `Z`**, en heure locale avec décalage ou sans (format qu'Obsidian
   reconnaît : à confirmer avec `2026-12-16T09:30:00`), ou accepter le texte.
3. **`type: calendar` → « Unknown view type: calendar »** (L11). → option A
   (`type: table` + `pinkha_view: calendar`) obligatoire.
4. **Enfants option B** (indentation par tabulation) **devient un bloc de
   code** — écartée.

### Recommandations confirmées par la vérification

| # | Décision proposée |
|---|---|
| O1 couleur | **B** — `<span style="color: var(--color-…)">` |
| O2 souligné | **A** — `<u>` |
| O3 icône d'encadré | **A** — `> [!note] 💡` (emoji en titre) ; un SF Symbol s'écrit en clair (`sf:…`), lisible mais pas joli dans Obsidian |
| O4 verset | **B** — encadré `[!verse]` + lien |
| O5 embed | **A** — `<url>` ; `![](url)` casse les pages ordinaires |
| O6 image | **A** — `\|240` / `\|480` en pixels |
| O8 tri | **C** — la clé **native** `sort:` pour les tris par propriété ; `pinkha_sort` seulement pour les sources propres à Pinkha (manuel puis création, publication) |
| O9 calendrier | **A** — `table` + `pinkha_view: calendar` |
| O12 enfants | **A** — marqueurs `<!-- pinkha:children -->` |

Non vérifié ici (exige une interaction souris) : R2 (mise en évidence au clic),
R5 (forme d'un `^id` généré), I4 (renommage d'une pièce jointe), le thème
clair, et le Live Preview.

## 16. Décisions de Gloire (2026-12-16)

Prises sur pièces, après la vérification du § 15.

| # | Décision |
|---|---|
| O1 couleur | **les 10 couleurs de Pinkha**, `<span style="color: var(--color-…)">` |
| O2 souligné | `<u>` |
| O3 icône d'encadré | **emoji en titre** : `> [!note] 💡` |
| O4 verset | **encadré + lien** : `> [!verse] Bereshit 1:1-3 — La Bible ONT` |
| O13 composter une étagère | **le dossier part entier** dans `.trash/` (alors `.compost/`), ses feuilles avec lui ; restaurer ramène tout. Change le comportement actuel (où les feuilles restaient en place) — la section « root-ness » de `CLAUDE.md` (`ShelfRepository::delete` non destructif) sera mise à jour **dans la PR qui change ce comportement**, pas avant |
| Dates | **les deux** : voir ci-dessous |

Les autres points suivent la recommandation du § 15 (O5 `<url>`, O6 `|240`/`|480`,
O8 `sort:` natif + `pinkha_sort`, O9 `pinkha_view: calendar`, O12 marqueurs).

### Dates : une heure murale pour Obsidian, un instant pour Pinkha

Mesuré dans Obsidian 1.15.1 : une propriété n'est reconnue comme **date-heure**
que sous la forme `YYYY-MM-DDTHH:mm` — **sans secondes, sans fuseau, sans
`Z`**. Avec `+01:00`, `Z` ou des secondes, elle reste du texte. `YYYY-MM-DD`
est reconnue comme date.

Or `created_at` et `published_at` sont des **instants**. Une heure sans fuseau
n'est qu'une **heure murale** : écrite à Paris, relue à Montréal, elle
désignerait un autre instant. D'où deux propriétés :

```yaml
created: 2026-12-16T09:30                         # heure murale, pour Obsidian (tri, Bases, calendrier)
pinkha_created: 2026-12-16T09:30:00.123+01:00     # l'instant, AVEC le décalage d'écriture — fait foi
```

- `pinkha_created` garde **le décalage utilisé à l'écriture**, jamais un `Z` :
  c'est toujours un instant exact (RFC 3339 avec décalage), et c'est lui qui
  rend la détection indépendante du fuseau où l'on relit.
- **Pinkha écrit les deux** ; `created` = l'heure murale de `pinkha_created`
  dans **son propre décalage**, tronquée à la minute.
- **Détection, à la lecture** : on recalcule l'heure murale de
  `pinkha_created` **dans son décalage stocké** (jamais dans le fuseau
  courant), tronquée à la minute.
  - égale à `created` → rien n'a bougé, **quel que soit le fuseau actuel** ;
  - différente → quelqu'un a modifié `created` dans Obsidian : **la
    modification gagne**. La nouvelle heure murale est lue **dans le décalage
    stocké**, et les deux clés sont réécrites. (Choix déterministe : c'est le
    seul qui reste juste quand la modification et la lecture se font dans
    deux fuseaux différents.)
- Une note sans `pinkha_created` (écrite par Obsidian) prend l'instant de son
  heure murale dans le fuseau courant, et ce décalage est alors fixé.
- `≅` (§ 2) compare les instants ; `created` est dérivé.
- Même schéma pour `published` / `pinkha_published`, et pour une colonne Date
  d'un livre si elle porte une heure.

> ⚠️ **Le défaut écarté** (relevé par Pinkha Manager) : comparer dans le fuseau
> *courant* fait passer un voyage pour une modification. Écrite à Paris
> (`09:30`, `08:30Z`), relue à Montréal, l'heure murale recalculée vaut
> `03:30` ≠ `09:30` → « modifiée », instant décalé de six heures et réécrit à
> tort. Le passage à l'heure d'été ferait de même, deux fois par an, sur toutes
> les feuilles.

**Test de propriété (phase 1)** : un aller-retour sous `TZ=Europe/Paris` puis
`TZ=America/Montreal` (et à travers un changement d'heure d'été) ne réécrit
**rien**.

## 17. `.base` : n'écrire que si le sens change, et dans la forme d'Obsidian

Obsidian réécrit un `.base` à l'ouverture (§ 15). Sur un vault partagé, une
comparaison au texte produirait une **écriture en boucle** — Pinkha écrit sa
forme, Obsidian la normalise, Pinkha la réécrit… — chaque tour transporté par
iCloud, et avec deux appareils ouverts, des copies en conflit.

**Invariant : Pinkha n'écrit un `.base` que si son *sens* change.** L'égalité
sémantique (YAML lu, clés et listes comparées, guillemets et ordre ignorés)
s'applique **avant d'écrire**, pas seulement en lecture.

**Et quand il écrit, il écrit la forme normalisée d'Obsidian**, pour que la
réécriture à l'ouverture soit sans effet :

- au premier niveau, **les clés inconnues d'abord**, dans leur ordre (le bloc
  `pinkha:` arrive donc en tête), **puis** `filters`, `formulas`,
  `properties`, `views` — ce n'est **pas** l'ordre alphabétique (`pinkha`
  précède `filters`) ; règle exacte au § 18 ;
- les guillemets d'Obsidian : aucun quand la valeur n'en exige pas, doubles
  sinon, simples quand la valeur contient `"` mais pas `'` ;
- les chemins de propriété comme Obsidian les écrit (`groupBy.property:
  Statut`, pas `note.Statut`) ; `note["Lu le"]` reste tel quel dans `sort` —
  mais Obsidian y lit une propriété **nommée** `note["Lu le"]` (§ 18).

**Test à verrouiller (phase 1)** : un `.base` écrit par Pinkha, ouvert dans
Obsidian (VM `pinkha-obsidian`), **garde la même empreinte** (SHA-256). Les
fichiers d'exemple réécrits par Obsidian le 2026-12-16 servent de référence de
la forme normalisée.

## 18. Phase 1B — ce que le codec des livres a établi (2026-12-16)

Codec : `src/infrastructure/vault/book_format/`. Les deux `.base` réécrits par
Obsidian sont les fixtures de `tests/fixtures/vault_book/obsidian/` ; le
codec les reproduit **octet pour octet**.

### 18.1 La forme normalisée d'Obsidian, lue dans son code

La différence entre les exemples et leur réécriture laissait des règles à
deviner. Elles ont été lues dans le paquet d'Obsidian lui-même
(`QueryConfig.getSerializable`, la sérialisation d'une vue, `stringifyYaml`).

| Élément | Règle |
|---|---|
| bibliothèque YAML | le paquet npm `yaml` (v2), schéma *core* YAML 1.2, appelé avec `lineWidth: 0` (aucun repli de ligne) et `nullStr: ""` |
| premier niveau | clés inconnues dans leur ordre, puis `filters`, `formulas` (si non vide), `properties`, `views`, `newItemFolder`, `newItemTemplate` ; `display` est versé dans `properties.<id>.displayName` puis supprimé ; `summaries` garde sa place |
| une vue | `type`, `name`, `filters`, `groupBy`, `groupOrder` (seulement avec `groupBy`), `order`, `sort`, `limit` (si > 0), `summaries`, puis les clés inconnues (`pinkha_*`) dans leur ordre |
| une entrée de `properties` | ses clés inconnues, puis `displayName` en dernier ; une entrée vide disparaît |
| chemins de propriété (`order`, `sort`, `groupBy`, clés de `summaries`) | `note.X` devient `X`, sauf si `X` commence par `file.`, `formula.` ou `note.` |
| guillemets | aucun si possible ; doubles sinon ; **simples** si la valeur contient `"` sans `'` ; toujours quand le schéma *core* lirait autre chose qu'un texte (`true`, `12`, `1.5`, `null`, `~`, `.inf`) — une clé `"2"` comprise |
| texte sur plusieurs lignes | bloc littéral `\|`, `\|-` ou `\|+` |
| nombres | comme `String(nombre)` en JavaScript (`1e+21`, `1e-7`) |

### 18.2 `note["Lu le"]` dans `sort` n'est pas un tri sur `Lu le`

Dans `order`, `sort` et `groupBy`, Obsidian attend un **identifiant de
propriété** (`Lu le`, `note.Lu le`, `file.name`, `formula.x`), pas une
expression. `note["Lu le"]` y désigne une propriété **nommée**
`note["Lu le"]`, qui n'existe pas : la vue « Essai : clé sort » de l'exemple
ne triait vraisemblablement rien (L8 n'a pas été noté au § 15). Pinkha écrit
donc le tri natif avec le nom nu (`property: Lu le`), comme l'interface
d'Obsidian (L9 : `property: Pages`). La syntaxe `note["…"]` ne sert que dans
les **expressions** (filtres, formules).

### 18.3 Ce que Pinkha écrit, et ce qu'il garde

- **Rien ne bouge sans changement de sens.** Le tri, les filtres, le type
  d'une vue qui se relisent à l'identique restent écrits tels quels. Une vue
  de l'exemple qui garde un tri sur colonne dans `pinkha_sort` (format d'avant
  le § 15) le garde donc, jusqu'à ce que son tri change dans Pinkha.
- **Tris (O8-C)** : tous sur des colonnes → `sort:` natif seul. Dès qu'une
  source propre à Pinkha est là (`created`, `published`,
  `manual_then_created`) → `pinkha_sort` porte **toute** la liste, dans
  l'ordre de priorité, et `sort:` les tris sur colonnes. À la lecture, si le
  `sort:` natif ne correspond plus aux tris sur colonnes de `pinkha_sort`, le
  tri a été changé dans Obsidian : **le natif gagne**. Les entrées natives sur
  autre chose qu'une colonne (`file.mtime`, une formule) sont gardées.
- **Filtres** : un élément du `and:` que Pinkha ne sait pas lire est gardé,
  après les siens ; un `or:` / `not:` est gardé entier.
- **Formules** : Pinkha ne possède que celles des rollups `Count`
  (`<relation>.length`, nom de formule dans `schema[].formula`). Les autres —
  dont `pinkha_publication` de l'exemple — sont gardées telles quelles et
  **pas engendrées**.
- **Nom de la colonne Titre et d'un rollup `Count`** : le `displayName` de
  `properties` l'emporte sur `schema[].name` (un en-tête renommé dans
  Obsidian).
- **Calendrier** : `type: calendar` (O9-B) se lit comme un calendrier et se
  réécrit en O9-A.
- **Une référence vers aucune colonne** (rollup, tri, filtre, regroupement)
  s'écrit par son UUID, qui se relit.
- **Identifiants provisoires** (§ 5.2) pour un livre, une colonne ou une vue
  sans `id` : UUID v5 (dossier ; id du livre + nom ; id du livre + nom +
  rang). Ils ne sont **pas** écrits tant qu'ils restent provisoires.
- **Titre du livre** : `pinkha.title` seulement si son Markdown en ligne
  diffère du nom du dossier (O7-C).

### 18.4 Dates avec heure d'une colonne

Le § 16 dit « même schéma » sans nommer la clé de l'instant. Retenu :
**`pinkha_instant_<Nom>`** (`Lu le` → `pinkha_instant_Lu le`). Une colonne ne
commence jamais par `pinkha_` (§ 9.6), et ce préfixe ne recoupe aucune clé de
feuille (`pinkha_order`, `pinkha_theme`…), alors que `pinkha_<Nom>` le ferait
pour une colonne nommée `order`. Une date seule (`YYYY-MM-DD`) garde une clé
unique.

### 18.5 Renommer une colonne

`plan_column_rename` rend le livre renommé, le `.base` avec
`renamed_from`, et pour chaque ligne qui porte la clé une modification
**`Rename { from, to }`** (la clé change de nom **sur place**, sa source
reste intacte, § 1.2) — ou `Remove` quand la ligne porte déjà le nouveau nom.
La clé d'instant d'une date suit. Après une coupure, `resume_rename_edits`
finit le travail à la réindexation. Le Titre (nom du fichier) et un rollup ne
touchent aucune ligne.

### 18.6 Restes connus

- `should_write` renvoie une **erreur** (et n'écrit rien) si le fichier
  existant n'est pas du YAML valide ou n'est pas un `.base` de Pinkha.
- Le test de propriété des fuseaux (§ 16) porte sur des **décalages fixes**
  (Paris, Montréal…). Le passage à l'heure d'été d'un vrai fuseau exige une
  base de fuseaux (`chrono-tz`) que le dépôt n'a pas ; `LocalZone` passe par
  le fuseau du système.
- Une vue sans `views` du tout : Obsidian y ajoute une vue par défaut ;
  le codec ne l'imite pas (un livre Pinkha a toujours au moins une vue).
- L'émetteur YAML est l'émetteur partagé du vault,
  `src/infrastructure/vault/yaml.rs` (`book_format::yaml` n'en est qu'un
  réexport).

## 19. Phase 1A — ce que le codec des feuilles a établi (2026-12-16)

Codec : `src/infrastructure/vault/leaf_format/` (issue #420). Partagés avec
le codec des livres : `vault/yaml.rs` (l'émetteur d'Obsidian, § 18.1),
`vault/dates.rs` (§ 16), `vault/error.rs`, et `vault/file_name.rs` (§ 3).

### 19.1 Lecture des blocs : un scanner ligne à ligne, pas `pulldown-cmark`

Le critère décisif est l'aller-retour octet pour octet (§ 1.2) : chaque
octet du fichier appartient à un bloc ou à un intervalle entre deux blocs, et
se réécrit tel quel. Un analyseur CommonMark normalise ce qu'il faut garder
(lignes paresseuses, blancs) et ignore les formes d'Obsidian (encadrés,
wikiliens, `^id`) et les marqueurs de Pinkha. Le scanner lit **strictement**
ce que l'écrivain produit, plus les graphies courantes d'Obsidian ; tout le
reste devient un bloc brut. Une erreur de lecture ne peut donc coûter que de
l'interprétation, jamais des octets.

### 19.2 Le frontmatter

- Ordre écrit : `id`, `title`, `icon`, `cover`, `created`,
  `pinkha_created`, `published`, `pinkha_published`, `pinkha_pinned`,
  `pinkha_order`, `pinkha_locked`, `pinkha_theme`, `pinkha_accent`,
  `pinkha_direction`, `pinkha_notion_id`, les 12 `pinkha_reader_*` (ordre du
  § 4.2), `pinkha_deleted`, puis les valeurs de colonnes d'une ligne de
  livre (codec des livres, dans l'ordre des colonnes).
- Guillemets : la forme d'Obsidian (§ 18.1), comme pour les `.base` —
  **valeurs de colonnes comprises** (§ 4.3, aligné le 2026-12-16) : un seul
  émetteur, `vault/yaml.rs`, écrit tout le frontmatter.
- Une clé **inchangée** garde son texte exact ; une clé inconnue garde sa
  place. Une clé nouvelle de Pinkha va après la dernière clé de Pinkha qui
  la précède dans l'ordre ci-dessus ; s'il n'y en a aucune, en tête.
- Un frontmatter qui ne se découpe pas clé par clé (JSON, mapping en ligne)
  se réécrit **en entier** quand il change : clés de Pinkha, puis les autres.
- `pinkha_pinned` et `pinkha_deleted` sont des instants écrits tels quels
  (pas de paire heure murale).
- Un frontmatter invalide est une erreur typée (`InvalidYaml`) ; un
  frontmatter qui n'est pas un mapping aussi (`InvalidValue`).

### 19.3 Dates (§ 16, précisions)

- **Quel décalage à l'écriture** : un instant en UTC (`Z`, `+00:00` — la
  forme des horloges de l'app) n'a pas encore de décalage choisi : il est
  écrit dans le décalage du fuseau d'écriture **à cet instant**. Tout autre
  décalage est gardé. Un instant relu dans le fichier n'est jamais
  re-localisé.
- Un `created` sans heure (`2026-12-01`) d'une note d'Obsidian se lit à
  minuit dans le fuseau de lecture.
- Une heure murale modifiée dans Obsidian, ou un `title` que le renommage
  contredit, marque la lecture `edited_outside` : la prochaine écriture
  réécrit les clés, même sans autre changement.
- Le fuseau est **toujours** un paramètre (`WallClockZone`, partagé avec
  le codec des livres ; il donne aussi le décalage **à un instant**, pour
  localiser). `chrono-tz` est refusé par `cargo audit` (non maintenu) : les
  tests de fuseau ont leurs propres règles de Paris et de Montréal
  (`tests/vault_support/zones.rs`), changements d'heure compris — Paris →
  Montréal, et à travers les quatre changements de 2026. Le reste du § 18.6
  sur les fuseaux est ainsi levé pour les feuilles.

### 19.4 Blocs : précisions et ajouts

| Point | Retenu |
|---|---|
| ligne vide **entre** deux blocs | seulement entre éléments de liste **de même nature** (puce/puce, numéro/numéro, case/case) — c'est ce que montre l'exemple ; le § 6.1 disait « de même profondeur » |
| ligne vide **dans** un bloc | une ligne `<br>` seule (une vraie ligne vide couperait le bloc) |
| fermeture des enfants (O12) | `<!-- /pinkha:children -->`, comme l'exemple vérifié ; la graphie `<!-- pinkha:/children -->` de la grammaire du § 6.6 est lue aussi |
| sous-page, livre ou embed **hors du vault** | marqueurs `<!-- pinkha:leaf id="…" -->`, `<!-- pinkha:book id="…" -->`, `<!-- pinkha:embed url="…" -->` (une URL sans schéma ou avec des blancs) |
| `^id` | en fin de ligne pour paragraphe, titre, élément de liste ; sur sa propre ligne pour tout le reste (image, embed, sous-page, livre, séparateur, code, verset, bloc brut) |
| attributs + `^id` d'un élément de liste | `- texte <!-- pinkha:block … --> ^id`, sur la dernière ligne du texte |
| verset sans texte en cache | `> [!verse] <référence> — La Bible ONT` puis le lien ; le texte vient du cache (`passage`) à la lecture |
| verset, image, code… avec enfants | marqueurs `pinkha:children` après le bloc |
| largeur d'image relue | ≤ 360 px : Small ; ≤ 720 px : Medium ; au-delà : Full (la source garde la valeur d'Obsidian) |
| code ` ```dataview ` | relu comme bloc **Code**, pas brut : le texte est gardé sans perte, et la clôture aussi tant qu'il ne change pas (écart au § 6.8) |
| couleur hors palette | `<span class="pinkha-<nom>">` (O1-C), relu |
| `title` sur plusieurs lignes | `<br>` |

### 19.5 Échappements ajoutés au § 7.4

- `$` toujours (un `&#32;` ou un délimiteur peut séparer `$` du blanc qui
  le suit, et `$x$` est une formule) ;
- `!` et `^` en fin de segment, devant un autre segment (`![`, `^[`) ;
- en début de ligne : `-`, `+`, `=` et `1.` / `1)` (liste, titre souligné) ;
- espace ou tabulation en **bord de ligne** : `&#32;` / `&#9;` ;
- « blanc » veut dire espace ou tabulation : une espace insécable est du texte.
- le libellé d'un lien commence après son `[` : un `#` en tête de libellé
  n'y est **pas** un tag, même derrière un blanc (`[#a1](…)`), et l'écrivain
  l'échappe d'après le caractère qui le précède dans le texte (#429).
- en tête du libellé d'un lien, ce qui lirait comme un bloc une fois le
  libellé en début de ligne : `!` → `\!` (`> [!…` est l'en-tête d'un
  encadré) et `]` → `&#93;` (`- [\] ` serait une case au statut `\`) (#454).

### 19.6 Identifiants

- Espace des identifiants provisoires (§ 5.2) : `UUID v5(NAMESPACE_URL,
  "https://pinkha.app/vault")`.
- Un bloc référencé : `UUID v5(id de la feuille, "^" + id court)` ; sinon
  `UUID v5(id de la feuille, "2.0.1")` (§ 8.2).

### 19.7 Le modèle (§ 11)

- **Ajoutés** : `BlockContent::Raw { markdown }` et `InlineStyle::Raw`
  (dans `chaqaq`). Les miroirs Swift (`BlockContentFfi`, `InlineStyleFfi`)
  ne les connaissent **pas encore** : à faire avant que le store du vault ne
  serve ces blocs à l'app (phase 2).
- **Pas ajouté** : `Leaf.extra_frontmatter`. Les clés inconnues vivent dans
  la source gardée par l'adaptateur (`LeafSource`, rendue par la lecture et
  redonnée à l'écriture), comme la source des blocs : Pinkha ne les modifie
  jamais, et le domaine n'a pas à les porter.

### 19.8 Ce qu'Obsidian pourrait lire autrement

Le lecteur de Pinkha est plus souple que CommonMark sur l'emphase (il ne
regarde que les blancs, pas la ponctuation autour des `*`). L'aller-retour
dans Pinkha est exact ; dans Obsidian, deux cas rares s'affichent mal :
deux segments voisins sans style commun (`*a****b***`) et un `**` collé à une
ponctuation suivie d'une lettre. Non vérifié dans Obsidian.

### 19.9 Les fichiers d'exemple

Les fichiers des options **retenues** (§ 16), `Tous les blocs` et sa
sous-page, et l'étagère `Recettes/` sont passés au schéma de dates du § 16
et aux guillemets d'Obsidian ; `![[Recettes/Pain]]` y devient `![[Pain]]`
(le chemin le plus court, § 5.3). Ce sont maintenant **exactement** les
octets qu'écrit le codec. Les options écartées gardent leur forme : elles
servent de test de lecture.

Les lignes des livres d'exemple (`Lectures/*.md`, `Auteurs/*.md`), la
sous-page `Lectures/Dune/Notes de lecture.md` et la feuille du compost sont
passées au schéma du § 16 par le codec lui-même (une écriture forcée, rien
d'autre de changé) : un instant relu dans la clé murale garde son décalage
(`+00:00`), il n'est jamais re-localisé (§ 19.3).

## 20. Phase 1C — le store du vault (2026-12-16)

Code : `src/infrastructure/vault/store/` (issue #425). `MarkdownVaultStore`
implémente les trois ports — `LeafRepository`, `BookRepository`,
`ShelfRepository` — sur un dossier : les use cases tournent sans
changement. Le FFI reste sur SQLite (phase 2).

```
use cases ─► ports ─► MarkdownVaultStore ─► leaf_format / book_format
                          │          │
                VaultFileSystem    Index (SQLite, hors du vault)
             (std::fs, mémoire ;
              phase 2 : NSFileCoordinator)
```

### 20.1 L'API

| Élément | Rôle |
|---|---|
| `MarkdownVaultStore::open(fs, index_path, zone)` | ouvre le vault, indexe tout, n'écrit rien |
| `MarkdownVaultStore::in_memory()` | vault et index en mémoire (tests) |
| `rebuild_index()` | relit tout le vault ; finit un renommage de colonne interrompu |
| `search_leaves(query)` | recherche titre + texte par l'index (repli des accents de l'app) |
| `leaf_path` / `shelf_path` / `book_path` | où vit un élément (outils, tests) |
| `VaultFileSystem` | `read_bytes` (et `read`, décodé en UTF-8 côté Rust), `read_many` (un lot), `write_atomic_if` (et `write_atomic`), `create_dir_all`, `list`, `stat` (genre, date, taille, téléchargement, conflit ; `kind` et `modified` en dérivent), `walk` (tout l'arbre en un appel), `rename` (n'écrase jamais), `move_to_trash` (purge seulement), `remove_empty_dir` (un dossier vide seulement) — **aucune méthode de suppression** (§ 20.6). `walk` et `read_many` ont une implémentation par défaut (un appel par élément) ; l'adapter FFI de la phase 2 les fait en un lot coordonné |
| `StdFileSystem`, `MemoryFileSystem` | disque (fichier temporaire + rename ; corbeille du système, ou `with_trash_folder` pour les tests), mémoire (journal des écritures, liste de la corbeille ; simule un fantôme iCloud, un conflit, une écriture d'une autre app ; horloge strictement croissante) |
| `Fingerprint` | SHA-256 des octets, hexadécimal minuscule : l'empreinte de l'index **et** celle que `write_atomic_if` compare — Swift la recalcule avec CryptoKit (phase 2, § 4.3) |
| `VaultCondition` | `NotDownloaded` (fantôme : rien lu, rien écrit) et `Changed` (l'empreinte attendue ne correspond plus) : deux erreurs typées portées par un `io::Error`, que le store reconnaît (`VaultCondition::of`) |

### 20.2 L'index

- **Hors du vault** (`index_path`) : un SQLite synchronisé par iCloud se
  corrompt, et `.pinkha/` ne porte que des caches de contenu (§ 2.6).
- Par feuille, étagère, livre : le chemin, l'endroit (vivant / compost) et
  ce que `list()`, l'instantané de la Library, les tris et la recherche
  lisent sans ouvrir le fichier (titre, icône, dates, épingle, ordre,
  `notion_id`, texte plié, valeurs d'une ligne). Une table `links`
  (source → cible) donne les rétroliens du § 5.4.
- **Reconstructible** : `rebuild_index()` le refait depuis les fichiers.
  Deux tables seulement ne se reconstruisent pas, et leur perte est ce que
  le format permet déjà : `block_ids` (l'id d'un bloc non référencé à
  travers une sauvegarde, N1 — valable pour le seul texte pour lequel il a
  été fait, § 20.9) et `entries` (l'id d'une ligne quand il diffère de
  celui de sa feuille, § 9.1).
- **Lecture du dossier** (§ 2) : `X/` à côté de `X.md` = sous-pages ; un
  dossier avec un `.base` Pinkha = un livre (`<dossier>.base` d'abord) ;
  tout autre dossier = une étagère. `.`-quelque chose et `_assets/` (à la
  racine) ne sont jamais lus comme feuilles vivantes ; `.trash/` est lu à part, comme le Compost (§ 20.6). Un `.md` illisible (frontmatter invalide)
  reste hors de l'index, et intact.
- Un fichier renommé ou déplacé hors de l'app est retrouvé par son `id` :
  un `load` qui ne trouve plus le fichier relance la lecture du vault.

### 20.3 Décisions prises là où la spec se taisait

| # | Point | Retenu |
|---|---|---|
| S1 | Date du compost d'une étagère | `deleted:` dans son `.pinkha.yaml` |
| S2 | Date du compost d'un livre | `pinkha.deleted` dans son `.base` |
| S3 | Nom déjà pris dans le compost | suffixe (`.trash/Note 2.md`) ; la restauration retrouve le nom tiré du titre |
| S4 | Dossier d'origine disparu à la restauration | le plus proche dossier vivant au-dessus, sinon la racine |
| S5 | Dossiers miroirs vides laissés dans le compost | retirés quand un élément en revient ou part à la corbeille du système ; seulement un dossier **vide** (`remove_empty_dir`), aucun fichier touché |
| S6 | Feuille dont le nom est celui d'un dossier existant | la feuille prend le suffixe (l'écrivain ne renomme pas un dossier existant) |
| S7 | Cache des versets (O4) | `passages/<uuid v5 de la référence>.json` = `{reference, passage}` **dans le dossier de caches de l'app** (`open_vault(…, cache_dir)`), hors du vault depuis la phase 2 (R5, décision 4 de `PHASE-2-VAULT-APP.md` § 10 : un cache ne voyage pas par iCloud) ; `.pinkha/passages/` seulement pour un store ouvert sans caches (outils, tests). La clé ne dépend que de la référence (la lecture ne connaît qu'elle), l'empreinte est dans le contenu ; écrire le cache n'échoue jamais une sauvegarde |
| S8 | Id provisoire et déplacement | Pinkha écrit l'`id` d'une étagère dans son `.pinkha.yaml` avant de la déplacer ; les notes sans `id` d'un dossier déplacé changent d'id provisoire (rien ne les référençait) |
| S9 | Lien sans alias vers une feuille renommée | suit le nouveau nom (`[[Nouveau]]`), comme Obsidian ; un lien avec alias garde son texte (`[[Nouveau\|texte]]`) |
| S10 | Renommage de colonne, réécriture des lignes | par l'écrivain des feuilles : l'ancienne clé est retirée, la nouvelle placée dans l'ordre des colonnes — **pas sur place** comme le dit le § 18.5 (il faudrait un renommage de clé dans la source du frontmatter : à faire) |

### 20.4 Le contrat (Liskov)

`tests/contract_repositories.rs` : **50 vérifications** des trois ports,
écrites une fois et jouées contre **trois** backends — les stores SQLite
(un fichier partagé, comme `PinkhaApi`), le vault en mémoire, le vault sur
disque. 150 sur 150 passent. Trois vérifications disent leur écart avec
`is_vault()` ; les voici, avec les autres différences voulues :

| Écart | SQLite | Vault | Pourquoi |
|---|---|---|---|
| Composter une étagère (O13) | l'étagère seule ; ses feuilles remontent à la racine | le dossier entier, feuilles et sous-étagères | décision O13 |
| Purger une étagère | feuilles et sous-étagères relogées | le dossier et son contenu vont à la corbeille du système | ce qui est au compost part avec lui |
| `delete_book_cascade` | compte les feuilles des lignes | rend 0 : les lignes sont parties avec le dossier | une ligne et sa feuille sont un seul fichier (§ 9.1) |
| Ligne sans feuille (`add_entry`) | ligne de tableau | un fichier au corps vide ; `leaf_id: None` tant que l'index s'en souvient | § 9.1, § 12 |
| `Entry.id` ≠ `Leaf.id` | gardé | gardé par l'index ; après reconstruction, `Entry.id` = `Leaf.id` | § 9.1 |
| Jeter la feuille d'une ligne | la ligne reste | la ligne part au compost avec elle | un seul fichier |
| Relier une feuille à un livre | elle reste dans son étagère, et quitte un autre livre (#542) | elle va dans le dossier du livre (et quitte un autre livre) | § 9.8 |
| Ligne retirée d'un livre | supprimée | devient une feuille volante à la racine ; une ligne compostée puis purgée (`purge_entry`) va à la corbeille du système | jamais de suppression |
| Purger (feuille, livre, étagère, ligne, vider le compost) | suppression dans la base | **déplacement vers la corbeille du système** ; refusé → l'élément reste, erreur `TrashUnavailable` | Pinkha ne supprime aucun fichier (§ 20.6) |
| `move_to_shelf` vers une étagère inconnue, étagère créée sous un parent inconnu | accepté | `NotFound` | un dossier n'existe pas par son id |
| Déplacer une étagère dans elle-même | accepté | `InvalidOperation` | un dossier ne s'y met pas |
| Sous-page rangée dans une étagère | garde son parent | perd son parent | son dossier n'est plus celui du parent |
| `Leaf.created_at`, `Book.created_at` au `load` | `None` si jamais fixé | toujours rempli (la date du fichier) | le fichier la porte |
| Ordre des lignes | ordre d'insertion | celui de l'app tant que l'index s'en souvient, puis par création | un dossier n'a pas d'ordre (N8) |
| Nom de colonne réservé (§ 9.6) | accepté | `InvalidOperation` | il écraserait une clé de la feuille |

### 20.5 Restes connus

- Le renommage de clé sur place (S10).
- ~~La reconstruction complète à l'ouverture~~ : incrémentale depuis R3
  (§ 20.8).
- `book_schema` relit le `.base` une fois par opération ; un cache entre
  opérations viendra avec la mesure.

### 20.6 La purge va à la corbeille du système, et le Compost est `.trash/` (2026-12-16)

Deux décisions de Gloire, issue #436.

**1. Pinkha ne supprime jamais un fichier de l'utilisateur, même à la purge.**

- Le port `VaultFileSystem` n'a plus de méthode de suppression :
  `remove_permanently` devient `move_to_trash(path) -> TrashOutcome` (où le
  système a mis l'élément, quand il le dit). Il ne reste que
  `remove_empty_dir`, qui refuse tout dossier non vide (les dossiers miroirs
  vides de S5).
- `StdFileSystem` : la Corbeille de l'utilisateur sur **macOS 15+**, par
  `/usr/bin/trash` (`NSFileManager.trashItem`, il dit où il a mis l'élément) ;
  **`Unsupported`** ailleurs, et avant macOS 15. Le crate `trash` a été
  écarté : il se décrit lui-même comme « Unmaintained », et le dépôt a déjà
  vu `cargo audit` refuser un crate non maintenu (`chrono-tz`) ; un appel
  Objective-C écrit à la main exigerait du code `unsafe`, que le dépôt n'a
  nulle part. `with_trash_folder` remplace la corbeille par un dossier, pour
  que les tests ne remplissent pas la vraie Corbeille.
- **iOS** : `FileManager.trashItem(at:resultingItemURL:)` existe depuis
  iOS 11. Il passera par le FFI avec `NSFileCoordinator` (phase 2). **À
  vérifier sur l'appareil en phase 2, par un test instrumenté** : un élément
  d'un dossier iCloud Drive arrive-t-il dans « Supprimés récemment » ?
  Rien ici ne le suppose.
- **Règle d'échec** : si le déplacement échoue ou n'est pas possible,
  l'élément **reste dans `.trash/`**, intact, et la purge rend
  `PinkhaError::TrashUnavailable { path, detail }` (FFI : `Storage`,
  réessayable). Jamais de repli sur une suppression. Une feuille avec
  sous-pages : les sous-pages d'abord, puis le fichier ; un refus au second
  temps laisse la feuille au compost et ses sous-pages dans la corbeille du
  système, d'où elles se récupèrent.
- Un test (`no_code_path_in_the_vault_can_delete_a_file`) lit les sources de
  `src/infrastructure/vault/` : aucun appel de suppression hors du port, et
  dans le port, seulement `remove_dir` (dossier vide) et le fichier
  temporaire d'une écriture atomique ratée. Un autre vide tout le compost et
  retrouve chaque texte, dans le vault ou dans la corbeille.

**2. Le Compost est `.trash/`, partagé avec Obsidian** (§ 2.5).

- `.compost/` est renommé `.trash/` partout ; la règle « ignorer `.trash/` »
  s'inverse : `.trash/` est **lu comme le Compost**, hors de la Library
  vivante et de la recherche.
- Obsidian range ses fichiers à plat (**non vérifié**). Pinkha lit tout ce
  qui est dans `.trash/`. L'origine d'une feuille jetée, pour la restaurer :
  1. celle dont **l'index** se souvient (Pinkha l'enregistre quand il jette ;
     une réindexation retient où vivait chaque feuille avant de relire, donc
     une feuille qu'Obsidian a jetée revient dans son dossier) ;
  2. sinon le **chemin miroir** que Pinkha écrit ;
  3. un fichier jeté par Obsidian sans origine connue revient **à la racine**
     (son chemin miroir est la racine), ou au plus proche dossier vivant.
- Pinkha continue d'écrire le chemin miroir pour ses propres gestes ; la
  restauration d'Obsidian ne regarde pas le chemin.
- Une étagère ou un livre jetés par Obsidian (le dossier entier, `.pinkha.yaml`
  ou `.base` compris) se lisent comme une étagère ou un livre au compost.
  Un dossier jeté sans ces fichiers se lit feuille par feuille.
- **Décidé ici** : vider le compost purge les **éléments de Pinkha** (feuilles,
  livres, étagères), y compris les notes qu'Obsidian y a mises. Les autres
  fichiers de `.trash/` (une image, un `.canvas` jetés dans Obsidian) ne sont
  pas des éléments du Compost : Pinkha ne les montre pas et ne les déplace
  pas.
- Pas de migration de `.compost/` : rien n'a été livré avec ce nom.

### 20.7 Les fantômes iCloud (phase 2, R2)

`PHASE-2-VAULT-APP.md` § 3.2. **Un fantôme n'est pas une suppression.**

- Le port signale un fichier dont les octets ne sont pas sur l'appareil :
  `stat` rend `Download::NotDownloaded`, `read` et `write_atomic_if` lèvent
  `VaultCondition::NotDownloaded` sans rien lire ni écrire.
- À la lecture du vault, un fantôme garde l'enregistrement que l'index avait
  **au même chemin** (titre, icône, dates, liens), marqué `available = false` ;
  inconnu, il reçoit un enregistrement provisoire (titre = nom du fichier,
  id provisoire). `unavailable_leaves()` les donne à l'app.
- Toute écriture qui passerait par un fantôme est refusée
  (`PinkhaError::NotDownloaded`) : sauvegarde, renommage, compost,
  restauration, et renommage d'une feuille qu'il lie.
- Étagère dont le `.pinkha.yaml` est fantôme, livre dont le `.base` l'est :
  ils gardent leur enregistrement ; un renommage de colonne attend ses lignes
  fantômes.

### 20.8 L'index incrémental (phase 2, R3)

`PHASE-2-VAULT-APP.md` § 7.1. L'ouverture ne reconstruit plus l'index : elle
le **rattrape**.

- Table `files` : par chemin suivi (feuilles, `.base`, `.pinkha.yaml`,
  dossiers vivants ; tout `.trash/`), la date (ms), la taille, l'état de
  téléchargement, le conflit, l'empreinte. Table `unresolved_links` : les noms
  qu'une feuille n'a pas pu résoudre.
- `refresh(paths)` : un `walk`, la comparaison avec `files`, un `read_many`
  de ce qui a changé ; un changement de **structure** (un dossier, un `.md`
  qui apparaît ou disparaît, un `.base`, un `.pinkha.yaml`) relit le dossier.
  Puis les liens qui peuvent se résoudre autrement sont relus.
- **Invariant, prouvé par un test de propriété** : pour toute suite de
  changements faits par d'autres apps, `refresh` donne l'index que donne une
  reconstruction complète. Ce qu'il ne sait pas trancher (un `id` revendiqué
  deux fois, un `id` changé, un très gros changement), il le passe à une
  reconstruction.
- Reconstruction complète : premier passage, index d'une autre version,
  `rebuild_index()`. Elle lit aussi en un `walk` et un `read_many`.
- `load` d'un fichier introuvable : `refresh` de son dossier, puis du vault.
- Dossier copié (même `.pinkha.yaml` ou `.base`) : la copie reçoit un id
  provisoire, comme une feuille (§ 5.1), au lieu d'écraser l'original.

### 20.9 La garde d'empreinte (phase 2, R4)

`PHASE-2-VAULT-APP.md` § 4.3. **Une sauvegarde n'applique jamais le modèle
de l'éditeur sur un fichier changé ailleurs.**

- Le store retient l'empreinte (SHA-256) du texte que chaque `load` a servi.
  `save` refuse — `PinkhaError::Conflict { leaf_id }`, rien d'écrit — quand
  le fichier tient autre chose.
- Toute écriture de feuille est conditionnelle (`write_atomic_if`) : elle ne
  remplace que les octets dont elle repart.
- « Garder les deux » : `keep_both` (la version de l'éditeur) et
  `keep_version_copy` (le texte d'une autre version), en nouvelle feuille à
  côté de l'originale, nouvel `id`, titre suffixé.
- **La garde passe aussi avant l'édition** (issue #474) :
  `ensure_unchanged_since_served(id)` compare l'empreinte servie au texte du
  fichier **avant** qu'une édition ne relise la feuille, et rend `Conflict`
  s'ils diffèrent. Sans elle, une édition de bloc manquait son bloc
  (`NotFound`) avant d'atteindre la garde de `save` : relu depuis un texte
  changé ailleurs, les blocs sans `^id` reçoivent d'autres ids
  (`PHASE-2-VAULT-APP.md` § 4.5). Une feuille jamais servie passe.
- **`block_ids` ne vaut que pour le texte pour lequel il a été fait** : la
  table `block_ids_text` retient, par feuille, l'empreinte de ce texte, et
  une lecture d'un autre texte ne remappe rien. Avant, la première lecture
  après un changement extérieur rendait les ids dérivés, et les suivantes
  (l'index ayant appris le nouveau texte) les remappaient avec la carte de
  l'ancien : deux lectures du même fichier ne donnaient pas les mêmes ids,
  et un bloc né ailleurs pouvait hériter de l'id d'un autre.

### 20.10 Le pont FFI (phase 2, R5)

`PHASE-2-VAULT-APP.md` § 1, § 6.2. `PinkhaApi` porte deux backends : la
bibliothèque classique (par défaut, inchangée) et, sur option, un vault.

- `PinkhaApi.openVault(files:indexPath:cacheDir:)` : `files` est le trait
  étranger `VaultFiles` que l'hôte implémente (S1, `NSFileCoordinator`) ;
  l'index et les caches vivent hors du vault. `pinkha.db` n'est pas ouvert.
- `ForeignFileSystem` (Rust) met les fichiers de l'hôte derrière le port ;
  `LocalVaultFiles` fait l'inverse (un `VaultFileSystem` Rust vu comme
  `VaultFiles`), pour les tests et les outils.
- Les méthodes propres à la base classique (instantanés, restauration,
  relevé, imports, démo) refusent sur un vault ; les méthodes du vault
  (`refresh_vault`, `vault_census`, placeholders, conflits, « garder les
  deux ») refusent sur la base classique. `InvalidOperation` dans les deux cas.
- Erreurs FFI dédiées : `Conflict(id)` (non récupérable) et
  `NotDownloaded(path)` (récupérable).
- `vault_leaf_path(id)` (ajouté par S4) : le chemin du fichier d'une feuille,
  relatif au vault ; l'app en a besoin pour atteindre ses versions en conflit
  (`NSFileVersion`).


### 20.11 Les instantanés du vault (phase 2, R7)

`PHASE-2-VAULT-APP.md` § 6.3, § 6.4. **Un vault effacé se retrouve depuis un
instantané rangé hors de lui.**

- `snapshot_vault(dir, keep)` : un fichier SQLite `vault-YYYYMMDD-HHMMSS.db`
  dans `Snapshots/Vault/<clé>/` (iCloud, ou le repli local), jamais dans le
  vault. Il tient chaque `.md`, `.base` et `.pinkha.yaml` suivi par l'index,
  vivant ou dans `.trash/` : chemin, octets, empreinte, l'élément (feuille,
  livre, étagère) que l'index y voyait. Lu en un `walk` et un `read_many`,
  sous le verrou du store. Une lecture annulée abandonne tout.
- Rotation : les `keep` plus récents, **jamais le dernier qui contient
  quelque chose** — la règle de la base classique, même fonction.
- `inspect_vault_snapshot` ouvre en lecture seule (aucun `-journal` qui
  partirait dans iCloud) et compte les lignes : fantômes compris.
- « Restaurer les feuilles manquantes » (`restore_vault_missing`) : écrit
  seulement ce qui manque — `id` ni vivant ni au compost, octets absents du
  vault, chemin libre —, par le port, **sans jamais remplacer un fichier**
  (copie dans `.pinkha/restore/`, puis `rename`, qui refuse de remplacer).
  Le vault tel qu'il était part d'abord en instantané `…-before-restore`.
- Le relevé du lancement par vault : `vault_launch_record` et
  `evaluate_vault_launch` (`libraryVanished`, `containerReset`,
  `vaultUnreachable`, jamais confondu avec un vault vide).
- Aucune suppression dans le vault : `backup.rs` est sous le test
  `no_code_path_in_the_vault_can_delete_a_file`, comme `ffi/vault_backup.rs`.
  Seule la rotation supprime, et seulement des instantanés (`vault-*.db`),
  dans leur dossier hors du vault.

## 21. Phase 3 — la migration (2026-12-16)

Code : `src/application/migration/` (le use case, ses ports, le plan des
normalisations, le rapport), `src/infrastructure/migration/` (la source
SQLite, les dossiers d'images, le vault écrit puis relu, `≅` sur des
éléments entiers), `src/infrastructure/vault/store/import.rs` (ce que le
store offre à la migration), `src/ffi/migration.rs`, `src/bin/pinkha-migrate.rs`.
Issue #485.

### 21.1 L'ordre

1. **Instantané** `pinkha-YYYYMMDD-HHMMSS-before-vault.db` (`VACUUM INTO`),
   dans le dossier des instantanés classiques — la vue Backup le liste et
   sait le restaurer. **La source est l'instantané**, ouvert en lecture
   seule : la base vivante n'est lue qu'une fois, jamais écrite.
2. **Plan** (pur, testé règle par règle) : les normalisations du § 12 et
   du § 21.3, l'ordre parents d'abord.
3. **Écriture** : étagères ; schémas des livres (deux fois : un rollup nomme
   les colonnes d'un autre livre) ; feuilles **vivantes** en deux passes —
   noms et places d'abord, corps ensuite, pour que chaque lien devienne
   `[[Nom]]` et non un id ; puis le compost, dans un ordre qui le garde
   lisible (§ 21.4) ; les lignes des livres vivants ; les images
   **copiées** dans `_assets/` (jamais déplacées, jamais remplacées).
4. **Relecture** par un store neuf et un index neuf (en mémoire), puis
   comparaison **élément par élément** : feuilles (`leaf_difference`),
   livres (schéma, vues, lignes avec N7/N8), étagères ; manquants et
   inattendus comptés. L'index que l'app ouvrira est reconstruit à la fin.
5. **Rapport** : comptes source / vault, images, écarts par élément (id,
   genre, **champ** — jamais de contenu : un écart de bloc dit
   `blocks[3]: content (Text read back as Raw)`), éléments sautés (genre
   d'erreur seulement), normalisations comptées. « Propre » = zéro écart,
   rien de sauté, aucune image manquante ou différente : **seul état où la
   bascule est proposée**.

### 21.2 Destination et reprise

- Acceptée : un dossier vide (`.DS_Store` toléré), un vault d'Obsidian qui
  n'a que `.obsidian/` (jamais touché), ou une migration interrompue.
  Tout autre contenu : refus **avant** l'instantané.
- Le vault porte `.pinkha/migration.json` (`writing` → `verified` ou
  `mismatched`), écrit avant tout élément. Un dossier marqué `writing` ou
  `mismatched` accepte une nouvelle passe : toute écriture est par id, la
  passe converge sur le même vault (testé : mêmes fichiers, aucun doublon,
  images `already_there`). `verified` refuse : déjà migré.

### 21.3 Normalisations ajoutées au § 12

Comptées dans le rapport sous leur code ; les N1–N11 y sont comptées aussi,
par élément, quand la comparaison s'en est servie.

| Code | Avant | Après |
|---|---|---|
| `M-duplicate-column` | deux colonnes au même nom (casse ignorée) | la seconde suffixée ` 2` |
| `M-empty-column-name` | colonne sans nom | `Colonne` |
| `M-row-title` | titre de la ligne ≠ titre de la feuille | celui de la ligne (§ 9.2) |
| `M-row-created` | `Entry.created_at` ≠ celle de la feuille | celle de la feuille (un fichier, une date) |
| `M-row-leaf-state` | ligne vivante et feuille au compost, ou l'inverse | les deux vivantes : rien de visible ne disparaît |
| `M-dangling-row-leaf` | ligne dont la feuille n'existe plus (purgée) | ligne sans feuille → feuille au corps vide |
| `M-composted-book-rows` | lignes d'un livre au compost | dans son dossier au compost ; une feuille **vivante** y reste vivante, et la ligne devient une feuille qui la lie |
| `M-created-from-index` | feuille ou livre sans `created_at` dans ses données | la date de la colonne indexée (ce que la Library affiche) |
| `M-parent-cleared` | feuille vivante sous un parent absent, au compost, ou dans un cycle | sans parent |
| `M-subpage-shelf` | sous-page hors de l'étagère de son parent | celle du parent (le dossier le dit) |
| `M-shelf-cleared` | feuille vivante d'une étagère au compost | à la racine (là où l'app la montre déjà) |
| `M-composted-leaf-detached` | feuille au compost dont l'étagère ou le parent n'est pas vivant | à la racine du compost |
| `M-shelf-parent-cleared` | étagère sous un parent absent, au compost, ou dans un cycle | à la racine |
| `M-image-path` | bloc image dont le fichier n'est pas un nom nu | gardé tel quel, non copié |

**HEIC** (§ 12, O6-2) : **non converti**, mais **jamais en silence**
(#489). Un HEIC/HEIF copié est un **avertissement**, pas un écart : le vault
relit toujours la bibliothèque à l'identique, le verdict reste propre. Le
rapport donne leur nombre et leurs **noms de fichier** (`<uuid>.heic`,
dernier composant seul — aucun contenu) : ligne `warning` de
`pinkha-migrate`, encadré orange « HEIC photos Obsidian cannot display » de
l'app (`MigrationAssetsFfi.heic_files`). Un HEIC manquant compte comme
manquant, pas comme HEIC.

Conversion des existants : **suite à part**. Il faudrait décoder (ImageIO
côté app, `sips` sur Mac), réécrire le nom dans chaque bloc et couverture
qui le cite — par le store du vault, puisque la base classique n'est jamais
écrite — et revérifier. Pas simple ni sans risque pour un cas absent du vrai
instantané ; les nouvelles images sont en JPEG depuis #489.

### 21.4 Le compost reste lisible

Dans `.trash/`, un `X.md` à côté d'un dossier `X/` se lit « X et ses
sous-pages » : le dossier est alors caché. Chaque écrivain prend un nom
libre, donc ce qui arrive en premier garde son nom :

1. les lignes jetées des livres vivants (leur dossier doit être celui du
   livre, et les lignes du livre doivent les y trouver) ;
2. les livres jetés, puis leurs lignes écrites **dans** leur dossier au
   compost ;
3. les étagères jetées, les plus profondes d'abord ;
4. les autres feuilles jetées, les dossiers les plus profonds d'abord.

Une feuille jetée est écrite **directement** au compost
(`import_composted_leaf`) : elle n'est jamais vivante en chemin, donc aucun
lien écrit entre-temps ne la vise par son nom (il la vise par son id, qui se
relit au compost comme ailleurs).

### 21.5 Défauts du store trouvés en route, corrigés

Chacun trouvé par le test de propriété ou par le vrai instantané :

- **Date de publication sans heure** (`published: 2019-11-06`) : relue comme
  minuit dans le fuseau de lecture, donc changée. Gardée telle quelle
  désormais (un livre dont la date suit une colonne Date en donne). Trouvé
  sur 21 feuilles et 2 livres du vrai instantané.
- **Rollup** : la cible, nommée dans l'autre livre, se relisait en id
  provisoire — perdue au premier rechargement. `book_schema` lit les autres
  livres quand le `.base` a un rollup.
- **Étagère ou livre jeté dans un nom pris** au compost (`Notes 2/`) : se
  relisait `Notes 2`. Le nom est désormais gardé (`.pinkha.yaml` `name:`,
  `.base` `pinkha.title`), à la mise au compost comme à la restauration.
- **Étagère au nom vide** : se relisait `Sans titre`. Un `name: ""` est un nom.
- **Feuille titrée `x.md`** : `[[x.md]]` vise le fichier `x.md` ; le lien
  s'écrit `[[x.md.md]]`.
- **Paragraphe-lien dont le texte ne tient pas dans un alias** (`]]`, `|`) :
  s'écrivait `[[Cible|[[texte]]]]`, illisible. Lien Markdown vers le fichier
  désormais.

### 21.6 Essai à blanc sur données réelles (Mac, 2026-12-16)

Sur des **copies** des instantanés iCloud (`pinkha-*.db`), jamais les
originaux, par `pinkha-migrate` :

| Instantané | Source | Vault | Écarts | Normalisations notables |
|---|---|---|---|---|
| 16 déc. (le plus récent) | 268 feuilles, 8 livres (268 lignes), 0 étagère, compost vide | identique | **0** | 268 `M-entry-id`, 8 `M-page-link-column`, 8 `M-row-title`, 3 `M-row-published`, 3 `M-row-created`, 4 `M-created-from-index` |
| 14 déc. (avec compost) | 266 + 3 au compost, 8 livres (287 lignes) | 288 + 1 | **0** | 20 `M-dangling-row-leaf`, 2 `M-row-leaf-state` |

230 couvertures copiées, aucune manquante, aucun HEIC. ~10 s en release
sur M3 Max (iPhone, coordination iCloud : à mesurer).

## 22. L'ordre de l'onglet Livres (2026-12-17, #515)

L'onglet Livres se trie comme la Library : Manuel, Nom, Créé, Modifié,
Publié. Le tri est fait en Rust (`list_books_sorted`) ; deux données en
dépendent.

### 22.1 L'ordre manuel — `pinkha.order`, écrit seulement s'il change

`Book.manual_order` vit dans la clé `pinkha:` du `.base`, sous `order:`,
comme celui d'une étagère vit dans son `.pinkha.yaml` (§ 2.1). Un livre
jamais placé à la main n'a pas la clé (N7).

- **Une donnée du fichier, pas de l'index seul.** L'ordre doit survivre à
  une reconstruction de l'index et passer d'un appareil à l'autre par
  iCloud ; un index seul le perdrait au premier `rebuild_index`.
- **§ 17 tenu.** `set_manual_order` compare l'ordre voulu à celui de
  l'index, puis à celui du fichier : un `.base` dont l'ordre ne change pas
  n'est pas réécrit. Glisser un livre réécrit les `.base` des livres dont le
  rang bouge, pas tous. La réécriture passe par la forme normalisée
  d'Obsidian (§ 18.1), comme `pinkha.deleted`.
- **Lecture** : un entier ; toute autre valeur se lit comme « pas d'ordre ».
- **Index** : `BookRecord.manual_order`, relu du fichier à chaque lecture du
  `.base` ; `#[serde(default)]` rend lisible un index d'avant ce champ, sans
  hausse d'`INDEX_VERSION` (aucun `.base` antérieur ne portait la clé).

Côté SQLite : colonne `books.manual_order` **et** champ `manual_order` du
blob, écrits dans le même `UPDATE` (`json_set`) — la règle des colonnes
dénormalisées de `CLAUDE.md`. Migration v19.

### 22.2 « Publié », pour un livre — dérivé, jamais écrit

Un livre n'a pas de date de publication à lui. Celle qu'on trie est **la
plus récente date de publication de ses lignes vivantes**, lue comme le tri
« Publié » du livre la lit (une ligne sans date suit sa création) ; un livre
sans ligne suit **sa propre création**, comme une feuille sans date.
`domain::book::latest_publication`. Les dates se comparent en **instants**
(`…+01:00` contre `…Z`), pas en texte.

- **Vault** : calculée à la lecture, depuis les lignes de l'index
  (`published` / `created` de chaque note du dossier). Rien n'est écrit :
  une donnée dérivée dans le `.base` serait fausse dès qu'on publie une
  ligne dans Obsidian.
- **SQLite** : colonne `books.published_at`, recalculée par `save()` depuis
  le blob qu'il écrit — seul écrivain du blob, donc sans dérive possible ;
  remplie par la migration v19 (en Rust : `MAX()` en SQL compare du texte).

## 23. Livre suivant, livre précédent (2026-12-23, #545)

Deux livres se suivent : tourner la dernière feuille de A ouvre la première
de B. **Un seul sens est écrit**, dans le `.base` de A :

```yaml
pinkha:
  next_book: d741d561-…           # Book.id de B
```

Le `.base` de B ne dit rien. « Le précédent de B est A » se **déduit** : deux
clés, une par fichier, finiraient par se contredire dès qu'un seul des deux
fichiers se synchronise.

- **Un id, pas un nom ni un lien** : B peut être renommé, dans Pinkha comme
  dans Obsidian, sans que A soit réécrit.
- **L'id de B doit donc être écrit chez lui.** Un livre sans `pinkha.id` a un
  id provisoire tiré du nom de son dossier (§ 5.2), que le renommer
  changerait. Lier un livre écrit son `pinkha.id` s'il manquait, et un id
  écrit reste écrit, même s'il est égal à l'id provisoire.
- **§ 17 tenu** : lier, délier ou relier à l'identique ne réécrit que les
  `.base` dont `next_book` change, dans la forme normalisée (§ 18.1), comme
  `pinkha.order`. Un livre au compost peut l'être sans en sortir.
- **Lecture tolérante** : une valeur qui n'est pas un UUID se lit « pas de
  suivant ». Un id que rien ne porte (fichier pas encore téléchargé, livre
  supprimé hors de Pinkha) termine la chaîne et **reste écrit**.
- **Conflits** : deux appareils, ou une main, peuvent écrire deux livres de
  même suivant, ou une boucle. À la lecture, les liens sont pris dans l'ordre
  des ids de livre et ceux qui ne tiennent pas avec les précédents sont
  ignorés — le même choix sur tous les appareils (`BookChain::new`). Ils sont
  effacés à la prochaine modification d'un lien.
- **Compost** : un livre composté garde sa clé ; la lecture passe par-dessus
  en suivant son lien, et le restaurer le remet à sa place. Le purger relie
  ses deux voisins.
- **Index** : `BookRecord.next_book_id`. `INDEX_VERSION` passe à 3 : un
  Pinkha plus ancien a pu indexer un `.base` dont un autre appareil avait
  écrit le lien, et ce fichier n'a pas changé depuis.

Côté SQLite : champ `next_book_id` du blob, sans colonne ni migration
(`json_set` pour l'écrire seul, sans toucher `updated_at`).
---

## 24. Tout Markdown, modifiable — l'audit et la cible (2026-12-23)

> Demande de Gloire : « tout ce que Markdown couvre doit être couvert par
> Pinkha ». Le périmètre est **CommonMark 0.31.2** et **GitHub Flavored
> Markdown**, notes de bas de page comprises. Ce tableau dit où l'on en est et
> quand c'est fini : une ligne est faite quand elle porte « oui » partout.

### 24.1 La mesure

Les 652 exemples de CommonMark et 43 exemples de GFM (extensions, tableaux,
notes) passent par le codec : `tests/integration_markdown_spec.rs`, exemples
dans `tests/fixtures/markdown/`. Trois propriétés :

| Propriété | Exigence | Au 2026-12-23 |
|---|---|---|
| `write(parse(s)) = s` : un fichier non modifié ressort octet pour octet | 695 / 695 | 695 / 695 |
| `parse(write(f)) ≅ f` : réécrit de zéro, il se relit pareil | 695 / 695 | 695 / 695 |
| **lu comme la spec le dit** | tout, sauf ce qui reste brut (§ 24.3) | **594** (293 au départ, puis 323, 343, 471) |

Les deux premières tiennent depuis la phase 1. La troisième est l'objet de ce
chantier. « Compris autrement » est le cas à craindre : le fichier est intact
tant qu'on n'y touche pas, mais **modifier** le bloc écrit la mauvaise lecture
(`[texte][ref]` deviendrait `\[texte\]\[ref\]`, et le lien serait mort).

La commande qui réimprime le détail, exemple par exemple :

```bash
cargo test --test integration_markdown_spec -- --ignored --nocapture
```

`READ_AS_SPECIFIED`, dans ce test, retient le compte de chaque section : il ne
peut que monter.

### 24.2 Par construction

« Créable » : depuis le sélecteur de blocs, le menu `/`, un raccourci tapé ou
la barre du clavier. **Lot** : la livraison qui ferme la ligne.

| Construction | Lue comme | Modifiable | Créable | Lot |
|---|---|---|---|---|
| Paragraphe, saut de ligne | `Text` | oui | oui | fait |
| Gras, italique, barré | styles | oui | oui | fait |
| … collés à un mot, imbriqués, ambigus (`foo**bar**baz`, `***a** b*`) | styles, par l'algorithme de CommonMark (§ 24.7) | oui | oui | fait |
| Titres 1 à 3 | `Heading` | oui | oui | fait |
| Titres 4 à 6 | `Heading` | oui | oui | fait |
| Titres soulignés (`===`, `---`) | `Heading`, réécrit en `#` | oui | — | fait |
| Code en ligne | style `Code` | oui | oui | fait |
| Bloc de code | `Code` | oui, langage compris | oui | fait |
| … clôture indentée, jamais fermée, ou par 4 espaces | `Code`, réécrit entre clôtures | oui | — | fait |
| Séparateur | `Divider` | oui | oui | fait |
| Citation d'un paragraphe | `Quote` | oui | oui | fait |
| Citation qui **commence** par une liste, un titre, du code, une citation | `Quote` sans texte, ses blocs dedans | oui | oui (mettre en retrait) | fait |
| Citation dont la suite n'a plus de `>` (*lazy continuation*) | entière | oui | — | fait |
| Liste à puces, numérotée, à cocher | élément de liste | oui | oui | fait |
| … sous-liste indentée de **2 ou 3 espaces** | imbriquée | oui | oui | fait |
| … second paragraphe, code ou citation dans un élément, indentés de 2 ou 3 | enfants de l'élément | oui | oui | fait |
| … qui commence à un autre numéro que 1 | `list_start` | oui | oui (menu du bloc) | fait |
| Tableau | `Table` (§ 24.4) | oui | oui | fait |
| Lien `[texte](url)` | style `Link` | oui | oui | fait |
| … avec un titre (`[a](u "titre")`) | `Link` + `Title` | oui, titre gardé | non | fait |
| … par référence (`[a][b]`, `[a]`) | `Link` ; sa définition reste un bloc brut | oui, réécrit `[a](url)` | — | fait |
| Lien nu : `<https://…>` | `Link`, ou `Embed` seul sur sa ligne | oui | oui | fait |
| … `https://…`, `www.…`, `a@b.fr` sans chevrons (GFM) | `Link`, réécrit nu | oui | oui | fait |
| Image seule `![[_assets/…]]` | `Image` | oui | oui | fait |
| Image `![alt](url)` seule sur sa ligne | `Image` | oui | — | fait |
| … dans le texte | style `Image`, montré par sa description | oui | oui, en la tapant | fait |
| Note de bas de page | style `Footnote` (l'appel) et bloc `Footnote` (la note), § 24.6 | oui | oui | fait |
| Échappements `\*` | texte | oui | — | fait |
| Entités (`&copy;`, `&ouml;`) | le caractère | oui | — | fait |
| Tabulations, lignes vides | conservées | oui | — | fait |

### 24.3 Ce qui reste brut, et c'est voulu

Gardé et réécrit octet pour octet, affiché comme source :

- un lien ou une intégration vers une **feuille absente** du vault ;
- une intégration avec un **alias** (`![[Note|texte]]`) ou au milieu d'une
  phrase, sauf une image ;
- un **lien** (sans `!`) vers un fichier : `[[Rapport.pdf]]` ;
- l'intégration d'un **son**, d'une **vidéo**, d'un **canvas**, d'une recherche
  (bloc `query`, lui, est un bloc de code), et un réglage de PDF autre que
  `page` et `height`.

Dataview, et ce qu'ajoute toute autre extension, est un bloc de code :
modifiable, sans rendu.

Le **HTML** (bloc et en ligne) fait partie de CommonMark, mais Pinkha ne
l'interprète pas : brut aussi, sauf ce que Pinkha écrit lui-même (`<u>`,
`<span style="color: …">`, `<br>`, `<code>`, `<strong>`, `<em>`, `<del>`).

### 24.4 Les tableaux (2026-12-23, #560)

```markdown
| Plante | Hauteur | Notes |
| --- | --: | :-: |
| *Basilic* | 40 cm | au soleil<br>`a\|b` |
| Menthe | | envahit **tout** |
```

- `Table { alignments, rows }` : toujours rectangulaire, `rows[0]` est
  l'en-tête, qui peut être vide. Alignements : `---` naturel, `:--`, `:-:`,
  `--:`.
- **La barre `|` sépare partout**, dans un segment de code aussi, sauf
  précédée d'une barre oblique : elle est ajoutée à l'écriture, retirée avant
  de lire la cellule. Saut de ligne dans une cellule : `<br>`.
- **`\|` en code** n'a pas de forme dans un tableau (GFM retire toujours la
  barre oblique) : il s'écrit `<code>…</code>`, que Pinkha relit en code.
- **Un tableau est complété, jamais coupé.** GFM ignore les cellules en trop
  d'une ligne ; Pinkha élargit le tableau pour les montrer. C'est un écart
  voulu à la spec (exemples 204 et 1008) : sans lui, modifier le tableau
  effacerait ces cellules.
- L'en-tête doit avoir une **vraie** barre : `\|` au-dessus de `-` reste du
  texte.

### 24.5 Conteneurs, listes et images (2026-12-23, #564)

- **Un élément contient ce qui est indenté jusqu'à son contenu** (2 colonnes
  pour `- `, 3 pour `1. `), comme CommonMark. Une **tabulation** compte pour un
  niveau quelle que soit la largeur du marqueur : c'est ce qu'écrivent
  Obsidian et Pinkha.
- **Écart voulu** : dans un élément, un marqueur ouvre toujours une sous-liste,
  même vide (`-`) ou à un autre numéro (`2.`). CommonMark y lit du texte, et
  `-` sous un texte en fait même un titre ; Pinkha les a toujours écrits ainsi.
- **`Block.list_start`** : le numéro où commence la liste. Deux listes
  numérotées qui se touchent se distinguent par leur délimiteur (`1.` puis
  `1)`), la seule façon qu'a Markdown de le dire.
- **Une liste garde ses marques** (`*`, `1)`) quand un de ses éléments change.
- **Une citation qui n'a pas de texte à elle** s'écrit par son premier bloc
  (`> - a`), sans `&nbsp;`.
- **Images.** `![[…]]` pour un fichier du vault ; `![description|300](adresse)`
  pour une image du web, avec la largeur d'Obsidian. Seule sur sa ligne, c'est
  un bloc. Un *paragraphe* qui ne contient qu'une image écrit son adresse entre
  chevrons, `![x](<adresse>)`, pour rester un paragraphe.
- **Sur une page publiée, une image du web est un lien** vers elle : la page ne
  charge rien d'ailleurs.
- **Restes** : deux listes à puces qui se touchent (`-` puis `+`) n'en font
  qu'une ; une tabulation coupée en deux perd ses espaces dans du code.

### 24.6 Notes de bas de page (2026-12-23, #565)

```markdown
Une affirmation[^1] et une autre[^source].

[^1]: Sa preuve.
[^source]: Un premier paragraphe.

	Un second, dans la même note.
```

- **L'appel** est un style, `Footnote(label)`, dont le texte est l'étiquette ;
  aucun autre style ne se voit dessus. **La note** est un bloc,
  `Footnote { label, text }`, qui peut en contenir d'autres.
- L'étiquette est gardée telle quelle : ni espace ni crochet. `[^1]` et
  `[^É-2]` en sont ; deux étiquettes qui ne diffèrent que par la casse
  désignent la même note.
- Une nouvelle note prend le **premier numéro libre** (`free_footnote_label`)
  et va à la fin de la feuille. Les notes se suivent sans ligne vide.
- Un appel sans note, ou une note sans appel, est gardé : rien ne se supprime
  tout seul.
- **Sur une page publiée**, les notes sont rassemblées à la fin et numérotées
  dans l'ordre des appels, comme sur GitHub ; dans la feuille, elles restent où
  elles sont écrites, avec leur étiquette.
- La note écrite dans le texte, `^[…]`, est propre à Obsidian : § 25.7.

### 24.7 Emphase, références, adresses (2026-12-23, #566)

- **Emphase** : `emphasis.rs` applique les règles de délimiteurs de
  CommonMark. Un signe écrit sur une lettre (point-voyelle hébreu, accent
  séparé) appartient à son mot, il n'est pas de la ponctuation.
- **Ce qui est écrit est relu.** Contre une lettre, `a**(b)**` n'ouvre rien :
  ni Obsidian ni GitHub n'y voient du gras. Le codec relit donc ce qu'il vient
  d'écrire et n'épelle en balise que le groupe mal relu :
  `a<strong>(b)</strong>`. Partout ailleurs, des étoiles.
- **Conséquence pour les vaults d'avant** : Pinkha écrivait `a**(b)**` et le
  relisait en gras. Il y lit maintenant ce qu'Obsidian y montre, des étoiles.
  Le texte est intact ; le gras de ces quelques endroits est à remettre.
- **Liens par référence** : les définitions sont cherchées dans toute la note,
  la première d'une étiquette gagne. Un bloc non modifié garde `[a][b]` tant que
  sa définition n'a pas changé ; sinon, il est réécrit `[a](url)`, et le lien ne
  meurt pas avec elle.
- **Adresses nues** : reconnues comme sur GitHub, ponctuation finale exclue.
  Elles restent nues dans le fichier.
- **Imports Bear et TextBundle** : lus par ce même codec. Leurs habitudes
  restent : une ligne est un bloc, `---` sous un texte est un séparateur, un
  `#tag` ou un `[[nom]]` est du texte. Une image livrée en fichier à côté de la
  note n'est pas importée : son Markdown reste, en texte.

### 24.8 Ce qui n'est toujours pas lu comme la spec le dit

101 exemples sur 695 :

- le **HTML**, gardé brut (§ 24.3), qui en fait les trois quarts ;
- ce que Pinkha et Obsidian lisent autrement : `[[…]]`, `![[…]]` ;
- les écarts voulus des §§ 24.4 et 24.5 (tableaux, listes) ;
- trois adresses nues que CommonMark laisse en texte et que GFM lie ;
- un appel de note sans sa note, que GFM laisse en texte ;
- des cas limites : une tabulation coupée en deux dans du code, une adresse
  coupée par un saut de ligne, une image dont la description contient un lien,
  un `===` sous la suite sans `>` d'une citation.

---

## 25. Les extras d'Obsidian (2026-12-23)

> Demande de Gloire : « récupère tous les extras de Obsidian ». Ce qu'Obsidian
> comprend lui-même, d'après son aide ; pas les extensions (Dataview…).

### 25.1 Surlignage (#578)

```markdown
==texte==  ==🔴rouge==  ==🟠orange==  ==🟡jaune==  ==🟢vert==  ==🔵bleu==  ==🟣violet==
```

- Style `Highlight(couleur)` ; la couleur est vide pour l'usuelle. **Les six
  d'Obsidian et l'usuelle, pas d'autre** : une septième n'aurait pas d'écriture
  dans un vault. Un fond Notion prend la plus proche.
- **Le texte sur la bande est toujours blanc ou noir**, quelle que soit sa
  couleur propre, gardée mais non montrée : contraste d'au moins 7 dans les deux
  thèmes, tenu par un test sur la page et dans l'app.
- La bande court sous les espaces intérieurs, s'arrête aux bords non blancs et
  ne passe pas la ligne. Relue de travers, elle s'écrit `<mark>` (§ 24.7).
- Un texte qui commence par l'une de ces pastilles l'écrit `&#128308;`.

### 25.2 Tags (#579)

- **Un tag est du texte**, rien d'autre : `#idée`, `#travail/notes`, après un
  blanc ou en début de ligne, pas seulement des chiffres. Ce qui en fait un se
  décide à un seul endroit, `domain::tag`, que consultent la recherche, l'index
  du vault et l'éditeur. Dans du code, un lien ou une source, il n'y en a pas.
- **`\#mot` se lit `#mot`**, donc un tag. Pinkha échappait jusqu'ici tous ceux
  qu'on tapait dans un vault : ils redeviennent des tags. Revers : un `\#mot`
  voulu dans Obsidian en devient un aussi, dans Pinkha tout de suite, dans le
  fichier quand le bloc est modifié.
- La propriété `tags` (liste ou texte) compte comme ceux du texte ; Pinkha la
  lit et ne l'écrit pas.
- `#travail` trouve aussi `#travail/notes` ; un tag s'affiche comme il a été
  écrit la première fois ; la casse ne compte pas.
- Dans la recherche : la liste des tags tant que rien n'est tapé, puis ceux dont
  le nom contient la requête ; `#nom` donne les feuilles qui l'ont.

### 25.3 Encadrés (#580)

```markdown
> [!warning]- Un titre
> Un premier bloc.
>
> > [!faq]
> > Un encadré dans l'encadré.
```

- Bloc `Callout { kind, title, fold }` ; ce qu'il contient, ce sont ses enfants.
  Les treize types d'Obsidian et leurs autres noms (`domain::callout`) ; un nom
  inconnu est gardé et montré comme une note. Ce qui suit un `|` est pour les
  thèmes d'Obsidian : gardé, ignoré.
- Sans titre, il montre le nom de son type, comme Obsidian.
- **Le repli se lit, il ne s'écrit pas** : toucher la flèche ouvre ou ferme pour
  cette lecture, même sur une feuille verrouillée ; le fichier dit seulement
  comment l'encadré s'ouvre (`+`, `-`), et se change dans son menu.
- L'encadré à icône de Pinkha (`> [!note] 💡`) ne bouge pas (N18).
- Sur une page, il se replie sans script : `<details>`.

### 25.4 Formules (#581)

```markdown
Un texte avec $x^2$ dedans.

$$
\frac{a}{b}
$$
```

- Style `Math` pour une formule dans un texte, dont le contenu est le TeX sans
  les dollars ; bloc `Math { tex }` pour une formule sur ses lignes. `$$x$$` seul
  sur une ligne est un bloc aussi.
- **`$5 et $10` n'est pas une formule.** La règle est celle de Pandoc et
  d'Obsidian : rien de blanc contre un dollar, à l'intérieur, et pas de chiffre
  après le second. Revers, le même que chez eux : `$5 et 10$` en est une.
- Un `$$` jamais fermé est un texte ; il rendait brut tout le reste de la feuille.
- **Un titre nomme son fichier** : une formule qui devrait s'y écrire autrement
  qu'elle n'est n'y est que son texte.
- Dans l'app, SwiftMath dessine (police Fira Math, sans réseau). Sur une page,
  `math-core` donne du MathML. Les deux ne connaissent pas les mêmes commandes :
  ce que l'un ne sait pas dessiner montre sa source, sans rien perdre. Au-delà de
  soixante-quatre groupes l'un dans l'autre, aucun n'essaie (`is_readable`).
- VoiceOver la lit en mots (`domain::math::spoken`), en français ou en anglais.

### 25.5 Diagrammes (#582)

- **Rien de neuf dans le fichier** : un bloc de code dont la langue est
  `mermaid` (`domain::diagram`), comme dans Obsidian. N'importe quel éditeur le
  relit ; Pinkha le dessine.
- **Mermaid 12.4.1** (MIT) voyage dans l'app, compressé (1,3 Mo au lieu de 5,8),
  et une épreuve compare son empreinte à celle du fichier publié. La 13.0.0
  avait une semaine le jour du choix.
- Le dessin se fait dans une vue web **jamais montrée, sans réseau et sans
  script à elle** (`default-src 'none'`), qui rend un PDF : net à tout
  agrandissement. Elle s'arrête après trente secondes sans rien à dessiner, et
  un diagramme qui n'aboutit pas en quinze secondes est abandonné.
- Les couleurs sont celles du thème de la feuille. Un texte posé sur une couleur
  choisie dans le diagramme devient noir ou blanc dès que leur contraste passe
  sous 4,5 : ces couleurs sont presque toujours pensées pour une page claire.
- Ce que Mermaid ne comprend pas montre sa source et son message.

### 25.6 Commentaires (#583)

```markdown
Un texte %%et ce que je suis seul à voir%% qui continue.

%%
Tout un passage,
sur plusieurs lignes.
%%
```

- Dans un texte : style `Comment`, sans aucun autre. Sur ses lignes : bloc
  `Comment { text }`, dont le contenu est gardé tel quel.
- **Un `%%` jamais refermé cache toute la suite**, comme dans Obsidian : la
  laisser voir publierait ce que l'auteur croit caché.
- **Un commentaire ne sort pas de la bibliothèque.** Page, texte partagé et
  fichier `.pinkha` passent tous par `domain::aside::without_comments`, qui
  retire aussi ceux d'un bloc brut (`%%…%%` et `<!-- … -->`). Une épreuve par
  sortie cherche le mot caché dans tout ce qui est produit. Un diagramme garde
  ses lignes `%%` : ce sont celles de Mermaid, dans sa source.
- La recherche de l'app les trouve ; un `#tag` écrit dedans n'en est pas un.
- Bear n'a pas de commentaires : un `%%…%%` venu de lui reste du texte visible.

### 25.7 Notes dans le texte (#583)

- `^[texte]` est un style, `Note`, qui se combine aux autres : le crochet
  entoure tout le groupe. Un crochet seul s'y échappe.
- Sur une page et dans un texte partagé, c'est une **note de bas de page**, au
  premier numéro libre (`for_a_reader`). Un `.pinkha` qui en porte une demande
  la version 10 ; les autres restent lisibles par les versions d'avant.

### 25.8 États d'une tâche (#583)

- `Block.task_mark` : le caractère de la case quand ce n'est ni une espace ni
  `x`. **Tout caractère est gardé** ; Pinkha en propose quatre : à faire, `/` en
  cours, `x` fait, `-` annulé.
- `x` et `-` comptent comme finis (`done`), les autres comme à faire : une
  version d'avant, qui ignore `task_mark`, montre donc la bonne case.
- Cocher une case marquée la fait passer à `x`, et la décocher à vide.

### 25.9 Endroits d'une feuille, et PDF (#597)

**Un endroit** est ce que suit le `#` : un titre (`Titre`, ou `Titre#Sous-titre`)
ou un bloc (`^id`).

- **Dans le modèle**, il finit l'URL du lien ou de l'`Embed` :
  `pinkha://leaf/<uuid>#<endroit encodé>` ; dans la feuille même, `#<endroit>`.
  Un seul lecteur : `domain::place`.
- **Un titre se reconnaît à ses lettres et chiffres**, sans casse : la forme
  d'Obsidian (ponctuation retirée) et celle de GitHub (`#mon-titre`) mènent au
  même. Le premier qui convient l'emporte, comme dans Obsidian.
- **Ce qu'il tient** : un titre va jusqu'au prochain titre de même niveau ou
  au-dessus ; un bloc vient avec ce qu'il contient.
- **`^id` se résout dans un vault seulement** : c'est là que l'identifiant d'un
  bloc en est tiré (§ 8.2). Ailleurs, le lien ouvre la feuille en haut.
- **Le texte d'un lien sans alias** est `Cible > Titre > Sous-titre`, ce
  qu'Obsidian montre ; il n'est donc pas réécrit en alias.
- **Dans la feuille même**, un lien qui a ses propres mots s'écrit
  `[mots](#titre)`, que tout Markdown comprend ; sans mots à lui, `[[#Titre]]`.
  `[mots](Note.md#Titre)` se lit aussi.
- **Renommer un titre ne change pas les liens** qui y mènent : ils ouvrent la
  feuille en haut, et l'intégration dit que le passage n'y est plus.
- **Intégrer** (`![[Note#Titre]]`) : Pinkha montre le passage, en lecture ; un
  toucher ouvre la feuille là. Un passage intégré dans un passage ne montre que
  son nom : deux qui se citent ne finiraient jamais.

**Un PDF** est `Pdf { file, page, height }`, `page` et `height` absents par
défaut.

- Le fichier est rangé dans `_assets/` sous **le nom qu'il avait**, suivi de
  huit chiffres hexadécimaux : `Rapport-1f3a9c02.pdf`. Le nom montré retire ces
  huit chiffres.
- `![](Rapport.pdf)` se lit de même ; un PDF du web (`![](https://…)`) reste une
  image, comme Obsidian la lit.
- Un nom qu'aucun wikilien ne peut tenir (`|`, `[`, `#`…) passe par le marqueur
  `<!-- pinkha:pdf file="…" -->`.

**Une vidéo** (#649) est `Video { file, width }` : un fichier `.mp4`, `.mov` ou
`.m4v`, nommé comme un PDF, et large comme une image (`|240`, `|480`, `|n`).
Un nom qu'aucun wikilien ne peut tenir passe par `<!-- pinkha:video … -->`.
Une version de Pinkha qui ne connaît pas ce bloc garde sa ligne telle quelle.

**Hors du vault.** Une page publiée ouvre ses propres liens à leur endroit ;
l'intégration d'un passage y est un lien vers la page de sa feuille, si elle est
publiée, et rien sinon ; un PDF ou une vidéo y est son nom. Un fichier `.pinkha`
emporte les PDF, et les vidéos tant qu'il reste sous 256 Mo ; le texte partagé
les nomme.
