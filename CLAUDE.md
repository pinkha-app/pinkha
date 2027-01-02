# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Vision

**pinkha** — app de notes personnelle, mélange Craft (beauté, fluidité, rendu natif) + Notion (structure, databases). Full Rust pour le core. Objectif : publication open source, car un rich text editor en Rust n'existe pas encore dans l'écosystème.

Plateformes cibles : iPhone, iPad, Mac. Décision UI : **SwiftUI + UniFFI** — rendu 100 % natif (iOS 26, scroll physics natif, tab bar native), Rust pour le core.

## Vocabulaire métier

Pinkha utilise un vocabulaire orienté "bibliothèque physique" plutôt que les termes génériques de Notion/Apple Notes. Mapping complet + grammaire d'actions + i18n EN/FR : **`utilities/docs/VOCABULARY.md`**.

| Concept | Nom (code + UX) | Pair sémantique |
| --- | --- | --- |
| Document riche text | **Leaf** | feuille d'un livre |
| Database / collection | **Book** | recueil relié de feuilles |
| Row d'un Book | **bound Leaf** | feuille reliée |
| Document standalone | **loose Leaf** | feuille volante |
| Folder | **Shelf** | étagère qui contient livres + feuilles |
| Workspace (la home tab) | **Library** | la bibliothèque |
| Trash | **Compost** | feuilles tombées en compost |

Grammaire : **take** a leaf, **open** a book, **build** a shelf, **bind** a leaf to a book, **unbind**, **shelve**, **discard to compost**.

Termes externes préservés (ne pas renommer dans le code) : `NotionDatabase*`, `notion_database`, `child_database`, `ChildDatabase*` (terminologie API Notion), `DocumentDataModel` (type Realm/Craft externe), `db_path` (chemin fichier SQLite — pas un Pinkha Book), `documentation`/`documented`/`documenting` (anglais courant).

## Commands

Les commandes shell Pinkha sont engendrées par
`utilities/scripts/generate-shell-aliases.sh` dans `~/.zpinkha-alias.zsh`, chargé
par une seule ligne du `.zshrc` (indépendant des commandes ONT). Installation :
`./utilities/scripts/generate-shell-aliases.sh && source ~/.zpinkha-alias.zsh`.
Au quotidien : `pinkha-iphone`, `pinkha-sim`, `pinkha-both`, `cd-pinkha`.
Après l'ajout d'un script exécutable, `pinkha-alias` régénère et recharge les
fonctions `pinkha-<nom-du-script>`. Ne pas recopier une liste d'alias à la main.
Les fonctions privilégient le checkout/worktree Pinkha courant ; hors de Pinkha,
elles utilisent le dépôt où le fichier a été engendré. `--dire` prévisualise sans
écrire. Ces commandes shell sont distinctes des alias Git de `setup-aliases.sh`.

```bash
cargo run     # alias: r
cargo build   # alias: cb
cargo check   # alias: cc
cargo test

# Tester uniquement le crate chaqaq
cargo test -p chaqaq

# Régénérer les bindings Swift après modification du .udl ou de ffi.rs.
# pinkha.swift va dans le SwiftPM package, les headers C (pinkhaFFI.h /
# .modulemap) restent dans swift-bindings/ pour build-xcframework.sh.
cargo build
cargo run --bin uniffi-bindgen -- generate --library target/debug/libpinkha.dylib \
    --language swift --out-dir swift-bindings/
mv swift-bindings/pinkha.swift app/Packages/PinkhaFFI/Sources/PinkhaFFI/

# Publier une nouvelle version de chaqaq sur crates.io
# (bumper la version dans crates/chaqaq/Cargo.toml d'abord)
cd crates/chaqaq && cargo publish
```

## Architecture (Clean Architecture côté Rust + multi-target SwiftPM côté Swift)

Le repo est un **Cargo workspace** avec trois crates Rust + une application Swift modulaire en 7 packages SwiftPM (12 targets).

### Vue d'ensemble

```
pinkha/
├── crates/                  Cargo workspace
│   ├── chaqaq/              Rich text editor autonome (crates.io: chaqaq v0.1.0, MIT OR Apache-2.0)
│   ├── realm-codec/         Parser/writer Realm v9 binary (crates.io: realm-codec v0.1.0)
│   └── pinkha-mcp/          Serveur MCP stdio : Claude Desktop lit le vault (cf. section dédiée)
├── src/                     Le core Rust pinkha (dépend de chaqaq via path)
├── pinkha.xcframework/      XCFramework généré par ./build-xcframework.sh (gitignoré)
├── swift-bindings/          Headers C (.h + .modulemap) consommés par le xcframework
└── app/                     Application iOS SwiftUI
    ├── project.yml          Config xcodegen
    ├── Pinkha.xcodeproj/    Généré
    ├── Packages/            7 packages SwiftPM (12 targets) (cf. section dédiée)
    └── Sources/
        ├── App/             Composition root uniquement (PinkhaApp, ContentView, AppDelegate, SplashView, Composer+QuickActions)
        ├── Assets.xcassets
        ├── Info.plist
        └── Localizable.xcstrings
```

### Rust — `src/`

```
src/
  domain/                   types purs, aucune dép externe (sauf chaqaq)
    leaf.rs                 re-exporte InlineStyle/InlineText depuis chaqaq + Block, Leaf, LeafMeta
    book/                   moteur type Notion (Property, Entry, View, Filter, Sort, Rollup)
    shelf.rs                Shelf + ShelfMeta
    parser.rs / rich_text.rs / editor.rs / commands.rs   re-exports chaqaq
  application/              traits + use cases (dépend seulement de domain)
    repository.rs           trait LeafRepository
    book_repository.rs      trait BookRepository
    shelf_repository.rs     trait ShelfRepository
    book_use_cases/         CRUD + query + properties + views + search/rollup
    shelf_use_cases.rs
    use_cases/
      leaf.rs               CRUD leaves + blocs
      blocks.rs             ajouter/modifier/supprimer/réordonner/imbriquer/déplacer
      search.rs             super_search dédupliquée côté Rust
      trash.rs              empty_trash bulk
      book_leaf_sync.rs     orchestration cross-domain (Leaf + Book) — update_entry_propagating_title, delete_book_cascade, set_published_at_source…
    resilience.rs           retry_with_backoff (exponentiel, 3 essais, transient-only)
    error.rs                PinkhaError (NotFound / InvalidOperation / Io / Json / Db)
    page/                   render_page : une feuille → une page web autonome (phase 5, PAGES.md) — pur, déterministe, sans JS, assainisseur maison, contraste 7:1 testé
  infrastructure/           stockage (dépend de application)
    migrations.rs                  migrations SQLite versionnées + rename_legacy_schema (documents→leaves, databases→books, folders→shelves, folder_id→shelf_id, parent_doc_id→parent_leaf_id) idempotent
    sqlite_leaf_store.rs           SqliteLeafStore : local-first
    sqlite_book_store.rs           SqliteBookStore
    sqlite_shelf_store.rs          SqliteShelfStore
    leaf_store.rs / book_store.rs  JsonStore : tests legacy
    vault/                         le vault Markdown (`utilities/docs/VAULT-FORMAT.md`) — codecs purs (leaf_format, book_format), sans I/O
      store/                       MarkdownVaultStore : les trois ports sur un dossier de fichiers (port VaultFileSystem std/mémoire, index SQLite reconstructible hors du vault). Pas encore branché au FFI (phase 2) ; contrat commun avec SQLite dans `tests/contract_repositories.rs`
      leaf_format/                 une feuille ⇄ un `.md` (write_leaf / parse_leaf, source gardée bloc par bloc, ≅ dans equivalence.rs)
      book_format/                 un livre ⇄ son `.base` + les valeurs de ligne
      yaml.rs / dates.rs / error.rs / file_name.rs   partagés : YAML d'Obsidian, § 16 (heure murale + instant), erreurs, noms de fichiers
  extractors/               imports (Notion / Bear / Craft)
    notion/                 reqwest rustls-tls, API v1 paginée, 2-pass mention rewriting
    bear/                   rusqlite read-only + parseur Markdown Bear
    craft_textbundle/, craft_combined/  realm-codec read-only
  ffi/                      façade UniFFI éclatée par domaine (composition root)
    mod.rs                  struct PinkhaApi (stores + uow()), re-exports
    error.rs                PinkhaError FFI + From<CoreError>
    types.rs                dictionnaires FFI (LeafMetaFfi, BookMetaFfi, ShelfMetaFfi, SuperSearchResultsFfi…) + converters
    validation.rs           parse_uuid, parse_json (5 Mo max), check_string (64 Ko max)
    leaves.rs / books.rs / shelves.rs / library.rs / extractors.rs   impl PinkhaApi par domaine
    vault.rs / vault_files.rs   mode vault (phase 2) : trait étranger VaultFiles + adapter ForeignFileSystem
  pinkha.udl                interface UDL déclarant l'API publique Swift/Kotlin
  bin/uniffi-bindgen.rs     binaire local pour générer les bindings
  main.rs                   point d'entrée démo
```

Règle de dépendance : `infrastructure` → `application` → `domain`. Le domaine ne sait rien du stockage.

### Swift — `app/Packages/` (7 packages SwiftPM (12 targets))

L'application iOS est éclatée en **7 packages SwiftPM (12 targets)** avec un DAG enforced par le compilateur. Le target Xcode `Pinkha` ne contient plus que la composition root (`App/`) + les ressources.

#### Packages plateforme (6)

```
PinkhaFFI                   wrappe pinkha.xcframework (binaryTarget) + miroirs Codable des types Rust
  ├─ pinkha.swift           bindings générés par uniffi-bindgen
  ├─ {Leaf,Book,Entry,Property,PropertyValue,View,BlockContent}.swift  miroirs Codable
  └─ PinkhaApi+Typed.swift  extensions typées qui décodent automatiquement les FFI JSON-string

PinkhaCore                  utilitaires cross-cutting (dépend PinkhaFFI)
  ├─ AppSettings.swift              @Observable @MainActor (accent, appearance, recentCount, hapticsEnabled, theme, rotationLock)
  ├─ PinkhaStore.swift              @Observable @MainActor — owner du PinkhaApi + ListItems + recents
  ├─ WorkspaceItem.swift            enum Leaf | Book (nom conservé pour éviter le conflit SwiftUI.LibraryItem)
  ├─ SettingsView.swift             liste des réglages par sujet + outils de la bibliothèque ; pages dans SettingsPages.swift et RecentsSettingsPage.swift
  ├─ Resilience.swift               tryCatch(into:), errorAlert, PinkhaError userMessage/isRecoverable
  ├─ Keychain.swift                 wrapper kSecAttrAccessibleWhenUnlockedThisDeviceOnly (tokens Notion)
  ├─ Observability.swift            wrapper Sentry (start/capture/captureAsEvent)
  ├─ Haptic.swift                   Haptic.tap/toggle/soft/success/warning + HapticTapStyle PrimitiveButtonStyle
  ├─ CoversDirectory.swift          CoverImageStorage (FS helpers pour images de cover)
  ├─ ISO8601DateFormatter+FullRfc.swift   formatter RFC 3339 partagé (round-trip Rust ↔ Swift)
  ├─ Vault/                         mode vault (phase 2, opt-in, Réglages › Avancé) : CoordinatedVaultFiles (trait étranger VaultFiles sous NSFileCoordinator), VaultRegistry (vaults.json, bookmarks, index/caches hors du vault), VaultOpener, LibraryBackend, écrans « accès perdu » — cf. utilities/docs/PHASE-2-VAULT-APP.md
  └─ UIKit/                         bridges UIKit : UIKitContextMenu, GlobalKeyboardDismissPan

PinkhaDesignSystem          composants UI réutilisables (dépend PinkhaCore + PinkhaFFI)
  ├─ SectionHeader.swift            label uppercase semibold avec kerning
  ├─ CoverImageView.swift           rendu cover (gradient / file / URL / placeholder)
  ├─ LockToolbarButton.swift        toolbar lock partagé Leaf + Book
  ├─ SystemAlertCard.swift          alert glass clone iOS 26 + .systemAlertOverlay(isPresented:card:)
  └─ PropertyInputRow.swift         row d'édition d'une PropertyValueFfi pour les sheets

PinkhaRichText              éditeur chaqaq-backed (dépend PinkhaCore + DesignSystem + FFI)
  ├─ RichTextEditor.swift                       UIViewRepresentable (33+ closures dans son init public)
  ├─ RichTextEditorCoordinator.swift           UITextViewDelegate + UIGestureRecognizerDelegate
  ├─ RichTextEditorCoordinator+{Menus,Selection,Style,Toolbar}.swift
  ├─ ExpandingTextView.swift                    UITextView custom (hauteur auto, hooks raccourcis)
  ├─ SuggestionBar.swift                        puces au-dessus du clavier (@-mention et menu /)
  ├─ SlashMenu.swift                            règles pures du menu / (ouverture, filtre, retrait)
  ├─ RichTextAttributes.swift                   NSAttributedString.Key.pinkhaColor
  ├─ RichTextConversion.swift                   spansToAttributed / attributedToSpans
  └─ MarkdownShortcuts.swift                    markdownShortcut(for:) — H1 à H6/code/Quote/Callout/Todo/listes/Divider

PinkhaComposer              orchestrator composition (dépend PinkhaCore + FFI)
  ├─ Composer.swift                  @Observable @MainActor (sheets, createMode, CreationContext, Notification.Name, TabKind, PendingChildPage)
  └─ StandaloneStyle.swift           type partagé Leaf/Library (cover, icon, theme, publishedAt, customCoverData)

PinkhaClayPot               le pot de l'icône en 3D (aucune dépendance Pinkha — PinkhaCore, où vit SettingsView, dépend de lui)
  ├─ PotProfile / PotMesh            profil en coupe tourné autour de l'axe : vraie paroi, vraie lèvre, occlusion calculée
  ├─ PotClayShader / PotClay         couleur, relief, rugosité cuits sur le GPU au chargement (aucune image embarquée)
  ├─ PotStudio                       RealityKit `RealityRenderer` : lumière fixe, caméra fixe, une image à la demande
  ├─ PotMotion                       doigt, inertie, retour en place — logique pure, testée
  └─ PotSurface / ClayPotView / ClayPotScreen   la couche Metal et les vues ; aucune image demandée quand rien ne bouge
```

#### Package features (PinkhaFeatures, 6 targets)

```
PinkhaFeatures              6 cibles avec DAG : LeafFeature ← BookFeature ← {LibraryFeature, SearchFeature, ImportFeature} ; LeafFeature ← RecentsFeature
  ├─ LeafFeature            éditeur de leaf
  │   ├─ Editor/LeafView, LeafViewModel (+ Persistence/Blocks/TitleCover/Undo), LeafView+Toolbar, LeafView+BlockCallbacks, LeafTitle, LeafDecor, LeafViewHelpers, EditableBlock, ActionRepeater, EmojiPicker, LeafReadingLock
  │   ├─ Blocks/BlockRows, BlockRowsExtra, EmbedRowView, EmbedMetadata
  │   ├─ Sheets/BindLeafToBookSheet, LeafPublishDateSheet
  │   ├─ Paging/OpenedLeaf (seule porte d'entrée), LeafPager, LeafPageOrder, PageSlideGeometry, PageEdgeGesture, PageCurlSession, LeafPageSurface   tourner les pages d'un Book
  │   └─ TabManager.swift   cache MRU des LeafViewModel ouverts (Safari-style tab switcher)
  │
  ├─ BookFeature            ← LeafFeature (NavigationLink → LeafView)
  │   ├─ BookView, BookViewModel, BookHeader, BookToolbar, BookCascadeDialogs, BooksHomeView, BooksSortKey
  │   ├─ Sheets/BookFilterSheet, BookPropertiesSheet
  │   └─ Views/{Board,Calendar,Gallery,List,Table}View + BookGroupHeader
  │
  ├─ LibraryFeature         ← LeafFeature + BookFeature
  │   ├─ LibraryView, LibraryView+Sort, LibraryRow, LibraryEmptyState
  │   ├─ RecentStrip
  │   ├─ ShelfView, ShelvesSectionView, ShelfRow
  │   ├─ CompostView (anciennement TrashView, struct gardée TrashView pour l'instant)
  │   ├─ InboxView, CreateLeafSheet (le menu « + » est `CreationMenu`, dans PinkhaComposer)
  │   └─ PinkhaStore+Composer.swift   overloads createNote(in:Composer.CreationContext, style:StandaloneStyle), createNoteInBook, applyStandaloneStyle
  │
  ├─ ImportFeature          ← (indépendant — aucune dep feature)
  │   ├─ NotionImportView, NotionOAuth2
  │   ├─ BearImportView
  │   └─ CraftTextBundleImportView, CraftCombinedImportView
  │
  ├─ RecentsFeature         ← LeafFeature : l'onglet « Recents », cartes et groupes
  │   ├─ RecentsView (+Bars, +Actions, +Drag)   pages de groupes, grille, contour de la carte lue
  │   ├─ RecentCardView, CardHost, LeftSwipe     la carte ; menu et glisser UIKit ; balayage qui ferme
  │   ├─ GroupSwitcherBar, CardSearchBar, GroupsSheet
  │   └─ CardActions        une action dite une fois, pour UIMenu, SwiftUI et VoiceOver
  │
  └─ SearchFeature          ← LeafFeature + BookFeature + LibraryFeature
      └─ SearchView         hits leaves + books + shelves, NavigationLink direct vers Leaf/Book/Shelf
```

### Mac natif, en cours (#707)

L'app Mac actuelle est la version iPad (Mac Catalyst). Elle est remplacée
paquet par paquet par une app SwiftUI/AppKit, et reste utilisable entre-temps.
**Portés : `PinkhaFFI`, `PinkhaClayPot`, `PinkhaCore`** — la CI les compile
pour `platform=macOS`.

- **Les différences techniques vivent dans
  `PinkhaCore/PlatformTypes.swift`** : `PlatformFont`, `PlatformImage`,
  `Platform.isMac` / `copy` / `keepingAwake`, `inlineNavigationTitle()`,
  `Color.page`. Ajouter l'adaptateur là plutôt qu'un `#if` dans une vue.
- Un choix de dessin différent sur Mac reste, lui, visible dans la vue.
- Tester le Mac par `Platform.isMac`, pas par `userInterfaceIdiom`, qui
  n'existe pas en natif.
- Ne sont pas encore en natif : le pot d'argile, les images d'essai des tests
  d'interface.

### `app/Sources/` — app target

```
app/Sources/
├── App/
│   ├── PinkhaApp.swift              @main — bootstrap @Observable Composer/AppSettings/TabManager/PinkhaStore
│   ├── AppDelegate.swift            @UIApplicationDelegateAdaptor, drainage Quick Actions
│   ├── ContentView.swift            TabView 5 onglets : Library | Desk | Books | Inbox | Search ; orchestre les sheets et alertes globales
│   ├── SplashView.swift             écran d'ouverture (le pot 3D sort du noir)
│   └── Composer+QuickActions.swift  extension qui lit AppDelegate.pendingShortcutType (app-side car AppDelegate ne peut pas vivre en package)
├── Assets.xcassets
├── Info.plist + InfoPlist.xcstrings
└── Localizable.xcstrings
```

Règle : un fichier qui doit lire/écrire `AppDelegate.pendingShortcutType` ou observer le scene lifecycle reste **forcément** dans `app/Sources/App/` — sinon il appartient à un package.

### `crates/pinkha-mcp` — Claude Desktop lit le vault (phase 4)

Serveur MCP en **stdio** sur le SDK officiel **`rmcp`** (sert la révision sans état 2026-07-28 et la poignée de main `initialize` des précédentes). `pinkha-mcp <vault> [--allow-writes] [--cache-dir <dossier>]` ouvre le vault avec `MarkdownVaultStore` sur `StdFileSystem`, index SQLite **hors du vault** (`~/Library/Caches/pinkha-mcp/<vault>-<hash>/`), et appelle `refresh(None)` au début de chaque outil.

- **Lecture seule par défaut, tenue au port** : `ReadOnlyFileSystem` refuse toute écriture ; les outils d'écriture ne sont listés qu'avec `--allow-writes`.
- Outils : `search`, `list_shelves`, `list_books`, `list_leaves`, `recent_leaves`, `read_leaf` (le fichier tel quel + empreinte), `query_book` ; en écriture `create_leaf`, `append_to_leaf` (empreinte redemandée + garde `load_for_editing`). **Aucun outil ne supprime.**
- `library.rs` = un appel de use case par outil (Rust-first, rien de dupliqué) ; `server.rs` = déclarations `rmcp` minces.
- Tests : unitaires par outil sur une copie de `vault-samples/`, intégration du binaire en JSON-RPC réel (`tests/integration_stdio.rs`), E2E fichier modifié sur disque (`tests/e2e_disk_edits.rs`).
- Mode d'emploi et extrait `claude_desktop_config.json` : `crates/pinkha-mcp/README.md`. Plan : `utilities/docs/PINKHA-CLOUD.md` § 5.

### `crates/chaqaq` — crate autonome (publié sur crates.io)

Toute la logique d'édition inline vit ici. Seule dépendance : `serde`.

- **`InlineStyle`** : Bold, Italic, Underline, Strikethrough, Color(String), Link(String), Raw, Code
- **`InlineText { content, styles }`** — fragment sérialisable de texte riche
- **`RichText`** : string plate de chars + `Vec<Span>`. Indices char Unicode (pas bytes). `insert_char` / `delete_char` / `toggle_style` / `restore_spans`. Conversion `From<&Vec<InlineText>>` ↔ `From<&RichText> for Vec<InlineText>` sans perte.
- **`EditorState { text, cursor, selection }`** : `insert`, `delete_before/after`, `move_left/right`, `go_to_start/end`, `select(range)`, `toggle_style(style)`
- **`Command` trait** + `Insert`, `Delete`, `ApplyStyle` — chacun implémente `execute` / `undo`
- **`History`** : pile undo/redo, capacité configurable (défaut 1 000), `apply` / `undo` / `redo` / `can_undo` / `can_redo`
- **`parse_inline(input)`** : `**bold**`, `_italic_`, `__underline__`, `~~strike~~`, `{color:text}`, `[label](url)`, `` `code` ``, combinaisons. **Seul un balisage complet est consommé ; tout le reste est du texte, rendu tel quel** (`[x]`, `{10:30}`, `____`, `snake_case`, un `**` non fermé). L'ancien parser jetait `[texte]` sans url : des titres y ont perdu des mots (#543). Un proptest (`no_visible_character_is_ever_lost`) tient la règle. `parse_inline_with(input, is_color)` laisse l'appelant dire quels noms sont des couleurs ; Pinkha passe par `domain::parser::parse_inline`, qui n'accepte que ses dix couleurs — ne pas appeler `chaqaq::parse_inline` directement.

> **Note langue** : tous les commentaires et doc-comments sont en **anglais** — dans `crates/chaqaq` comme dans `pinkha`.

> **Publication** : bumper la version dans `crates/chaqaq/Cargo.toml` (semver), puis `cd crates/chaqaq && cargo publish`. Une version publiée est immuable. pinkha référence chaqaq via `{ path = "crates/chaqaq" }` donc compile toujours en local sans publier.

### `domain/leaf.rs`
Re-exporte `InlineStyle` et `InlineText` depuis chaqaq. Définit les types pinkha-spécifiques :
- `BlockContent` — **22 variants** : Text, Heading { level, text }, Quote { icon, text }, Callout { kind, title, fold }, Divider, Todo { done, text }, Breadcrumb, Book { id }, BulletedListItem, NumberedListItem, Code, Leaf { id }, Embed, Image, Pdf { file, page, height }, Video { file, width }, Verse, Table, Footnote, Math { tex }, Comment { text }, Raw { markdown } (Markdown du vault que Pinkha ne sait pas lire, réécrit octet pour octet ; `InlineStyle::Raw` est son pendant en ligne, dans chaqaq).
- `Block { id: Uuid, content: BlockContent, children: Vec<Block>, color, background_color, text_direction }` — nœud récursif
- `Leaf { id, cover, icon, title: Vec<InlineText>, blocks: Vec<Block>, shelf_id, parent_leaf_id, locked, created_at, accent_color, text_direction, theme, published_at, pinned_at, manual_order }` — **15 champs**
- `LeafMeta { id, cover, icon, title, updated_at, created_at, published_at, shelf_id, parent_leaf_id, pinned_at, manual_order }` — vue légère sans blocks pour `list()`, construite **depuis les colonnes SQLite** (pas depuis le blob JSON)

