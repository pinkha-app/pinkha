# Pages publiées — le rendu d'une feuille en page web

Phase 5 de [`PINKHA-CLOUD.md`](PINKHA-CLOUD.md) § 6. Le contrat avec le serveur
est [`PUBLISH-API.md`](PUBLISH-API.md) ; ce document décrit **le rendu** : la
fonction Rust qui fait d'une feuille une page autonome. Code :
`src/application/page/` (#493).

```
Leaf ──► render_page(leaf, &PageContext) ──► RenderedPage
                    ▲                          ├─ html      → S3 <page id>
   PageContext ─────┘                          ├─ assets    → S3 <page id>/<sha256>.<ext>
   page_id, images, leaves (leaf_id → page_id),└─ manifest  → PUT /pages/{id}
   verses, language, site_title, limits
```

Une fonction pure : aucun fichier ouvert, aucun appel réseau. Ce que la feuille
ne sait pas d'elle-même arrive dans le contexte, par trois ports :

| Port | Question | Qui répond |
|---|---|---|
| `ImageSource` | les octets de `photo.png` ? | le vault (`_assets/`) |
| `LeafPages` | cette feuille est-elle publiée, à quelle URL ? son titre ? | les pages du Trousseau synchronisé (URL = `kSecAttrLabel`, telle que `POST /pages` l'a rendue) |
| `VerseCache` | le dernier texte de `bereshit/bereshit-1?v=1-3` ? | le cache des versets |

`PageResources` les implémente tous les trois sur des `HashMap`, pour les tests
et pour un appelant qui a déjà tout en mémoire.

## 1. Trois garanties, chacune tenue par une épreuve

| Garantie | Épreuve |
|---|---|
| **Rien d'exécutable** | `page_support::audit` relit chaque page comme un navigateur strict ; corpus de 40 attaques XSS ; propriété sur des feuilles arbitraires |
| **Lisible dans les deux thèmes** | `palette::contrast_pairs` : chaque couleur de texte sur chaque fond, 6 thèmes × 2 schémas |
| **Déterministe** | même entrée → mêmes octets → même SHA-256 ; vérifié par la propriété et l'E2E |

**Le déterminisme a un prix connu** : aucun identifiant de bloc n'est écrit
(pas d'ancre `#^abc`). Le vault retire au sort l'UUID des blocs que rien ne
référence, à chaque lecture : les écrire changerait la page sans que la
feuille change, et elle serait renvoyée à chaque publication.

## 2. Le document

- `<!doctype html>`, UTF-8, `lang` = la langue du contexte (`fr` / `en`).
- `<meta name="color-scheme" content="dark light">`, `<meta name="robots"
  content="noindex">` (page non listée, PUBLISH-API § 6). **Les pages ne sont
  pas indexables** : décision de Gloire du 2026-12-16, `noindex` reste.
- **Un seul `<style>`**, dans `<head>` ; ailleurs, seulement des classes et
  des `style=` passés par l'assainisseur.
- Aucun `<script>`, aucun attribut `on*`, aucune URL `javascript:`, aucun
  formulaire, aucune ressource externe : la CSP de `server/terraform/pages.tf`
  les bloquerait, mais **le rendu n'en émet pas** — c'est la règle, la CSP est
  le filet.
- Polices **du système** seulement. Chaque thème a sa pile, la plus proche
  possible de sa police dans l'app :

| Thème | Police dans l'app | Pile web |
|---|---|---|
| Original, Gras | San Francisco | `-apple-system, system-ui, …, sans-serif` |
| Tranquille | Newsreader | `ui-serif` (New York chez Apple), Iowan Old Style, Georgia |
| Papier | Charter | Charter, Bitstream Charter, Sitka Text, Cambria |
| Calme | Playfair Display (didone) | Didot, Bodoni 72, Georgia |
| Attention | Avenir Next | Avenir Next, Avenir, Segoe UI |

La police choisie dans les réglages de lecture passe devant (Athelas, Charter,
Georgia, Iowan Old Style, Palatino…) ; un nom inconnu est ignoré.

## 3. Bloc par bloc

| Bloc | HTML | Note |
|---|---|---|
| Titre | `<h1 class="title">` | vide → « Sans titre » |
| Couverture | `<img class="cover">` | un fichier du vault seulement ; une URL distante ou un préréglage (`cover.clay`) est **omis** (la CSP interdit l'une, l'autre n'existe qu'en Swift) |
| Icône | emoji en texte, ou image | **`sf:` omis** : un symbole SF n'a pas d'équivalent web, et un glyphe de remplacement dirait autre chose |
| Text | `<p>` ; vide → `<p><br></p>` | retour à la ligne → `<br>` |
| Heading 1/2/3 | `<h2>`/`<h3>`/`<h4>` | le titre de la feuille est le `<h1>` |
| Puces, numéros | `<ul>` / `<ol>`, les blocs consécutifs regroupés | enfants imbriqués dans le `<li>` |
| Todo | `<ul class="todo">`, case **dessinée** (`role="img"`, `aria-label` « Fait », « À faire », « En cours », « Annulé », ou le caractère de la case) | jamais d'`<input>` |
| Quote | `<blockquote>` | |
| Encadré (Quote + icône) | `<div class="callout">` + emoji | icône `sf:` → encadré sans icône |
| Code | `<pre dir="ltr"><code class="language-x">` | langue réduite à `[a-z0-9+#._-]` |
| Formule | `<div class="formula" role="region" tabindex="0">` + MathML | plus large que la colonne, elle défile ; § 5 bis |
| Diagramme (code `mermaid`) | `<figure class="diagram">` : `<picture>` et sa source dans `<details>` | § 5 ter ; non dessiné → bloc de code |
| Commentaire (`%%…%%`, en bloc ou dans un texte) | **rien** | retiré avant le rendu, blocs bruts et titres compris (`for_a_reader`) ; `a_page_never_shows_a_comment` |
| Note dans le texte (`^[…]`) | comme une note de bas de page | |
| Divider | `<hr>` | |
| Image | `<figure class="image w-small|w-medium|w-full|w-free">` + `<figcaption>` | 1/3, 2/3, pleine colonne, ou la largeur libre en `style="width:…%"` ; jamais plus haute que 80 % de l'écran ; `alt` = légende en texte |
| Verset | `<figure class="verse">` | § 5 |
| Embed | lien | `pinkha://leaf/…` → règle des liens (§ 4) ; autre schéma → texte |
| Leaf (sous-page) | `<p class="subpage">` | § 4 |
| Book | `<p class="placeholder">` « Un livre (base de données) n'est pas publié sur le web. » | |
| Breadcrumb | rien | c'est une navigation de l'app ; une page n'a pas d'étagère où remonter |
| Raw | `<div class="raw">` (`white-space: pre-wrap`), source **assainie** | un tableau Markdown reste lisible en texte |

Couleur de bloc → classe `c-<nom>`, fond → `bg-<nom>`, direction → `dir`.
Sans direction (ni bloc, ni feuille), chaque bloc de texte porte `dir="auto"`,
comme l'alignement naturel de l'app : un paragraphe hébreu s'aligne à droite.

Styles en ligne : gras `<strong>`, italique `<em>`, souligné `<u>`, barré
`<s>`, couleur `<span class="c-…">` (nom canonique, alias français compris —
`domain::text_colour`, partagé avec le vault), lien `<a href rel="noopener
noreferrer">`, brut → assaini.

Réglages de lecture : taille (×0,7–1,6), gras, justification (toujours,
comme dans l'app), et — seulement si « mise en page personnalisée » est
active, comme dans l'app — interligne, espace entre paragraphes, approche,
espace entre mots, marges. **Le choix d'apparence de la feuille (forcer clair
ou sombre) n'est pas appliqué** : sur le web, c'est le réglage du lecteur qui
décide, parce qu'un lecteur qui a besoin du sombre doit toujours l'avoir.

## 4. Liens entre feuilles — ne jamais fuir

| Cible | Rendu |
|---|---|
| feuille publiée | lien vers **l'URL que le serveur a rendue** (`POST /pages`), jamais une origine construite par l'app : dev, recette et production gardent chacun leurs liens |
| feuille non publiée | **rien** : ni le titre, ni la mention, ni un substitut |
| URL invalide dans la carte (pas `http(s)://<hôte>/<page_id>` valide) | traitée comme non publiée : rien de non vérifié n'entre dans un `href` |
| feuille inconnue | rien |

**Une feuille non publiée ne laisse aucune trace** (décision de Gloire du
2026-12-16) : un titre peut être privé. Un bloc sous-page disparaît, un embed
de feuille aussi, et une mention dans le texte disparaît **avec son libellé**
— une mention importée de Notion porte justement le titre de la cible.

Seule l'**URL de la page** (publique) apparaît dans un `href` — jamais
l'UUID d'une feuille, jamais un titre. Une feuille est rendue **seule** ;
publier ses sous-pages est N publications, enfants d'abord, une option de la
feuille « Publier » décochée par défaut (PUBLISH-API § 3).

**Quand une cible change, les pages qui la citent sont republiées** : publier
ou dépublier une feuille republie, en arrière-plan et l'une après l'autre,
les pages publiées qui la lient (`linked_leaves`) — le lien apparaît, ou la
mention disparaît.

## 5. Versets

Décision de Gloire (2026-12-16) : le texte, l'hébreu et sa translittération
comme dans la liseuse, l'attribution **« La Bible ONT »** et un lien vers le
passage sur chaque bloc.

- Le texte vient du **cache** s'il l'a, sinon de celui gardé dans le bloc.
- Libellé `Bereshit 1:1-3 — La Bible ONT`, lien « Lire sur ontbible.com »
  (`VerseReference::web_url`).
- Hébreu : `(<i lang="he-Latn">bereshit</i> / <bdi lang="he"
  dir="rtl">בְּרֵאשִׁית</bdi>)` — le `<bdi>` isole la portée droite-à-gauche,
  qui ne peut donc pas réordonner la ligne. Vérifié à l'écran.
- Gloses : `<details>` / `<summary>[…]</summary>` — repliées, ouvertes au
  toucher, **sans une ligne de script**.
- Sans texte (jamais chargé) : libellé, attribution et lien restent.

## 5 bis. Formules

En **MathML**, que le navigateur compose et que les lecteurs d'écran lisent :
ni script, ni image, ni police à charger. `math-core` (MIT, version exacte)
traduit le TeX, et sa sortie est **relue balise par balise** contre deux listes,
balises et attributs ; `\href`, les couleurs et ce qu'il ne connaît pas n'y
passent pas. La formule montre alors sa source, `<code>$…$</code>`.

Elle entre dans le texte **après** l'assainisseur, à la place d'un caractère que
personne ne peut taper (U+FDD0), et jamais dans une balise : le `<math>` d'un
HTML brut reste refusé (§ 7).

## 5 ter. Diagrammes

Une page n'exécute rien et refuse le SVG : elle porte **deux PNG**, un par
schéma, choisis par `<source media="(prefers-color-scheme: dark)">`,
le tout sans script. C'est l'app qui les dessine, à la demande du rendu
(`DiagramSource` ; côté hôte, `DiagramDrawer` et `PageDiagrams`), aux couleurs
exactes du thème de la page. Ce qui y est écrit devient l'`alt`, et la source
reste lisible dessous, repliée. Sans hôte, ou si Mermaid ne comprend pas la
source, la page montre le bloc de code.

Ils comptent dans les cent images d'une page.

## 6. Images

- Formats lus **dans les octets**, jamais dans l'extension : JPEG, PNG, GIF,
  WebP. Tout le reste est refusé par une erreur typée
  `UnsupportedImage { file, format }` où `format` vaut `svg`, `heic`, `avif`,
  `tiff`, `bmp`, `pdf`, `video`, `empty` ou `unknown`. Le HEIC se convertit en
  JPEG côté app, **avant** le rendu.
- Image absente → `MissingImage { file }` (un fantôme iCloud non téléchargé,
  par exemple).
- Nom publié : `<sha256 hex>.<ext>` (`AssetKind::extension`) ; `src` =
  `/<page id>/<nom>`. Une image montrée deux fois n'est envoyée qu'une fois.
- `content_type` reste sur `RenderedPage.assets` pour l'envoi, **jamais** dans
  le manifeste : il se déduit de l'extension (`AssetKind::content_type`).
- Le manifeste est `publish_api::Manifest`, validé contre `Limits` par le rendu
  lui-même : `TooLarge(ManifestError)` nomme la limite.

## 7. L'assainisseur — écrit à la main, et pourquoi

`ammonia` a été écarté : la base d'avis locale lui compte **dix** avis, dont
**quatre en 2026** (RUSTSEC-2026-0193, -0213, -0373, -0533), presque tous des
XSS par *mutation* — le navigateur relit l'arbre resérialisé autrement que
l'assainisseur. Celui de Pinkha ne construit jamais d'arbre :

1. il reconnaît une grammaire minuscule — 25 balises en ligne, 29 de bloc
   (Raw seulement), 7 attributs ;
2. il réécrit chaque balise reconnue **sous une forme canonique qu'il produit
   lui-même**, et échappe tout autre octet en texte ;
3. aucune balise à texte brut (`script`, `style`, `textarea`, `title`…) ni
   contenu étranger (`svg`, `math`) n'est jamais admise : rien ne peut changer
   le mode d'analyse du navigateur ;
4. une balise orpheline (`<u>jamais fermé`) devient du texte visible, comme
   l'app montre une source brute ; la sortie est donc toujours équilibrée.

| Attribut | Règle |
|---|---|
| `href` (`<a>`) | décodé d'abord (`jav&#x61;script:` est jugé décodé) ; `https:`, `http:`, `mailto:`, `/chemin`, `#ancre` ; **tout blanc, contrôle ou `\` refuse** ; `rel="noopener noreferrer"` ajouté |
| `style` | `color`, `background-color`, `font-weight`, `font-style`, `text-decoration` ; valeurs faites de mots, nombres, `#hex`, et d'appels à `rgb rgba hsl hsla var` seulement — `url(`, `expression(`, `\`, guillemets, `!`, commentaires refusent la déclaration |
| `class` | `c-<couleur>` et `bg-<couleur>` des dix seulement |
| `dir`, `lang` | `ltr rtl auto` ; `[A-Za-z0-9-]{1,35}` |
| `colspan`, `rowspan`, `start` | nombres de 1 à 4 chiffres |
| `title` (`<abbr>`) | texte |

Les variables d'Obsidian que le vault écrit (`var(--color-red)`,
`var(--text-muted)`) sont définies par la page sur ses propres valeurs : un
`<span style>` venu d'Obsidian suit donc le schéma clair ou sombre.

Le corps de la page, lui, ne pose d'`id` que là où **ses propres liens**
mènent (`place-1`, `place-2`…) : jamais les mots d'un titre, qui viennent de
l'auteur. Un passage intégré d'une autre feuille est un lien vers la page de
celle-ci, sans son texte ; d'une feuille non publiée, il ne reste rien, pas même
son nom. Un PDF ou une vidéo est publié comme son nom : le fichier ne
part pas.

## 8. Contraste

Règle de l'auteur (basse vision) : **7:1** pour tout texte que la page écrit
d'elle-même, **4,5:1** au moins pour les dix couleurs que l'auteur choisit,
sur **tous** les fonds — la page et les dix bandes de fond de bloc (le code,
les encadrés et les versets sont sur la bande grise).

Les bandes ne sont pas choisies à la main : page mêlée à la teinte vive
(11 % en clair) ; en sombre, la page est d'abord assombrie de 45 % puis mêlée
à 20 %, pour qu'une bande ne rapproche jamais le fond du texte clair.

Pire rapport, tous thèmes et toutes bandes confondus (Tranquille est sombre
dans les deux schémas, d'où sa présence en colonne « clair ») :

| Couleur | page | bande |
|---|---|---|
| corps | 7,89 | 7,70 |
| légende, numéros de verset | 7,56 | 7,38 |
| lien, renvoi de verset | 7,31 | 7,13 |
| terme ONT | 7,48 | 7,31 |
| nom propre (verset) | 7,52 | 7,34 |
| rouge · rose · violet | 4,96 · 5,10 · 5,02 | 4,84 · 4,98 · 4,90 |
| orange · jaune · vert | 5,16 · 5,81 · 5,60 | 5,04 · 5,07 · 5,16 |
| cyan · bleu · marron · gris | 5,78 · 5,30 · 5,29 · 5,36 | 5,06 · 5,18 · 5,14 · 5,07 |

Sur le thème **Original** (page `#FFFFFF` / `#1C1C1E`), les dix couleurs
atteignent **7:1** dans les deux schémas (7,39 à 12,01). Sur Calme
(`#F1E2C9`) et Tranquille (`#4A4A4D`), elles s'arrêtent entre 4,8 et 6,2 :
les porter à 7:1 sur ces fonds les rendrait presque noires ou presque blanches,
et les dix ne se distingueraient plus — or une couleur choisie par l'auteur
n'a de sens que si elle se voit.

Deux écarts à l'app, voulus :

- le texte de **Tranquille** passe de `#E0E0E0` (6,7:1 sur `#4A4A4D`) à
  `#F2F2F2` (7,9:1) ;
- les dix couleurs ne sont pas les couleurs système (`systemYellow` sur blanc
  fait 1,6:1) mais leurs versions assombries (clair) ou éclaircies (sombre).

La table se régénère : `cargo test --test integration_page_render contrast --
--nocapture`.

## 9. Voir une page

```bash
PINKHA_PAGE_OUT=/tmp/page cargo test --test e2e_page_render
```

écrit `Tous les blocs` en `<page id>.html` (+ `original.html`, `calme.html`)
et ses images sous `<page id>/`. Servie avec la même CSP que CloudFront
(petit serveur local), puis capturée dans un `WKWebView` en apparence claire
et sombre, la page du 2026-12-16 montrait : fond blanc / `#1C1C1E`, texte et
liens nets dans les deux, la bande jaune et le rouge lisibles, l'hébreu à sa
place entre parenthèses, la glose repliée en `[…]`, aucune violation de CSP.

## 10. Ouvert, pour le contrat

- **Le lien « signaler »** (PUBLISH-API § 10) : le rendu peut l'écrire dans le
  pied de page dès qu'une URL est fixée — l'ajouter au contexte.

Tranchés le 2026-12-16 (Gloire, Pinkha Manager), voir § 2 et § 4 :
sous-pages publiables avec leur parent (enfants d'abord), feuille non
publiée invisible, pages citantes republiées, liens par l'URL du serveur,
`noindex` maintenu.