> ⚠️ **Root-ness a deux orthographes, et elles doivent rester d'accord.** `list_root_leaves` (use case) et `list_by_shelf(None)` (port) répondent à la même question ; `list_root_leaves` s'appuie sur le port et n'en écrit **jamais** une 2ᵉ définition. Le test de contrat `the_two_root_listings_agree` (`tests/contract_repositories.rs`) verrouille l'équivalence **sur chaque store** — SQLite et vault. Ce bug a shippé une fois. La règle dépend du store, parce que composter une étagère n'y fait pas la même chose :
>
> - **SQLite (l'app aujourd'hui)** : `ShelfRepository::delete` est non destructif — il laisse `leaf.shelf_id` intact pour que `restore` ramène le sous-arbre. Une leaf est donc à la racine quand elle n'a pas d'étagère **active** ; tester `shelf_id.is_none()` ferait disparaître de la Library les leaves d'une étagère compostée. Le prédicat SQL de `list_by_shelf(None)` fait autorité.
> - **Vault (`MarkdownVaultStore`, décision O13 de Gloire)** : composter une étagère déplace **le dossier entier**, feuilles et sous-étagères comprises, dans `.trash/` (le Compost, partagé avec la corbeille d'Obsidian) ; restaurer ramène tout. L'étagère d'une feuille est son dossier, donc une feuille vivante ne pointe jamais vers une étagère compostée : la racine, c'est `shelf_id.is_none()`, et les feuilles d'une étagère compostée ne sont ni à la racine ni dans `list_deleted()` (elles partent et reviennent avec elle). Vider le compost envoie donc aussi ces feuilles à la corbeille du système — c'est le sens d'O13. **Le store du vault ne supprime aucun fichier**, pas même à la purge : `VaultFileSystem::move_to_trash`, et si le système refuse, l'élément reste dans `.trash/` (`PinkhaError::TrashUnavailable`). Détail et autres écarts : `VAULT-FORMAT.md` § 20.

> ⚠️ Les champs dénormalisés (`shelf_id`, `parent_leaf_id`, `icon`, `pinned_at`, `manual_order`, `published_at`, `cover`, `title`) existent **à la fois** dans la colonne SQLite indexée et dans le blob JSON `data`. Tout mutateur qui n'écrit que la colonne sera écrasé au prochain `save()` (qui sérialise depuis le blob). Utiliser `json_set(data, '$.champ', …)` dans le même `UPDATE` — cf. `move_to_shelf`, `set_pinned`, `set_manual_order`. Cette classe de bug a déjà shippé deux fois.

> **Icônes : emoji ou SF Symbol, dans le même champ.** `icon` (leaf, book, shelf, callout) vaut soit un emoji, soit `sf:<nom>` (`sf:book.closed.fill`). Côté Rust : `SYMBOL_ICON_PREFIX` / `is_symbol_icon` (`domain/leaf.rs`) — l'export Markdown omet une icône `sf:`. Côté Swift : `IconKind.parse` (PinkhaCore, pour que le `SafariSwitcher` UIKit y ait accès) et **`IconView`** (PinkhaDesignSystem) pour tout affichage. Ne jamais réécrire `Text(icon)` : un symbole s'y afficherait comme `sf:…` en toutes lettres. Un nom inconnu de l'OS retombe sur `doc`. Le **pot d'argile** (#672) s'écrit `sf:pinkha.pot` : Rust, les fichiers du coffre et les anciennes versions le prennent pour un symbole, et rien n'a eu à changer chez eux. Son image `PotIcon` se refait par `render-clay-pot.sh glyph`.

### `domain/parser.rs` / `rich_text.rs` / `editor.rs` / `commands.rs`
Re-exports depuis `chaqaq` ; `parser.rs` y ajoute la liste des couleurs de Pinkha.

### `domain/book.rs`
Moteur type Notion (défini dans pinkha, pas dans chaqaq) :
- `PropertyType` : Title, Text, Number, Selection, SelectionMultiple, Date, Checkbox, Url, Relation, Rollup
- `PropertyValue` : valeurs correspondantes + `Empty`
- `Entry { id, created_at: String (ISO 8601), values: HashMap<Uuid, PropertyValue> }`
- `ViewType` : Table, Kanban { group_by }, Calendar { property_id }, Gallery
- `Filter { property_id, condition: FilterCondition }`, `Sort { property_id, order, source: SortSource }`
- `SortSource` : Property | Creation | ManualThenCreation (pour journaux mixtes)
- `Book { id, title, properties, entries, views, manual_order, … }`, `BookMeta { id, title, updated_at, created_at, published_at, manual_order }` — `published_at` d'un livre est **dérivé** : `latest_publication` (cf. « Onglet Livres » plus bas)

### `application/error.rs`
`PinkhaError` : `NotFound(Uuid)`, `InvalidOperation(String)`, `Io(std::io::Error)`, `Json(serde_json::Error)`, `Db(String)`
— `Db(String)` convertit les erreurs rusqlite en string pour ne pas coupler l'application à SQLite.
— implémente `std::error::Error` + `From<io::Error>` + `From<serde_json::Error>`

### `application/use_cases.rs`
- `create_leaf`, `get_leaf`, `list_leaves`, `delete_leaf`
- `update_leaf_title`, `update_leaf_cover`
- `add_block`, `update_block`, `delete_block`
- `reorder_blocks(leaf_id, order)` — réordonne les blocs racine
- `reorder_child_blocks(leaf_id, parent_id, order)` — réordonne les enfants d'un bloc
- `add_child_block(leaf_id, parent_id, content)` — imbrique un bloc
- `move_block(leaf_id, block_id, new_parent_id: Option<Uuid>)` — déplace vers un parent (None = racine)
- `save_edited_block(leaf_id, block_id, &EditorState)` — bridge éditeur → persistance
- `search_leaves(query)` — insensible à la casse dans les titres
- `search_in_blocks(query)` — plein texte dans le contenu des blocs (récursif)

### `application/book_use_cases.rs`
- `create_book`, `get_book`, `list_books`, `delete_book`
- `add_entry`, `update_entry`, `delete_entry`
- `add_property`, `rename_property`, `delete_property` (nettoie les valeurs dans les entrées)
- `add_view`, `update_view(view_id, filters, sorts)`, `delete_view` (bloque sur la dernière)
- `query(book_id, view_id)` — filtres + tris
- `query_with_rollups` — requête + rollups calculés à la lecture
- `column_aggregate(book_id, prop_id, aggregate)`
- `grouped_query(book_id, view_id, group_by)`
- `search_entries(book_id, query)` — insensible à la casse dans toutes les valeurs textuelles
- `evaluate_rollups(db, entries)` — calcul des colonnes Rollup (non persisté)

### Use cases Rust-first (la donnée ne se traite jamais en Swift)
- `library_snapshot()` — root leaves + all leaves + books + shelves en **un** crossing (`ffi/library.rs`). Remplace les 4 appels de `PinkhaStore.load()`, qui tourne après chaque mutation depuis ~20 sites. Au-delà du coût : 4 lectures séparées peuvent observer 4 états différents de la base si une écriture s'intercale. Root-ness délègue à `list_root_leaves` — surtout ne pas en écrire une 2ᵉ définition.
- `super_search(query)` — toutes les surfaces de recherche en un appel, dédup titre/contenu côté Rust (`use_cases/search.rs`)
- `edit_blocks` / `move_blocks` / `restore_blocks` — agir sur plusieurs blocs en un save (`use_cases/block_selection.rs`)
- `empty_trash()` — purge bulk docs + books + shelves (`use_cases/trash.rs`)
- `delete_items` / `restore_items` / `purge_items(leaf_ids, book_ids, shelf_ids)` — sélection mixte en **un** appel, retourne `BulkOutcomeFfi { affected, skipped }` (`use_cases/trash.rs`). Les ids déjà disparus sont `skipped`, pas une erreur : une sélection est un snapshot pris avant la confirmation, elle peut légitimement périmer. Remplace les boucles Swift qui payaient 1 crossing FFI + 1 `load()` complet **par item**.
- `list_child_shelves(parent_id)` — filtrage parent/enfant côté Rust (`shelf_use_cases.rs`)
- `list_books_sorted(key, ascending)` / `set_books_manual_order(ids)` — l'ordre de l'onglet Livres (`book_use_cases/library_order.rs`, FFI `ffi/books_order.rs`)
- `create_leaf_in_book(book_id, title, values)` — crée le doc, remplit la colonne `PAGE_LINK_PROPERTY` (`__pinkha_page__`) et la colonne Title, lie l'entry au doc (`book_leaf_sync.rs`)
- `get_leaf_meta(id)` — méta légère sans l'arbre de blocs (icône/cover/titre)

### `infrastructure/migrations.rs`
Migrations **écrites à la main** (le crate `rusqlite_migration` est déclaré dans Cargo.toml mais jamais importé). `apply_leaf_migrations` / `apply_book_migrations` délèguent toutes deux à `apply_migrations`, qui s'exécute en entier à chaque ouverture de store — donc 3× par démarrage à froid. Chaque évolution = un `add_column_if_missing` / `CREATE INDEX IF NOT EXISTS` de plus, suivi d'un bump de `PRAGMA user_version` (22 aujourd'hui). Tout doit donc rester idempotent — ou, pour une réparation qui décode chaque Book (v20, v21, v22 — dans cet ordre), être gardé par la version lue **à l'ouverture** (`opened_at`), puisque chaque bloc relève la version en passant.

### `infrastructure/sqlite_leaf_store.rs` + `sqlite_book_store.rs`
Stockage SQLite local-first. Schéma : leaf-as-JSON dans une colonne `data`, avec colonnes indexées (`title_text`, `title_json`, `cover`) pour `list()` rapide sans désérialiser les blocs.
- `updated_at` géré automatiquement à chaque `save()` — prêt pour sync future
- Soft delete : `delete()` pose `deleted_at` au lieu de supprimer — données récupérables pour CRDT
- SQLite bundlé (`features = ["bundled"]`) — pas de dépendance système, fonctionne sur iOS/Android/macOS
- `PRAGMA journal_mode=WAL` activé pour de meilleures performances concurrentes
- Constructeur `in_memory()` pour les tests

### `infrastructure/json_store.rs`
`JsonStore { dir: PathBuf }` — conservé pour compatibilité et tests existants.
`#[serde(alias = "style")]` sur `styles` pour la compat avec les anciens fichiers.

### `ffi/` + `pinkha.udl` — Couche UniFFI
Façade publique exposée à Swift via UniFFI 0.32.
- `PinkhaError` FFI : enum `NotFound { id }`, `InvalidOperation { detail }`, `Storage { detail }` — devient un `enum` Swift natif
- `LeafMetaFfi` / `BookMetaFfi` : structs dictionnaire (id, title_plain, title_json, cover, updated_at, created_at)
- `PinkhaApi` : ouvre les deux stores SQLite au même chemin, expose toutes les opérations leaves et books
- **Deux backends** (`enum Backend`, phase 2) : `Classic` (les trois stores SQLite, `PinkhaApi(dbPath:)`, défaut, inchangé) et `Vault` (`MarkdownVaultStore`, `PinkhaApi.openVault(files:indexPath:cacheDir:)`, sur option). `files` est le trait étranger `VaultFiles` (`[Trait, WithForeign]`) que Swift implémente avec `NSFileCoordinator` ; Rust l'appelle sur son propre fil, de façon synchrone. Les méthodes propres à `pinkha.db` (instantanés, restauration, relevé, imports, démo) refusent sur un vault ; celles du vault refusent sur la base classique. Conception : `utilities/docs/PHASE-2-VAULT-APP.md`
- Les blocs et books complètes transitent en JSON (String) pour éviter le type récursif `Block` dans l'UDL — Swift décode via `Codable`
- `add_block` retourne l'UUID du bloc créé (pas le leaf entier)
- Shift+Enter géré côté éditeur : `EditorState.insert('\n')` + `save_edited_block` — aucun variant `LineBreak` nécessaire dans le modèle

Usage Swift :
```swift
let api = try PinkhaApi(dbPath: path)
let id  = try api.createLeaf(title: "Ma note")
let json = try api.getLeafJson(id: id)  // → Codable
```

#### Runtime Tokio pour les extractors reqwest

UniFFI 0.32 ship son propre foreign-task executor, **qui n'est pas un runtime Tokio**. Un futur reqwest poll sous cet executor panique avec `there is no reactor running, must be called from the context of a Tokio 1.x runtime` — reqwest enregistre ses IO directement avec Tokio.

Pattern utilisé dans `ffi/extractors.rs` pour contourner :
1. Singleton process-wide via `OnceLock<tokio::runtime::Runtime>` (multi-thread, 2 workers, `enable_all()`)
2. La méthode FFI est déclarée **synchrone** (pas `async fn`, pas `[Async]` dans le UDL)
3. À l'intérieur, on `tokio_runtime().block_on(extractor.run(...))`
4. Swift dispatche depuis `Task.detached(priority: .userInitiated)` pour ne pas geler le main thread

Cf. `import_from_notion` comme référence — les futurs extractors qui font de l'I/O réseau (Google Keep API, Apple Notes export, etc.) doivent suivre ce pattern. Les extractors purement sync (Bear via `rusqlite`, Craft via `realm-codec`) peuvent rester `async fn` UniFFI sans souci, car ils n'attendent rien qui exige un reactor Tokio.

### Détails par package — points d'attention

**Miroirs Codable FFI** (`PinkhaFFI`) :
- `LeafFfi`, `BookFfi`, `BlockFfi`, `InlineTextFfi`, `InlineStyleFfi`, `BlockContentFfi`, `PropertyFfi`, `PropertyValueFfi`, `ViewFfi`, etc. — tous `Codable`, avec `init(from:)` / `encode(to:)` custom pour le format externally-tagged de serde.
- Inits publics memberwise pour `InlineTextFfi`, `BlockFfi`, `PropertyFfi` (auto-synth Swift = internal pour structs publics).
- Helpers sur `BlockContentFfi` : `plainText`, `spansOrEmpty`, `isTodo`, `doneTodo`, `withText`, `withSpans`, `toAttributedString`.
- **Décodage tolérant aux variantes futures** : une variante inconnue de `BlockContentFfi` ou d'`InlineStyleFfi` se décode en `.unknown(JSONValueFfi)`, qui garde le JSON d'origine et le réécrit tel quel — une variante ajoutée côté Rust ne rend plus jamais une leaf illisible. Seule une valeur qui n'a pas la forme d'une variante serde (`{}`, un nombre, un objet à plusieurs clés) lève encore. Les entiers restent entiers (`Int64`/`UInt64`), jamais arrondis par `Double`.
- **`.raw(markdown:)` / `InlineStyleFfi.raw`** (Markdown que Pinkha n'interprète pas, venu d'un vault) : bloc rendu en lecture seule, monospace, étiqueté « Markdown » (`RawBlockRowView`) ; « Change to » (`canChangeKind`) et la fusion par retour arrière (`isPreservedVerbatim`) lui sont retirés, pour que ses octets repartent intacts. Une portion inline `.raw` s'affiche en monospace et survit à l'aller-retour `NSAttributedString` par `.pinkhaRaw` ; les styles inconnus, par `.pinkhaUnknownStyles`.

**RichTextEditor** (`PinkhaRichText`) :
- `ExpandingTextView : UITextView` — hauteur auto via `intrinsicContentSize`, hooks pour Shift+Enter et toggles bold/italic/underline (clavier hardware).
- `RichTextEditor : UIViewRepresentable` — bindings `spans` / `isFocused`, init public à 33 paramètres (callbacks + accent + theme + keyboard appearance + mention lookup…).
- `spansToAttributed` / `attributedToSpans` — conversion aller-retour avec `NSAttributedString.Key.pinkhaColor` pour préserver le nom de couleur (round-trip fiable).
- `MenuButton : UIButton` — détecte la fermeture des menus déroulants (hide-on-menu façon Notes.app) via `contextMenuInteraction(_:willEndFor:)`.
- Toolbar pill iOS 26 : `UIVisualEffectView(UIGlassEffect())`, ordre Coller / Aa (B/I/U/S/code) / Highlighter / ¶ (block color) / Undo / Redo / Outdent / Indent, puis Return / Dismiss **épinglés** au bord droit (#531) : les outils défilent à côté d'eux, jamais dessous.
- `markdownShortcut(for:)` (free function, testable) : `# `→H1, `## `→H2, `### `→H3 … `###### `→H6, trois backticks→bloc de code, `> `→Quote, `!! `→Callout, `[ ] `→Todo, `- `/`* `→puce, `1. `/`1) `→numéro, `---`→Divider.
- Optim : `lastSyncedSpans` par Coordinator (skip recomputation sur blocs non modifiés), `lastCanUndo`/`lastCanRedo` (évite recréation UIImage des boutons toolbar).
- `textViewDidChange` → `save()` à chaque frappe → burst undo VM-side, persist SQLite différé au flush du burst (1 write par burst, pas par caractère).

**ContentView** (`app/Sources/App/`) :
- 5 onglets iOS 26 `TabView` + `Tab` : Library | Desk | Books | Inbox | Search. Le Bureau se coupe dans les réglages.
- La barre d'onglets ne se replie jamais, et rien n'est posé au-dessus d'elle (décision du 2026-12-30). On crée par le « + » en haut.
- Une feuille ouverte depuis Récents s'ouvre dans l'onglet Library : `composer.pendingLanding`, sous l'animation de `CardOpeningStage`.
- Délègue le rendu à `LibraryView`, `BooksHomeView`, `InboxView`, `SearchView` (chacun dans son feature target).
- Owner de `Composer`, `AppSettings`, `TabManager`, `PinkhaStore` via `@State`/`@StateObject`.
- Hoste les sheets globaux (create, import, trash, settings, attach-to-book).

**LeafView + LeafViewModel** (`LeafFeature/Editor/`) :
- `EditableBlock : Identifiable, Equatable` — modèle en mémoire : `id`, `content: BlockContentFfi`, `spans: [InlineTextFfi]`, `done: Bool`, `color/backgroundColor/textDirection`.
- `LeafViewModel : @Observable, @MainActor` — `load`, `saveBlock` / `saveBlock(id:spans:)` (burst), `persistBlock` (structurel), `addBlock`, `deleteBlock`/`deleteBlocks(ids:)`, `moveBlock`, `applyBlockOrder`, `toggleBlockDone`, `updateBlockIcon`, `convertBlockContent`, `saveTitle`, `saveCover`.
- Mutations en mémoire directe (pas de rechargement SQLite après insert/delete — évite l'effacement du contenu en cours d'édition).
- Blocs supportés : Text, Heading (1/2/3), Quote, Callout (Quote + icône emoji), Todo, Divider, BulletedListItem, NumberedListItem, Code, Page, Book, Embed, Breadcrumb.
- `ForEach($vm.blocks) { $block in }` — two-way binding pour l'édition en place.
- **Retour arrière en début de bloc** : décidé par `BackspaceAtStart.decide` (fonction pure, testée), appliqué par `vm.backspaceAtStart(of:spans:)`. Règle : aucun texte ne disparaît. Fusion seulement dans un bloc dont le contenu *est* ses spans (texte, titre, citation, todo, listes) et si le bloc n'a pas d'enfants ; derrière un Divider, c'est le séparateur qui part ; derrière tout autre bloc (verset, embed, image, book, lien, code, raw…), rien ne bouge (retour haptique). Chaque issue est une seule étape d'annulation. Avant, les spans étaient ajoutés à un bloc qui les ignore, puis le bloc de texte supprimé : le texte était perdu.
- **Mode sélection** (bouton ⇅) : choisir, déplacer, agir sur plusieurs blocs — cf. section dédiée. Swipe-to-delete + menu contextuel, `.scrollDismissesKeyboard(.interactively)`, `autoFocusId` (focus auto sur bloc créé OU réinséré via undo).

**Undo / redo unifié** :
- `UndoManager` natif, `levelsOfUndo = 1000` (aligné sur la capacité du back Rust).
- 2 UI synchronisées : pill glass en bas à droite (clavier fermé) + boutons dans la toolbar clavier (clavier ouvert).
- `canUndoProvider`/`canRedoProvider` = closures live qui lisent `vm.canUndo`/`vm.canRedo` → toujours frais à chaque `updateUIView` / `textViewDidChange` / `didChangeSelection`.
- `vm.canUndo = undoMgr.canUndo || !blockBurstAnchor.isEmpty` — le bouton s'allume aussi quand un burst de typing est pending.
- Toutes les ops VM enregistrent leur inverse : add/delete/move block, toggle todo, change icon, convert content, save title, save cover, frappe.
- **Burst undo** (style Notes) : rafale continue de `saveBlock` sur même bloc = 1 seule étape undo. `burstInterval = 300 ms` d'inactivité → flush + persist SQLite + register undo. Switch de bloc flush l'ancien immédiatement.
- `BlockSnapshot { content, spans, done }` (Equatable) — état capturé pré-burst.
- `applyBlockSnapshot(blockId:snapshot:)` remplace l'élément entier dans `blocks` + persiste + re-register la reverse.
- Observer `NSUndoManagerCheckpoint` async-dispatché → évite le warning « Publishing changes from within view updates ».

**Resilience** (`PinkhaCore/Resilience.swift`) :
- `PinkhaError.userMessage` (FR), `isRecoverable`, `tryCatch(into: &errorMessage)`, `.errorAlert(message:onRetry:)`.

### Fraîcheur du FFI — `utilities/scripts/ensure-ffi-fresh.sh`

UniFFI grave un checksum d'API dans `pinkha.swift` **et** dans la
bibliothèque Rust compilée. S'ils divergent, `uniffiEnsurePinkhaInitialized()`
appelle `fatalError` au premier `PinkhaApi(...)` : l'app meurt au lancement,
sans dialogue. C'est arrivé en vrai (Sentry `APPLE-IOS-1S`, six occurrences).

Le xcframework est gitignoré et construit localement, donc la garde de dérive
en CI ne peut pas le voir. `run-on-sim.sh`, `run-on-device.sh` et
`run-on-both.sh` appellent `ensure-ffi-fresh.sh`, qui reconstruit quand une
source Rust, le `.udl`, `Cargo.lock` ou les bindings sont plus récents qu'un
jeton posé après la dernière construction réussie. ~3 min à froid, instantané
à chaud.

**Il passe avant la recherche de l'iPhone.** `xcodebuild -showdestinations`
résout les paquets SwiftPM, dont `PinkhaFFI` qui pointe sur
`pinkha.xcframework` : dans un worktree neuf, sans xcframework, la résolution
échoue et la détection concluait « iPhone introuvable, déverrouille-le » à
tort. Deux sessions s'y sont trompées le 2026-12-15.

Ne pas régénérer les bindings **après** le xcframework : ils deviendraient
l'artefact le plus récent et la garde reconstruirait à chaque lancement.

### Pinkha sur le Mac (Mac Catalyst, #622)

`./utilities/scripts/run-on-mac.sh` construit et ouvre l'app sur ce Mac
(`--behind` : sans prendre l'écran). Signée localement, sans droits.

- **Synchro iPhone ↔ Mac = la bibliothèque en fichiers** (`Documents/Library/`
  du conteneur iCloud), un index par appareil. Mesuré sur le Mac entre deux
  Pinkha ouvertes sur le même dossier : une feuille écrite par l'une arrive
  dans l'autre en 3 s environ. Entre deux appareils s'ajoute le délai d'iCloud.
- **Le Mac rejoint, il ne crée pas** : `VaultChoice.pinkhaFolder()` refuse
  quand `Library/` n'existe pas. Une feuille écrite dans un dossier neuf
  empêcherait l'iPhone d'y convertir sa bibliothèque.
- **Deux portes, dans `ICloudContainer`** : `sharedURL()` pour ce qui se
  partage (la bibliothèque, ses instantanés, une clé par appareil) ; `url()`
  pour ce qu'un appareil garde de lui-même (instantanés classiques, journal
  des lancements), `nil` sur le Mac. Dans le même dossier, les instantanés
  vides du Mac pousseraient ceux de l'iPhone hors de la rotation.
- Une app Mac non sandboxée atteint le conteneur **même sans droits**. Un
  essai laisse donc `Snapshots/Vault/<clé>/` dans le vrai iCloud : à ranger.
- Idiome Mac (`TARGETED_DEVICE_FAMILY` 6) : taille réelle. L'idiome iPad
  réduit tout à 77 %.

#### Taille du texte : `Font.pinkha`, jamais `.font(.body)` (#632)

Le Mac dessine le texte à 13 pt (corps) et 10 pt (légendes), et n'a pas de
Dynamic Type : `.dynamicTypeSize` à la racine ne change rien sous Catalyst,
et agrandir la fenêtre entière rend le texte flou (mesuré dans #629, bords
nets 48 % → 4 % à ×1,5). D'où `MacTextSize` (PinkhaCore) : corps à 18 pt par
défaut, de 16 à 32 pt par ⌘+ / ⌘− / ⌘0 (menu Présentation), jamais rien
sous 14 pt, choix gardé d'un lancement à l'autre. `--mac-text-size <pt>`
fixe une taille pour un lancement sans l'écrire (captures).

- **Tout texte passe par `.font(.pinkha(.style))`** ou
  `UIFont.pinkhaPreferred(forTextStyle:)`, et les jetons `Font.pinkhaTitle…`
  y passent aussi. Sur iPhone et iPad ils rendent la valeur du système
  elle-même (`.body`, pas un équivalent) — un test le vérifie. Un
  `.font(.body)` neuf resterait à 13 pt sur le Mac.
- **Une longueur dessinée pour le texte** (cadre d'icône, marge de rangée)
  passe par `MacTextSize.metric(_:)` : elle grandit avec le texte sur le
  Mac, elle reste telle quelle ailleurs. La liste du Mac serre les rangées
  sur leur texte : sans marge, la date touchait le trait.
- **Ce que le système impose**, mesuré le 2026-12-24 :
  - la **barre latérale** (`sidebarAdaptable`) garde sa taille, environ
    13 pt, même avec une police posée sur le libellé du `Tab` ;
  - dans la **barre d'outils**, `Button(titre)` reste à 13 pt, mais une vue
    de libellé à nous garde sa police (et perd les couleurs de la barre, à
    reposer). Un bouton **désactivé** y redevient petit : la barre le
    redessine elle-même ;
  - les boutons à icône de la barre ne gardent que l'icône, quel que soit le
    style de libellé.

### Le pot d'argile : RealityKit, et le logo sort des mêmes sources (#652)

SceneKit est déprécié sur toutes les plateformes depuis la 26.0 : le pot est en
RealityKit. `RealityRenderer` plutôt que `RealityView`, parce qu'il ne dessine
que lorsqu'on le lui demande — un pot immobile ou caché ne coûte rien — et
qu'il sait dessiner hors écran sur le Mac.

`utilities/scripts/render-clay-pot.sh logo|icon|sheet` compile donc les sources
de l'app pour en tirer un PNG transparent, une icône candidate comparée à
l'actuelle, ou huit vues. Il n'écrit **jamais** dans `app/Pinkha.icon` : l'icône
part chez les testeurs, la changer est une décision de l'auteur.

**L'écran d'ouverture finit comme il commence, dans le noir** (#664, #685) : un
rayon fait le tour du pot de gauche à droite (`PotOpening`, une fonction pure et
symétrique), la lumière habituelle monte derrière lui et repart avant lui. L'app
sort ensuite de ce noir ; ne pas la faire apparaître sur le pot éclairé, la fin
paraît coupée. Ce fondu vit dans `OpeningView`, pas dans `PinkhaApp` : une
animation lancée depuis un `@State` de l'`App` n'atteint pas les vues de la
fenêtre, et l'app apparaissait d'une image à l'autre. À vérifier au film, aucun
test ne le voit. Le noir cache le temps de fabrication du pot ; pas prêt en 1,2 s,
ou avec Réduire les animations, c'est une image fixe (`LaunchPot`, tirée par
`render-clay-pot.sh still`) qui apparaît puis
s'efface. L'écran est noir **aussi en mode
clair**, comme le `UILaunchScreen` qui le précède (`LaunchNight`) : sinon un
éclair blanc. `render-clay-pot.sh opening` dessine l'animation en douze images.

### Polices du lecteur

Les thèmes Tranquille et Calme utilisent **Newsreader** et **Playfair
Display** (SIL OFL, embarquées dans `app/Resources/Fonts/OFL/`). Elles
remplacent Publico Text et Canela Text, qui appartiennent à Commercial Type
et ne sont **pas redistribuables** — `app/Resources/Fonts/Bundled/` est
gitignoré et ne doit jamais entrer dans un commit. Choix, mesures et pièges :
`utilities/docs/FONT-SUBSTITUTION.md`.

### Sombre : niveau d'interface élevé

En sombre, iOS résout `systemBackground` en **noir pur**. `ContentView`
applique `.pinkhaElevatedSurfaces()`, qui place la fenêtre au niveau
*elevated* d'UIKit — page `#1C1C1E`, rangées `#2C2C2E`. Ne pas « corriger »
ça en forçant une couleur sur la page seule : les rangées gardent la leur et
l'écart tombe de 28 à 3 points de luminance, rendant les cartes moins
lisibles. Mesuré. Cf. `ElevatedInterfaceLevel.swift`.

### Bords de défilement doux : la vue défilante possède le bord

Le contenu se **fond** sous les barres au lieu d'y être tranché (demande de
l'auteur, 2026-12-17 : « je veux du flou, du fondu »). Depuis iOS 26, chaque
vue défilante porte un *scroll edge effect* là où une barre flottante la
recouvre. Son style `automatic` devient `hard` (coupure nette et trait) sur
certains écrans, dont les listes à en-têtes de section collants.

- **Un modificateur, deux sortes d'emplacements** : `.pinkhaSoftScrollEdges()`
  (PinkhaCore, `SoftScrollEdges.swift`). Une fois à l'extérieur de tout le
  `body` de `ContentView` : il descend dans les onglets et les écrans
  poussés. Et une fois **à la racine de chaque feuille qui défile**, dans
  son type : une feuille présentée **n'en hérite pas** (mesuré sur iOS 27.2,
  `SoftScrollEdgesTests`). Une feuille neuve avec une liste le pose à son
  tour. Exclues : les feuilles de thème du lecteur (`ReaderSettingsSheet`,
  `ReaderThemeCustomizationSheet`), qui ont leur propre verre.
- **Haut et bas** (`.vertical`) : le système dessine l'effet aux deux bouts
  dans le sens du défilement — barre de navigation en haut, barre d'onglets
  et bulles en bas. Les deux bouts s'accordent.
- **La barre n'y peut rien.** `UINavigationBarAppearance` (fond transparent
  ou par défaut) ne change pas le bord : mesuré à pixels égaux chez ONT. En
  UIKit, c'est `scrollView.topEdgeEffect.style = .soft`.
- **C'est un réglage de rendu** : aucune zone sûre, aucun inset ne bouge. Il
  ne peut donc pas nourrir la boucle de `LeafNavBarMinimizationModifier`.
  `ScrollEdgeSmokeUITests` le garde : il fait défiler chaque onglet et une
  leaf, puis change d'onglet depuis une leaf défilée, le geste qui gelait.
- `SoftScrollEdgesTests` relit `topEdgeEffect.style` sur la vue UIKit
  derrière une `List` : c'est le seul endroit où le style se laisse relire.
  Son test `aSheetDoesNotInheritItFromTheRoot` échouera le jour où iOS
  propagera le style aux feuilles : les copies par feuille pourront partir.

### Au défilement, la barre d'une feuille se rassemble en son cadenas (#666, #670)

Sur iPhone, défiler vers le bas ne laisse en haut que le cadenas, ouvert ou
fermé ; remonter de 20 pt ou revenir en haut ramène tout. Demande de l'auteur
(2026-12-30) : verrouiller sans devoir d'abord remonter.

| pièce | rôle |
|---|---|
| `BarGathering` | la règle, pure et testée : 6 pt vers le bas, 20 vers le haut, le haut de la feuille déploie toujours |
| `BarGatherer` | la suit sans redessiner la feuille : SwiftUI ne voit que `isGathered`, et seulement quand il change |
| `documentToolbar` | vide la barre dès que le rassemblement commence, la remplit dès qu'il se défait |
| `navigationBarBackButtonHidden` | retire le bouton retour, tant que la barre est rassemblée |
| `GatheringControls` | dessine le mouvement **sur la page**, à la place exacte de la barre : un seul cadenas, une seule taille — celle du texte du lecteur, comme la barre —, le même chemin dans les deux sens (#690) |
| `BarCurtain` | masque la barre pendant qu'elle se vide ou se remplit (0,6 s), à son propre rythme |
| `.toolbarVisibility(.visible)` | garde la barre en place quand elle est vide |
| `SteadyScrollEdges.topBand` | remonte le flou de 54 pt, dès que la barre est vide |

- **Pourquoi ne pas laisser faire le système.** Son verre gonfle en voyageant,
  et le cadenas avec lui : 18 % de trop, puis un rétrécissement à l'arrivée
  (mesuré image par image). Au retour, c'était un cadenas fondu dans un autre.
  Les places de la barre sont **figées** au moment où la page prend la main
  (`placesAtRest`) : la barre les bouge pendant qu'elle se règle. Les autres
  boutons sont **par-dessus** le verre, pas dedans : le verre ne rend pas une
  opacité intermédiaire.
- **Pourquoi le cadenas quitte la barre.** Tout ce que la barre contient, verre
  ou non, appelle le flou de la barre entière : texte net à partir de 146 pt,
  quoi que fasse notre bande. Barre vide : 94 pt.
- **Une barre vide doit rester visible.** SwiftUI retire une barre vide, et UIKit
  ne compte plus une barre d'opacité 0 : dans les deux cas la zone sûre perd
  54 pt, la page saute d'autant, le saut passe pour une remontée, la barre se
  rouvre et se referme sans fin (journal du 2026-12-30 : un tour toutes les
  0,6 s, sous le doigt). `.toolbarVisibility(.visible)` l'empêche ; ne pas le retirer.

- La minimisation du **système** ne sait pas épargner un élément (vérifié dans
  le SDK 27.3) : sur iPhone la barre reste donc en `.never`. iPad et Mac gardent
  celle du système.
- **Rien ne bouge dans la mise en page** : ni hauteur de barre, ni zone sûre, ni
  marge. La boucle décrite juste dessous n'a rien à se mettre sous la dent.
- **Une hauteur corrigée n'est pas un défilement.** La liste devine la hauteur
  des rangées jamais dessinées : une feuille rouverte à mi-parcours en a
  plusieurs écrans au-dessus. En y remontant, `contentOffset` et la hauteur
  totale sautent ensemble de 30 à 180 pt sans que rien ne bouge à l'écran ;
  pris pour une descente, chaque saut refermait la barre (une trentaine de
  bascules pour une remontée, vidéo de l'auteur du 2026-12-31). `BarGathering`
  ne décide rien sur une image où la hauteur change. `--ui-test-uneven-leaf`
  reproduit ce cas ; les feuilles aux paragraphes égaux, non.
- **Éprouver la barre avec un texte agrandi** (`simctl ui … content_size
  extra-extra-large`) : ses icônes suivent la taille du texte.
- Seul un défilement mené par le **doigt** (élan compris) rassemble : UIKit
  défile aussi pour montrer le curseur, et une recherche pour montrer un bloc.
- Le rebond du bas ne compte pas comme une remontée.
- Avec VoiceOver, la barre reste déployée. En plein texte et pendant une
  sélection aussi.
- Masquer le bouton retour coupe les gestes de retour **du système** ;
  `BackSwipeEdge` (#651) y répond alors, sans que la page suive le doigt. Le
  fondre par son opacité ne marche pas : le verre de toute la barre est un seul
  calque, et il reste un disque vide (opacité, `isHidden` et échelle du calque
  essayées).

### Minimisation de la barre de navigation : figer la zone sûre

*Sur iPhone la barre d'une feuille ne se minimise plus (section précédente) ;
ceci vaut pour l'iPad, et explique pourquoi le modificateur reste.*

`LeafNavBarMinimizationModifier` applique
`.toolbarMinimizationBehavior(.onScrollDown, for: .navigationBar)`. Il **doit**
rester accompagné de
`.toolbarMinimizationSafeAreaAdjustment(.disabled, for: .navigationBar)`.

Par défaut la zone sûre suit la barre pendant qu'elle se rétracte, pour que le
contenu occupe la place libérée. Mais changer la zone sûre d'un `ScrollView`
déclenche `_notifyDidScroll`, que l'observateur de défilement de la barre
écoute pour décider de sa hauteur — laquelle redéfinit la zone sûre. C'est un
cycle.

Hors transition il s'amortit : chaque tour attend l'image suivante. En tapant
un onglet depuis une leaf, la mise en page est **synchrone**
(`layoutBelowIfNeeded` sous `performWithoutAnimation`) : plus de frontière
d'image, le cycle tourne sur place, l'app gèle à 100 % de CPU avec les deux
écrans composités l'un sur l'autre. Profil d'un gel réel :

```
_UIViewControllerTransitionConductor startDeferredTransitionIfNeeded
  → performWithoutAnimation → layoutBelowIfNeeded
      → UIView _updateSafeAreaInsets
          → UIScrollView setSafeAreaInsets: → _notifyDidScroll
              → UINavigationController _observeScrollViewDidScroll:topLayoutType:
                  → _edgeInsetsForChildViewController:  (et on recommence)
```

`.disabled` fige la zone sûre pendant la rétraction : la barre se rétracte
toujours (le réglage d'accessibilité est préservé), mais plus rien ne reboucle.
Apple documente ce cas comme « utile quand le contenu passe sous la barre » —
soit une leaf à couverture, qui pose déjà `.ignoresSafeArea(.top)`.

> ⚠️ Ce gel a résisté à **six** bisections par hypothèse. Ce qui l'a trouvé :
> échantillonner le processus *pendant* le gel (`sample <pid>`) et lire l'épine
> à forte densité, pas relire le code. Deux fausses pistes coûteuses : la barre
> d'onglets du **bas** (`tabBarMinimizeBehavior`, testée et innocentée) et le
> nombre de blocs (800 blocs ne reproduisent rien). Le gel n'a **jamais** été
> reproduit automatiquement — la validation est passée par une bisection à deux
> coups sur l'appareil.

Corollaire testé à part : `titleInNavBar` compare
`contentOffset.y + contentInsets.top` à un seuil alors que sa réaction modifie
cet inset. `titleShouldEnterNavBar(offset:currently:)` porte une zone morte
40–60 pt pour que ce drapeau ne puisse pas osciller. Nécessaire, mais pas
suffisant seul : la rétraction déplace l'inset de bien plus de 20 pt.

### iOS 27 — `.reorderable()` avale les modificateurs posés dans la rangée

Sur iOS 27, `.reorderable()` ne laisse pas survivre les modificateurs de rangée
appliqués **à l'intérieur** de la vue de rangée. Ils doivent être posés sur le
`ForEach`.

Deux bugs visuels distincts en sont déjà venus :

- `.listRowSeparator(.hidden)` — un trait réapparaissait entre chaque bloc,
  donnant l'illusion qu'un Divider était inséré à chaque retour à la ligne
- `.listRowBackground(Color.clear)` — les blocs reprenaient le fond de rangée
  système, qui recouvrait le papier du thème. Le thème ne s'affichait plus que
  derrière l'en-tête (couverture, icône, titre), hors du `ForEach`. Mesuré :
  `#423B30` en haut, `#1C1C1E` en dessous

- `.listRowInsets(...)` — le troisième, resté dans la rangée jusqu'au
  2026-12-17 : chaque bloc retombait sur les marges par défaut de la liste,
  soit **+30 pt entre deux blocs** (un bloc vide prenait une ligne + 30 pt) et
  une marge figée à 16 pt, le curseur MARGINS sans effet (#520)

Règle : quand `.reorderable()` est là, **tout** modificateur `listRow*` se pose
sur le `ForEach`, jamais dans `blockListRow`. Ils sont regroupés dans
`LeafBlockRowChrome`, posé sur le `ForEach` de `LeafView.blockRows`.

### Mode sélection : choisir, déplacer, agir sur plusieurs blocs (#536, #537, #538)

Un seul mode, une seule entrée : le bouton ⇅ de la barre. **Aucun geste sur la
page n'y mène.** Chaque vue de texte portait un appui long « à un doigt » qui
l'ouvrait ; deux doigts posés sur deux blocs (le geste du mode lecture) étaient
pour chaque vue un appui à un doigt. Le reconnaisseur a été retiré
(`testTwoFingersHeldOnTwoBlocksDoNotSelect`, événements posés par
`MultiTouch.press`).

```
LeafView+Selection · BlockSelectionBar   mode, cartes, barre d'actions, glisser
  └─ LeafViewModel+Selection             applyBlockEdit : un appel, un undo
       └─ edit_blocks / move_blocks / restore_blocks   (ffi/block_selection.rs)
            └─ use_cases/block_selection.rs            un load, un save
```

- **Un geste = un appel Rust = un save = une étape d'annulation.** L'issue
  porte les blocs avant et après ; annuler rend l'arbre d'avant à
  `restore_blocks`. Les trois passent par `edit_leaf`, donc par la garde de
  conflit du vault. Indent / Outdent d'une rangée seule suivent ce chemin
  (ils n'étaient pas annulables).
- **Aucun texte perdu.** Un bloc qui ne peut pas prendre le type (image,
  séparateur, verset, embed, leaf, book, raw) garde son contenu et compte dans
  `skipped`, affiché. Le séparateur n'est pas un type proposé. Supprimer
  épargne un enfant laissé hors de la sélection : il prend la place du parent.
- **Déplacer** : `reorder_blocks` ne connaît que la racine, or la liste est
  l'arbre aplati. Un enfant déplacé, ou les enfants d'un parent déplacé, ne
  bougeaient qu'à l'écran. `move_blocks` déplace les sous-arbres ; un bloc
  garde son niveau si l'endroit le permet, sinon le plus proche.
- **Glisser (iOS 27)** : le menu contextuel d'une rangée est coupé dans le
  mode, son appui long prenait celui du glisser. Les rangées qui voyagent
  (enfants, ou reste de la sélection) se replient à hauteur nulle, sans
  quitter la liste.

> ⚠️ **Le `move` de `.reorderContainer` ne doit bouger que la rangée tenue**
> avant de rendre la main : la liste anime elle-même ce déplacement, et un
> second dans la même mise à jour fait planter `UICollectionView` (« attempt
> to move item … to both … and … »). D'où `placeRow`, puis `moveBlocks` au
> tour de boucle suivant.

`--ui-test-every-block` sème un bloc de chaque sorte, listes imbriquées en tête.

**« Change to » d'un seul bloc passe par la même action** (`edit_blocks`,
`NewBlockType.convertible` pour les deux menus). Il reconstruisait le bloc
depuis ses spans, qu'un bloc de code, un embed ou un lien de sous-page n'a
pas : le contenu partait. `BlockContentFfi.canChangeKind` ne décide que de ce
que le menu montre ; un test vérifie qu'il dit la même chose que Rust. Le
séparateur n'y est plus (il effaçait le texte) : `/` ou `---`. « Convert to
embed » n'est offert que si le bloc **est** un lien, rien d'autre.

**Un verrou pose fin au mode** : « verrouiller en quittant » (#532) peut
verrouiller la leaf depuis l'arrière-plan, blocs encore choisis. Hors du mode,
la poignée d'une image et le bord qui tourne la page se touchent presque (4 pt
de recouvrement, la poignée gagne) ; dans le mode, ni l'une ni l'autre ne
répond. `EditorGesturesTogetherUITests` garde ces rencontres.

Tout bloc neuf — frappe, image, verset — s'insère par
`LeafViewModel.insertNewBlock` : même place à l'écran et dans l'arbre de Rust.

### La leaf et l'aperçu « Customize Theme » : une seule mise en page

`Editor/LeafBlockColumn.swift` porte tout ce qui place un bloc sur la page :
`LeafBlockRow` (indentation + `BlockRowView`), `LeafBlockRowChrome`,
`LeafBlockListStyle`, `ReaderRenderingEnvironment`. `LeafView.documentList` et
`ReaderThemePreview` sont construits avec — l'aperçu montre les premiers blocs
de la leaf (callouts, blocs vides compris, `ReaderPreviewContent`), avec des
rappels en lecture seule. Ne pas redonner à l'aperçu son propre rendu : il
avait réimplémenté le texte seul, et à réglages égaux un callout devenait un
paragraphe, l'écart entre paragraphes un tiers de celui de la page.
`PreviewParityUITests` mesure la leaf et l'aperçu dans l'app et exige
l'égalité (± 1 pt) ; `ReaderOptionsGeometryTests` mesure chaque option sur les
deux surfaces.

Deux options n'étaient pas appliquées, corrigées à la racine :

- **WORD SPACING** posait `.tracking`, qui est un interlettrage : il écartait
  toutes les lettres. TextKit n'a pas d'attribut d'espace entre mots ; la
  valeur voyage dans `.pinkhaWordSpacing` et `applyWordSpacing` la change en
  kern sur les espaces (au rendu et à chaque frappe) ;
- **Bold** ajoutait un trait de graisse au descripteur d'une fonte NOMMÉE
  (Georgia, Charter, Newsreader…) : le nom l'emporte, la graisse restait 0.
  `UIFont.withWeight` choisit la face de la famille la plus proche.

### Tout Markdown, modifiable (VAULT-FORMAT § 24)

La cible : tout ce que CommonMark et GFM expriment se modifie dans Pinkha.
`tests/integration_markdown_spec.rs` passe les 695 exemples des deux specs au
codec ; `READ_AS_SPECIFIED` retient combien sont lus comme la spec le dit, par
section, et ne peut que monter.

- **Un bloc de code est un seul span sans style** (`spansOrEmpty`), édité par
  la même vue que les autres blocs (`RichTextEditor(isCode: true)`) : frappe,
  annulation et focus sont ceux de tout le monde. Retour = une ligne de code ;
  **après deux lignes vides à la fin, il quitte le bloc**.
- **UIKit perd les attributs maison à la frappe** : une lettre tapée dans du
  code garde la police, pas `.pinkhaCode`. `markMonospacedRuns` la remarque —
  sans lui, une lettre tapée dans un `#tag` brut deviendrait du code.
- **Chaque niveau de titre est un cran plus grand que le suivant**
  (`HeadingFace`, 10 à 15 % selon la taille du texte), le dernier à la taille du
  corps, le titre de la feuille au-dessus de tous. La taille d'abord, puis la
  graisse et l'espace ; jamais une couleur plus pâle (kératocône).
- **Un tableau n'a qu'une vue de texte** (`TableRowView`) : la cellule où l'on
  écrit ; les autres sont du texte dessiné. La forme (lignes, colonnes) se
  change en Rust (`edit_table`). Il n'est **pas** `.disabled` sur une feuille
  verrouillée mais `isReadOnly` : sous `.disabled`, il ne reçoit plus aucun
  toucher et un tableau large ne défile plus.
- **Coller** passe d'abord par `paste_markdown` : du Markdown ou des lignes de
  tableur deviennent des blocs, la prose reste dans la ligne.
- **La barre d'une citation court le long des blocs qu'elle contient**
  (`enclosingQuoteDepths`, dessinée par `LeafBlockRow`).
- **Le numéro d'une liste** vient de `list_numbers` (Rust) et de
  `numberedListOrdinal` (Swift), qui lisent tous deux `list_start` : changer
  l'un, c'est changer l'autre.
- **Une note de bas de page est deux choses** : l'appel, un style dont le texte
  est l'étiquette, et la note, un bloc à la fin de la feuille.
  `addFootnote(in:)` pose les deux en une seule annulation. L'appel est un lien
  `pinkha://footnote/<étiquette>` ; le toucher amène à la note, et l'étiquette
  de la note ramène à l'appel.
- **La marque d'un surlignage est sa couleur de fond elle-même**
  (`HighlightColor.band`, un objet `UIColor` unique par couleur) : UIKit garde
  `.backgroundColor` à la frappe et perd nos attributs. Les teintes sont celles
  de `page/palette.rs` ; changer l'une, c'est changer l'autre.
- **Les rangées cachées par un encadré replié** ne sont pas retirées de
  `vm.blocks` : `rowsHidden(by:)` les rend vides, pour que déplacer, annuler et
  numéroter continuent de compter juste.
- **Une formule est un seul caractère dans l'éditeur** (`FormulaAttachment`),
  quelle que soit la longueur de son TeX. Une position se compte avec
  `editorLength`, jamais avec la longueur de `content` ; un texte se compare et
  se copie avec `sourceText`, car deux formules ont le même `string`. SwiftMath
  et `math-core` sont épinglés à une version exacte : changer l'un, c'est
  repasser `no_formula_breaks_the_page` et `FormulaTests`.
- **Un diagramme est un bloc de code `mermaid`**, dessiné par
  `DiagramRenderer.shared` : une seule vue web pour toute l'app, jamais montrée,
  dont la page interdit tout script (la bibliothèque y entre en *user script*).
  Monter de version : recompresser `dist/mermaid.min.js` par `xz -9e`, changer
  l'empreinte dans `DiagramIntegrationTests`, regarder un diagramme de chaque
  sorte en sombre.
  Ses fichiers vivent dans `app/Resources/Diagrams`, pas dans le paquet : le
  2026-12-23, la CI a gardé dans l'app une copie du matin du bundle de
  `LeafFeature`, sans eux, et aucun diagramme ne se dessinait. Rien, dans le
  plan de Xcode, ne lui fait relire ce bundle après l'écriture du paquet. Les
  fichiers de la cible app, eux, sont suivis un par un.
- **Un commentaire ne sort jamais** : toute sortie nouvelle (page, partage,
  export pour quelqu'un d'autre) part de `domain::aside::without_comments` ou
  `for_a_reader`, jamais de la feuille elle-même. Dans l'éditeur, sa marque est
  son soulignement en tirets, celle d'une note la couleur de sa bande
  (`Aside`) : comme pour le surlignage, ce qu'UIKit garde à la frappe.
- **L'état d'une tâche** se change par `set_task_state`, qui tient `done` et
  `task_mark` d'accord. `update_block` efface la marque quand `done` change.
- **Un lien vers une feuille se lit par `domain::place::LeafLink`**, jamais en
  découpant l'URL (`leafLink(url:)` en Swift) : il peut finir par un endroit
  (`#Titre`, `#^id`), ou n'être qu'un endroit de la feuille même. Un nouvel
  écran qui montre des liens passe par `onOpenLeafLink`.
- **Un passage intégré** (`LeafSectionCard`) réemploie `LeafBlockRow` avec les
  callbacks `readOnly` ; `isInsideSection` empêche un passage d'en montrer un
  autre, sans quoi deux feuilles qui se citent ne finiraient jamais.
- **Un PDF en sombre** est inversé puis tourné de 180° de teinte (`PDFPaper`),
  réglage `pdfDarkPages`, allumé par défaut.
- **Un variant qui porte du texte riche** l'expose par `rich_texts()` : la
  recherche, les liens, le partage et les imports le parcourent par là.
- **Version `.pinkha` écrite au plus juste** (`share.rs`, `version_needed`) :
  un nouveau variant du modèle monte la version, seulement pour les feuilles
  qui l'emploient.
- **Un construct appris** : monter `READER_VERSION`
  (`migrations/raw_markdown.rs`) et `INDEX_VERSION` (index du vault) ; les
  sources brutes sont relues une fois, et remplacées seulement si elles
  se réécrivent à l'octet près.

### Conversion à la frappe : raccourcis markdown et menu `/`

`convertWhileTyping` (`LeafViewModel+TypedConversion.swift`) est le seul chemin
d'une conversion déclenchée par la frappe. Quatre règles, chacune mesurée le
2026-12-23 :

- **La rangée change de type, donc de vue : il faut rendre le focus au bloc.**
  Sans `autoFocusId`, chaque raccourci fermait le clavier. Et la rangée
  sortante peut entendre la demande avant la nouvelle : `isBeingReplaced`
  l'empêche de la prendre (une fois sur deux sinon, tracé). La nouvelle
  prend le clavier dès qu'elle entre dans la fenêtre (`takesKeyboardOnEntry`) :
  par `isFocused`, 100 à 250 ms sans premier répondant perdaient des lettres.
- **`---` n'arrive jamais tel quel depuis le clavier à l'écran.** La
  ponctuation intelligente écrit `—` au deuxième tiret, puis `—-`. `typeText`
  d'XCUITest ne le montre pas : seuls des taps sur les touches le font.
- **Un raccourci ne convertit que la frappe qui le complète** (comparaison avec
  `knownText`). Tester le seul préfixe reconvertit les caractères littéraux
  qu'une annulation vient de rendre, dès la lettre suivante.
- **Deux étapes d'annulation.** `UndoManager` regroupe tout ce qui est
  enregistré dans un même tour de boucle ; `startNewUndoStep()` ferme le groupe
  **et le rouvre aussitôt**. L'un sans l'autre lève une exception Objective-C.

Un texte qui n'est pas un bloc à lui seul (titre, légende d'image) passe
`onConvert: nil` : `# ` dans une légende transformait l'image en titre.

Le numéro d'une liste numérotée est **calculé** (`numberedListOrdinal`), jamais
stocké ; vault, page web et Markdown partagé appliquent la même règle — une
suite d'éléments frères, qu'un autre bloc interrompt et que les enfants
n'interrompent pas.

### Fond de page : calque à la racine, pas `.background` sur la liste

Le fond du thème d'une leaf est un frère du `ScrollViewReader` dans un `ZStack`,
à la racine de `LeafView.body`. Il ne doit **pas** revenir en `.background(...)`
sur la liste.

En `.background`, il est soumis à la zone sûre : le papier s'arrête sous la
barre d'état, au-dessus de la barre d'onglets, et sous la pastille du clavier.
Corriger ça sur place revient à élargir l'exclusion de zone sûre de la liste —
or c'est cette même zone qui définit la fenêtre visible dont dépend l'ancre de
`proxy.scrollTo`. Un `.ignoresSafeArea()` nu y fait viser 90 % d'un écran
s'étendant sous le clavier : le bloc atterrit derrière lui et le défilement au
tap paraît mort. Deux besoins sur un seul point ; en calque séparé, ils cessent
de se disputer.

Corollaire : il n'y a plus de défilement automatique quand un bloc prend le
focus. UIKit révèle déjà le curseur seul. La version maison visait une ancre
définie par cette zone sûre — retirée sur demande après l'avoir constaté.

### La zone du clavier ne compte que s'il y a un clavier (#530)

SwiftUI tient sa propre idée de la zone sûre du clavier, et elle peut lui
survivre : la page reste courte, la pastille annuler et le bouton d'édition
flottent au milieu de l'écran. UIKit, lui, a raison (`keyboardWillHide` est
bien reçu, c'est ce qui fait revenir ces boutons). Défaut connu d'Apple, sous
plusieurs déclencheurs : FB20749624, FB24706384,
https://developer.apple.com/forums/thread/804413.

`KeyboardRegionGate` ignore donc la région `.keyboard` tant que
`keyboardVisible` est faux. Il se pose **à la racine** de `LeafView.body`, hors
de tout ce qui se cale sur le bas. Clavier levé, rien ne change : la révélation
du curseur a été mesurée identique avec et sans.

Ce qui est établi et ce qui ne l'est pas :

- sur la capture de l'auteur, l'écart vaut **488 pt**, soit clavier et
  accessoire (408) plus l'accessoire une seconde fois (80). UIKit annonce
  exactement ce cadre, un instant, quand l'édition passe d'un bloc à l'autre :
  chaque bloc apporte sa propre barre ;
- le blocage lui-même n'a **jamais** été reproduit sur simulateur (iOS 27.3) :
  des centaines de fermetures, par la pastille, au doigt, pendant un changement
  de bloc, avec mouvement réduit, rotation et passage en arrière-plan ;
- SwiftUI ignore les notifications de clavier fabriquées : inutile d'essayer
  d'en poster pour simuler le défaut.

### Feuilles verrouillées : trois réglages, éteints par défaut (#532, #649)

- **Verrouiller en quittant** (`locksLeafOnLeaving`) : dès que la feuille quitte
  l'écran (retour, page tournée, autre onglet, sous-page) et au passage en
  arrière-plan (`.background`, jamais `.inactive`). `vm.lockOnLeaving()` écrit
  d'abord la frappe en attente, renonce si elle n'a pas pu l'être, ne touche pas
  une feuille déjà verrouillée et n'entre pas dans la pile d'annulation. Côté
  Rust, `update_leaf_locked` ne fait rien quand l'état est déjà le bon.
- **Plein texte une fois verrouillée** (`readsLockedLeavesInFullText`) : le mode
  lecture (`ReaderMode`), 1 s après. `automaticLeafId` retient la feuille qui
  l'a allumé : il s'éteint avec elle, alors que celui que l'utilisateur a choisi
  reste.
- **Éteindre un plein texte venu tout seul déverrouille la feuille** (#568), par
  le bouton lunettes comme par l'appui à plusieurs doigts : `ReaderMode.exit()`.
  Quitter la feuille, tourner la page ou changer d'onglet ne déverrouille rien,
  et un mode lecture demandé à la main ne touche pas au cadenas. Entre deux
  pages verrouillées, `lockedLeafArrived` passe aussitôt la main à la page
  affichée : c'est elle qu'on déverrouille, jamais celle qu'on vient de quitter.
- **Verrouiller en lisant** (`locksLeafWhileReading`, délai `readingLockDelay`) :
  `LeafReadingLock.swift`. La feuille se verrouille quand rien n'a été écrit et
  que ni clavier, ni feuille modale, ni menu n'a été ouvert pendant ce délai.
  **Tout toucher de l'écran relance le délai entier** (#671), et il ne part
  qu'une fois la feuille arrivée : `isCovered` compte la transition et la carte
  qui grandit (`PageCurtain`), sinon 500 ms passaient pendant l'ouverture. Ce verrou **reste en mémoire**
  (`isLockedByReading`) : lire ne change ni la date ni le fichier d'une feuille,
  et n'entre pas dans l'annulation. Un double tap sur le texte l'ouvre, sort du
  plein texte et pose le curseur sous le doigt ; le verrou que le lecteur a posé
  lui-même l'ignore. Ouvert par le cadenas ou les lunettes, il ne se referme pas
  avant qu'on ait défilé du doigt, écrit ou quitté la feuille (`staysOpen`) :
  le délai entier part de ce premier défilement (#691).
  Après le double tap, elle reste ouverte jusqu'au début de la frappe : le
  premier clavier peut venir plus tard que le délai.
  Les rangées verrouillées ne reçoivent aucun toucher : le double tap vit sur la
  vue hôte, qui retrouve le texte sous le point.
- Le feuilletage en *curl* monte la page suivante dès le début du geste.
  `PageGlimpse` dit qu'elle n'est qu'entrevue : rien ne se verrouille ni ne passe
  en plein texte tant que la page n'est pas tournée.

**L'en-tête d'une feuille verrouillée se referme** (#687) : la place des boutons
de couverture et d'icône revient au texte, qui monte avec le verrou. Tout ce qui
change `vm.locked` sous les yeux du lecteur le fait dans
`withAnimation(ReaderMode.motion)`, sinon la page saute. Plus bas dans la
feuille, l'en-tête hors de l'écran ne déplace pas les mots qu'on lit
(`testTheTextStaysPutWhileTheLockClosesAndOpensFurtherDown`).

### Mode lecture : les barres s'effacent sur place, elles ne partent pas (#568)

**Ne pas revenir à `.toolbar(.hidden)`** : la barre quitte la mise en page d'un
coup, sans animation, la zone sûre bouge et le texte avec, et le flou des bords
disparaît. Comme aucune zone sûre ne change, la boucle du gel décrite plus haut
n'a rien à se mettre sous la dent.

- **En haut**, la barre de navigation reste et ne garde que le retour et
  `readerToolbar`, là où se tenait « … ». **Ne pas masquer le bouton retour** :
  `navigationBarBackButtonHidden` coupe aussi les gestes de retour du système. C'est un élément de la barre, pas un
  bouton flottant : le système le place sur tout appareil, et rétrécit le groupe
  en lui puis l'en fait ressortir. Elle ne se minimise pas en plein texte :
  c'est la sortie.
  Son verre fait 8 pt de plus que l'élément : une étiquette de 36 pt donne le
  cercle de 44 (44 donnait un ovale de 52 × 44).
- **En bas**, `ReaderChromeFade` fond la barre d'onglets et la bulle de création
  jusqu'à **0** : à 0,011, leur fantôme se lisait sur une page sombre. Le flou
  qu'elles n'appellent plus vient de `SteadyScrollEdges`, plus bas. Le
  glissement de 12 pt passe par `sublayerTransform`, car déplacer la barre
  déplacerait la zone sûre ; rien ne glisse avec Mouvement réduit.
- **Le rythme vit dans `ReaderMode`**, posé par `withAnimation`. Déverrouiller et
  sortir se font dans **une seule** modification : un déverrouillage à part
  atteint la barre le premier et lui enlève son animation.
- `LeafNavBarMinimizationModifier` ne se retire **jamais** : son ancien
  `active: false` changeait de branche, reconstruisait la liste et renvoyait le
  lecteur en haut de la feuille. Même raison pour les rangées « Ajouter un
  bloc » et « Ajouter une couverture / une icône », qui deviennent invisibles au
  lieu de partir.
- Limite connue, **iPad seulement** : avec « masquer la barre d'état »
  (éteint par défaut), iPadOS retire la hauteur de cette barre de la zone sûre et
  le texte bouge d'autant. Rien de tel sur iPhone.

**Le flou du bas est court en plein texte** (`SteadyScrollEdges`) : 60 pt depuis
le bord, contre 189 sous la barre ouverte et la bulle, 126 sous la barre réduite,
134 sur iPad. Hors plein texte, celui des barres, inchangé. Pièges mesurés :

- le système redessine l'effet **en une fois**, même dans une animation. La bande
  change donc de hauteur image par image, par une vue `Animatable` — SwiftUI
  n'interpole pas un `UIViewRepresentable` directement ;
- les barres comptent pour le flou, tout entier, dès que leur opacité passe 0,01 ;
- la bande part de la hauteur exacte des barres et reste 150 ms après leur
  retour, pour que le flou ne soit jamais sans l'une ni l'autre.

**Le bas revient sur une seule horloge** (`ReaderChromeMotion`, fonctions pures
testées, #596), entraînée image par image par `ReaderMode.motion` : le flou monte
d'abord, puis les barres se fondent en montant de 12 pt. Entrer est la même
courbe lue à l'envers. La pilule d'annulation et le crayon font le même geste.

- **Le verre ne se dessine pas** tant que l'opacité **réelle** de sa vue vaut 0,
  même si une animation de calque prétend la montrer : les barres restaient
  absentes 300 ms puis surgissaient en une image. Entre 0 et 1, il reste du verre.
- UIKit ne donne aucun toucher à une vue sous 0,01 : `FirstTouch` rend les
  barres touchables juste avant qu'il cherche qui reçoit le toucher, sans quoi
  un appui rapide sur un onglet se perd.
- Une transition `.scale` posée après `.frame(maxWidth: .infinity)` grandit
  depuis le milieu de l'écran : la pilule traversait la page.

**Le flou du haut est là tout le temps** (`SteadyScrollEdges`), feuille ordinaire
comprise. Il suivait la barre : 156 pt sous la barre ouverte, 102 une fois
qu'elle s'est rétractée. Une `UIScrollEdgeElementContainerInteraction` se tient à
la place de la barre ouverte et ne part jamais. Quand la barre se rassemble en son
cadenas, elle **glisse** de 54 pt vers le haut (156 → 102), image par image, et
redescend avec les contrôles ; en plein texte elle reste haute. Il lui faut le cadre de la barre
**et du verre** à plus de 0,01 d'opacité : une étiquette, une image ou un bouton
ne suffisent pas (douze configurations mesurées). Elle ne touche aucun inset.

### Quand deux hypothèses tombent, instrumenter

Ce projet l'a prouvé deux fois dans la même journée (2026-08-11) :

- le gel au changement d'onglet a résisté à **six** bisections par hypothèse ;
  `sample <pid>` pendant le gel a donné la réponse en une lecture (PRO-144)
- le placement du curseur a résisté à **sept** hypothèses ; trois captures de
  `textViewDidChangeSelection` ont livré le fait établi (PRO-145)

Deviner coûte un aller-retour utilisateur par essai. Mesurer coûte un build.
Au-delà de deux hypothèses infirmées, instrumenter — journal horodaté, identité
de l'objet observé, pile d'appels — plutôt que d'en formuler une troisième.

Deux pièges rencontrés en instrumentant : `NSLog` tronque les messages longs
(imprimer une trame de pile par ligne), et un journal qui n'identifie pas
l'objet observé mélange les instances — toutes les vues de texte partagent le
même délégué.

### Tourner les pages d'un Book (`LeafFeature/Paging/`)

Une leaf **reliée à un Book** passe à la précédente / suivante d'un balayage
**depuis les bords** de l'écran (24 pt), **d'où qu'on l'ouvre** (#514) : vues
du Book, accueil de la Library et ses récents, Shelf, Search (titre et
extrait), lien de sous-page ou mention, lien `pinkha://leaf/`, sélecteur
d'onglets. Une leaf volante s'ouvre comme avant : `LeafView` nu, aucun geste.

**Une seule façon d'ouvrir une leaf : `OpenedLeaf`** (`Paging/OpenedLeaf.swift`).
Aucun point d'entrée ne pousse `LeafView` ou `LeafPager` lui-même. La décision
(`LeafOpening.decide`, fonction pure testée) :

| ouverte depuis | ordre des pages |
|---|---|
| une vue du Book | celui que **cette vue** affiche — tri, filtre, recherche (`BookViewModel.pageOrder`, publié par `BookView` dans l'environnement `leafPageOrder` et lu **dans la rangée** : une destination poussée n'hérite pas de l'environnement du lien) |
| partout ailleurs | celui que **le Book affiche en ce moment** — la vue où l'auteur l'a laissé, avec son tri, son sens, son regroupement par date et ses filtres — lu en Rust en **un** appel : `leaf_book_context(leaf_id)` (`use_cases/page_turn.rs`) |
| leaf volante, ou seule de son Book | aucune — `LeafView` nu |

**Sens (#522, règle de l'auteur)** : un balayage qui part du **bord droit**
(doigt vers la gauche) montre la leaf **suivante** — la rangée du dessous dans
cet ordre ; du **bord gauche**, la précédente. Mesuré par XCUITest depuis
l'accueil, le Book et Search (`PageTurnDirectionUITests`).

- **Vue active, persistée** : `Book.active_view_id` (blob JSON en SQLite,
  `pinkha.active_view` dans le `.base` d'un vault). `BookViewModel` l'écrit à
  chaque changement de vue (`set_active_view`, sans écriture si rien ne
  change) et rouvre le Book dessus. `Book::reading_view()` est **la** règle,
  des deux côtés : vue active si elle existe encore, sinon la première vue
  List, sinon la première vue. Rien n'est figé : un tri changé dans le Book
  vaut dès la prochaine ouverture, d'où qu'elle vienne.
- **Cause de #522** (mesurée) : l'ordre hors du Book était celui de la vue
  par défaut, pas celui de la vue que l'auteur regardait. Une Table triée par
  nom (One, Three, Two) contre une List non triée (One, Two, Three) : depuis
  « Page Two », le bord droit montrait Three, c'est-à-dire **la rangée du
  dessus** — l'inversion ressentie. Le geste, lui, était juste partout.
  Second défaut trouvé en chemin : changer de vue ne relisait pas les
  rangées (`activateView` / `addView` n'appelaient pas
  `refreshSortedEntries`) — le Book montrait l'ordre de la vue précédente
  sous le nom de la nouvelle.
- Filtres et tris de la vue s'appliquent (`book_use_cases::reading_order`) ;
  un regroupement par date se lit seau après seau, **sur une vue List
  seulement** (les autres dispositions l'ignorent, comme
  `BookViewModel.displayOrder`). Si le filtre exclut la leaf ouverte, on
  feuillette la même vue **sans filtre** plutôt que de refuser de tourner.
- **Leaf dans plusieurs Books** : le **plus ancien** Book (`created_at`, puis
  l'id à égalité). Ni l'ordre de reliure ni une édition ne le déplacent.
- Une rangée relie sa leaf selon **une seule règle**, `Book::row_leaf` :
  `Entry.leaf_id`, sinon la cellule cachée `__pinkha_page__`. Rust l'écrit
  dans `leaf_id` avant que les rangées ne traversent la FFI
  (`get_book_json`, `query_book_json` et dérivés, recherche, corbeille), et
  `BookViewModel.leafId(for:)` ne lit que `entry.leafId`. Le store SQLite ne
  charge que les Books dont le blob mentionne l'id (`candidate_books_for_leaf`).
- La décision est prise **une fois**, au premier `body`, et gardée
  (`OpeningMemo`) : basculer ensuite entre `LeafView` et `LeafPager`
  remonterait l'éditeur sous les doigts. `NavigationLink(destination:)`
  construit la struct pour chaque rangée visible : l'appel Rust n'a lieu que
  dans `body`, donc à l'ouverture.
- Après un tour de page, c'est la `LeafView` arrivée qui s'inscrit
  (`markOpened` dans son `onAppear`) : onglets, récents et contexte de
  création suivent la leaf **à l'écran**, pas celle du chemin de navigation.

**Passer d'un Book au suivant (#545).** Un Book peut avoir un Book suivant et
un précédent (réglages du Book, section « Reading order »). Au-delà de la
dernière leaf, le tour ouvre la première du suivant ; avant la première, la
dernière du précédent — dans l'ordre que **chaque** Book affiche en ce moment.

- **Un seul sens est stocké**, `Book.next_book_id` (blob SQLite ;
  `pinkha.next_book` dans un vault, VAULT-FORMAT § 23). Le précédent est
  toujours déduit par `BookChain` (`domain/book/chain.rs`), donc les deux ne
  peuvent pas se contredire. Ne jamais stocker l'autre sens.
- `link_books(first, second)` est la seule écriture ; `book_link_effect` dit
  avant ce qu'elle remplacerait, ou qu'elle ferait une boucle (refusée).
- Voisin vide ou au compost : enjambé en suivant **son** lien. Purger un Book
  relie ses deux voisins.
- **Rust choisit la leaf d'arrivée** (`BookCrossings`, dans
  `leaf_book_context` ; `book_crossings` pour une leaf ouverte depuis une vue
  du Book, qui a déjà son ordre). Seuls les Books voisins sont lus, jamais la
  chaîne : en arrivant, le pager redemande par `leaf_context_in_book`.
- Côté Swift, « où est le lecteur » = une leaf **et** un Book :
  `LeafPagePosition`, structure pure testée. Une leaf reliée à deux Books a
  une place dans chacun, donc l'id de leaf ne suffit pas.
- L'étiquette du Slide nomme le Book quand le tour en change
  (`LeafPageStop.enteredBook`). Le Curl n'a pas d'étiquette.
- Une rangée dont la leaf est au compost ne compte plus dans
  `leaf_book_context` : au bout d'un Book, elle barrerait le passage.

Deux animations, réglage `AppSettings.bookPageTurn` :

- **Slide** (défaut) — le balayage de chapitres d'ONT (`ChapterSwipe.swift`)
  porté valeur pour valeur (`PageSlideGeometry`), le numéro de chapitre
  remplacé par le titre de la leaf suivante.
- **Curl** — `UIPageViewController(.pageCurl)` sur des **photographies** de la
  leaf, dans un calque posé au-dessus de la vue hôte le temps du geste.

Invariants :

- **Une seule `LeafView` vivante.** Elle thème la fenêtre, prend le contexte
  de création, s'inscrit comme onglet et possède la barre d'outils : deux à la
  fois se battraient. L'échange se fait en deux temps (démonter A, puis monter
  B au tour de boucle suivant), sinon `B.onAppear` peut passer avant
  `A.onDisappear` et A rend la fenêtre à l'apparence globale juste après que B
  l'a thémée.
- Le geste vit en UIKit sur la vue hôte et fait **attendre** les actions de
  balayage des rangées (Indent / Outdent / Delete) — jamais le défilement de
  la liste.
- **D'où part un glissement, et ce qu'il fait** (#649, #651), écrit dans
  `PageEdge` :

  | départ | vers la droite | vers la gauche |
  |---|---|---|
  | bord gauche (44 pt) | page d'avant ; retour s'il n'y en a pas | — |
  | milieu, feuille verrouillée | retour | page d'après |
  | milieu, feuille ouverte | Indent | Outdent / Delete |
  | bord droit (24 pt) | — | page d'après |

  Le geste de retour système n'est coupé que s'il y a une page avant.
- **Sur une feuille ouverte, les rangées mangeaient le retour**, même parti du
  bord : `_UISwipeActionPanGestureRecognizer` commence 70 ms après celui du
  système et l'annule. `BackSwipeEdge` le fait attendre sur 44 pt.
- **Le retour système refuse aussi un geste vif, ou qui monte un peu**, même
  sur une feuille verrouillée (mesuré : 2 500 pt/s, pente −0,4). S'il n'est
  pas parti, `BackSwipeEdge` revient au lever
  du doigt. Au-delà de 30° environ, c'est un défilement.
- La leaf publie son papier et son encre (`LeafPageSurfaceKey`) : seul endroit
  où son thème résolu est connu.
- Ouverte depuis la Library, la leaf arrive par la transition **zoom** : le
  balayage depuis le bord gauche tourne quand même la page, il ne dépile pas
  (vérifié par XCUITest). Le pager ne touche ni à la minimisation de la barre
  de navigation ni à la zone sûre : ce sont ceux de la `LeafView` intérieure,
  avec leurs gardes (`.toolbarMinimizationSafeAreaAdjustment(.disabled)`).
- Un résultat de recherche par extrait passe `scrollToBlockId` au pager, qui
  ne l'applique qu'à la première leaf et l'oublie au premier tour.

Tests : Rust `use_cases/page_turn.rs` (unitaires) + `tests/integration_page_turn.rs`
(FFI) ; Swift `LeafOpeningTests` (décision), `LeafOpeningIntegrationTests`
(ouverture depuis l'accueil, Search et une vue du Book, FFI réelle) ;
XCUITest `PageTurnUITests`, sur un Book semé par `--ui-test-book` (« Page
One » à « Page Three », visibles sur l'accueil) — slide, curl, et leaf volante
qui ne tourne pas. Books liés : `tests/integration_book_chain.rs` (les deux
backends), `LeafPagePositionTests` (avec ce que le curl propose au bout d'un
Book), `BookChainIntegrationTests`, `BookChainUITests` (`--ui-test-chained-books`). Le réglage d'animation se force au lancement par
`-pinkha.settings.bookPageTurn slide|curl`.

> ⚠️ **Le curl ne démarre pas sous XCUITest** (simulateur, 2026-12-17), ni
> depuis la Library ni depuis la vue du Book : le pan de
> `UIPageViewController` passe à `.failed` juste après que
> `gestureRecognizerShouldBegin` a dit oui (journal horodaté, pas une
> hypothèse). Avant #514, l'overlay restait alors **collé** pour de bon — la
> photo de la page quittée par-dessus la leaf vivante, et plus aucun tour
> possible. `watchForAStillbornCurl` le rend désormais. Le test du curl est
> marqué `XCTExpectFailure(strict: false)`. Une assertion « le titre arrivé
> existe » ne prouve rien pour le curl : la leaf vivante change dès le début
> du geste, sous l'overlay ; seul « le titre quitté a disparu, une fois posé »
> prouve un tour (`assertSettled`). Reste à vérifier au doigt sur l'appareil.

### Sauvegarde : l'instantané se fait en Rust, jamais par copie de fichier

`PinkhaApi::export_library(dest_path)` fait un `VACUUM INTO` depuis la
connexion vivante et renvoie la taille écrite. Swift ne copie **jamais**
`pinkha.db` lui-même.

La raison est mesurable : en mode WAL, la fin des écritures validées vit
encore dans `pinkha.db-wal` tant qu'aucun point de contrôle n'a eu lieu. Une
copie du seul fichier principal expédie donc une base amputée de ses écritures
les plus récentes — précisément celles auxquelles l'utilisateur tient le plus.
`VACUUM INTO` replie le journal dans un fichier unique et défragmenté, sans
annexes à transporter.

`LibraryExport.makeArchive` (PinkhaCore) assemble l'instantané, le dossier
`Covers/` et un `LISEZ-MOI.txt`, puis compresse via
`NSFileCoordinator(readingItemAt:options:[.forUploading])` — le mécanisme
système, sans dépendance tierce. L'option conserve le **dossier racine** dans
l'archive, d'où son nom lisible par un humain.

La feuille de partage passe par `UIActivityViewController` et non par
`fileExporter` : ce dernier exige un `FileDocument`, donc un `Data` en
mémoire, et une bibliothèque avec ses couvertures pèse plusieurs dizaines de
mégaoctets.

> ⚠️ `BackupView` reçoit le store par injection explicite
> (`BackupView().environment(store)`). Une feuille iOS 26 ne propage pas de
> façon fiable l'environnement de la vue qui la présente ; sans cette ligne le
> bouton d'export reste grisé et la liste des instantanés vide, silencieusement.
>
> La sauvegarde vit dans Réglages → Bibliothèque, avec l'import, le compost et
> les doublons (choix de l'auteur, 2026-12-30 : le menu « … » n'existe plus).

**Pourquoi cette fonctionnalité existe.** Le 2026-09-02, la base d'un appareil
réel s'est retrouvée vide du jour au lendemain : fichier de 4 Ko, zéro ligne,
schéma intact. Les couvertures avaient survécu au même endroit, et aucun code
de l'app ne peut supprimer ce fichier (`auto_vacuum` est à 0, donc une
suppression de lignes ne réduit pas le fichier ; et `delete_all_leaves` fait
une suppression *douce*). Cause non élucidée, appareil sous iOS bêta. Sept
années d'écrits n'ont tenu qu'à une copie oubliée sur un simulateur, restaurée
à la main via `devicectl device copy to`. Les fichiers d'origine du téléphone
sont conservés hors dépôt dans un dossier `pinkha-rescue-*`.

### Instantanés automatiques : à CÔTÉ de la base, jamais dedans

`snapshot_library(dir, keep)` écrit `pinkha-YYYYMMDD-HHMMSS.db` dans `dir` et
n'y garde que les `keep` plus récents. L'horodatage UTC en tête du nom rend
l'ordre alphabétique équivalent à l'ordre chronologique — la purge n'interroge
donc jamais le système de fichiers pour savoir qui est vieux. Elle ne touche
que les fichiers portant le préfixe `pinkha-` et l'extension `.db` : un dossier
partagé ne doit jamais voir disparaître ce qui ne nous appartient pas.

Côté Swift, `LibrarySnapshots.runIfDue` est appelé au passage en arrière-plan
(`scenePhase == .background` dans `ContentView`). Ce moment est le bon : plus
personne ne regarde l'écran, aucune frappe n'est en cours donc la base est
cohérente, et iOS accorde encore un court sursis. Cadence : 6 h, 7 copies —
soit une semaine de dégâts silencieux avant que la dernière copie saine ne
soit écrasée.

Destination : **iCloud Drive d'abord, local en repli**.
`LibrarySnapshots.destination()` tente
`url(forUbiquityContainerIdentifier:)` puis retombe sur
`Application Support/Pinkha/Snapshots/`. Le repli n'est pas cosmétique : le
conteneur vaut `nil` quand l'utilisateur n'est pas connecté à iCloud, quand
il a coupé iCloud Drive pour l'app, ou quand la build n'a pas les droits —
trois situations ordinaires. Refuser de sauvegarder là punirait exactement
ceux qui n'ont pas de sauvegarde iCloud.

Le dossier iCloud vit sous `Documents/` du conteneur et `Info.plist` déclare
`NSUbiquitousContainerIsDocumentScopePublic` : il apparaît donc dans l'app
Fichiers sous « Pinkha ». Une sauvegarde qu'on ne peut atteindre que depuis
l'app qui a perdu les données ne vaut pas grand-chose.

Le repli local est **frère** de `pinkha.db` et non enfant. Lors de la perte
du 2026-09-02, `pinkha.db` a disparu tandis que le dossier frère `Covers/`
est resté intact. Ce n'est pas une preuve, mais c'est la seule observation
disponible et elle ne coûte rien à suivre.

Droits : `app/Sources/Pinkha.entitlements` déclare
`CloudDocuments` (des fichiers dans iCloud Drive), **pas** `CloudKit` — la
synchro d'enregistrements entre appareils reste un chantier distinct. La
signature automatique a provisionné le conteneur sans intervention dans le
portail développeur ; vérifié avec `codesign -d --entitlements -` sur la
build appareil.

`LibrarySnapshots` n'est délibérément **pas** `@MainActor` : l'écriture est
bloquante et doit rester hors du fil principal.

> ⚠️ Présenter une feuille depuis `onAppear` rouvre la récursion de mise à
> jour documentée dans `LeafView`. L'ouverture automatique des réglages sous
> test (`--ui-test-settings`) passe par `.task`, qui s'exécute sur un tour de
> boucle neuf. Avec `onAppear`, l'app rendait un écran noir et XCUITest
> n'obtenait jamais l'arbre d'accessibilité (`kAXErrorServerNotFound`).

**La rotation ne détruit jamais le dernier instantané qui contient
quelque chose.** Après un effacement, les instantanés continuent : valides,
récents et vides. Sept d'entre eux poussaient la dernière copie saine hors de
la rotation en 42 h. `prune_snapshots` l'épargne désormais (test
`snapshot_rotation_never_drops_the_last_snapshot_with_content`).

### Restaurer : depuis l'app, jamais par `devicectl` (PRO-146)

La bibliothèque de l'iPhone réel a disparu **trois fois** (2026-09-02, entre
le 2026-09-02 et le 2026-10-07, puis avant le 2026-11-30). Le sysdiagnose du
2026-12-01 établit :

- l'app n'avait pas été réinstallée depuis le 2026-09-02 (`MobileInstallation`) ;
- c'est le **contenu** de `Library/` qui a disparu, pas le conteneur ;
- ce conteneur avait été **créé par `com.apple.CoreDevice.dtfilesandboxd`**
  (le service de fichiers de `devicectl`/Xcode) le 2026-06-27, pas par
  `installd`, puis restauré par `devicectl` le 2026-09-02.

Apple connaît un bug sur ce chemin précis : une app peut perdre ou mal lire
ses données après un remplacement du contenu de son conteneur par Xcode ou
`devicectl` (FB13253099 corrigé côté Xcode ; FB13800727 côté système, non
confirmé corrigé — https://developer.apple.com/forums/thread/751689). Piste
forte, **pas prouvée** : le journal qui aurait daté l'effacement était écrasé.

D'où la règle : **on ne pousse plus jamais de base dans le conteneur depuis le
Mac.** `restore_library(source_path, safety_dir)` restaure par l'API *online
backup* de SQLite, à travers la connexion vivante — les trois stores voient le
contenu restauré sans réouverture. Avant d'écrire, la source est vérifiée
(`quick_check`, tables présentes, schéma pas plus récent), puis la
bibliothèque courante est sauvée comme instantané `…-before-restore.db` :
toute restauration s'annule depuis la même liste. Le nom de cette copie ne
réutilise jamais un fichier existant — sinon annuler dans la même seconde
écraserait la source avant de la lire (bug attrapé par le test d'intégration).

`inspect_snapshot(path)` ouvre un instantané **en lecture seule** (pas de
`-wal` qui irait se synchroniser dans iCloud) et rend ses compteurs :
la vue Backup (`BackupView`, Réglages → Bibliothèque) affiche « Empty » sur les instantanés vides et ne
les laisse pas restaurer. Les fichiers iCloud passent par une lecture
coordonnée (`SnapshotCatalog.withLocalFile`), qui télécharge un fantôme
avant de le lire.

**Les couvertures suivent la base (PRO-147).** Elles ne sont pas dans
l'instantané SQLite : `CoverBackup` les réplique dans
`Snapshots/Covers/` (iCloud) après chaque instantané réussi, en ne copiant
que les nouvelles ou modifiées, et sans jamais rien effacer côté iCloud. Une
restauration recopie les couvertures **manquantes** sans écraser celles de
l'appareil ; la vue Backup propose « Restore cover images » quand iCloud en
a que l'appareil n'a pas. La base les désigne par leur nom de fichier
(`<uuid>.jpg`) : remettre le bon fichier au bon nom suffit.

### Rendu : un défaut global, et des feuilles qui s'en détachent (2026-12-16)

Réglages → **Rendu** fixe le thème, la taille, la police et les espacements
de toutes les feuilles (`AppSettings.theme` + `AppSettings.defaultReaderSettings`,
dans `UserDefaults` : un réglage **par appareil**). Une feuille n'a ses propres
réglages (`Leaf.reader_settings`) que si l'utilisateur les a touchés depuis
elle ; sinon elle suit le défaut, y compris quand il change.

- `LeafViewModel.readerSettings` reste le jeu **effectif** : tous les
  points d'appel le lisent sans savoir d'où il vient.
  `hasOwnReaderSettings` dit lequel ; `followDefaultReaderSettings` reçoit
  le défaut de la vue (avant `load()`, et à chaque changement).
- « Revenir au rendu par défaut » (feuille « Aa ») : `useDefaultReaderSettings`,
  annulable. « Appliquer à toutes les feuilles » : `reset_all_reader_settings`
  en Rust, **une** requête qui vide la colonne ET le blob (le piège de
  dénormalisation décrit plus haut).
- **Réglages → Rendu ouvre directement « Personnaliser le thème » (#512).**
  L'écran intermédiaire (curseur de taille, ligne « Police et espacement »,
  « Appliquer à toutes les feuilles ») a disparu : la feuille faisait déjà
  tout, aperçu en plus. Présentée en **feuille**, pas poussée : elle porte
  son propre ✕ / ✓ autour de l'aperçu épinglé, qu'un bouton retour
  doublerait. `DefaultRenderingSheet` vit dans LeafFeature ; `SettingsView`,
  dans PinkhaCore, la reçoit toute faite de la Library
  (`SettingsView(renderingSheet:)`) et la présente.
- **Deux contextes, nommés par `RenderingScope`** — jamais un drapeau :

  | | `.appDefault` (Réglages) | `.leaf(excerpt:)` (feuille « Aa ») |
  |---|---|---|
  | écrit | `AppSettings.theme` + `defaultReaderSettings` (`DefaultRenderingEditor`) | le thème et les réglages **de la feuille** (`LeafView`) |
  | titre | « Rendering » | « Customize Theme » |
  | aperçu | le passage d'exemple (pas de feuille) | les premiers paragraphes de la feuille |
  | ligne d'explication | « Every leaf uses this rendering unless you customized it from the leaf itself. » | aucune |

  « Appliquer à toutes les feuilles » et « Réinitialiser le thème » font la
  même chose dans les deux (`RenderingDefaults.applyToAllLeaves`,
  `RenderingDefaults.factorySettings`).
- **Clair ou sombre, depuis Réglages** : `DefaultRenderingEditor.rendersDark`
  résout l'apparence du défaut (`ReaderAppearance`) comme `LeafView` résout
  celle d'une feuille. L'ancien écran lisait l'interrupteur
  `themeDarkVariant` : en sombre, il montrait Calme crème pendant que les
  feuilles rendaient Calme sombre. Le choix « lumière ambiante » s'y replie
  sur l'apparence de l'app (pas de capteur lu depuis Réglages).
- **Espacement des paragraphes ≠ interligne.** L'interligne
  (`lineHeightMultiple`) espace les lignes d'un paragraphe ; l'écart entre
  deux blocs est la marge interne verticale du texte de chaque bloc (moitié
  en haut, moitié en bas, `RichTextEditor.paragraphInsets`), réglée par
  `paragraph_spacing` (0 = blocs jointifs, 0,6 par défaut ≈ les 10 pt
  d'avant). La liste de la feuille pose `defaultMinListRowHeight = 0` : une
  `List` `.plain` gonfle sinon chaque rangée à 44 pt, et un paragraphe d'une
  ligne flottait à ~24 pt de son voisin — l'écart ne pouvait jamais descendre
  sous ça. Un retour à la ligne DANS un bloc (Maj+Entrée) n'est pas un
  paragraphe : pas d'écart.
- ⚠️ Limite connue : l'apparence clair/sombre et le thème d'une feuille sont
  dans le même lot que la typographie. Changer l'une détache donc aussi
  l'autre du défaut.

**« Personnaliser le thème » porte tout ce qui change l'aperçu (#510).**
La feuille (`ReaderThemeCustomizationSheet`) ouvre sur les **Thèmes**
(`ReaderThemeSwatches` : une pastille par `AppSettings.Theme`, dans son papier
et son encre, dérivée de `ReaderThemeOption.all` — jamais une palette recopiée),
puis **Texte**, dont la première ligne est la **taille** : un **curseur**
(#512 — l'aperçu épinglé répond pendant le glissé, et neuf crans valent un
geste au lieu de neuf touchers), lié au même `fontScale`, aux mêmes bornes
(70–160 %) et au même pas (10 %) que le A− / A+ de « Thèmes et réglages » :
les deux ne peuvent pas diverger. Le curseur additionne ses pas en flottant
(1,2999999999999998) : `RenderingDefaults.snappedFontScale` remet la valeur
sur la grille avant de l'écrire. En bas, **« Appliquer à toutes les feuilles »**, après
confirmation.

- **Thème choisi depuis une feuille** : `RenderingDefaults.leafThemeKey` —
  `nil` (suivre le thème global) quand c'est le thème global, son nom sinon.
  L'ancienne règle (« `nil` pour Original ») rendait Original inatteignable
  sous un autre thème global. L'anneau suit le thème **rendu**
  (`selectedTheme:` des deux feuilles), pas la clé stockée : une feuille qui
  hérite de Calme allume Calme. Le thème apporte sa typographie
  (`withFactoryTypography`) ; taille, police et apparence restent.
- **Appliquer à toutes les feuilles** (`RenderingDefaults.applyToAllLeaves`) :
  le thème et les réglages **affichés** deviennent le défaut
  (`AppSettings.theme` + `defaultReaderSettings`, posés **d'abord**), puis
  `reset_all_leaf_rendering` vide le thème **et** les réglages de chaque
  feuille vivante, en **un** appel Rust : un seul `UPDATE` sur SQLite
  (colonne + blob, `$.reader_settings` et `$.theme`), feuille par feuille par
  le store sur un vault (frontmatter seul réécrit ; le garde d'empreinte
  s'applique, et une feuille modifiée ailleurs pendant qu'un éditeur la tient
  est laissée telle quelle sans arrêter les autres). Rend le nombre de
  feuilles changées. Réglages → Rendu emploie le même appel (le défaut y est
  déjà ce qu'affiche la feuille).
- **Les éditeurs ouverts suivent** : `PinkhaStore.renderingResetCount`
  augmente ; chaque `LeafView` affichée appelle
  `followDefaultRenderingAfterReset` (mémoire seule, rien de persisté). Les
  onglets hors écran relisent la bibliothèque à leur `onAppear`.
- **Pas d'annulation en un geste.** Faisable à bas coût (le cas d'usage
  rendrait les couples id → thème/réglages effacés, un second appel les
  réécrirait, Swift garderait l'ancien défaut), non fait : la confirmation et
  les instantanés couvrent le risque.

### Icônes : tous les emoji, et les SF Symbols (2026-12-16)

Une icône (leaf, book, shelf, encadré) est une `String` : l'emoji lui-même,
ou **`sf:<nom du symbole>`**. Un seul sélecteur pour tous
(`EmojiPickerSheet`), deux onglets, recherche FR/EN sans accents.

- **Catalogues générés, pas écrits à la main** (`utilities/scripts/icon-catalog/`) :
  - emoji : `emoji-test.txt` d'Unicode **18.0** + noms français CLDR
    (`cldr-json` **49.0.0**, qui reproduit le catalogue à l'identique),
    filtrés par `renderable_emoji.swift`, qui ne garde que ce que CoreText
    dessine en un seul glyphe Apple Color Emoji (un emoji trop récent
    s'afficherait en carré vide). Les sources ne sont pas commitées, seul le
    JSON dérivé l'est ; leurs URL épinglées sont en tête de `parse_emoji.py` ;
  - teints de peau (#506) : une base qui prend les modificateurs Fitzpatrick
    porte `t`, ses cinq formes du clair au foncé (312 emoji). Un emoji à
    plusieurs personnes (🧑‍🤝‍🧑, 💏, 👫…) n'a que les formes où **tous ont le
    même teint** — pas de teint par personne. Tout ou rien au filtre de
    rendu : une forme qui ne se dessine pas retire `t` à sa base ;
  - symboles : métadonnées de `CoreGlyphs.bundle` (ordre, catégories,
    mots-clés, année) — sans les symboles réservés à Apple
    (`symbol_restrictions`), sans variantes de langue (`.ar`, `.hi`…, iOS
    choisit seul), jusqu'à la cible de déploiement (2025.1 = iOS 26.1).
  - Régénérer après une mise à jour d'iOS/Xcode : relancer les deux scripts
    sur une machine du même SDK.
- L'affichage d'une icône `sf:` passe par `IconView` (PinkhaDesignSystem),
  jamais par `Text(icon)`.
- **Teint au toucher long** : un appui long sur un emoji à teints (ou
  l'action VoiceOver « Skin tone ») ouvre une palette en popover
  (`.presentationCompactAdaptation(.popover)`, sinon l'iPhone en fait une
  feuille). Le dernier teint choisi est retenu **par emoji de base** dans
  `UserDefaults` (`SkinTonePreferences`, clé `leaf.icon.skinTones`), jamais
  dans la bibliothèque. Une icône teintée n'est qu'une chaîne plus longue :
  SQLite, le frontmatter du coffre et le `.pinkha` la gardent telle quelle
  (tests `skin_toned_icons_round_trip_through_the_vault`,
  `a_skin_toned_icon_survives_storage_and_sharing`).
- Le bouton garde un `LongPressGesture` **simultané** : le doigt qui a ouvert
  la palette se relève sur le bouton et déclencherait son tap ;
  `swallowNextTap` avale ce tap-là.

### Images dans une feuille (2026-12-16)

`BlockContent::Image { file, caption, width }` : la base ne garde que le
**nom** du fichier (`<uuid>.<ext>`), comme pour les couvertures ; les octets
vivent dans `Application Support/Pinkha/Images/` (`ImageStorage`).

- **Pleine résolution, format lisible par Obsidian** (#489, VAULT-FORMAT
  O6). À l'insertion, `VaultImageEncoder` (PinkhaCore) garde ce qu'Obsidian
  affiche (JPEG, PNG, GIF, WebP, AVIF, BMP, SVG) et réencode le reste (HEIC,
  HEIF, TIFF…) en **JPEG 0,9** (`<uuid>.jpg`, le `file` du bloc suit), en
  PNG si l'image a de la transparence. Mêmes dimensions, orientation et
  profil colorimétrique. Hors du fil principal : `LeafViewModel.addImage`
  est `async`. L'appareil photo écrit directement du JPEG 0,9. Le nommage et
  l'écriture du fichier restent en Swift (`ImageStorage`) ; Rust n'enregistre
  que le bloc. Les images d'avant #489 peuvent être en HEIC.
- **Jamais de lieu** (#498) : une feuille part en `.pinkha` et sera publiée
  en page web. GPS (EXIF + XMP) et champs ville/pays IPTC/XMP sont retirés de
  **toute** image et couverture qui en porte (`ImageLocation`). Un JPEG est
  réécrit **sans recompression** (`CGImageDestinationCopyImageSource`, pixels
  identiques) ; un PNG, GIF, WebP, AVIF ou BMP avec lieu devient un PNG
  (sans perte ; APNG pour une animation) — la copie en place d'ImageIO
  refuse ces formats, ou laisse le GPS du PNG (mesuré). Toute sortie est
  relue ; un lieu qui resterait fait **refuser** l'image
  (`VaultImageEncoder.Failure`), jamais la garder. Une image sans lieu garde
  ses octets.
- **Couvertures, mêmes règles** (#498) : `CoverImageStorage.save` passe par
  le même encodeur — feuille (`LeafViewModel.saveCoverImage`, `async`),
  livre (`BookViewModel.saveCoverFromData`, `async`), feuille créée avec
  une couverture (`CreateLeafSheet`). Les trois menus partagent
  `CoverSourceButtons` (Photos, Fichiers, icônes neutres). `shelf` n'est
  **pas** un SF Symbol : ce nom, laissé par le renommage Folder → Shelf,
  n'affichait rien. Test UI `--ui-test-cover-heic` ; la
  couverture porte `leaf-cover-<fichier>` en identifiant d'accessibilité.
  Images de test : `app/Tests/Shared/TestPicture.swift`, partagé par les
  cibles unitaire et d'intégration.
- L'affichage passe TOUJOURS par `ImageStorage.thumbnail(maxPixelSize:)`
  (ImageIO) — une photo de 12 Mpx décodée entière pèse ~48 Mo. Plein écran
  plafonné à 4 096 px. `maxPixelSize` borne le **grand côté** : pour un
  portrait, c'est la hauteur affichée qu'il faut donner, pas la largeur de
  colonne (`ImageRowView.decodedPixels`). L'oublier décodait une capture
  d'iPhone à 498 px pour l'étirer sur 1 083 : floue (#539).
- **Taille à l'écran** (`ImageSizing`, pur, testé ; #539) : proportions
  gardées, **jamais plus de 65 % de la hauteur de l'écran** — ce que les
  barres laissent libre — et 80 % sur la page publiée, qui n'en a pas
  (`max-height:80vh`). « Pleine largeur » veut dire « aussi large que ça
  tient ». `ImageFrame` est un `Layout`, pas une largeur mesurée : la rangée a
  sa bonne hauteur dès le premier passage (taille lue dans l'en-tête du
  fichier, `ImageStorage.pixelSize`).
- **Largeur libre** : poignée sur le bord droit, crans à ⅓, ⅔ et plein.
  `ImageWidth::Pixels(n)`, en pixels d'une colonne de **720** — ceux qu'écrit
  Obsidian (`|300`). JSON : `"width":"Small","pixels":300`, le palier voisin
  restant lisible par une version antérieure. Toujours construire par
  `from_pixels` / `init(pixels:)`, qui ramène 240, 480 et 720 à leur palier.
- **La poignée est en UIKit** (`ImageResizeHandle`) : elle passe avant les
  actions de balayage, le réordonnancement et la page qu'on tourne
  (`OwnsHorizontalDrag`, lu par `PageEdge.accepts`) ; un geste vertical est
  rendu à la liste.
- **Pas de `.contextMenu` dans une rangée** : il cache celui du bloc
  (Dupliquer, Supprimer…). Ce qui est propre à un type va dans
  `BlockRowView.kindMenu`.
- **Légende = les spans du bloc** (`spansOrEmpty` / `withSpans`) : éditeur
  riche, rafales et annulation réutilisés tels quels. Recherche, Markdown
  (`🖼 légende`) et réécriture des liens la voient. Vide, elle ne prend
  **aucune place** : le champ n'existe que s'il y a une légende ou si on en
  demande une (menu « Ajouter une légende », ou `autoFocusId`).
- **Pièges clavier** : Retour arrière au début d'une légende ne fusionne pas
  (ça supprimerait l'image) ; un texte ne se fusionne pas DANS une légende.
- **Sources** (`ImageInsertion.swift`) : Photos (`loadTransferable(Data)`,
  l'original), appareil photo (JPEG pleine taille), Fichiers, Coller. Test UI
  `--ui-test-insert-heic` : la feuille ouverte reçoit un HEIC par `addImage`
  (le sélecteur n'est pas pilotable sur simulateur) ; la rangée d'image porte
  `image-block-<fichier>` en identifiant d'accessibilité (jamais lu).
- **Migration** : un HEIC copié dans le vault est un **avertissement** nommé
  (nombre + noms `<uuid>.heic`), pas un écart — VAULT-FORMAT § 21.
- **Les images voyagent avec la base** : réplique iCloud `Snapshots/Images/`
  (`CoverBackup.Folder`, mêmes règles que les couvertures : rien n'est
  effacé côté iCloud, la restauration ne recopie que ce qui manque),
  archive d'export (`Images/`), paquet `.pinkha` (champ `images`, version 2
  dès qu'il y a une image, plafond 256 Mo ; noms neufs à l'arrivée).
- Reste à faire : purger les fichiers d'images dont le bloc n'existe plus
  (au vidage du Compost), et importer les images Notion/Craft.

### Blocs vidéo : de fichier à fichier (#649)

`BlockContent::Video { file, width }`, `![[clip.mp4]]` dans le vault. Le fichier
vit à côté des images (`VideoStorage`), sous le nom qu'il avait suivi de huit
chiffres hexadécimaux, comme un PDF. MP4, MOV et M4V : ce qu'iOS lit **et**
qu'Obsidian montre.

- **Une vidéo ne passe jamais entière en mémoire** : copie de fichier à
  l'insertion, `copy_in` (`VaultFiles`) à la migration, morceaux de 48 Ko en
  base 64 dans le `.pinkha` (`bundle_videos.rs`, champ `videos`, version 12).
- **Le `.pinkha` reste sous 256 Mo** : une vidéo qui le ferait dépasser ne part
  pas. `export_leaf_bundle` rend son nom, et l'app le dit avant d'envoyer.
- **Jamais de lieu**, comme les images : une vidéo qui en porte un est recopiée
  sans lui et sans réencodage (`AVMetadataItemFilter.forSharing()`), ou refusée.
- **Rien ne se lance seul** : une image fixe, puis le lecteur du système au
  toucher (`VideoRowView`).
- Sur le web et sur papier, une vidéo est son nom.
- Une version antérieure garde `![[clip.mp4]]` octet pour octet dans un vault ;
  dans une bibliothèque SQLite, elle refuse d'ouvrir la feuille, sans l'abîmer.

### Migration vers le vault : prouvée avant d'être proposée (#485)

`migrate_library_to_vault` (`application/migration/`, FFI sur le `PinkhaApi`
classique, outil Mac `pinkha-migrate`) : instantané `…-before-vault.db`
**d'abord**, puis tout est lu **depuis l'instantané** (la base vivante n'est
jamais écrite), écrit dans un dossier vide (ou un vault Obsidian à
`.obsidian/` seul), relu par un store et un index neufs, comparé élément par
élément avec `≅`. La bascule n'est proposée que si le rapport est propre.
Détail et normalisations : `utilities/docs/VAULT-FORMAT.md` § 21.

- Le rapport ne contient **jamais** de contenu : ids, genres, champs, codes.
  Garder cette règle dans tout ajout (un message d'erreur peut porter un
  chemin, donc un titre : on ne rapporte que le genre d'erreur).
- `.pinkha/migration.json` rend la migration reprenable après un arrêt ;
  `verified` la ferme.
- Essai à blanc : `cargo run --release --bin pinkha-migrate -- <copie.db>
  <dossier vide> --covers … --images …` — **sur une copie**, jamais sur un
  instantané d'origine ; l'outil recopie de toute façon le fichier avant de
  l'ouvrir.

### Le Bureau (Desk) : cartes, groupes et place de lecture (2026-12-23, #590)

**L'onglet s'appelle Desk / Bureau depuis le 2026-12-30** (#665) : les feuilles
sont posées sur le bureau, on les en enlève. Le code garde `Recents` partout
(types, `recents.db`, `Composer.TabKind.recents`) : c'est le même objet.

**L'ordre est un état du groupe, pas une action** (`RecentGroup.order`, colonne
`sort_order`) : `LastOpened` par défaut, `Book`, ou `ByHand`, où un glisser fait
passer. Il est appliqué à la lecture (`seen_from`), jamais en Swift.

Une **carte** est une feuille gardée ouverte ; les cartes vivent dans des
**groupes**. Règle centrale : *jamais deux cartes pour la même feuille dans un
groupe*. Tout ce qui décide est en Rust (`domain/recents/`,
`application/recents_use_cases.rs`, `ffi/recents.rs`) ; Swift ne garde que la
dernière réponse (`RecentsModel`).

- **Fichier à part** : `recents.db`, à côté de la bibliothèque, avec son propre
  `user_version`. Les cartes sont l'état d'un appareil, pas du contenu : elles
  ne partent ni dans un vault ni dans un instantané.
- **Le groupe principal a un identifiant constant** (UUID nul). Tiré au sort,
  il changeait à chaque lecture tant que rien n'était enregistré.
- **Épingler une carte ≠ épingler une feuille** (`pinned_at`).
- **La place de lecture** = un bloc + une distance dedans, jamais un décalage
  en points : elle survit à une autre taille de texte, un autre thème, une
  rotation. Elle appartient à la carte. Écrite quand la lecture se pose, à la
  sortie, au changement de page, en arrière-plan — jamais par image.
- **L'image d'une carte** (`Reading/CardPictures`, `PagePhotographer`) est prise
  sur la vraie page à la sortie, ou dessinée hors écran, une à la fois, quand
  la grille est immobile. Le défilement ne dessine jamais de page.

Pièges payés :

- la carte est portée par `CardHost` (UIKit) parce que SwiftUI ne laisse pas
  choisir ce qui se soulève ni où ça retombe ;
- `.environment(\.self, …)` posé sur la **racine** d'une vue hébergée retire
  la carte de l'arbre d'accessibilité (VoiceOver et XCUITest ne la voient
  plus) : la vue est enveloppée dans un `ZStack` ;
- aux tailles de texte d'accessibilité, la grille passe à **une colonne** et
  les barres s'arrêtent à `xxxLarge` : à deux colonnes il restait deux lettres
  de chaque titre, et la barre de sélection sortait de l'écran ;
- le contour de la carte lue est dessiné **une fois par la page**, pas par
  carte (`matchedGeometryEffect` se perdait à la fermeture du menu) ;
- « Set as reading » attend 400 ms : le contour ne se voit glisser qu'une fois
  le menu refermé.

**Un bloc de plus doit aussi se dessiner sans être ouvert** (`StillPage`, la
page d'une carte redessinée hors écran). Quatre règles, chacune tenue par
`RecentCardBlocksIntegrationTests`, qui compare la carte à la page :

- **Aucune requête web.** `\.asksTheWeb` vaut `false` : `WebPicture` (jamais
  `AsyncImage` dans une feuille) rend ce qui a déjà été montré depuis le
  lancement, sinon une place avec le nom du site. Une carte peut être
  redessinée après un changement venu d'un autre appareil : l'auteur n'a pas
  ouvert cette image-là, son site n'a pas à le savoir.
- **Pas de filtre SwiftUI** (`colorInvert`, `hueRotation`, `blur`) pour ce qui
  porte du sens : `layer.render(in:)` les ignore. La page sombre d'un PDF est
  dans l'image (`PDFPaper.darkened`).
- **Ce qui se dessine en différé se fait attendre** : le photographe attend
  `DiagramRenderer.isDrawing`.
- **Les rangées cachées ne comptent pas** : un encadré replié n'a pas de
  rangée pour ses blocs ; `ReadingPlaceRuler` reçoit donc `hidden`.

**Une carte rouvre toujours sa feuille à neuf (#669).** Le `path` de la
Bibliothèque dit avec quelle feuille une page a été ouverte, pas laquelle elle
montre : tourner une page (`LeafPager.position`) ou ouvrir une sous-page
(`pushedLeaf`) ne le change pas. Comparer `path.last` à la feuille demandée
laissait donc l'autre à l'écran. `clear()` vide
donc d'abord le `path`, puis la feuille est remise un tour plus tard : reposée
aussitôt, SwiftUI ne voit aucun changement, et changer l'`.id` de la page ne
retire pas la sous-page posée dessus (essayé). Ne pas remettre
de raccourci « elle est déjà ouverte ».

« Marquer comme en lecture » n'existe pas dans le tri par dernière ouverture :
la feuille lue y est la première, car marquer ou revenir à une feuille met à
jour `opened_at` (`RecentGroup::read`).

### Partager une feuille : une copie, pas un lien (2026-12-10)

« Partager » du menu « … » envoyait `pinkha://leaf/<id>` — un lien qui ne
s'ouvre que sur l'appareil qui possède la feuille. Le destinataire recevait
un lien mort. Demandé après qu'une utilisatrice a voulu envoyer une feuille.

Il envoie désormais un fichier **`.pinkha`** (type `com.gloiiire.pinkha.leaf`,
déclaré dans `Info.plist`) : du JSON `{format, version, root, leaves, covers}`
qui contient la feuille, ses sous-pages (blocs `Leaf { id }`, récursivement)
et leurs couvertures en base 64. « Partager en texte » envoie du Markdown.

- **Tout en Rust** : `application/use_cases/share.rs` (collecte, import,
  Markdown), `ffi/share.rs` (fichiers et couvertures).
- **L'import fait une copie neuve** : identifiants de feuilles **et de blocs**
  retirés au sort, liens internes au paquet réécrits, liens vers l'extérieur
  ramenés à du texte, blocs Book aplatis en une ligne. Ce qui appartient à la
  bibliothèque de l'expéditeur ne voyage pas : étagère, épingle, ordre manuel,
  origine Notion, verrou. La copie arrive à la racine.
- **Une couverture reçue prend un nom neuf** (`<uuid>.<ext>`) : un fichier
  reçu ne peut jamais écraser une image déjà utilisée.
- Refusés avant toute écriture : autre `format`, `version` plus récente,
  racine absente, fichier de plus de 64 Mo.
- Ouverture : `.onOpenURL` dans `ContentView`. À froid, le fichier arrive
  avant `connect()` et avant que `LibraryView` écoute `pendingOpenLeaf` —
  d'où l'attente avant d'ouvrir la copie.
- Aucun serveur, aucun compte : la fiche App Privacy ne change pas.

### Copier des blocs (#649)

`copy_blocks` rend trois choses, que `LeafViewModel.copyBlocks` pose sur **un
seul** élément du presse-papiers : le JSON des blocs (type
`com.gloiiire.pinkha.blocks`, que seul Pinkha lit), leur Markdown, et le
fichier quand il n'y a qu'une image, un PDF ou une vidéo.

- `copy_blocks` écarte les enfants non sélectionnés, comme « Dupliquer » :
  l'appelant passe les identifiants de tout le sous-arbre.
- **Un texte à côté d'un fichier l'emporte** au collage (`BlocksPasteboard`).
- Demander les **types** du presse-papiers n'affiche pas l'avis de collage
  d'iOS ; lire son contenu, si.

### Capture « Page entière » (#649)

L'éditeur de captures d'iOS demande un PDF à
`UIScreenshotServiceDelegate`. `ScreenshotPages` est ce délégué : un par scène,
que la scène **retient** (le service ne le tient que faiblement), et à qui la
feuille à l'écran dit ce qu'elle peut imprimer (`LeafScreenshotHost`).

- La page vient de Rust : `printable_page`, le rendu de la page publiée avec
  `Medium::Paper` — papier clair, pas de pied de page, liens non publiés
  gardés, commentaires retirés. `LeafPrinter` la fait paginer par WebKit.
- **Les images ne voyagent pas dans le HTML** : la page les demande à
  `/picture/<fichier>`, et chacune est décodée à sa taille d'impression.
- **La complétion est toujours appelée**, échec et dépassement compris : sinon
  l'éditeur attend.
- L'endroit visible est rendu en coordonnées PDF, origine **en bas à gauche**.

### Publier une feuille sur le web (phase 5, 2026-12-16)

Contrat : `utilities/docs/PUBLISH-API.md` (tenu par Pinkha Manager), types
dans `crates/publish-api`, serveur dans `server/api`.

- **Rust mène le flux** (`application/publish/`) : clé App Attest, réservation,
  manifeste, envois présignés (images d'abord, HTML en dernier), mise à jour,
  dépublication, reprises. HTTP par `reqwest` sur le runtime Tokio des
  extracteurs (`infrastructure/publish_http.rs`) — choisi plutôt qu'URLSession
  pour que tout le flux tourne dans `cargo test` contre un serveur local.
- **Swift fournit deux traits étrangers** (`ffi/publish.rs`) :
  `AppAttestProvider` (`DeviceAppAttest`, qui attend les rappels d'Apple sur
  le fil de Rust) et `PublishKeychain` (`SystemPublishKeychain` : `keyId` sur
  cet appareil seul, jetons **synchronisés**, service `app.pinkha.pages`,
  compte = page, `kSecAttrGeneric` = feuille, libellé = URL).
- **Une seule requête signée à la fois pour tout le processus**
  (`shared_signing_lock`) : le compteur d'Apple refuse un ordre inversé.
- `PublishCenter` (PinkhaCore) porte le `Publisher` ; l'adresse vient de
  `PINKHA_API_URL` (Info.plist ← `Secrets.xcconfig`), vide tant que le serveur
  n'est pas déployé : la feuille le dit.
- **Aucune image ne part avec un lieu** : un troisième trait étranger,
  `PublishImageCleaner` (`LocationStrippingCleaner` → `VaultImageEncoder`),
  nettoie **chaque** image *avant* qu'elle soit nommée — nom et empreinte
  sont ceux des octets nettoyés, les seuls qui partent. Un lieu impossible à
  retirer refuse toute la page (`ImageLocation`), rien n'est envoyé.
  `preview_page` rend la page sans serveur (tests, aperçu).
- **Rendu** : `render_page` (#499) derrière `PageSource`, dans
  `ffi/publish.rs`. Le nettoyage se fait dans son `ImageSource`
  (`CleanedImages`) : `render_page` ne voit que des octets nettoyés. Faute de
  canal d'erreur dans `ImageSource`, un refus y est gardé et l'emporte sur
  l'erreur du rendu.
- **Sous-pages** (Gloire, 2026-12-16) : case « Publier aussi les sous-pages »,
  décochée par défaut. Cochée, tout le sous-arbre (`Leaf { id }`, récursif,
  `publish/tree.rs`) est publié **enfants d'abord**, une page et un jeton
  chacun, marqués « publiés avec » la racine ; dépublier la racine propose de
  les dépublier avec elle. Une sous-page déjà publiée seule reste à part.
- **Une feuille non publiée ne laisse aucune trace** dans une page : ni titre,
  ni mention, ni substitut (`page/render.rs`, PAGES.md § 4). `noindex` reste.
- **Liens = l'URL rendue par le serveur** (`POST /pages`, gardée dans
  `kSecAttrLabel`) : plus aucune origine en dur, `LeafPages::page_url`.
- **Pages citantes republiées** : après une publication ou une dépublication,
  `PublishCenter.republishCiting` republie en arrière-plan, en file, les pages
  publiées qui lient la feuille (`page::linked_leaves`).
- **Réservations creuses** (PUBLISH-API, Q3) : le jeton est gardé dès
  `POST /pages` ; tout échec avant le premier envoi fait un `DELETE` ; l'état
  « contenu envoyé » vit **sur l'élément du Trousseau** (`kSecAttrComment`,
  JSON écrit par Rust seul) — il voyage avec le jeton, donc n'importe quel
  appareil peut balayer. Au lancement, `sweep_abandoned` supprime les
  réservations creuses de plus d'une heure (le délai protège un autre
  appareil en train de remplir la sienne).
- **Vault** : les images se lisent dans `_assets/` du vault actif
  (`MarkdownVaultStore::picture_bytes`), pas dans `ImageStorage`.
- Tests UI : `--ui-test-publish-sheet` ouvre la feuille, `--ui-test-published`
  marque la feuille comme publiée dans un trousseau **en mémoire** — un test
  n'écrit jamais dans le vrai trousseau synchronisé. « Dépublier » doit rester
  visible sans défiler au cran `.medium` (vérifié par le test UI).

### Images, PDF et vidéos suivent le vault (#659)

En mode vault, les fichiers vivent à deux endroits : les dossiers plats de
l'appareil (`Pinkha/Covers`, `Pinkha/Images`), que toutes les vues lisent, et
`_assets/` du vault, que porte iCloud. Le Rust fait le travail
(`share_asset`, `catch_up_assets`, `fetch_missing_assets`,
`asset_device_name`) ; `VaultAssets` (PinkhaCore) dit seulement quand.

- **Partage** : chaque `save` d'`ImageStorage`, `VideoStorage` et
  `CoverImageStorage` appelle `VaultAssets.share` — un seul point, pas un
  par site d'appel.
- **Rattrapage** à chaque ouverture et retour dans l'app, dérivé des
  références de l'index (version 16 : il retient les fichiers de chaque
  feuille) : une liste de `_assets/`, aucune marque « fait ». Couvre ce
  qu'aucun `save` n'a vu (imports, `.pinkha`, couvertures restaurées).
- **Arrivée** : `fetch_missing_assets` ramène en une passe les couvertures et
  images de moins de 20 Mo (`VaultAssets.largestBroughtUnseen`) ; tant
  qu'iCloud télécharge, nouvelles passes espacées (5 s → 320 s, ~10 min)
  puis plus rien jusqu'au retour dans l'app. Les **vidéos et fichiers plus
  gros** ne viennent que quand leur rangée s'affiche (`VaultAssets.bring`,
  dans la `.task` de la rangée : la quitter arrête les essais) — jamais
  téléchargés ni dupliqués sans être vus. En réseau limité (tout cellulaire
  — `isExpensive` —, partage de connexion, Économiseur de données), la
  rangée attend un toucher (« Download from iCloud »). Le moniteur réseau
  démarre à l'ouverture du vault ; tant qu'il n'a pas répondu (borne
  d'1 s), le réseau compte comme limité. Les rangées relisent quand
  `VaultAssets.arrivals.generation` bouge, et affichent « In iCloud, not
  downloaded yet » au lieu d'un spinner (`MissingFile.swift`).
- **Jamais rien d'effacé ni de remplacé** dans `_assets/` : même nom, autre
  contenu → les deux restent, compté vers Sentry sans nom de fichier.
- Une image nommée par un chemin du vault (`Dossier/photo.png`, Obsidian) est
  rangée à plat sous `vault-<fnv64>-photo.png` ; `..`, `/…`, `\` refusés.
- **Aucune copie sous le verrou de l'index.** Seule la liste des noms se lit
  sous `MarkdownVaultStore::with` ; hachage et copie coordonnée se font
  après, sur le système de fichiers nu. `_assets/` à la racine n'est jamais
  indexé : il n'y a pas de « touches » à noter. Tenu sous le verrou, le
  premier passage après une conversion (des centaines de fichiers, une
  vidéo) gelait tous les appels du fil principal — testé par un système de
  fichiers dont la copie attend (`library_answers_during`).
- **Un fichier en erreur n'arrête pas la passe** : compté dans `failed`,
  journalisé par Swift, réessayé au passage suivant. Seul un vault
  injoignable (liste de `_assets/` refusée) arrête tout.

### Le miroir iPhone ↔ Mac (#733)

L'app du Mac est un miroir de l'app iOS : les données voyagent par la
bibliothèque en fichiers, et **ce que l'appareil montre** par son dossier
`_sync/` (cf. `utilities/docs/VAULT-FORMAT.md` § 2.8). Rust décide
(`domain/mirror.rs`, `application/mirror_use_cases.rs`), Swift lit et écrit
`UserDefaults` (`MirroredPreferences`) et rythme les échanges
(`DeviceMirroring` : à l'ouverture, quand les fichiers changent, toutes les
5 s à l'écran, au départ).

> **Un nouveau réglage voyage s'il commence par `pinkha.settings.`,
> `leaves.`, `pinned.`, `shelves.` ou `books.`** — sinon l'ajouter à
> `MirroredPreferences`, ou le préfixer `pinkha.mac.` s'il est propre à un
> appareil. Et un réglage gardé dans un `@State` doit se relire quand
> `store.mirroredPreferencesGeneration` change.

La fermeture automatique des cartes du Desk attend le premier échange
(`mirrorIsCurrent`) : un appareil qui revient jugerait un Desk périmé, et sa
fermeture, plus récente, gagnerait sur les autres.

### Relevé au lancement (`LaunchCensus`)

À chaque lancement, `PinkhaStore.connect()` mesure le disque **avant**
d'ouvrir la base (l'ouverture recrée un fichier vide et effacerait l'indice),
puis lit `library_census()`. Le verdict, fonction pure testée, compare au
lancement précédent :

| Verdict | Condition |
|---|---|
| `libraryVanished` | il y avait du contenu, il n'y en a plus |
| `containerReset` | le marqueur `.pinkha-container` posé à côté de la base a disparu |

Trois emplacements, choisis pour survivre à ce qu'on observe : le relevé
précédent dans le **trousseau** (hors conteneur), le marqueur **dans** le
conteneur (sa disparition est le symptôme), le journal dans iCloud Drive
`Documents/Diagnostics/launches.jsonl` (visible dans Fichiers). Un verdict
alarmant part chez Sentry en événement, et `libraryVanished` propose la
restauration à l'écran. Compteurs, tailles et dates seulement — jamais de
contenu.

### En mode vault : instantanés, restauration et relevé à part (R7)

Sur un vault, `snapshot_library` / `restore_library` / `library_census`
refusent ; leurs équivalents sont dans `ffi/vault_backup.rs` :
`snapshot_vault` (un SQLite `vault-*.db` dans `Snapshots/Vault/<clé>/`,
**hors du vault**, même rotation — le dernier non vide n'est jamais
supprimé), `inspect_vault_snapshot`, `restore_vault_missing` (« restaurer
les feuilles manquantes » : n'écrit que ce qui manque, **ne remplace
jamais** un fichier, `…-before-restore` d'abord), `export_vault_snapshot`,
`vault_launch_record` + `evaluate_vault_launch` (relevé **par vault**,
fantômes comptés présents, verdict `vaultUnreachable` jamais confondu avec
un vault vide). Décisions : `PHASE-2-VAULT-APP.md` § 6.3–6.4, « Tranché
dans R7 ».

**Dans l'app (S5, #473)** — le vault a le même filet que la base classique,
jamais le sien mélangé à l'autre :

- **Instantanés automatiques** : `LibrarySnapshots.runVaultIfDue(api:key:vaultRoot:)`
  au passage en arrière-plan, à la place de `runIfDue` (que le mode vault
  n'appelle jamais : la rotation classique ne tourne pas). Même cadence (6 h,
  7 copies, 15 min si l'instantané est resté en local). `SnapshotSeries`
  (`.classic` / `.vault(key:)`) porte le dossier, le préfixe et les clés
  `UserDefaults` de chaque série : chaque vault a sa cadence, et la série
  classique garde ses clés d'origine. Destination :
  `<conteneur>/Documents/Snapshots/Vault/<clé>/`, repli
  `Application Support/Pinkha/Snapshots/Vault/<clé>/` — et
  `LibrarySnapshots.choose` écarte tout dossier **à l'intérieur** du vault
  (un vault choisi sur `Documents/` contiendrait le dossier iCloud). Un
  instantané qui échoue (lecture annulée par la suspension) n'est pas compté :
  le passage suivant réessaie. Contrairement au `VACUUM INTO` classique, il
  lit chaque fichier sous coordination, d'où `BackgroundAssertion`
  (`beginBackgroundTask`) autour de lui dans `ContentView`.
- **Sauvegarde** (`VaultBackupView` + `VaultBackupModel`, `PinkhaCore/Vault/`) :
  l'entrée « Backup » des réglages reste visible en mode vault et ouvre
  cette vue (injection explicite `.environment(store)`, comme `BackupView`).
  Liste des instantanés, plus récent d'abord, avec leurs chiffres ; « Empty »
  et les instantanés sans octets ne se restaurent pas. « Restore missing
  leaves » passe par une confirmation qui dit ce qu'elle fait, puis affiche
  restaurées / déjà là / place prise / abîmées, les chemins restaurés (pour
  les renvoyer au Compost si l'on veut annuler : la restauration n'ajoute
  que des fichiers) et où est la copie `…-before-restore`. Le catalogue est
  Swift (`SnapshotCatalog.all(of:)`), pas `list_vault_snapshots` : `std::fs`
  ne voit pas un fantôme iCloud `.vault-….db.icloud` ; chaque lecture passe
  par `SnapshotCatalog.withLocalFile`.
- **Export** : `export_vault` dans un dossier temporaire, nommé
  `vault-YYYYMMDD-HHMMSS.db` (remis dans `Snapshots/Vault/<clé>/`, il
  redevient un instantané restaurable), puis la feuille de partage par
  `UIActivityViewController` (`ShareSheet`), pas `fileExporter` ni
  `ShareLink` : le fichier n'existe qu'après un travail asynchrone, et
  `fileExporter` exigerait un `FileDocument`, donc tout le vault en mémoire.
  Le dossier temporaire est supprimé à la fermeture de la feuille. Les images
  de `_assets/` n'y sont pas (§ 6.3) : elles restent dans le dossier du vault.
- **Relevé** : le verdict d'un vault n'arrive qu'après son ouverture (tâche
  détachée), donc après le `.task` qui lit celui de la base classique ;
  `ContentView` l'observe par `.onChange(of: store.launchVerdict)`, et
  `libraryVanished` propose « Choose a snapshot » → la sauvegarde du vault.

### Sentry `debug` reste éteint — il bloquait l'app au lancement, et XCUITest (#477)

Du 2026-09-02 au 2026-12-16, XCUITest n'obtenait plus l'arbre
d'accessibilité (`App event loop idle notification not received`,
`kAXErrorServerNotFound`, `Timed out while evaluating UI query`), et l'app
restait parfois sur un écran vide au lancement. **Une seule cause, trouvée
par `sample <pid>` pendant le blocage** : un interblocage (*deadlock*) de
sentry-cocoa 8.x, qui n'existe que quand `options.debug` vaut `true` — ce
qui était le cas de toutes les builds Debug.

Les deux piles, identiques dans les huit blocages échantillonnés :

```
io.sentry.default        LoadValidator.internalCheckForDuplicatedSDK      (debug seulement)
                           → objc_copyClassNamesForImage
                             → dyld … withLoadersReadLock   ← TIENT le verrou de dyld, suspendu
io.sentry.app-hang-tracker  SentryANRTrackerV1.ANRDetected
                           → getCurrentThreadsWithStackTrace (tous les fils suspendus)
                             → symbolicate_internal → sentrycrashdl_dladdr  (debug seulement)
                               → withLoadersReadLock → __ulock_wait   ← ATTEND ce verrou, pour toujours
main-thread              … → dyld … withLoadersReadLock → __ulock_wait
```

Le traqueur de blocages se déclenche dès que le fil principal cale 2 s — ce
qui arrive au premier lancement d'une build Debug sur une machine chargée,
et à chaque lancement sous XCUITest. Il suspend tous les fils, dont celui
du validateur qui tenait le verrou de dyld, puis attend ce verrou pour
symboliser. Rien ne le relâchera plus. Amont : getsentry/sentry-cocoa#4056
et #5609, corrigé seulement en 9.x (PR #6562).

Mesures sur un simulateur iOS 27.2 jetable, premier lancement après
installation (`sample` sur chaque blocage) :

| | blocages |
|---|---|
| avant, juste après une grosse compilation | **8 / 20** |
| avant, ensuite (avec et sans `--ui-test-data`, mode vault) | 0 / 35 |
| avant, Sentry désactivé | 0 / 20 |
| **après** le correctif | **0 / 65** |
| relances à chaud, avant | 0 / 40 |

Le taux dépend de la charge de la machine — il faut que le fil principal
cale 2 s. **XCUITest, lui, le déclenche à coup sûr** :
`testAppLaunchesAndShowsGreeting` échouait 3 fois sur 3 avant (même paire
de piles échantillonnée pendant l'attente), passe 4 fois sur 4 après
(« Wait for … to idle » en 4 à 9 s), et toute la suite `PinkhaUITests`
passe : 23 réussis, 12 ignorés exprès (`ImportUITests`, `XCTSkip`), 0 échec.
Correctif : `options.debug = false`, dans `Observability.configure`. Les
builds Release n'ont jamais eu `debug` : elles n'étaient pas touchées.

**Le troisième niveau de la pyramide de tests est de nouveau en service.**
Les fonctionnalités livrées entre-temps sans leur test UI peuvent
maintenant l'avoir.

Règle : **ne jamais rallumer `options.debug`** tant que Pinkha est en
sentry-cocoa 8.x — deux tests unitaires (`SentryOptionsTests`) le
verrouillent. Ce qu'on perd : les journaux du SDK dans la console. Pour les
lire le temps d'une enquête, une build locale jamais commitée, en sachant
qu'elle peut geler au lancement. Passer en sentry-cocoa 9.x lèverait la
contrainte ; c'est un changement de version majeure, donc un chantier à part.

### Blocs verset de La Bible ONT (#401)

Un bloc `BlockContent::Verse { reference, passage }` cite des versets de La
Bible ONT et se tient à jour quand l'ONT change son texte.

```
ontbible.com/corpus/manifeste.json   schema 2, contrat 4, ETag, cache 5 min
  └─ livres/<id>.<empreinte>.json    un fichier par livre, immuable sous son nom
         │  infrastructure/ont_corpus.rs   lit le format du fil, cache disque
         ▼
  CorpusSource (application/verse_corpus.rs)   port, en termes Pinkha
         │  use_cases/verses.rs   resolve_passage, corpus_catalog, refresh_leaf_verses
         ▼
  ffi/verses.rs   synchrone + block_on Tokio (comme import_from_notion)
```

- **La référence est la forme du site** : `bereshit/bereshit-1?v=1-3`. Le
  second segment est l'**identifiant** d'unité, pas son numéro :
  `bereshit/1?v=1-3` répond 404 (mesuré le 2026-12-16). Les unités ne
  suivent pas les chapitres (`bereshit-7` couvre 7–8), et `?v=` numérote
  dans l'unité.
- **Aucun identifiant de livre en dur** : le sélecteur lit la table des
  matières du corpus (`fichiers.plan`), ou les livres eux-mêmes à défaut.
  L'ONT va renommer ses livres (`bereshit` → `be-reshit`).
- **`contrat` inconnu → refus, cache intact** : un manifeste illisible ne
  remplace jamais sur disque celui qu'on sait lire, et les blocs gardent leur
  texte. Monter `KNOWN_CONTRACTS` est un geste délibéré, avec le rendu.
- **Le bloc garde son texte** (`passage`, avec l'empreinte du livre) : il se
  lit hors ligne, et une référence disparue du corpus garde son dernier texte.
- **Le modèle est celui de Pinkha, pas celui du fil** : l'adaptateur aplatit
  les nœuds ONT en `PassageRun` (texte stylé, hébreu, glose, saut). Un type de
  nœud inconnu garde ses mots.
- Rafraîchissement : `LeafView.task` → `refreshVerses()` ; Rust télécharge
  puis écrit **bloc par bloc** ; Swift ne remplace que ces blocs en mémoire.
- Cache disque : `Caches/Pinkha/OntCorpus/` (`VerseCorpusCache`), une version
  par livre.
- **Gloses** : fermées en `[…]` ; ouverte, **toute** la glose est un lien qui
  la referme, et finit par un ✕ (#541). Les seuls crochets, larges de quelques
  points, passaient pour impossibles à refermer. L'état ouvert vit dans
  `BlockRowView`, dont le menu les referme toutes.
- **Droits** : décision de l'auteur du 2026-12-16 (relayée par la session
  Pinkha) — Gloire s'accorde l'usage du texte ONT dans Pinkha, et chaque bloc
  porte « La Bible ONT » et un lien vers le passage
  (`https://ontbible.com/fr/lire/…`, la forme que l'ONT partage). L'ONT
  s'engage à ne pas casser `/corpus/` et à prévenir Pinkha de tout changement
  (`~/ONTBible/SYNCHRONISATION.md`).
- Le test `the_live_corpus_reads` (`#[ignore]`) lit le vrai corpus : à lancer à
  la main après un préavis de l'ONT.

### Mises à jour : `app/updates.json`, une entrée par envoi (2026-12-31)

Un seul fichier, en français et en anglais, de la plus récente à la plus
ancienne. Trois lecteurs :

- **l'app** : `WhatsNewAtLaunch` montre l'entrée la plus récente une fois, à la
  première ouverture après une mise à jour ; elle reste dans les Réglages. Qui
  vient d'installer Pinkha ne voit rien. Toutes les bêtas s'appellent « 1.0 » :
  c'est la **date** qui les distingue ;
- **les testeurs** : `livraison.yml` en tire leurs notes (`updates.py`). Avant,
  c'était le message de fusion, que `pommier beta` coupe à la première ligne
  vide : ils n'en lisaient que le titre ;
- **le site** : pinkha.app/updates (dépôt `landing-page`).

Une nouveauté qui n'existe pas partout porte son propre `platforms`
(`["ios"]`) : l'app ne la montre pas ailleurs, et une entrée sans aucune ligne
pour l'appareil ne s'annonce pas. Les notes des testeurs gardent tout.

**Avant de promouvoir vers `beta-test`, ajouter une entrée** : sans entrée
neuve, la livraison s'arrête avant de compiler. L'app y dit « vous ».

### Le Mac chez les testeurs : prêt, éteint (2026-12-31, #765)

`livraison.yml` sait archiver et envoyer l'app Mac (Catalyst) après celle de
l'iPhone, sous le même numéro de build. Rien ne part tant que la variable du
dépôt **`DELIVER_MAC`** ne vaut pas `yes`. Un échec du Mac n'arrête pas
l'iPhone : c'est le job `distribuer-mac` qui le signale. L'App Store n'est pas
couvert (`soumettre` reste iOS seul).

- **App Sandbox, en Release seulement** (`PinkhaMac.entitlements`) : Apple
  l'exige. `run-on-mac.sh` installe un Debug, sans sandbox.
- **`container-migration.plist`** fait passer `Application Support/Pinkha` dans
  le conteneur au premier lancement. La doc d'Apple dit « copie » ; mesuré en
  VM, c'est un **déplacement** : une app sans sandbox lancée ensuite ne trouve
  plus la bibliothèque locale. `run-on-mac.sh` refuse déjà de remplacer une app
  qu'il n'a pas signée : ne pas contourner ce refus.
- **Signets de dossier** : `.withSecurityScope` sur Mac, jamais
  `.minimalBookmark` (« cannot be used with scoped bookmarks »).
- Éprouvé en VM signé ad hoc, donc **sans iCloud** ni export du `.pkg` : ces
  deux-là se vérifient au premier envoi.
- À la main avant d'allumer : ajouter la plateforme macOS à la fiche App Store
  Connect. Le certificat « 3rd Party Mac Developer Installer » est déjà là.

### Livraison : le système d'ONT, porté à l'identique (2026-12-01)

**Depuis le 2026-12-10, les appels à App Store Connect passent par
[`pommier`](https://github.com/gloiiire/pommier)** (binaire Rust, épinglé par commit à 1.1.0
dans les workflows) : `available`, `beta`, `submit --asset`, `listing push`,
`assets push`. Le contenu de la fiche vit dans **`app/store.json`** (texte en-US,
catégorie, âge, prix, contact de revue en `$ASC_CONTACT_*`, captures). Le job CI
« Delivery dry run » fait tourner pommier **à blanc contre Apple** à chaque PR.
Les scripts Python ci-dessous restent dans le dépôt, et leurs épreuves en CI,
jusqu'à la première vraie livraison réussie avec pommier (1.0.1) — le retour
arrière est un revert. Un défaut de pommier se corrige **dans pommier** (session
`pommier-d3`), pas par un contournement ici.

Un seul workflow, `.github/workflows/livraison.yml`, déclenché par un `push`
sur `dev`, `beta-test` ou `app-store`, et des scripts Python dans
`.github/scripts/` (`asc.py`, `version_libre.py`, `beta.py`, `soumettre.py`,
`fiche.py`), éprouvés par `epreuves.py` dans la CI (job « Delivery scripts »).
Copiés d'ONTBibleApp, qui livre réellement depuis août 2026 ; fastlane n'est
plus dans la chaîne (`testflight.yml` et `appstore.yml` supprimés).

| branche | effet |
|---|---|
| `dev` | build envoyé ; le groupe interne **Dev** le reçoit sans revue |
| `beta-test` | build envoyé, rattaché au groupe externe **Beta-test**, revue de bêta demandée |
| `app-store` | build envoyé, **soumis à la revue de l'App Store** (`releaseType: AFTER_APPROVAL`) |

Invariants hérités d'ONT, chacun payé une fois chez eux :

- **Build daté** `AAMMJJ.hhmm` UTC, jamais un compteur. La version publique
  (`CFBundleShortVersionString`, dans `app/Sources/Info.plist`) se monte à la
  main dans une PR ; `version_libre.py` arrête la livraison **avant** de
  compiler si ce numéro est déjà approuvé.
- **Téléverser ne distribue pas** : un groupe externe ne reçoit rien sans
  rattachement explicite et revue de bêta (« No Compatible Build » sinon ;
  un testeur a attendu du 2026-07-22 au 2026-09-03). La revue de bêta se
  demande une fois par *version* : 409 toléré **sur le motif**, jamais sur le
  code entier.
- Groupes désignés **par leur nom**, jamais par identifiant.
- `concurrency: apple-delivery`, `cancel-in-progress: false`.
- `paths-ignore` : un changement de CI ou de doc seul ne livre rien.
- `soumettre.py` refuse de soumettre une fiche **sans captures**, et (écart
  Pinkha) sans `ASC_CONTACT_EMAIL` / `ASC_CONTACT_TELEPHONE` — vérifiés avant
  d'attendre le build, car Apple répond par un 409 muet.
- La fiche (`fiche.yml`) est **manuelle seulement**, et ne soumet rien.

Écarts propres à Pinkha, tous commentés dans `livraison.yml` :

1. **Runner auto-hébergé** (API d'iOS 27, donc Xcode 27 publié) et garde
   « Xcode publié » — Apple refuse tout binaire d'un Xcode de pré-version.
2. **Aucun certificat « Created via API ».** Les livraisons d'ONT révoquent
   ce nom à l'échelle de l'équipe N49VNC2G57, que les deux dépôts partagent —
   leur `concurrency` ne protège que leur dépôt. Pinkha signe avec les
   identités **nominatives** du trousseau et s'arrête si elles manquent (le
   2026-11-28, l'identité de développement avait disparu de cette machine).
3. **Secrets de l'app** lus dans `~/.config/pinkha/Secrets.xcconfig` sur la
   machine, jamais sur GitHub ; la livraison refuse un fichier absent ou
   factice.
4. Clé d'API en base 64 (`APP_STORE_CONNECT_API_KEY_CONTENT`), décodée en
   mémoire par `asc.cle_privee()`.

**Captures** : `./utilities/scripts/captures.sh`, porté d'ONT (PRO-164). Il
lance l'app avec `--store-screenshots --screen <library|leaf|book>` : base
**éphémère** remplie par `seed_demo_library` (Rust, contenu inventé, refuse
une bibliothèque non vide). Thème **parchemin** imposé (choix de l'auteur, 2027-01-02), 9:41,
simulateurs « Pinkha Pro Max » et « Pinkha iPadOS », taille vérifiée sur une
vraie capture, écran vide refusé. Sortie dans `app/Captures/`, que lit
`fiche.py`. Les captures passent par `$TMPDIR` : le service des simulateurs
n'a pas le droit d'écrire sur le SSD externe.

**Vitrine (Asset Library, depuis le 2026-10-05)** : en-tête 3840×1646 et image de
recherche 3840×2560, composées par `app/Captures/vitrine-app-store/composer.py`
dans le style du site (Fraunces, crème et argile). `fiche.yml` les monte et les
**place** sur la localisation de la version (`bibliotheque.py`), sans soumettre ;
`soumettre.py` les joint à **la même** soumission que la version — Apple n'en
accepte qu'une ouverte par plateforme. Porté d'ONT ; les noms de champs viennent
des refus du serveur (`category`, `assetLibrary`, aucune empreinte).

**Première soumission App Store** : Pinkha n'y a jamais été. Restent à la main,
car l'API ne les expose pas : étiquettes **App Privacy**, statut de
**commerçant** (DSA), puis captures (`app/Captures/iphone-6.9`, `ipad-13`) et
relecture du **brouillon** de fiche dans `fiche.py`.

### Récents : les cartes vivent dans leur propre fichier

`recents.db`, à côté de `pinkha.db` (ou `recents-vault-<clé>.db` pour un
coffre), avec **sa propre** `PRAGMA user_version` (2). Pas de table dans la
base de la bibliothèque : les cartes sont l'état d'un appareil, pas du
contenu, elles n'ont rien à faire dans un instantané ni dans un coffre — et
elles existent pour les deux sortes de bibliothèque.

- Tout est dans `domain/recents/` (type valeur `Recents`, sans stockage),
  `application/recents_use_cases.rs`, `infrastructure/sqlite_recents_store.rs`
  et `ffi/recents.rs`. Swift n'ordonne, ne déplace ni ne fusionne rien : il
  envoie un `RecentChangeFfi` et affiche le `RecentsFfi` rendu.
- **Invariant : un groupe ne tient jamais deux cartes pour la même leaf.**
  Déplacer une carte vers un groupe qui a déjà la leaf fusionne les deux.
- **L'épingle d'une carte n'est pas celle de la leaf** (`pinned_at`).
- Une leaf compostée garde sa carte, masquée ; la purge seule l'efface.
- **La position de lecture est une ancre, jamais une distance en points**
  (`ReadingPlace`) : le bloc en haut de l'écran, le caractère qui commence sa
  première ligne visible, une fraction de cette ligne. `resolve` la retrouve
  dans la leaf telle qu'elle est devenue : même bloc, sinon même texte, sinon
  plus proche bloc survivant, sinon même rang.
- Un fichier illisible est mis de côté (`.unreadable-<date>`) et l'onglet
  repart vide : il ne doit jamais empêcher l'app de s'ouvrir.

## Roadmap

Ce qui est **fait** — backend Rust + UI SwiftUI :
- Parser inline complet (bold, italic, underline, color, link, combinaisons)
- Types de blocs et leaves avec blocs imbriqués récursifs
- `LeafMeta` pour `list()` sans charger tout le contenu
- Erreurs custom `PinkhaError` (plus de `Box<dyn Error>`)
- `RichText` + `EditorState` : édition en mémoire (curseur, sélection, toggle style)
- Undo/redo via pattern Command côté Rust (`History` avec capacité configurable)
- Moteur book type Notion (propriétés, entrées, vues, filtres, tris, rollup, relation)
- CRUD complet blocs : ajouter, modifier, supprimer, réordonner (racine et enfants), imbriquer, déplacer
- Recherche leaves par titre + plein texte dans les blocs
- Recherche dans les entrées de book
- Gestion complète des propriétés (ajout, renommage, suppression)
- Gestion complète des vues (ajout, modification filtres/tris, suppression)
- **SQLite local-first** : `SqliteLeafStore` + `SqliteBookStore` avec soft delete, `updated_at`, migrations versionnées, WAL, retry exponentiel
- **Crate `chaqaq` v0.1.0** : core rich text editor extrait en crate autonome, publié sur crates.io (MIT OR Apache-2.0). Cargo workspace.
- **Crate `realm-codec` v0.1.0** : parser + writer Realm v9 binary (NodeHeader, Group, B-tree, cluster tree format Realm SDK 5+, `RealmBuilder`/`TableBuilder`), publié sur crates.io (MIT OR Apache-2.0). Utilisé par l'extractor Craft.
- **Couche FFI UniFFI** : `PinkhaApi` exposée à Swift en API anglaise idiomatique
- **XCFramework** : `pinkha.xcframework` compilé (ios-arm64, ios-arm64-simulator, macos-arm64)
- **Projet Xcode** : `app/Pinkha.xcodeproj` généré par xcodegen
- **UI SwiftUI** :
  - **Tab bar 5 onglets** (iOS 26 `TabView` + `Tab`) : Library | Desk | Books | Inbox | Search. La bulle Search détachée exige **`.tabViewSearchActivation(.searchTabSelection)`** sur le TabView : depuis iOS 27 ce traitement est le « prominent tab », réservé aux onglets dont `UISearchTab.automaticallyActivatesSearch` vaut `true` (défaut `NO`). `Tab(role: .search)` **seul ne détache pas**.
  - **Notes** : salutation dynamique, strip horizontale "Récents" (5 derniers docs, cards Apple Music style), liste complète avec swipe-to-delete, FAB `square.and.pencil`
  - **Bases** : placeholder (backend Notion complet côté Rust, UI à venir)
  - **Recherche** : `searchable` SwiftUI + `api.searchLeaves(query:)` FFI, résultats en temps réel
  - Éditeur de leaf : blocs Text, Heading (×3), Quote, Callout (Quote + emoji), Todo, Divider
  - Texte riche : gras, italique, souligné, barré, 9 couleurs (rouge, rose, orange, jaune, vert, cyan, bleu, violet, marron)
  - Toolbar pill (style Notes.app) glass effect : Coller / Aa (B/I/U/S/code) / Highlighter / ¶ (block color) / Undo / Redo / Outdent / Indent, Return et Dismiss épinglés à droite — hide-on-menu façon Notes
  - **Block color** : `Block.color: Option<String>` côté Rust, palette ¶ dans la toolbar (même palette que le highlighter), priorité inline > block au render (un span sans inline color hérite, un span avec inline color override) — toute la chaîne validée Rust + UI + import Notion + best-effort Craft
  - **Indent / outdent** : boutons `increase.quotelevel` / `decrease.quotelevel` dans la pill, FFI Rust dédié (`indent_block` / `outdent_block`) qui gère le positionnement (outdent place le bloc juste après l'ancien parent, pas en fin de liste)
  - Raccourcis markdown : `# `, `## `, `### ` … `###### `, trois backticks (code), `` `x` `` (code dans le texte), `> `, `!! ` (callout), `[ ] `, `- `, `* `, `1. `, `---`
  - Menu `/` : change le type du bloc, filtré à la frappe (français et anglais, sans accents)
  - Enter → nouveau bloc, Shift+Enter / Return toolbar → saut de ligne dans le bloc, drag & drop, swipe-to-delete, dismiss clavier par swipe
  - Focus automatique sur le bloc créé OU réinséré via undo
  - Undo/redo unifié (1000 niveaux) : pill en bas à droite + boutons toolbar, burst typing 300 ms style Notes, focus auto sur block réinséré
  - Perf : persist SQLite différé au flush burst, cache spans par bloc, cache état boutons undo
- **CI** : GitHub Actions `cargo test` sur push/PR vers app-store/beta-test/dev (`macos-15`). Swift job suspendu en attendant Xcode 26 sur les runners
- **Architecture modulaire Swift** : 7 packages SwiftPM (12 targets) avec un DAG enforced par le compilateur (cf. section Architecture). L'app target ne contient plus que le composition root (`App/` + `Resources/`).
- **Vocabulaire métier "Library/Leaf/Book/Shelf/Compost"** appliqué à tout le code (Rust + Swift + SQLite tables + i18n EN/FR + docs). Cf. `utilities/docs/VOCABULARY.md`.
- **Sécurité repo** : branches protégées (PR obligatoire, force-push bloqué, suppression bloquée, Rust CI requise), Secret Scanning + Push Protection, Dependabot Alerts + Security Updates, Dependabot config mensuelle pour Cargo + Actions, job CI `cargo-audit --deny warnings` (scan CVE à chaque PR)
- **Stockage secrets** : `Keychain.swift` (wrapper minimal `kSecAttrAccessibleWhenUnlockedThisDeviceOnly`, jamais synchronisé iCloud) pour les tokens d'API. Token Notion persisté après import réussi seulement. OAuth2 client secret JAMAIS embarqué dans le binaire iOS — `NotionOAuth2.tokenProxyUrl` pointe vers un backend proxy qui détient le secret.
- **Architecture OAuth2 Notion** (multi-tenant) — modèle "1 paire de credentials d'app, N tokens utilisateurs" :
  - Credentials de l'app (`NOTION_CLIENT_ID` + `NOTION_CLIENT_SECRET`) = identifient l'app pinkha auprès de Notion. **Une seule paire pour toute l'app, jamais dans le binaire iOS, jamais dans le repo.** Vit uniquement dans les env vars de la fonction Lambda du proxy (et dans `notion-proxy/.env` gitignored en local).
  - Access token utilisateur = scoped à un workspace Notion donné. Généré au runtime via le flow authorization-code, retourné par le proxy à l'app, stocké dans le Keychain iOS (par-device, jamais sync iCloud).
  - **HTTPS callback bridge** : Notion rejette les custom URL schemes en redirect URI depuis 2024. Le `redirectUri` envoyé à Notion pointe sur `https://<proxy>/oauth/callback` ; cette route fait un `302` vers `pinkha://oauth/notion?code=...` que `ASWebAuthenticationSession` (`callbackURLScheme: "pinkha"`) capture pour revenir dans l'app. Pas de HMAC sur ce GET (browser-initiated, `code` Notion single-use et short-lived).
  - Flow concret par user (Alice ouvre l'app distribuée App Store) : (1) `ASWebAuthenticationSession` ouvre `api.notion.com/v1/oauth/authorize?client_id=...&redirect_uri=https://proxy/oauth/callback` (2) Alice login avec son compte Notion → consent screen "Authorize pinkha?" (3) Notion redirige le browser vers `https://proxy/oauth/callback?code=...` (4) le proxy renvoie un `302 pinkha://oauth/notion?code=...` (5) iOS rouvre l'app via le custom scheme (6) app POST `code` à `https://proxy/oauth/token` avec HMAC (7) proxy combine `code` + `client_secret` → `api.notion.com/v1/oauth/token` (8) Notion retourne un `access_token` propre à Alice (9) proxy renvoie le token, app le persiste en Keychain.
  - Bob fait pareil → token distinct. Les users n'ont jamais à connaître les credentials de l'app.
  - **Configuration côté Swift** : une seule clé Info.plist `NOTION_PROXY_URL` (injectée depuis `app/Config/Secrets.xcconfig`) configure le base URL ; `redirectUri` = `\(base)/oauth/callback`, `tokenProxyUrl` = `\(base)/oauth/token`. `NotionOAuth2.proxyBaseUrl` lit la valeur au runtime.
  - **Setup release App Store** : créer une Notion integration **Public** (pas Internal), ajouter `https://<api-id>.execute-api.<region>.amazonaws.com/oauth/callback` comme redirect URI (HTTPS obligatoire), configurer les 4 env vars sur la Lambda (`NOTION_CLIENT_ID`/`SECRET`, `PROXY_HMAC_SECRET`, `SENTRY_DSN`) via `cargo lambda deploy --env-file .env`, mettre cette même base URL dans `NOTION_PROXY_URL` du `Secrets.xcconfig`. Tout user public est ensuite supporté sans config additionnelle.
  - **Hébergement du proxy** : AWS Lambda (ARM64) derrière une API Gateway HTTP API, et non une Function URL — le compte AWS refuse les Function URLs anonymes, et `/oauth/callback` est une redirection navigateur qui ne peut pas être signée en SigV4. Voir `notion-proxy/CLAUDE.md`.
- **Observabilité (Sentry)** : crash reporting + tracing distribué via [sentry-cocoa](https://github.com/getsentry/sentry-cocoa) 8.49+ (SPM).
  - DSN dans `app/Config/Secrets.xcconfig` (gitignored) + `Secrets.xcconfig.example` (template commit), injecté dans `Info.plist` via build setting. `https://` doit être échappé en `https:/$()/` (xcconfig interprète `//` comme commentaire).
  - Wrapper `app/Packages/PinkhaCore/Sources/PinkhaCore/Observability.swift` — `start()` no-op silencieux quand DSN absent ou placeholder, `capture(_:)` / `capture(message:)` safe pré-init.
  - Init au démarrage dans `PinkhaApp.init()`. Hook `tryCatch(into:)` dans `Resilience.swift` capture les `PinkhaError.Storage` (transient) + toutes les erreurs non-typées. `NotFound` / `InvalidOperation` restent silencieux (états utilisateur attendus, pas des bugs).
  - **Distributed tracing** : le header `sentry-trace` est ajouté aux requêtes URLSession (vers `notion-proxy` notamment) par l'intégration réseau de Sentry, installée dès que `enableNetworkBreadcrumbs` est actif (défaut) — `SentryNetworkTracker.addTraceWithoutTransactionToTask`. Il ne dépend **pas** de `enableAutoPerformanceTracing` (vérifié dans sentry-cocoa 8.58.3). Aucun code custom requis dans `NotionOAuth2.swift`.
  - **Performance automatique coupée** (`Observability.measurePerformance = false`, 2026-12-10) : elle démarre le *frames tracker* de Sentry, un `CADisplayLink` qui réveille le thread principal à **chaque image** même écran immobile — 0,6–0,9 % de CPU en permanence contre 0,0 % sans, mesuré au repos sur l'accueil. Perdus : temps de démarrage, images lentes/figées, transactions d'écran. Gardés : plantages, blocages (app hang V1, son propre thread), terminaisons watchdog, erreurs. À rallumer le temps d'une build si l'on a besoin de mesures, puis à recouper.
  - **`options.debug` toujours éteint, même en Debug** (#477, 2026-12-16) : en sentry-cocoa 8.x il fait interbloquer le validateur de chargement et le traqueur de blocages sur le verrou de dyld — écran vide au lancement, et XCUITest aveugle. Cf. la section « Sentry `debug` reste éteint ».
  - 2 projets Sentry séparés dans l'org `Pinkha-app` : `apple-ios` (app) + `notion-proxy` (backend). `tracesSampleRate` à 1.0 en debug, 0.2 en release.
- **Pipelines d'extraction** (`src/extractors/`) :
  - Architecture `Extractor` trait (async, `Config` associé, `ImportResult`)
  - **Notion** : client reqwest rustls-tls, API v1 paginée (book schema → pages → blocs récursifs), mapping complet propriétés/valeurs/blocs. **FFI synchrone** (`block_on` un `tokio::runtime::Runtime` singleton via `OnceLock`) — UniFFI 0.32 n'expose pas de reactor Tokio, mais reqwest en exige un. Swift dispatche via `Task.detached`. Flow OAuth2 + token exchange + import end-to-end validés sur device le 2026-06-02 (token Notion reçu via le proxy — hébergé sur Railway à cette date, migré sur AWS Lambda depuis —, import book → SQLite local-first OK). Block colors mappées via `map_block_color`. **2-pass mention rewriting** : un map `NotionPageId → PinkhaDocId` est construit pendant l'import, puis chaque doc est revisité pour remplacer les `https://notion.so/...{page_id}` en `pinkha://doc/{uuid}` (les mentions internes pointent désormais sur les notes pinkha importées, plus sur Notion).
  - **Bear** : lecteur SQLite read-only, conversion timestamps Core Data, parseur Markdown Bear ligne par ligne
  - Trois nouveaux variants `BlockContent` : `BulletedListItem`, `NumberedListItem`, `Code` — full-fidelity import, rendu read-only + édition dans l'éditeur
  - **Craft** : lecteur Realm v9 binary read-only via `realm-codec` (crate library), heuristique `rawProperties.titleEnabled == "true"` pour détecter les pages, 2498 docs / 4224 blocs / 41 skipped sur fichier réel
  - `NotionImportView.swift` (thin FFI wrapper) + `BearImportView.swift` (fileImporter) + `CraftImportView.swift` (fileImporter `.realm`) + `NotionOAuth2.swift` (ASWebAuthenticationSession)
  - FAB menu : "Import from Notion" + "Import from Bear" + "Import from Craft"

Ce qui **reste** à construire :
1. **UI Books** — vue table + sort par colonne, mais manque : filtres UI complets, switch entre views (Kanban/Calendar/Gallery) toujours en cours, tri multi-colonnes, link picker pour Relation. Cf. `utilities/docs/UI-AUDIT.md`.
2. **Vue iPad / Mac** (NavigationSplitView)
3. **Sync entre appareils** (CRDT — s'inspirer de y-octo) — `updated_at` et soft delete déjà en place
4. **Réactiver Swift CI** quand Xcode 26 sera dispo sur les runners GitHub Actions
5. **Import fidelity** — cover/icon Notion, image/file blocks, mapping views/filters Notion. Audit complet dans `utilities/docs/IMPORT-AUDIT.md`.
6. **Synchro CloudKit entre appareils** — l'export manuel et les instantanés automatiques (iCloud Drive avec repli local) sont en place. Reste la synchro d'enregistrements, chantier distinct qui rejoint la ligne CRDT de la feuille de route.
7. **Localizable.xcstrings polish complet** — pass critique fait (labels les plus visibles + verbes Bind/Unbind/Shelve/Discard), reste 3631 lignes à reviewer une par une pour la cohérence et le ton.

### Cross-domain orchestration (`application/use_cases/book_leaf_sync.rs`)
Quand une opération doit toucher plusieurs domaines (Leaf + Book), le module `book_leaf_sync` est le bon endroit — il dépend de `&dyn LeafRepository` ET `&dyn BookRepository` sans coupler les domaines entre eux. Exemple en place : `update_entry_propagating_title(uow, book_id, entry_id, values)` qui renomme un leaf quand on rename une row de DB.

### Une feuille et sa rangée : un seul titre, un seul livre (#542)
`Book::row_leaf` dit quelle feuille une rangée représente (`leaf_id`, sinon la cellule `__pinkha_page__`). Une rangée reliée **lit** les dates et le titre de sa feuille (`load_book_for_reading` → `adopt_leaf_dates`, `adopt_leaf_titles`) : rien de stocké ne peut les contredire. Une feuille sans titre laisse à la rangée le nom qu'elle a.
- **Renommer la feuille** : `update_leaf_title_with_rows` écrit aussi les rangées stockées. **Renommer la rangée** : `update_entry_propagating_title` renomme la feuille, seulement si le texte change — la cellule revient avec chaque édition de la rangée, et réécrire le titre à l'identique lui ferait perdre son style.
- **Une feuille n'est que dans un livre** (décision de l'auteur, 2026-12-23 ; #544 abandonné). `bind_leaf_to_book` (`use_cases/leaf_binding.rs`, FFI `attach_leaf_to_book`) la **déplace** : les deux livres sont écrits ensemble (`save_together`, une transaction sur SQLite), les cellules suivent par nom et type de colonne, et l'ancienne rangée est écartée (`deleted_at`) sans être détruite : elle resservira si la feuille revient. Relier deux fois au même livre rend la rangée existante. `preview_leaf_binding` dit avant ce qui ne suivra pas ; `books_of_leaf` dit où est la feuille (deux livres possibles seulement pour des données anciennes : on garde et on montre les deux).
- **Côté Swift**, tout renommage poste `Composer.docTitleChangedNotification` ; `ContentView` recharge le store, sans quoi la Library garde l'ancien nom quand on y passe depuis une feuille restée ouverte dans l'onglet Books. Un `BookView` **à l'écran** relit ses rangées à chaque `store.loadGeneration`.
- Migrations SQLite v21 (titres coupés, repris de la rangée) **puis** v22 (noms des rangées, repris des feuilles) : l'ordre est obligatoire.

### Les propriétés d'une feuille, sous son titre (#673)
Une feuille d'un livre montre sa rangée sous son titre : icône, nom, valeur,
puis « N de plus ». Un toucher ouvre `LeafPropertiesSheet`, où tout s'édite, les
cases vides comprises. Verrouillée, elle montre les mêmes lignes au même endroit
(le texte ne doit pas bouger quand le verrou se ferme) et la feuille de
propriétés est en lecture seule.

- **Une lecture, en Rust** : `leaf_properties(leaf_id)` rend la rangée du livre le
  plus ancien, colonnes calculées et noms des relations compris, et dit lesquelles
  se montrent. Ni la colonne Titre ni `__pinkha_page__` n'en sont. Lue **dans**
  `LeafViewModel.load()` : plus tard, elle pousserait le texte. `StillPage` (les
  photos de cartes) dessine les mêmes lignes.
- **Une case s'écrit seule** : `update_entry_value` relit la rangée et n'y change
  qu'une valeur, puis passe par `update_entry_propagating_title`. `update_entry`
  remplace toute la rangée : une feuille ouverte depuis longtemps effacerait ce
  qui a changé ailleurs.
- **Réglage du livre**, dans sa feuille « Propriétés » : `Book.hides_properties_in_leaves`
  et, par colonne, `Property.in_leaf` (toujours, si remplie par défaut, jamais).
  Dans le blob en SQLite, dans le `.base` en vault ; l'index du vault n'en porte
  rien (`INDEX_VERSION` 17 le note).
- **« Publié »** ne s'affiche que si aucune colonne ne le dit déjà
  (`published_at_source`), et sur une feuille volante seulement si la date a été
  posée à la main.
- **`PropertyDate`** (PinkhaCore) est la seule façon de lire et d'écrire une case
  de date. Les anciens éditeurs ne lisaient que le jour : une date de Notion avec
  une heure s'affichait comme aujourd'hui, et l'heure se perdait.

### `published_at` (Leaf + Entry)
Tous deux exposent `published_at: String` user-éditable, distinct de `created_at` (immuable). Empty string = "follow `created_at`" (sentinel traité côté `SortSource::Published`). SQLite tient une colonne dédiée (backfill = `created_at` à la migration). UI : sheet `LeafPublishDateSheet` (overflow menu du leaf) + `PublishDatePickerSheet` (context menu d'une row de Book) + `SortSource::Published` dans le `sortMenu` côté Book + `SortKey.publishedAt` dans `LibraryView+Sort`. Use cases : `update_leaf_published_at`, `update_entry_published_at`. FFI tronque à 64 bytes (taille RFC 3339).

**Comparer des dates, départager les égalités (#526).** Une seule règle, en Rust, pour les tris d'un Book (`query` → vue du Book, `leaf_book_context` → tour de page), l'onglet Livres et la Library (`order_library_items`, appelé par `LibraryView+Sort` pour Nom / Créé / Modifié / Publié ; « Dernière ouverture » reste en Swift, c'est une liste MRU en mémoire) :

- les dates se comparent comme des **instants** (`compare_dates`) ; **un jour nu (`2026-12-15`) vaut le début de ce jour dans le fuseau du lecteur** (`chrono::Local`, celui de l'appareil) : il passe avant toute heure du 15 vécue par le lecteur, après toute heure du 14. Avant, la comparaison était textuelle pour les rangées d'un Book (`"2026-12-15" < "2026-12-15T…"` par hasard de préfixe, et des fuseaux mêlés mal ordonnés) ;
- **égalité** (un lot publié le même jour nu, cas typique d'un import ou d'une date saisie à la main) → l'**instant de création** (il porte toujours une heure), puis l'**ordre manuel** (leaves et Books ; une rangée de Book n'en a pas), puis l'**id**. **Le sens du tri s'applique au départage** : « oldest first » met bien la plus anciennement créée en tête parmi les rangées du même jour. Avant, les égalités gardaient l'ordre de stockage (Book) ou n'avaient aucun ordre (Library : le comparateur Swift répondait `!naturalOrder` sur une égalité, ce qui n'est pas un ordre strict) ;
- une vue sans tri garde l'ordre de stockage.

**Une rangée reliée a les dates de sa leaf (#528).** Pour une rangée qui a une leaf (`Book::row_leaf`), création = `leaf.created_at` et publication = `leaf.published_at` (vide = suit la création) — sauf si le Book a une colonne de publication (`published_at_source`), qui décide comme avant. Une rangée tabulaire garde ses propres dates.

- **Lu, pas recopié** : `load_book_for_reading` (Rust) applique `Book::adopt_leaf_dates` à chaque lecture — vue du Book (`query` et dérivés), date affichée sur la rangée, regroupement par date, `leaf_book_context`, `get_book_json`, recherche, corbeille. Aucune valeur stockée ne peut contredire la leaf.
- **Pourquoi** : les rangées reliées avant #388 portent l'instant où la leaf a été **classée** dans le Book. Un Book rempli d'un coup avait toutes ses rangées « créées » le même jour à quelques secondes d'écart, d'où « Published — oldest first » = ordre de classement (J'avais, De Dieu, Robot dans « 7 Sha'el ») au lieu de l'ordre d'écriture (Robot, De Dieu, J'avais).
- **Réparation des Books existants** : migration SQLite **v20**, une seule fois (gardée par `opened_at`) — recopie les dates des leaves dans les rangées stockées et recalcule `books.published_at`, que lit l'onglet Livres. Le vault n'en a pas besoin : ses rangées *sont* des fichiers de leaves, leurs dates sont celles de la leaf.
- **Écritures tenues ensemble** : une date de publication posée sur une rangée reliée (menu contextuel) est écrite sur la leaf (`update_entry_published_at`) ; une date posée sur la leaf descend dans les rangées stockées (`update_leaf_published_at_with_rows`, branché sur le FFI `update_leaf_published_at`). `attach_leaf_to_book` reprend déjà les dates de la leaf (#388).

### Onglet Livres : le tri (#515)
Même menu que la Library, même place (barre du haut, à droite) : **Manuel, Nom, Créé, Modifié, Publié** + Croissant/Décroissant (masqué en Manuel, comme la section Épinglés). Le composant est partagé : `SortMenuSections` / `SortMenuOption` (`PinkhaDesignSystem/Controls/SortMenu.swift`), que `LibraryView+Sort` emploie aussi. Préférence à part : `@AppStorage("books.sortKey")` / `("books.sortAsc")`, défaut Modifié décroissant.
- **Le tri est en Rust** : `PinkhaStore.sortedBooks(by:ascending:)` → `list_books_sorted`. Nom = `text_fold::reading_order` (#408, casse et accents ignorés) ; un livre sans titre reste en bas dans les deux sens. Dates comparées en instants (`domain::book::compare_dates`) ; égalités départagées par création, ordre manuel puis id, dans le sens du tri (`sort_items`, partagé avec la Library — voir « `published_at` »).
- **Manuel** : glisser (`.onMove`, seulement sous cette clé) → `set_books_manual_order`. Les livres jamais placés viennent après, du plus ancien au plus récent — comme un nouvel épinglé. SQLite : colonne `books.manual_order` + `json_set` du blob dans le même `UPDATE`. Vault : `pinkha.order` du `.base`, écrit seulement pour les livres dont le rang change (VAULT-FORMAT § 22).
- **« Publié » d'un livre** = la plus récente date de publication de ses lignes vivantes (une ligne sans date suit sa création) ; sans ligne, sa propre création. Dérivé, jamais saisi : colonne `books.published_at` recalculée par `save()` sur SQLite, calculé depuis l'index sur un vault. `WorkspaceItem.publishedAt` d'un livre l'emploie aussi, donc le tri « Publié » de la Library est d'accord.
- **La date sous le titre suit la clé** (`BooksSortKey.displayDate`), comme `LibraryView.displayDate` : Créé → création, Publié → publication, Modifié / Nom / Manuel → dernière modification.
- Test d'interface : `--ui-test-books` (trois livres, base qui survit à une relance) + `--ui-test-books-reset` ; `BooksSortUITests`.

### Import Notion — concurrence, annulation, link_to_page
- **Concurrence** : `stream::buffered(3)` sur le fetch des pages (calé sur la rate limit ~3 req/s de Notion). `import_page` ne crée plus l'entry lui-même — il retourne les valeurs et le consommateur insère séquentiellement dans l'ordre Notion (le load-modify-write du blob book ne race jamais). Map notion→pinkha sous `Mutex`.
- **Annulation** : `extractors::cancel` (AtomicBool process-wide), FFI `cancel_import()`. Le loop vérifie entre chaque page ; sur cancel → `purge_partial_import` (hard delete de tous les docs créés + la book, rien en corbeille) → `ExtractorError::Cancelled` → message calme côté Swift. Rollback par compensation — le vrai UoW transactionnel SQL reste en dette.
- **`link_to_page`** : mappé en paragraphe portant un lien `notion.so/{page_id}` — le pass 2 le réécrit en `pinkha://doc/` et la promotion en fait un bloc `Page` quand la cible est dans l'import ; sinon le lien notion.so reste cliquable.

### Cascade delete / restore des books
`delete_book_cascade` / `restore_book_cascade` (book_leaf_sync, FFI homonymes) : la suppression/restauration d'une DB embarque les leaves liés (`Entry.leaf_id`), docs déjà traités skippés (`NotFound`). UI : `BookCascadeDialogs.swift` — confirmationDialogs partagés (« & its pages » / « only ») branchés sur BooksHome, NotesHome (swipe) et Trash. Les chemins bulk-selection restent DB-only.

### Sort par vue (Book) — un seul point d'hydratation
Chaque `View` possède son propre tri. `BookViewModel.hydrateViewConfig(from:)` est **le** seul endroit qui lit `view.sorts` + `dateGrouping` ; il est appelé depuis `load()`, `activateView()` et `addView()`. Trois bugs ont vécu là : lecture depuis `allViews.first` au lieu de la vue active, absence de re-hydratation au changement de vue, et héritage du tri en mémoire par une vue neuve. Un quatrième dessous : `applySort`/`setDateSort` persistaient via FFI sans rafraîchir le cache `views` que l'hydratation relit — le tri disparaissait de l'UI en changeant de vue tout en restant sur disque. `cacheViewSort` miroite l'écriture. Trois tests d'intégration verrouillent reopen / switch-and-return / vue neuve. Depuis #522, la vue active elle-même est persistée (`Book.active_view_id`, écrite par `activateView` / `addView`) : le Book rouvre sur elle, et ses leaves tournent dans son ordre partout ; changer de vue relit aussi les rangées (`refreshSortedEntries`).

### Lock book — 3 niveaux
Le header locké rend du `Text` statique (pas un TextField `.disabled` — bypassable sur device iOS 26 avec `axis: .vertical`) ; le VM ignore le commit-au-blur ; `update_book_title`/`update_book_description` refusent en `InvalidOperation` côté Rust.

### `Book.published_at_source: Option<Uuid>`
Colonne Date qui pilote le `published_at` de chaque row (et du doc lié). Adoption = backfill de toutes les entries ; clear = reset au sentinel "suit `created_at`". Sync vivante : `add_entry`/`update_entry` recalculent `published_at` quand la cellule source change (`Book::source_publish_date`), `update_entry_propagating_title` propage au leaf. Use case cross-domain `set_published_at_source(uow, book_id, Option<prop_id>)` dans `book_leaf_sync.rs`, FFI homonyme. Import Notion : auto-adoption quand exactement une prop Date porte un nom publish-flavored (`mapper::detect_publish_source` — match exact, casse-insensible : publication/published/publish date/…). UI : section "Publish date" dans `BookPropertiesSheet` (Picker None / colonnes Date).

## Git workflow

### Branches permanentes — une branche nomme un destinataire

- `device` — **vos appareils à vous**. Le travail s'y accumule librement, sans
  PR ni contrôle requis, et s'installe par `utilities/scripts/run-on-device.sh`.
- `dev` — le groupe interne. Promu depuis `device`.
- `beta-test` — les testeurs invités (TestFlight). Promu depuis `dev`.
- `app-store` — la revue d'Apple, donc le public. Promu depuis `beta-test`.
  Branche par défaut du dépôt.

**Pourquoi `device` existe.** Le téléversement chez Apple est limité par
application, par plateforme et par jour. Sans palier libre, chaque poussée
réflexe consomme une place — et c'est la promotion vers les testeurs qui se
fait refuser le soir. `device` ne figure dans le déclencheur d'aucun workflow
de livraison ; on y vérifie sur l'appareil sans rien dépenser. Modèle repris
d'`ONTBibleApp`, qui a perdu dix des onze places d'une journée le 2026-08-31.

`branch-policy.yml` tient la chaîne : on ne saute pas un palier. Les mises à
jour Dependabot en sont exemptées — elles visent `dev` et n'ont pas d'appareil
à traverser.

### Branches éphémères (à créer puis supprimer après merge)
- `feature/<nom-court>` — nouvelle feature
- `fix/<nom-court>` — bug fix
- `refactor/<nom-court>` — refactoring sans changement de comportement
- `docs/<nom-court>` — modifications de documentation uniquement
- `chore/<nom-court>` — maintenance (deps, CI, tooling…)
- `perf/<nom-court>` — optimisation de performance ciblée

### Flow
1. `git checkout device && git pull` puis `git checkout -b feature/ma-feature`
2. Commits sur la branche, PR vers `device`
3. Merge dans `device` → la branche éphémère est supprimée (remote + local)
4. Quand `dev` est stable : merge `dev` → `beta-test` pour les testeurs
5. Quand `beta-test` est validée : merge `beta-test` → `app-store` (= revue Apple)

### Règles
- **Ne jamais commit directement sur app-store, beta-test, ou dev** — toujours via PR depuis une branche éphémère.
- **Nommage en kebab-case** : `feature/undo-redo-toolbar`, pas `feature/UndoRedo` ni `feature/undo_redo`.
- **Une branche = une intention** : ne pas mélanger feature + fix + refactor dans la même branche.
- **Supprimer les branches mergées** (remote ET local) — éviter l'accumulation.

## Code style

### Langue
Tout dans le repo est en **anglais** : identifiants, commentaires, doc-comments, chaînes utilisateur, placeholders, accessibility labels. Exception unique : **CLAUDE.md** est en français.

### Conventions
- Pas de `unwrap()` — toujours `?` et `Result` côté Rust
- Nommage idiomatique : Rust `snake_case`/`PascalCase`, Swift `camelCase`/`PascalCase`
- `flush()` pattern pour les parsers

### Règle Doc-first (non négociable)

**Avant tout plan ou implémentation, consulter la doc officielle.**

Pour SwiftUI / UIKit / iOS APIs : `developer.apple.com/documentation`, les forums développeur Apple (`developer.apple.com/forums`), et les notes de WWDC les plus récentes. Pour Rust crates : `docs.rs`. Pour les frameworks SDK side : leur doc publique.

**Pourquoi non négociable** : sans la doc en main, on bricole. Exemple coûteux : le 2026-06-15, j'ai désactivé une douzaine de modifiers SwiftUI dans pinkha pour traquer un rendu menu gris en iOS 26. Une recherche initiale sur la doc Apple aurait immédiatement révélé que c'est un bug iOS 26 confirmé (FB19221675, thread Apple Developer Forums) sans workaround SwiftUI. ~2h de tâtonnement évitable.

**How to apply** : avant chaque chantier impliquant une API système ou une lib externe, premier réflexe = WebFetch/WebSearch la doc officielle + parcourir les issues/forums pertinents. Le diagnostic empirique vient APRÈS la lecture, pas avant.

### Règle Rust-first (non négociable)

**Toute opération sur les données appartient à Rust, jamais à Swift.**

Avant d'écrire un loop ou une logique de traitement en Swift, s'arrêter et implémenter dans Rust :
1. Ajouter la méthode dans le bon sous-module de `ffi/` (suivre le pattern `delete_all_leaves` comme référence)
2. L'exposer dans `pinkha.udl` (`[Throws=PinkhaError]`)
3. Rebuilder le XCFramework (`./build-xcframework.sh`)
4. Appeler le FFI depuis Swift

**Opérations qui doivent être dans Rust :**
- Mutations bulk (`delete_all_leaves`, `delete_all_books`, etc.)
- Requêtes filtrées / recherches / agrégations
- Toute logique qui touche au store SQLite

**Exceptions acceptables en Swift (UI layer uniquement) :**
- Formatage pour l'affichage (dates, nombres)
- Wrapping en enum Swift (`WorkspaceItem.note($0)`, `WorkspaceItem.book($0)`)
- `.map(\.id)` pour construire les tableaux d'UUIDs passés aux appels FFI
- Filtres de présentation sur des données déjà fetchées (ex: filtrer les propriétés système de la UI table view)

### Architecture — SOLID + Clean Architecture
- **Single Responsibility** : chaque module/type fait une chose. Domain (types purs), application (use cases + traits), infrastructure (stockage), ffi (adaptateur). Pas de "God objects".
- **Open/Closed** : ajout d'une fonctionnalité = nouveau type/impl, pas de modification des use cases. Les `match` exhaustifs forcent par le compilateur à traiter chaque variant ajouté (voulu).
- **Liskov** : toute impl de `LeafRepository`/`BookRepository` doit être strictement substituable (les tests tournent sur `MockRepo`, la prod sur `SqliteLeafStore`).
- **Interface Segregation** : un trait = un rôle. `LeafRepository` et `BookRepository` sont séparés ; un client leaves ne dépend pas des méthodes book.
- **Dependency Inversion** : les use cases dépendent d'abstractions (`&dyn LeafRepository`), jamais de stores concrets. Seul `ffi/` (composition root) connaît les implémentations concrètes (`SqliteLeafStore`).

### Résilience (back + front)
- **Erreurs typées, pas de panic** : `Result<T, PinkhaError>` côté Rust, throws/Result côté Swift. Jamais de `unwrap()`/`!` en production.
- **Conversion d'erreurs aux frontières** : `From<E>` Rust (cf. `From<CoreError> for PinkhaError` FFI) ; mapping en `PinkhaError` côté Swift via `do/catch` qui remonte un `errorMessage: String?` au store.
- **Pas de couplage à l'impl** : `PinkhaError::Db(String)` convertit les erreurs `rusqlite` en string pour ne pas coupler l'application à SQLite.
- **Retry avec backoff exponentiel** : `application/resilience.rs::retry_with_backoff` (3 essais, 50ms→500ms doublés) wrappe les opérations SQLite write/read. `is_transient()` ne retente que les erreurs verrou/I/O bloquante, jamais les erreurs métier (`NotFound`, `InvalidOperation`).
- **Validation aux frontières FFI** (`ffi/validation.rs`) :
  - `parse_uuid` rejette les UUID malformés en `InvalidOperation`
  - `parse_json` refuse les payloads > **5 Mo** (`MAX_JSON_BYTES`)
  - `check_string` refuse les chaînes > **64 Ko** (`MAX_STRING_BYTES`) — appliqué à title/query/new_name
- **Soft delete + `updated_at`** : pas d'effacement dur, préparation CRDT/sync. Toute écriture passe par `save()` qui met à jour `updated_at`.
- **Mutations UI optimistes** : mémoire d'abord (les blocs en mémoire), persistance ensuite — évite l'effacement du contenu en cours de frappe lors d'un rechargement SQLite. La désync mémoire/disque est détectée au rechargement.
- **Concurrence** : SQLite en `WAL` pour la lecture concurrente. `@MainActor` côté Swift pour les view models. Pas d'accès direct au store hors façade.
- **UX erreur Swift** (`Resilience.swift`) :
  - `PinkhaError.userMessage` → message français lisible par utilisateur (au lieu de l'erreur brute)
  - `PinkhaError.isRecoverable` → true pour `Storage` (retry possible)
  - `tryCatch(into: &errorMessage)` capture l'erreur sans propager, remonte le message au view model
  - `.errorAlert(message:onRetry:)` modificateur SwiftUI qui présente l'alert avec bouton « Réessayer » optionnel
- **Tests à 3 niveaux côté Rust** : unitaires (`#[cfg(test)] mod tests` dans chaque module — y compris `resilience.rs` avec 6 tests), intégration (`tests/integration_*`), E2E (`tests/e2e_*`). 690+ tests.
- **Tests à 3 niveaux côté Swift** : `app/Tests/Unit/` (Swift Testing — `@Suite`/`@Test`/`#expect`, code pur), `app/Tests/Integration/` (Swift ↔ FFI réelle avec DB SQLite temporaire), `app/Tests/UI/` (XCUITest — pilote l'app comme utilisateur). Cibles xcodegen : `PinkhaTests`, `PinkhaIntegrationTests`, `PinkhaUITests`. **224 unitaires + 133 d'intégration + XCUITest** (mesuré 2026-08-06).

**Commandes de test** :
```bash
# Rust seul (rapide, sans simulateur) :
cargo test

# Swift complet (tous niveaux, nécessite simulateur booté) :
xcodebuild test -project app/Pinkha.xcodeproj -scheme Pinkha -destination 'id=<UDID>'

# Swift unit + integration seulement (rapide, pas de XCUITest) :
xcodebuild test -project app/Pinkha.xcodeproj -scheme Pinkha -destination 'id=<UDID>' \
    -only-testing:PinkhaTests -only-testing:PinkhaIntegrationTests

# Swift UI seulement :
xcodebuild test -project app/Pinkha.xcodeproj -scheme Pinkha -destination 'id=<UDID>' \
    -only-testing:PinkhaUITests
```

**Launch arguments pour UI tests** (évitent `typeText`, flaky sur simulateur iOS 26) :
- `--ui-test-data` : DB éphémère + 2 docs pré-seedés ("Seeded Note 1", "Seeded Note 2")
- `--ui-test-clean` : DB éphémère vide (pour tester l'état vide)
- `--ui-test-book` : en plus, un Book « Seeded Book » à trois leaves reliées, visibles sur l'accueil (tour de page hors du Book)
- `--ui-test-backup` : ouvre la feuille « Backup » (celle du vault en mode vault) une fois la bibliothèque ouverte ; en DEBUG, `--ui-test-vault-restore` demande la restauration du plus récent instantané restaurable (la confirmation s'affiche) et `--ui-test-vault-restore-confirm` la confirme — vérifier ces écrans au simulateur sans toucher l'écran
- **Règle** : toute fonctionnalité doit avoir des tests aux 3 niveaux, pas seulement les features critiques.

## Notes
- `#![allow(dead_code)]` intentionnel pour le code book non encore connecté à l'UI.
- `#[serde(alias = "style")]` sur `InlineText.styles` pour charger les anciens JSON.
- Les mutations de blocs en Swift se font en mémoire d'abord (pas de rechargement SQLite après insert/delete) pour éviter l'effacement du contenu en cours de frappe.
- `fontWithTraits(_:bold:italic:)` utilise `boldSystemFont`/`italicSystemFont` en fallback car `withSymbolicTraits` retourne `nil` sur SF Pro dans certains contextes iOS.
- `NSAttributedString.Key.pinkhaColor` stocke le nom de couleur (String) en parallèle de `.foregroundColor` pour un round-trip `NSAttributedString ↔ [InlineTextFfi]` fiable.

## Dette technique — à reprendre avant scaling / mise en prod sérieuse

Ces points sont **acceptables en l'état actuel** (projet solo, 690+ tests Rust + 357 tests Swift unit/integration) mais devront être traités avant d'ouvrir aux contributeurs / déployer en App Store. Ordre de priorité :

### Infrastructure (haute priorité dès qu'on collabore)
- **CI GitHub Actions** :
  - ✅ Rust : `cargo test` sur push/PR vers app-store/beta-test/dev (`macos-15` runner).
  - ✅ Swift : `xcodebuild test` (PinkhaTests + PinkhaIntegrationTests) sur **runner self-hosted** — la machine de dev, qui a Xcode 27. Le job crée son propre simulateur, `Pinkha SIM · <runner>`, **vierge** (`simctl create`, jamais `clone`), et le supprime en dernière étape quoi qu'il arrive (`if: always()`). **Aucun simulateur permanent** : décision de l'auteur du 2026-12-09, qui ne les utilise jamais lui-même. Les scripts passent par `utilities/scripts/simulateur-jetable.sh`, qui crée au besoin, ne supprime que ce qu'il a créé, et dont le rangement se pose dans un `trap` **avant** le travail. Éteindre ne rend aucune place : seule la suppression en rend. Label custom `xcode27` : quand la machine est éteinte, le job expire au timeout (45 min) au lieu de bloquer la PR. Garde anti-fork obligatoire (`head.repo.full_name == github.repository`) — le repo est public avec forks autorisés, sans elle une PR quelconque exécuterait du code arbitraire sur la machine perso. Les XCUITest restent hors CI : ils exigent une session graphique connectée, le runner tourne en LaunchAgent. Setup complet + pièges (PATH launchd, locale, garde anti-fork) : **`utilities/docs/SELF-HOSTED-RUNNER.md`**. Les tests passent par **`app/Pinkha.xctestplan`** (`diagnosticCollectionPolicy: Never`) : sans lui, `xcodebuild` bloque 600 s après chaque run sur la collecte de diagnostics du simulateur — ~615 s contre ~12 s. Ne pas retirer ce réglage sans lire la section dédiée de la doc.
  - ⏸ ~~Swift `xcodebuild test` désactivé temporairement~~ — les runners ont Xcode 16.4 / iOS 18.5 SDK, alors que le projet target iOS 26.0 et utilise `UIGlassEffect` / `.glassEffect()`. À réactiver soit (a) quand Xcode 26 stable arrive sur les runners post-WWDC 2026, soit (b) en backportant avec `if #available(iOS 26.0, *)` + fallback `UIBlurEffect`. Voir `.github/workflows/ci.yml` (job `swift-placeholder`).
- **Branch protection** : `app-store`, `beta-test`, `dev` protégées — PR obligatoire, pas de force-push, pas de suppression. Status checks (CI requise pour merge) à ajouter quand la CI Swift sera réactivée.
- **Code coverage** : Rust gaté à **89% de lignes** en CI (ratchet — on ne descend plus ; tightening progressif vers 95/98% prévu) via `cargo llvm-cov --workspace --fail-under-lines 89 --summary-only` avec exclusions sur les paths intestables unitairement (entry points, Notion HTTP, extractors Craft/Bear nécessitant fixtures externes). Couverture mesurée 2026-06-02 (après vague 1 + reader.rs complet) : **91.40% lines / 88.98% functions / 93.22% regions**. Tests :
  - 90 dans `tests/integration_ffi.rs` (PinkhaApi : docs, blocs, books, properties, views, queries, shelves, validation)
  - 20 dans `tests/integration_shelf_store.rs` (CRUD/move/delete shelf store)
  - in-module `src/domain/shelf.rs`
  - 26 dans `crates/realm-codec/tests/reader_new_format.rs` — bytes new-format cluster-tree construits à la main pour exercer `read_table_new` / `collect_strings_new` (3 variantes leaf : inline-multiply, compact-string, per-row refs) / `collect_ints_new` / `collect_linklists_new` / `cluster_index_for_col` (Timestamp 2-slots + BackLink 0-slot après fix du bug code 13/14) + paths défensifs. `reader.rs` passé de **31.48% → 79.44%**. Reste 20% non couverts = old-format B-tree (`read_cell_btree`, `count_node_rows` inner), probablement code mort en prod Craft cluster-tree.
  - Pour atteindre 98% : ~934 lignes restantes (ffi.rs imports HTTP non-mockables, retry paths SQLite, use_cases/blocks + book_leaf_sync, book_use_cases/query).
  - Swift : `xcodebuild -enableCodeCoverage YES` à mesurer quand le job Swift sera réactivé.
- **Workflow contributeur** : ✅ branches `feature/**`, `fix/**`, `refactor/**`, `docs/**`, `chore/**`, `perf/**` depuis `dev` ; promotion `dev` → `staging` → `master`. Cf. section "Git workflow" plus haut.
- **Pre-commit hook** : ✅ `utilities/scripts/hooks/pre-commit` versionné, installé via `./utilities/scripts/install-hooks.sh` (symlinks dans `.git/hooks/`). Tourne `cargo fmt --all --check` + `cargo clippy --workspace --all-targets -- -D warnings` quand au moins un fichier `.rs` est staged. Skip silencieux pour les commits docs/Swift-only. Bypass d'urgence via `git commit --no-verify` mais la règle reste : corriger plutôt que skip.
- **Clippy strict dans la CI** : ✅ `cargo clippy --workspace --all-targets -- -D warnings` est lancé avant les tests dans `.github/workflows/ci.yml` (job `rust`). Mirror du hook pre-commit — toute modification doit être appliquée aux deux gates pour rester synchronisés.

### Tests à renforcer
- **Coordinator class** (`RichTextEditor.Coordinator`) : selection memory (`rememberSelection`/`selectionForToolbar`), toolbar state updates (`updateToolbar`), color application chain — tout n'est testé qu'**en bout-en-bout** via le VM. Un bug subtil dans cette logique passerait. Extraire en helpers libres ou exposer pour tests.
- **`integration_retry.rs`** : prouve que les ops concurrentes ne cassent pas, **pas** que le retry se déclenche vraiment (test passe en 0.16s, scheduler n'a probablement pas créé de contention). Pour valider l'activation : ajouter point d'injection (mock connection avec `busy_timeout=0` + lock forcé) qui force un retry attendu.
- ~~**`ActionRepeater` async test**~~ ✅ résolu 2026-12-16 (#466) : l'attente passe par le protocole `RepeatClock` (`Editor/ActionRepeater.swift`) — `ContinuousRepeatClock` (`Task.sleep`, 120 ms) en production, `ManualRepeatClock` dans les tests, qui n'avance que sur `advance(by:)`. Plus aucun sommeil réel ni seuil d'horloge murale dans la suite.
- **Book FFI** : 13 tests sur une surface énorme. Manque : `queryWithRollups` avec vrais Relation + Aggregate (j'ai juste testé que DB vide retourne `[]`), filters complexes (`Equal`/`Contains` avec valeurs typées), `groupedQuery` avec données, `MultiSelect`/`Relation`/`Date` round-trip JSON.
- **`errorAlert` SwiftUI** : modificateur testé indirectement via les helpers Resilience, jamais visuellement. Ajouter snapshot testing (`swift-snapshot-testing`) pour les composants UI critiques.

### Limitations connues à résoudre
- **`typeText` flaky sur simulateur iOS 26** : bypass actuel via launch args `--ui-test-data`/`--ui-test-clean`. **Blocage** : impossible de tester E2E les flows demandant vraie saisie utilisateur (édition de titre dans la sheet de création, recherche). Pistes : `UIPasteboard` + long-press + Coller, `app.keys["X"].tap()` sur le clavier software, custom URL scheme pour pré-remplir.
- ~~**`xcframework` métadonnées trackées**~~ ✅ résolu mai 2026 : tout `pinkha.xcframework/` est désormais gitignored, reconstruit via `./build-xcframework.sh`.
- **OAuth Notion — custom URL scheme `pinkha://`** : le flow utilise un scheme custom déclaré dans `Info.plist` (`CFBundleURLSchemes = ["pinkha"]`) comme dernier saut du redirect (proxy → app). C'est exploitable en théorie : iOS ne valide pas l'unicité des custom schemes, une app malveillante installée après pinkha pourrait revendiquer `pinkha://` et intercepter le `code` Notion lors d'un consent. **Mitigation actuelle** : (a) `ASWebAuthenticationSession` ne livre le scheme qu'à l'app qui a démarré la session (pas un universel `openURL`), (b) le `code` Notion est single-use et expire en 10 min, (c) l'attaquant devrait persuader l'utilisateur d'installer son app *avant* de tenter un import. Risque résiduel faible mais réel. **Solution propre** : migrer vers **Universal Links** quand un domaine perso sera dispo : (a) acheter un domaine (ex. `pinkha.app`), (b) servir `https://pinkha.app/.well-known/apple-app-site-association` qui prouve l'association app↔domaine, (c) ajouter l'entitlement `applinks:pinkha.app` dans xcodegen, (d) remplacer `redirectUri` et `callbackScheme` par l'URL HTTPS du domaine. Le scheme `pinkha://` et le bridge `/oauth/callback` du proxy peuvent alors disparaître.
- **`realm-codec/src/reader.rs` à 79.44%** : les 20% restants sont uniquement du code **old-format B-tree inner node** (`count_node_rows` avec `is_inner = true`, `read_cell_btree`) qui n'est probablement jamais exercé en prod — Craft est 100% cluster-tree (SDK 5+), donc ces chemins sont **probablement morts**. Candidat à la suppression plutôt qu'aux tests si une revue confirme qu'aucun fichier `.realm` réel ne déclenche `read_cell_btree`. Bug BackLink **corrigé 2026-06-02** : `cluster_index_for_col` traitait à tort le nibble code 13 (LinkList) comme zero-slot ; corrigé en code 14 (BackLink) conformément au format Realm SDK 5+ et au mapping `ColumnType::from_u8`. Toutes les 3 variantes de string leaf désormais testées (inline-multiply, compact-string `[offsets_ref, blob_ref]`, per-row refs vers wtype=2 nodes).

### Features prioritaires (par valeur perçue)
1. **UI Books** — backend full testé, manque juste les vues SwiftUI. Énorme impact, faisabilité élevée (réutiliser `BlockTextEditor`/`BlockCallbacks` patterns).
2. **Barre de recherche** — `searchLeaves`/`searchInBlocks` FFI testés, faut une UI au-dessus (TextField + List filtrée). Quick win.
3. **iPad / Mac NavigationSplitView** — élargit drastiquement le public, faisabilité moyenne (gestion adaptive layout).
4. **Sync CRDT entre appareils** — gros morceau, à faire après les 3 du dessus. `updated_at` et soft delete déjà en place côté Rust.

### Pour chaque nouvelle feature, exige (règle non négociable)
- 1 test unitaire sur la logique pure (si y'en a)
- 1 test d'intégration sur le flow FFI / VM
- 1 test UI E2E si c'est interactif (avec launch args seeded si saisie nécessaire)

Cette discipline maintient la pyramide vivante sans CI. Le jour où on ajoute CI, ça force aussi PR-by-PR.
