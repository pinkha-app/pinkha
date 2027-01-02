# Phase 2 — l'app sur le vault : conception

> Phase 2 du plan `PINKHA-CLOUD.md` (§ 3, § 7). Issue #438. Écrit le
> 2026-12-16. **Aucun code** : ce document fixe ce que les PR de la phase 2
> construisent, dans quel ordre, et avec quels tests.
>
> Il part du store tel que le laisse la PR #437 (ouverte à cette date) :
> `remove_permanently` devient `move_to_trash` + `remove_empty_dir`, et le
> Compost devient `.trash/`, partagé avec Obsidian.
>
> **Règle de lecture.** Chaque affirmation sur une API Apple cite la page de
> documentation lue le 2026-12-16 (forme JSON de developer.apple.com, pages
> d'archive, forums). Ce qui n'a pas pu être confirmé est marqué
> **⚠️ non confirmé — à vérifier sur l'appareil**. Les sources sont en § 11.

## Sommaire

0. Résumé — les trois réponses
1. Le pont Rust ↔ Swift
2. Ouvrir un vault
3. iCloud : fantômes et changements venus d'ailleurs
4. Conflits
5. La corbeille du système
6. La bascule dans l'app
7. Performance : l'index incrémental
8. Découpage en PR
9. Risques de perte de données
10. Décisions qui restent à Gloire
11. Sources

---

## 0. Résumé — les trois réponses

| Question | Réponse | Statut |
|---|---|---|
| `NSMetadataQuery` voit-il un dossier choisi **hors** du conteneur (le vault Obsidian) ? | **Non, en pratique.** La portée faite pour ça (`NSMetadataQueryAccessibleUbiquitousExternalDocumentsScope`) est documentée, mais rend zéro résultat chez plusieurs développeurs ; le support technique d'Apple a qualifié ce comportement de « non conforme à la doc » (FB9631965). Pour un dossier externe : **un `NSFilePresenter` sur la racine du vault** (seul `presentedSubitemDidChange(at:)` est fiable) **+ une relecture incrémentale à chaque retour au premier plan**. | doc + forums ; ⚠️ à vérifier sur l'appareil |
| `trashItem` sur un élément d'iCloud Drive, sous iOS ? | **Inconnu.** La doc dit seulement « iOS 11+, déplace vers la corbeille », sans discussion. Les forums montrent que les éléments supprimés d'iCloud Drive vivent dans `Mobile Documents/.Trash/` et que l'état « supprimé » est une propriété de l'**enregistrement** du fichier chez le *file provider*. Rien ne dit qu'un appel tiers y mène. Protocole instrumenté en § 5.3. | ⚠️ non confirmé |
| Sur quel fil arrivent les appels du trait étranger ? | **Sur le fil Rust qui fait l'appel**, de façon synchrone : UniFFI appelle un pointeur de fonction C d'une *vtable* Swift. Donc sur le fil principal si Swift a appelé `PinkhaApi` depuis `@MainActor`. L'implémentation Swift est `Sendable`, ne touche jamais au `MainActor`, et les appels longs (ouverture, relecture) passent par `Task.detached`. | source UniFFI 0.32 lue |

**Les mots de ce document**

| Terme | Ce qu'il veut dire ici |
|---|---|
| *file coordination* | le verrou inter-processus de Foundation (`NSFileCoordinator`) que le démon iCloud respecte aussi |
| *file presenter* | un objet inscrit auprès du système pour être prévenu des changements coordonnés d'un fichier ou d'un dossier |
| fantôme (*placeholder*, *dataless file*) | un fichier iCloud connu de l'appareil mais dont les octets ne sont pas encore téléchargés |
| *foreign trait* | un trait Rust implémenté en Swift et appelé par Rust (UniFFI) |
| *security-scoped bookmark* | un jeton persistant qui rouvre l'accès à un dossier choisi par l'utilisateur hors du bac à sable |

---

## 1. Le pont Rust ↔ Swift

### 1.1 Où vit la frontière

```
 use cases ─► ports ─► MarkdownVaultStore ─► VaultFileSystem (port Rust, &str, io::Result)
                                                   │
                                   ForeignFileSystem (adapter Rust, src/ffi/vault_files.rs)
                                                   │  UniFFI : foreign trait `VaultFiles`
                                                   ▼
                                   CoordinatedVaultFiles (Swift, PinkhaCore)
                                                   │
                              NSFileCoordinator + FileManager + security scope
```

**Le port `VaultFileSystem` ne devient pas le trait UniFFI.** Deux raisons :

- UniFFI ne passe pas de références aux méthodes d'un trait étranger :
  « *references in foreign trait methods aren't supported, so all parameters
  must be passed by value* » (manuel UniFFI, *Foreign traits*). Le port prend
  des `&str` et rend des `io::Result` ; le changer ferait fuir UniFFI dans
  `infrastructure/`.
- Le port reste testable sans FFI (`StdFileSystem`, `MemoryFileSystem`), et
  la règle de dépendance du dépôt (`infrastructure` ne connaît pas `ffi`) tient.

Donc : un trait FFI `VaultFiles` (valeurs possédées, erreurs FFI) dans
`src/ffi/`, et un adapter `ForeignFileSystem(Arc<dyn VaultFiles>)` qui
implémente le port. C'est le même découpage que `PinkhaError` FFI ↔
`PinkhaError` cœur.

### 1.2 Le port Rust s'élargit d'abord (PR R1)

Le port actuel fait **un appel par fichier** pour lire, puis un pour la date
(`read` + `modified` dans `first_read`). Sur le disque, ça ne coûte rien
(47 ms pour 2 500 fichiers, § 7). À travers la coordination, chaque appel
coûte ~1 ms (§ 7.2). Le port gagne trois méthodes, **avec une
implémentation par défaut** pour que `StdFileSystem` et `MemoryFileSystem` ne
changent presque pas :

| Méthode | Rôle | Défaut |
|---|---|---|
| `stat(path) -> Option<FileStat>` | `kind`, date, **taille**, état de téléchargement, conflit en attente | `kind` + `modified` |
| `walk(dir) -> Vec<WalkEntry>` | tout l'arbre sous `dir`, avec `stat` de chaque élément, en **un** appel | récursion sur `list` + `stat` |
| `read_many(paths) -> Vec<ReadOutcome>` | lire un lot de fichiers en **un** appel (Swift les coordonne en lot) | boucle sur `read` |

Et deux changements de forme :

- **des octets, pas du texte** : `read` / `write_atomic` passent à `Vec<u8>`
  côté FFI. La réécriture d'une feuille est exacte à l'octet ; un aller-retour
  par `String` Swift laisserait la décision de décodage (BOM, UTF-8 invalide)
  à Foundation. Rust décode avec `String::from_utf8`, comme `read_to_string`
  aujourd'hui. Les images de `_assets/` en ont besoin de toute façon.
- **une écriture conditionnelle** :
  `write_atomic_if(path, bytes, expected: Option<Fingerprint>)` — Swift relit
  l'empreinte **dans le bloc d'écriture coordonnée** et refuse si elle a
  changé. C'est la garde du § 4.3.

```rust
pub struct FileStat {
    pub kind: EntryKind,
    pub modified: Option<SystemTime>,
    pub size: Option<u64>,
    pub download: Download,          // Local | Stale | NotDownloaded | NotUbiquitous
    pub has_conflicts: bool,
}
```

### 1.3 Le trait FFI — forme UDL exacte

Le dépôt déclare son API en UDL (`build.rs` → `generate_scaffolding`) : on
reste en UDL. La forme recommandée par UniFFI 0.32 est le **trait avec
`[WithForeign]`** ; le `callback interface` est « *soft deprecated* » (manuel,
*Callback interfaces*). Version verrouillée : `uniffi 0.32.2` (`Cargo.lock`).

```webidl
enum VaultEntryKind { "File", "Dir" };
enum VaultDownload { "Local", "Stale", "NotDownloaded", "NotUbiquitous" };

dictionary VaultStat {
  VaultEntryKind kind;
  i64? modified_ms;        // ms depuis l'époque Unix
  u64? size;
  VaultDownload download;
  boolean has_conflicts;
};

dictionary VaultWalkEntry {
  string path;             // relatif au vault, séparé par '/', sans '/' initial
  VaultStat stat;
};

dictionary VaultRead {
  string path;
  bytes? contents;         // None : voir `failure`
  VaultIoError? failure;
};

[Error]
interface VaultIoError {
  NotFound(string path);
  AlreadyExists(string path);
  PermissionDenied(string path, string detail);
  NotDownloaded(string path);          // fantôme : téléchargement demandé, rien lu
  Changed(string path);                // empreinte différente (write_atomic_if)
  Unsupported(string detail);          // ex. pas de corbeille
  Cancelled(string detail);            // coordination annulée (app suspendue)
  Other(string detail);
};

[Trait, WithForeign]
interface VaultFiles {
  [Throws=VaultIoError] bytes read(string path);
  [Throws=VaultIoError] sequence<VaultRead> read_many(sequence<string> paths);
  [Throws=VaultIoError] void write_atomic(string path, bytes contents, string? expected_fingerprint);
  [Throws=VaultIoError] void create_dir_all(string path);
  [Throws=VaultIoError] sequence<VaultWalkEntry> list(string dir);
  [Throws=VaultIoError] sequence<VaultWalkEntry> walk(string dir);
  [Throws=VaultIoError] VaultStat? stat(string path);
  [Throws=VaultIoError] void rename(string from, string to);
  [Throws=VaultIoError] string? move_to_trash(string path);
  [Throws=VaultIoError] void remove_empty_dir(string path);
};

interface PinkhaApi {
  constructor(string db_path);
  [Name=open_vault, Throws=PinkhaError]
  constructor(VaultFiles files, string index_path);
  // … méthodes existantes inchangées …
};
```

**Pourquoi `[Error] interface` et pas `[Error] enum`.** Un `enum` d'erreur
UDL est « plat » : les données associées ne traversent pas (manuel,
*Errors in UDL*). Ici Swift **lève** l'erreur et Rust doit retrouver le
chemin : il faut la forme à champs. ⚠️ non confirmé : qu'un `[Error] enum`
plat soit refusé comme erreur d'un trait étranger — la forme à champs évite
la question.

**Ce que Swift voit.** Pour un trait `WithForeign`, le générateur Swift
d'UniFFI 0.32 produit `public protocol VaultFiles: AnyObject, Sendable` et une
classe `VaultFilesImpl` pour les implémentations Rust (`gen_swift/mod.rs`,
`object_names` ; gabarit `Protocol.swift`). L'implémentation Swift s'écrit
donc :

```swift
final class CoordinatedVaultFiles: VaultFiles {   // Sendable exigé par le protocole
    let root: URL                                  // immuable
    let presenter: VaultPresenter                  // § 3.4
    func read(path: String) throws -> Data { … }
    …
}
```

**Côté Rust.** `PinkhaApi::open_vault(files: Arc<dyn VaultFiles>, index_path)`
(les traits `WithForeign` arrivent en `Arc<dyn …>`, manuel *Foreign traits*).
Le trait Rust porte `Send + Sync + Debug`, comme l'exemple du manuel.

### 1.4 Les erreurs

Trois étages, chacun convertit à sa frontière :

```
NSError (Swift)  ──►  VaultIoError (FFI)  ──►  io::Error (port)  ──►  PinkhaError (cœur)  ──►  PinkhaError FFI
```

**Swift → `VaultIoError`** (dans `CoordinatedVaultFiles`, un seul `switch`) :

| `CocoaError.Code` | `VaultIoError` |
|---|---|
| `.fileNoSuchFile`, `.fileReadNoSuchFile` | `NotFound` |
| `.fileWriteFileExists` | `AlreadyExists` |
| `.fileReadNoPermission`, `.fileWriteNoPermission` | `PermissionDenied` |
| `.userCancelled` | `Cancelled` — la coordination est annulée quand le processus est suspendu pendant l'attente (doc `NSFileCoordinator`, « *File Coordinators and iOS* ») |
| `.featureUnsupported` | `Unsupported` |
| `.ubiquitousFileUnavailable` | `NotDownloaded` |
| tout le reste | `Other(error.localizedDescription + domaine + code)` |

**Une erreur que Swift n'a pas déclarée** (une exception Objective-C, un
`throw` d'un autre type) : UniFFI la convertit en
`UnexpectedUniFFICallbackError`, **et panique si aucun
`From<uniffi::UnexpectedUniFFICallbackError>` n'existe pour le type
d'erreur** (manuel, *Foreign traits* et *Rust → Foreign calls*). Ce `From`
vers `VaultIoError::Other` est **obligatoire** dans la PR R5.

**`VaultIoError` → `io::Error`** (dans `ForeignFileSystem`) :

| `VaultIoError` | `io::ErrorKind` |
|---|---|
| `NotFound` | `NotFound` |
| `AlreadyExists` | `AlreadyExists` (le contrat de `rename` en dépend) |
| `PermissionDenied` | `PermissionDenied` |
| `Unsupported` | `Unsupported` (le contrat de `move_to_trash` en dépend, #437) |
| `Cancelled` | `Interrupted` → `is_transient` = vrai, donc retenté |
| `NotDownloaded`, `Changed` | `io::Error::other(VaultCondition::…)` : une erreur **typée** que le store reconnaît par `get_ref().downcast_ref()` |
| `Other` | `Other` |

**Dans le store**, `NotDownloaded` et `Changed` ne sont **pas** des échecs
ordinaires (§ 3, § 4) ; tout le reste remonte en `PinkhaError::Io`, donc en
`Storage` côté FFI (récupérable, bouton « Réessayer »).

### 1.5 Les fils d'exécution

**Fait établi.** Un appel Rust → Swift passe par une *vtable* : une structure
`repr(C)` de pointeurs de fonction que Swift enregistre au démarrage ; Rust
appelle le pointeur, **sur son propre fil**, et attend le retour (manuel,
*Rust → Foreign calls*). Pas de file, pas de saut de fil.

Donc :

| Qui appelle `PinkhaApi` | Où tourne `CoordinatedVaultFiles` |
|---|---|
| une vue `@MainActor` (aujourd'hui : presque tout, par `PinkhaStore`) | le fil principal |
| un `Task.detached` | un fil du *pool* coopératif |
| la relecture déclenchée par le *presenter* (§ 3.4) | le fil du `Task.detached` qui la lance |

**Règles qui en découlent.**

1. **`CoordinatedVaultFiles` est `nonisolated` et sans état mutable.** Le
   protocole généré est `Sendable` ; aucun `DispatchQueue.main.sync`, aucun
   `MainActor.assumeIsolated` : le fil principal peut être précisément celui
   qui attend.
2. **Un `NSFileCoordinator` neuf par opération**, créé sur le fil de l'appel :
   « *Each file coordinator object you create should be used on a single
   thread only* » et « *meant to be used on a per-file-operation basis* » (doc
   `NSFileCoordinator`).
3. **Chaque coordinateur est créé avec `init(filePresenter: vaultPresenter)`.**
   Sinon notre propre *presenter* reçoit les notifications de nos propres
   écritures — « *Receiving such notifications could also deadlock if the file
   presenter's code and its notifications run on the same thread* » (doc
   `init(filePresenter:)`).
4. **Le *presenter* a sa propre `OperationQueue` série**, jamais
   `OperationQueue.main` (doc `presentedItemOperationQueue`).
5. **Un rappel du *presenter* n'appelle jamais Rust de façon synchrone et ne
   coordonne rien.** Il note le chemin dans un ensemble protégé et programme
   une relecture différée (§ 3.4).

**Le scénario d'interblocage que la règle 5 évite.**

```
fil A (principal)                       fil P (file du presenter)
───────────────────                     ─────────────────────────
api.saveLeaf()                          
  └ verrou de l'index (Mutex Rust) ✔    
  └ coordinate(writingItemAt: X)        Obsidian écrit Y → presentedSubitemDidChange(Y)
      attend…                             └ api.reindex([Y])  ← appel synchrone
                                              └ verrou de l'index ✘ (tenu par A)
```

Si l'écriture de A doit attendre que P rende la main (un `relinquish…` en
cours sur la même file), personne ne bouge. La règle 5 coupe la boucle : P ne
prend jamais le verrou de l'index.

6. **Ne jamais imbriquer deux coordinations.** Appeler une méthode de
   coordination depuis le bloc d'une écriture lève une exception, sauf une
   lecture du même fichier (doc `coordinate(writingItemAt:…)`). Un
   déplacement coordonne **les deux chemins en un seul appel**
   (`coordinate(writingItemAt:options:writingItemAt:options:…)`, qui fait « *the
   canonical lock ordering that is required to prevent a potential deadlock* »).
7. **Le fil principal ne doit pas attendre longtemps.** Une lecture
   coordonnée d'un fichier non téléchargé « *blocks (potentially for a long
   time)* » (doc `coordinate(readingItemAt:…)`) : le *watchdog* d'iOS tuerait
   l'app. D'où la règle des fantômes (§ 3.2 : on ne lit **jamais** un fantôme,
   on lève `NotDownloaded`) et d'où le passage de l'ouverture et des relectures
   en `Task.detached`. Les opérations d'édition (une feuille, ~1–2 ms de
   coordination, § 7.2) restent synchrones en phase 2 ; Sentry mesure déjà
   les blocages du fil principal (*app hang*), on lit ce compteur avant
   d'aller plus loin.

### 1.5 bis Tranché dans R5 (issue #452)

- **`#[uniffi::trait_interface]`** sur le trait Rust : en mode UDL, c'est
  cet attribut qui ajoute la méthode cachée `uniffi_foreign_handle` dont le
  code généré a besoin (le manuel ne le dit que pour les macros).
- **Le constructeur prend un troisième argument**, `cache_dir` : la
  décision 4 du § 10 sort le cache des versets du vault, et c'est l'hôte qui
  connaît son dossier `Caches/` (`Caches/Vaults/<clé>/`). Écrire ce cache
  n'échoue jamais une sauvegarde.
- **`list` rend des `VaultWalkEntry`** (chemin relatif au vault + `stat`),
  comme `walk` : un seul type d'entrée côté Swift.
- **Erreurs FFI dédiées** `Conflict(id)` et `NotDownloaded(path)` (au lieu
  de `InvalidOperation` / `Storage` dans R2 et R4) : S4 les reconnaît sans
  lire un texte. `Resilience.swift` les nomme ; `NotDownloaded` est
  récupérable, `Conflict` jamais.
- **Méthodes du vault** exposées dès R5 pour S2–S4 : `refresh_vault`,
  `rebuild_vault_index`, `vault_census` (placeholders comptés comme
  présents), `vault_unavailable_leaves`, `vault_conflicted_leaves`,
  `keep_both_leaf`, `keep_version_copy`, `is_vault`.
- Les méthodes de la base classique refusent sur un vault **avant toute
  écriture** (un instantané ne crée pas son dossier pour rien).

### 1.6 Chaque opération, côté Swift

| Port | Coordination | Opération | Remarque |
|---|---|---|---|
| `read` | lecture, `.withoutChanges` | `Data(contentsOf:)` | refus si `ubiquitousItemDownloadingStatus == .notDownloaded` → `startDownloadingUbiquitousItem` + `NotDownloaded` |
| `read_many` | **une lecture coordonnée par fichier**, accordées par lots de 250 en **un** appel `coordinate(with: [readingIntent…], queue:)` (§ 1.6 ter, #482) | idem, dans l'accesseur, `intent.url`, matérialisation coupée | ×2,2–3,5 dans iCloud Drive face à `prepare` + un `coordinate` par fichier (§ 7.3) |
| `walk`, `list` | **une** lecture coordonnée du dossier | `FileManager.enumerator(at:includingPropertiesForKeys:)` avec date, taille, dossier, téléchargement, conflit | c'est le motif de l'article Apple *Providing access to directories* |
| `stat` | lecture `.withoutChanges` | `resourceValues(forKeys:)` | |
| `write_atomic` | écriture, `.forReplacing` si le fichier existe | fichier existant : écrire dans `url(for: .itemReplacementDirectory, …)` puis `FileManager.replaceItemAt(_:withItemAt:)` ; nouveau fichier : `Data.write(to:options: .atomic)` | `replaceItemAt` « *ensures no data loss occurs* » et met à jour l'**enregistrement** existant ; un « supprimer puis déplacer » crée un autre enregistrement côté iCloud (DTS, forum 818723). Si `expected_fingerprint` est donné : relire et comparer **dans le bloc** (lecture autorisée dans une écriture, doc), sinon `Changed` |
| `create_dir_all` | écriture sur le dossier parent | `createDirectory(withIntermediateDirectories: true)` | |
| `rename` | `coordinate(writingItemAt: from, .forMoving, writingItemAt: to, .forReplacing)` | refus si `to` existe ; `moveItem` ; `item(at:willMoveTo:)` puis `item(at:didMoveTo:)` | `willMoveTo` est « *nonfunctional in iOS* », mais `didMoveTo` « *must balance* » l'autre : on appelle les deux |
| `move_to_trash` | écriture, `.forDeleting` | `FileManager.trashItem(at:resultingItemURL:)` | § 5 |
| `remove_empty_dir` | écriture, `.forDeleting` | **`rmdir(2)`** (Darwin), jamais `removeItem` | `removeItem` supprime un dossier **plein** ; `rmdir` échoue s'il reste un fichier, y compris un fantôme `.X.icloud` caché |

Tous les chemins sont résolus **sous la racine** comme `StdFileSystem::resolve`
le fait (refus de `..` et des chemins absolus), puis **standardisés** et
vérifiés préfixés par la racine : un lien symbolique ne fait pas sortir du
vault.

### 1.6 bis Tranché dans S1 (`CoordinatedVaultFiles`)

- **`stat`, `walk` et `list` coordonnent avec
  `.immediatelyAvailableMetadataOnly`**, pas `.withoutChanges` : « *read an
  item's metadata without triggering a download* » (doc de l'option). Une
  lecture coordonnée ordinaire d'un fantôme attendrait son téléchargement,
  et `stat` part souvent du fil principal (§ 1.5, règle 7). `read` et
  `read_many` gardent `.withoutChanges`, après avoir refusé les fantômes.
- **Un fantôme a deux formes, les deux sont gérées** : l'ancienne
  (`.X.icloud`, *plist* dont `NSURLNameKey` et `NSURLFileSizeKey` sont lus) et
  la moderne (le fichier sous son vrai nom, `ubiquitousItemDownloadingStatus
  == .notDownloaded`). Laquelle iOS 26/27 produit reste la question D3.
  Quand un fichier et son `.X.icloud` coexistent (pendant un
  téléchargement), le fichier l'emporte. `rename`, `move_to_trash` et
  `write_atomic` sur un fantôme lèvent `NotDownloaded` après avoir demandé le
  téléchargement ; un `rename` **vers** un nom occupé par un fantôme lève
  `AlreadyExists`.
- **Un `walk` qui rencontre une erreur s'arrête** (`errorHandler` rend
  `false`) au lieu de sauter l'élément : un `walk` incomplet ferait oublier
  des fichiers à l'index.
- **La racine canonique se calcule par `realpath(3)` du plus proche ancêtre
  existant** : `resolvingSymlinksInPath()` laisse intact un chemin qui
  n'existe pas encore, et `/var/…/vault/Nouvelle.md` ne commençait plus par
  `/private/var/…/vault`.
- **`init(filePresenter:)` ne fait pas taire les rappels de nos propres
  écritures.** Mesuré sur le simulateur iOS 27.2 : un *presenter* de la
  racine passé au coordinateur reçoit quand même `presentedSubitemDidChange`
  pour le fichier écrit **et** pour le temporaire de l'écriture atomique
  (`Note.md.sb-…`), que personne n'a coordonné — ces avis viennent du
  système qui observe le dossier, pas de la coordination. Conséquence pour
  S3 : le *presenter* entend nos écritures ; il ne fait que marquer des
  chemins sales, et la relecture retrouve les octets écrits par Pinkha sans
  rien signaler (R3). Le coordinateur reste créé avec le *presenter* : c'est
  ce qui évite l'interblocage d'un `savePresentedItemChanges` (doc).
- **La portée de sécurité** n'est pas ouverte par `CoordinatedVaultFiles` :
  le propriétaire de la vie du vault (S2) l'ouvre une fois et la referme une
  fois (§ 2.3).

### 1.6 ter Lire un lot : une coordination par fichier, accordées ensemble (#482)

**La question.** Après #481, l'instantané d'un vault dans iCloud Drive passe
l'essentiel de son temps dans `readMany` : une lecture coordonnée par fichier
dans un `prepare`, 2,1–3,0 s pour 2 442 fichiers. Une seule lecture coordonnée
du **dossier**, puis des lectures simples, en prend 33–67 ms. Est-ce correct ?

**Non — c'est écrit en toutes lettres.**

| Source | Ce qu'elle dit |
|---|---|
| `NSFileCoordinator.h` (iPhoneOS 27.3 SDK), commentaire de la section asynchrone | « *A coordinated reader of a directory that is not a file package does not wait for coordinated writers of contained items, or cause such writers to wait.* » |
| doc `coordinate(readingItemAt:…)` | pour un dossier : « *does not wait if write operations are occurring on items inside the directory (but not on the directory itself)* » |
| doc `coordinate(with:queue:byAccessor:)` | « *coordinated access to a directory that is not a file package is not affected by coordinated access to the directory's contents* » — sauf les écritures `.forDeleting`, `.forMoving`, `.forReplacing` **du dossier** |
| forum 802972 (2025) | le demandeur le résume : coordonner un dossier ne prend qu'un verrou « *shallow* » ; la réponse DTS (lue par extrait seulement, page derrière une vérification) rappelle qu'un système de fichiers est une base partagée presque sans verrous |

Un vault n'est pas un *file package* (un dossier qu'iOS présente comme un seul
document, `.pages` par exemple). Donc **lire le dossier sous coordination ne
fait attendre personne** : iCloud qui pose une version téléchargée, ou une app
qui écrit sous coordination, peuvent écrire **pendant** notre lecture du
fichier. Le test d'intégration le montre : la forme « dossier » rend des
fichiers déchirés (§ 7.3).

**`prepare` ne coordonne rien à lui seul.** Le même en-tête :
« *The batchAccessor block you provide does not have exclusive access to the
given items when it is invoked. Instead, you must call coordinated read and
write methods for each individual item.* » Les 2,1–3,0 s mesurées sont
**déjà** celles de `prepare` + un `coordinate(readingItemAt:)` par fichier :
c'était le code d'avant #482. `prepare` ne fait que prévenir les *presenters*
une fois.

**`coordinate(with:queue:byAccessor:)` avec N intentions : une lecture
coordonnée par fichier, en un appel.** Chaque `NSFileAccessIntent.readingIntent`
est « *a specific read or write operation on a single document* » ; l'accesseur
ne tourne que quand **toutes** sont accordées, et Apple le recommande :
« *Wherever possible, invoke `coordinate(with:queue:byAccessor:)` once,
passing in multiple file access intent objects* ». C'est donc exactement la
garantie d'avant, fichier par fichier — et les *presenters* de chaque fichier
reçoivent leur `relinquishPresentedItem(toReader:)`.

**Est-ce que ça passe à l'échelle ?** En coût, linéaire : ~0,35 ms par fichier
dans iCloud Drive, quelle que soit la taille du lot (100, 250 ou 2 442 : même
temps, § 7.3), contre ~0,9–1,2 ms par fichier une à une. Hors iCloud, aucun
gain : 151–165 ms dans les deux formes, pour 2 500 fichiers.

**Les fantômes.** Un lot qui contient un fantôme **attend son téléchargement**
avant d'accorder quoi que ce soit (mesuré : 2,1 s pour un fichier évincé dans
un lot de 11), et sans réseau, le lot entier échouerait. D'où :

1. **le tri avant l'octroi**, comme avant : nom `.X.icloud`, `SF_DATALESS`, ou
   fantôme connu du registre → `NotDownloaded` sans rien coordonner. Fait **lot
   par lot**, juste avant son octroi : un fichier ne peut être évincé sans être
   vu que dans la fenêtre d'un lot ;
2. **un octroi qui échoue** (autre qu'une annulation) relit chaque fichier du
   lot sous sa propre coordination, avec la vérification iCloud de `read` :
   l'échec d'un fichier reste le sien ;
3. **un octroi annulé** (app suspendue : doc `NSFileCoordinator`, « *File
   Coordinators and iOS* ») annule chaque fichier du lot : l'instantané est
   abandonné, le `refresh` réessaie (§ 6.3, R7) ;
4. **dans l'accesseur, la matérialisation est coupée** pour le fil
   (`setiopolicy_np(IOPOL_TYPE_VFS_MATERIALIZE_DATALESS_FILES,
   IOPOL_SCOPE_THREAD, IOPOL_MATERIALIZE_DATALESS_FILES_OFF)`, TN3150) : un
   fichier devenu *dataless* après l'octroi lève `EDEADLK` au lieu de
   télécharger. Mesuré sur le Mac : refus en moins d'une milliseconde,
   `SF_DATALESS` toujours posé après. Le fil retrouve sa politique en sortant
   (c'est un fil de pool).

`.immediatelyAvailableMetadataOnly` ne sert pas ici : l'option accorde sans
attendre le téléchargement, mais « *Attempting to actually read the item's
contents during this coordinated read may give unexpected results or fail* »
(doc de l'option). Elle reste celle de `walk`, `list` et `stat`.

**Pourquoi pas « lecture simple + empreinte + relire ce qui a changé ».**
L'idée : lire sans coordination, comparer l'empreinte, relire sous
coordination les seuls fichiers suspects. Écartée, pour trois raisons :

- **une empreinte ne prouve un fichier entier que comparée à une version
  connue entière** — celle de l'index. Il faudrait la faire passer par le port
  (`read_many(paths, expected)`), et un fichier qui a **changé** n'en a pas :
  il faut le coordonner quand même. Le gain ne vaudrait que pour un vault à
  jour… dont l'instantané, toutes les 6 h, est souvent la première lecture
  complète depuis le lancement ;
- **une lecture coordonnée fait plus qu'attendre** : elle prévient les
  *presenters* du fichier (`relinquishPresentedItem(toReader:)`), et c'est
  elle qu'un *file provider* non répliqué reçoit pour fournir la version
  courante (doc `NSFileProviderExtension.startProvidingItem(at:)` :
  « *The system then passes the error back to the original coordinated read
  or write* »). Un vault choisi peut vivre chez un tel fournisseur ;
- **le test de R7 ne tranche pas** : `a_snapshot_taken_during_writes_is_whole_file_by_file`
  écrit par `write_atomic` (renommage atomique) **sans aucune coordination**.
  Il dit qu'un renommage ne déchire rien — vrai avec ou sans coordination —,
  pas qu'une écriture en place sous coordination ne déchire rien. Le nouveau
  test d'intégration couvre ce second cas.

**Ce que la coordination ne couvre pas, quelle que soit la forme** : une app
qui écrit **sans** coordonner et **en place** (non atomiquement). Personne ne
l'attend ; l'instantané peut alors garder un état intermédiaire de ce fichier,
que l'instantané suivant remplacera. Les écritures de Pinkha, elles, sont
atomiques et passent sous le verrou du store, que l'instantané tient.

---

## 2. Ouvrir un vault

### 2.1 Deux sortes de vault

| Sorte | Où | Comment on y accède | Signaux (§ 3) |
|---|---|---|---|
| **Pinkha** (défaut) | `<conteneur iCloud>/Documents/Library/` — repli local `<bac à sable>/Documents/Library/` | `url(forUbiquityContainerIdentifier: nil)`, hors fil principal | `NSMetadataQuery` + *presenter* + relecture |
| **Choisi** (dont le vault Obsidian) | n'importe quel dossier, typiquement `iCloud Drive/Obsidian/<vault>` | sélecteur + *security-scoped bookmark* | *presenter* + relecture |

**Pourquoi un sous-dossier `Library/` et pas `Documents/` lui-même.** Le
conteneur porte déjà `Documents/Snapshots/` et `Documents/Diagnostics/`
(`LibrarySnapshots`, `LaunchCensus`). À la racine, le store les lirait comme
des étagères. Et surtout : **un instantané rangé dans le vault meurt avec lui**
si le dossier du vault est supprimé (iCloud propage la suppression). Le vault
est donc un **frère** des instantanés, jamais leur parent — la même logique
que le repli local frère de `pinkha.db` (CLAUDE.md). Le nom exact est une
décision de Gloire (§ 10) ; ce document écrit `Library/`. Le chemin du § 5
de `PINKHA-CLOUD.md` (Claude Code) change en conséquence.

Rappel de la doc : `url(forUbiquityContainerIdentifier:)` « *Do not call this
method from your app's main thread* » et rend `nil` si iCloud est
indisponible ; pour savoir vite si iCloud est là, lire
`ubiquityIdentityToken`, qui est « *relatively fast* » (doc
`ubiquityIdentityToken`). Le code actuel de `LibrarySnapshots` le sait déjà
(il rend `nil` au premier lancement, puis réessaie).

### 2.2 Le sélecteur de dossier

**Retenu : `.fileImporter(isPresented:allowedContentTypes: [.folder],
allowsMultipleSelection: false)`**, avec
`.fileDialogDefaultDirectory(_:)` (iOS 17+) pour ouvrir près d'iCloud Drive.

| Option | Pour | Contre |
|---|---|---|
| `.fileImporter` (SwiftUI, iOS 14+) | dans le style du reste de l'app (SwiftUI pur) ; rend des URL *security-scoped* (doc) | rien de bloquant |
| `UIDocumentPickerViewController(forOpeningContentTypes: [.folder], asCopy: false)` (iOS 14+) | `directoryURL` ; c'est l'exemple exact de l'article Apple | un `UIViewControllerRepresentable` de plus |

Les deux rendent une URL *security-scoped* sur le dossier, qui donne accès
« *recursively … to the directory and all of its contents, which includes
accessing any new items you add to the directory in the future* » (article
*Providing access to directories*). **`asCopy: false` impérativement** : une
copie ne serait pas le vault d'Obsidian.

### 2.3 Le *bookmark*

**Créer** (juste après le choix, pendant l'accès) :

```swift
guard url.startAccessingSecurityScopedResource() else { throw … }
let data = try url.bookmarkData(options: .minimalBookmark,
                                includingResourceValuesForKeys: nil, relativeTo: nil)
```

`.minimalBookmark` est ce que montre l'article Apple pour iOS.
`withSecurityScope` est **macOS seulement** (sa page ne liste que macOS 10.7) —
la vue d'ensemble de `UIDocumentPickerViewController` dit de le passer, ce qui
contredit la page de l'option : on suit la page de l'option.
⚠️ non confirmé : qu'un `.minimalBookmark` résolu sur iOS redonne l'accès en
écriture après relance — c'est l'étape D2 du § 8.

**Persister.** `Application Support/Pinkha/Vaults/vaults.json` :

```json
[{ "key": "5f0c…", "kind": "picked", "display_name": "Obsidian ▸ Notes",
   "bookmark": "<base64>", "created": "2026-12-16T10:00:00Z" }]
```

Hors du vault (on n'écrit rien dans le vault pour l'ouvrir, VAULT-FORMAT
§ 1.3), hors de `UserDefaults` (une donnée de plusieurs centaines d'octets par
vault, qu'on veut sauvegarder avec l'app).

**Résoudre** à chaque lancement, hors fil principal :

```swift
var stale = false
let url = try URL(resolvingBookmarkData: data, bookmarkDataIsStale: &stale)
guard url.startAccessingSecurityScopedResource() else { → état « inaccessible » }
if stale { data = try url.bookmarkData(options: .minimalBookmark, …); persister }
```

La doc de l'initialiseur : si `bookmarkDataIsStale` vaut vrai, « *Your app
should create a new bookmark using the returned URL and use it in place of any
stored copies* ». L'exemple de l'article Apple, lui, s'arrête sur un bookmark
périmé (`guard !isStale`) : on suit la page de l'initialiseur, qui donne
l'URL et dit quoi en faire.

**Durée de l'accès.** `startAccessingSecurityScopedResource()` **une fois** à
l'ouverture du vault, `stopAccessingSecurityScopedResource()` **une fois** à sa
fermeture (changement de vault, sortie du mode vault). La doc exige l'équilibre
des appels et prévient qu'un accès jamais rendu « *leaks kernel resources* »
(doc `startAccessingSecurityScopedResource()`). Les URL obtenues en énumérant
le dossier sont elles aussi *security-scoped* (article Apple) ; on n'appelle
pas `start…` par fichier : l'accès au dossier couvre son contenu.

**Quand ça échoue** (dossier supprimé, accès retiré dans *Réglages ›
Confidentialité › Fichiers et dossiers* — l'article Apple dit que l'utilisateur
peut le révoquer « *at any time* ») :

- **jamais** de repli silencieux sur un autre vault, **jamais** de vault vide
  créé à la place ;
- l'app affiche « Pinkha n'a plus accès au dossier *Obsidian ▸ Notes* » avec
  deux actions : **Rechoisir le dossier**, **Revenir à la bibliothèque
  classique** ;
- le relevé du lancement enregistre un verdict `vaultUnreachable` (§ 6.4),
  distinct de `libraryVanished`.

### 2.4 Le vault par défaut et son repli

1. `ubiquityIdentityToken != nil` → conteneur → `Documents/Library/`.
2. Sinon → `<bac à sable>/Documents/Library/`, visible dans Fichiers (« Sur mon
   iPhone › Pinkha ») grâce à `UIFileSharingEnabled`. **Choix assumé** : le
   vault est *fait* pour être visible ; c'est l'inverse de la décision qui a
   sorti `pinkha.db` de `Documents/` (CLAUDE.md, `DatabaseLocation`), parce
   qu'ici les fichiers **sont** l'interface.
3. **Aucun déplacement automatique** de l'un à l'autre quand iCloud apparaît
   ou disparaît. Un geste explicite « Déplacer vers iCloud » viendra plus tard ;
   déplacer des milliers de fichiers sans le dire est exactement le genre
   d'opération qu'on ne fait pas en silence.
4. **Changement de compte iCloud** (`ubiquityIdentityToken` différent du
   jeton gardé ; la doc décrit la notification `NSUbiquityIdentityDidChange`) :
   fermer le vault, dire pourquoi, ne rien réindexer.

### 2.5 L'index SQLite, par vault

```
Application Support/Pinkha/
├── pinkha.db                   la bibliothèque classique — intouchée (§ 6)
├── Snapshots/                  repli local des instantanés classiques
└── Vaults/
    ├── vaults.json             les bookmarks (§ 2.3)
    └── <clé>/index.db          un index par vault
```

- **Hors du vault** : un SQLite synchronisé par iCloud se corrompt
  (VAULT-FORMAT § 20.2).
- **La clé** est un UUID tiré **au moment du choix** et gardé dans
  `vaults.json` — pas un hachage du chemin (le chemin change si l'utilisateur
  renomme le dossier ; le bookmark, lui, le suit), pas un fichier écrit dans le
  vault (ouvrir n'écrit rien).
- Rechoisir le même dossier donne une nouvelle clé : l'index se reconstruit
  (≈1 s, § 7). Simple et sans piège.
- L'index est jetable : le supprimer coûte une reconstruction. Deux tables ne
  se reconstruisent pas (`block_ids`, `entries`, VAULT-FORMAT § 20.2) ; leur
  perte est ce que le format permet déjà.

### 2.6 Tranché dans S2 (ouvrir un vault)

- **Deux *bookmarks* par dossier choisi.** `vaults.json` garde le
  `.minimalBookmark` de l'article Apple (`bookmark`) **et** un *bookmark* sans
  option (`full_bookmark`). À l'ouverture, le minimal est essayé d'abord, le
  complet ensuite ; le journal (`Logger`, sous-système `com.gloiiire.pinkha`,
  catégorie `vault`) dit lequel a ouvert le vault et s'il était périmé. Le
  simulateur ne dit rien de l'accès après relance (son bac à sable n'exige
  aucune portée) : c'est D2 qui tranchera, et l'on retirera alors celui qui
  ne sert pas. Coût : quelques centaines d'octets par vault.
- **Un *bookmark* périmé est refait tout de suite** (les deux), pendant
  l'accès, avec l'URL résolue — la page de l'initialiseur, pas l'exemple de
  l'article qui s'arrête.
- **Le vault Pinkha choisit son lieu une fois** : `kind` vaut `pinkha_cloud`
  ou `pinkha_local` (en plus de `picked`), fixé au choix selon
  `ubiquityIdentityToken`. Un vault `pinkha_cloud` sans iCloud est
  **inaccessible** (`iCloudUnavailable`), jamais rouvert en local à la place :
  ce serait un vault vide qui se fait passer pour le vrai (§ 2.4, point 3).
- **Un échec n'est jamais un vault vide** : clé inconnue, *bookmark* qui ne se
  résout plus, accès refusé, dossier disparu (jamais recréé), iCloud absent,
  index illisible — tous mènent à l'écran « accès perdu », qui recouvre les
  onglets. Pour un dossier choisi : « Rechoisir le dossier » (nouvelle clé,
  § 2.5) ; pour le vault Pinkha : « Réessayer ». Et toujours « Revenir à la
  bibliothèque classique ».
- **Non fait : le changement de compte iCloud** (§ 2.4, point 4). Comparer
  `ubiquityIdentityToken` demande d'archiver un jeton opaque dont rien ne
  garantit que l'archive soit stable ; un faux positif enfermerait
  l'utilisateur hors de son vault. Le relevé du lancement (`libraryVanished`,
  par vault) en voit l'effet. À reprendre si D7/D8 montrent un besoin.
- **La bascule** : `PinkhaStore.connect(backend:)` / `disconnect()` ;
  l'ouverture d'un vault tourne en `Task.detached` et s'abandonne si
  l'utilisateur a rebasculé entre-temps. `connectionID` re-crée l'arbre des
  onglets, et `TabManager.switchLibrary(scope:)` donne à chaque bibliothèque
  ses propres onglets et « récents » persistés : les ids de l'une n'ont aucun
  sens dans l'autre.
- **En mode vault**, l'interface masque « Sauvegarde » et « Importer depuis… »
  (la bulle de création), l'instantané classique au passage en arrière-plan
  ne tourne pas (donc sa rotation non plus, § 6.3), et l'alerte « bibliothèque
  vide » ne propose pas d'instantané classique.
- **Le relevé du lancement** (verdict calculé par Rust depuis S3, § 3.6) compare chaque vault à lui-même (une clé de
  trousseau par vault), sans mesure de disque ; un vault inaccessible donne
  `vaultUnreachable` **sans** remplacer le relevé précédent, pour que le
  lancement réussi suivant se compare à la dernière fois où l'on a vu le
  vault.

---

## 3. iCloud : fantômes et changements venus d'ailleurs

### 3.1 Ce qu'iOS fait d'un fichier iCloud

- Sur iOS, un fichier nouveau dans iCloud n'est pas téléchargé tout seul :
  l'appareil reçoit d'abord ses **métadonnées** ; l'app doit le télécharger
  « *explicitly or implicitly* » — implicitement en le lisant par
  `NSFileCoordinator`, explicitement par `startDownloadingUbiquitousItem`
  (*Designing for Documents in iCloud*, archive).
- « *After you explicitly download such an item, the system automatically
  downloads changes when it can* » (même page).
- L'état se lit sur l'URL : `ubiquitousItemDownloadingStatus` ∈ `current`
  (« *the most up-to-date version known to the device* »), `downloaded`
  (« *exists, but it is stale* »), `notDownloaded` (« *Use
  startDownloadingUbiquitousItem(at:) to download it* »).
- Lire un fantôme par coordination **bloque** jusqu'au téléchargement, ou
  échoue (doc `coordinate(readingItemAt:…)`).

**⚠️ non confirmé — la forme d'un fantôme dans une énumération.** Les forums
et un article de référence décrivent un fichier `a.txt` non téléchargé comme un
fichier **caché** `.a.txt.icloud` (une *property list*) dans
`contentsOfDirectory`. C'est établi pour les anciennes versions et pour le
conteneur de l'app ; pour iOS 26/27, et pour un dossier **externe** comme
celui d'Obsidian, rien de récent ne le confirme. Étape D3 du § 8.

**Ce qu'on sait depuis #481** (§ 3.7) : Apple décrit des fichiers
**_dataless_** dans iCloud Drive sur iOS depuis 16.4 au moins — le fichier
sous son vrai nom, sa taille gardée, le drapeau `SF_DATALESS` dans
`st_flags` (notes de version d'iOS 16.4 ; TN3150). Sur le Mac (macOS 27),
`brctl evict` donne exactement cela, et aucun `.X.icloud`. Pinkha reconnaît
les deux formes ; laquelle l'iPhone montre reste à voir (D3, D6).

**Conséquence immédiate pour le store actuel.** Il ignore tout nom qui commence
par `.` et laisse hors de l'index un fichier illisible (`first_read` :
`let Ok(text) = self.fs.read(path) else { return Ok(None) }`). Sur un iPhone
où la moitié du vault est en fantômes, **la moitié de la Library
disparaîtrait** — sans perte sur disque, mais avec l'effet d'une perte. D'où
le § 3.2.

### 3.2 Les fantômes dans le store (PR R2)

**Invariant : un fantôme n'est pas une suppression.**

- **Swift normalise** : `walk` rend `.Note.md.icloud` sous le nom `Note.md`
  avec `download = NotDownloaded` (et le nom réel lu dans la *plist* si elle le
  porte ; sinon le nom déduit). Rust ne voit jamais le suffixe.
- **`read` d'un fantôme** : Swift appelle `startDownloadingUbiquitousItem` et
  lève `NotDownloaded` **sans lire** (pas d'attente sur le fil appelant).
- **À la relecture**, un fantôme :
  - dont l'index a un enregistrement à ce chemin → l'enregistrement **reste**
    (titre, icône, dates, liens d'avant), marqué `available = false` ;
  - inconnu → un enregistrement **provisoire** : titre = nom du fichier, `id`
    provisoire (VAULT-FORMAT § 5.2), `available = false`.
- **L'UI** grise la feuille et affiche un nuage ; l'ouvrir lance le
  téléchargement et attend le signal du § 3.4 (avec un indicateur), jamais une
  lecture bloquante.
- **Écrire sur un fantôme est refusé** (`write_atomic_if` lève
  `NotDownloaded`) : écrire un fichier neuf à la place d'un fichier non
  téléchargé fabriquerait un conflit, ou pire, une nouvelle version qui
  gagne.
- **Télécharger d'avance** : pour le vault Pinkha, à l'ouverture,
  `startDownloadingUbiquitousItem` sur tous les `.md`, `.base`,
  `.pinkha.yaml`. Le guide Apple le suggère quand « *the number of files is
  small and each file is itself relatively small* » ; 2 500 feuilles font
  ~6 Mo de texte (§ 7). Les images de `_assets/` : à l'affichage seulement.

**Tranché dans R2** (issue #444) — là où ce paragraphe se taisait :

- l'enregistrement gardé est celui **du même chemin** ; un fantôme apparu à un
  autre chemin (déplacé ailleurs pendant qu'il était fantôme) prend un
  enregistrement provisoire, et son `id` revient à la lecture ;
- un `.pinkha.yaml` fantôme : l'étagère garde son enregistrement (id, nom,
  icône). Un `.base` fantôme : le livre connu reste un livre (ses lignes
  restent listées, sans valeurs de colonnes) ; un dossier jamais vu se lit
  comme une étagère jusqu'au téléchargement ;
- **renommer une feuille dont un rétrolien est un fantôme est refusé**
  (`NotDownloaded`) : la réécriture des liens lit chaque source avant le
  déplacement, et l'on ne laisse pas un lien cassé derrière soi ;
- un renommage de colonne interrompu attend ses lignes fantômes :
  `renamed_from` reste dans le `.base` tant qu'une ligne n'a pas été renommée ;
- toute lecture d'un fantôme demande son téléchargement — une réindexation
  les demande donc tous ;
- l'erreur est `PinkhaError::NotDownloaded { path }` côté cœur, et `Storage`
  côté FFI (récupérable : le même appel marche une fois le fichier arrivé),
  sans nouvelle variante FFI pour l'instant ;
- `MarkdownVaultStore::unavailable_leaves()` donne les feuilles à griser.

### 3.3 `NSMetadataQuery` : pour le conteneur seulement

| Portée | Ce que dit la doc | Ce qui se passe |
|---|---|---|
| `NSMetadataQueryUbiquitousDocumentsScope` | « *all files in the Documents directories of the app's iCloud container* » | la voie normale pour **notre** vault (guide d'archive, *Searching for Documents in iCloud*) |
| `NSMetadataQueryAccessibleUbiquitousExternalDocumentsScope` | « *documents outside the app's container … that the user previously opened using a document picker* », URL *security-scoped* | **ne rend rien** pour des fichiers ou dossiers importés : forum 689468 (2021 → juillet 2024, iOS 17.5.1), DTS a fait ouvrir **FB9631965** ; forum 709721 (2022), aucune réponse |

Pour le vault Pinkha, la requête apporte ce qu'aucun autre signal ne donne
aussi bien : **la liste des fantômes par leur vrai nom**, leur état de
téléchargement, et les retraits (`NSMetadataQueryUpdateRemovedItemsKey` — DTS
la cite comme le moyen de voir une suppression, forum 818723).

Réglages, d'après la doc et le guide : prédicat obligatoire
(`NSMetadataItemFSNameKey == "*"`), `operationQueue` sur une file à nous (pas
le fil principal), `disableUpdates()` pendant le traitement d'un lot puis
`enableUpdates()`, lots de 1 s par défaut (`notificationBatchingInterval`).
`url(forUbiquityContainerIdentifier:)` doit avoir été appelé une fois avant
(doc de cette méthode).

**Pour un dossier externe : pas de requête.** On ne s'appuie pas sur une
portée que DTS dit cassée. ⚠️ Étape D4 du § 8 : la retester sur iOS 26/27 ;
si elle marche, elle s'ajoute, elle ne remplace rien.

### 3.4 Les trois signaux, et ce qu'ils déclenchent

| Signal | Vault Pinkha | Vault choisi | Fiabilité |
|---|---|---|---|
| **A. `NSFilePresenter` sur la racine** | oui | oui | seulement les changements **coordonnés** : « *Your presenter objects are not notified about changes made directly using low-level read and write calls* » (doc `NSFilePresenter`). Le démon iCloud coordonne (guide d'archive *iCloud File Management*). Obsidian ⚠️ non confirmé. Seul `presentedSubitemDidChange(at:)` est fiable ; `…DidAppear` ne vient pas (forum 689468, citant des bugs anciens) |
| **B. `NSMetadataQuery`** | oui | non (§ 3.3) | bonne pour les fantômes et les retraits |
| **C. Relecture incrémentale** (§ 7) | oui | oui | **le filet** : à l'ouverture, à chaque `scenePhase == .active`, et 2 s après une rafale de A ou B. Elle voit tout, y compris ce qui a changé app fermée |

**Ce que fait chaque signal** : il ne fait **que** remplir un ensemble de
chemins sales (protégé par un verrou) et réarmer un minuteur. Au bout de
500 ms sans nouveau signal, un `Task.detached` appelle
`api.refreshVault(paths:)`. Rust :

1. `stat` de chaque chemin (ou `walk` du dossier quand c'est un dossier) ;
2. compare date + taille + état à la table `files` de l'index (§ 7.1) ;
3. relit ce qui a changé (`read_many`), réindexe, met à jour les liens ;
4. rend la liste des ids touchés.

Swift recharge alors `PinkhaStore.load()` et prévient les `LeafViewModel`
ouverts dont l'id est touché (§ 4.3).

**Le cycle de vie du *presenter*** (doc `NSFilePresenter` et
`NSFileCoordinator`, « *File Presenters and iOS* ») : un *presenter* actif
quand l'app passe en arrière-plan peut provoquer un interblocage chez un autre
processus, et l'app « *may be terminated by the system* ». Donc
`removeFilePresenter` à `.background`, `addFilePresenter` à `.active` — puis
**une relecture C**, puisque tout ce qui s'est passé entre-temps n'a pas été
notifié.

**Ses méthodes** — toutes rapides, aucune ne coordonne, aucune n'appelle Rust :

| Méthode | Action |
|---|---|
| `presentedItemURL` | la racine du vault |
| `presentedItemOperationQueue` | une `OperationQueue` série, `maxConcurrentOperationCount = 1` |
| `presentedSubitemDidChange(at:)` | marquer le chemin sale |
| `presentedSubitem(at:didMoveTo:)` | marquer les deux chemins sales |
| `accommodatePresentedSubitemDeletion(at:completionHandler:)` | marquer sale, **appeler `completionHandler(nil)` tout de suite** — « *failure to execute the block could stall threads in your application or in other processes* » |
| `presentedSubitem(at:didGain:)` | marquer sale + « conflit possible » (§ 4) |
| `relinquishPresentedItem(toWriter:)` | appeler `writer(nil)` tout de suite — même avertissement |

### 3.5 Le fichier ouvert qui change sous les doigts

Une feuille ouverte dans `LeafView` et modifiée ailleurs (Obsidian sur le Mac,
iCloud qui apporte la version de l'iPad) :

- **aucune frappe en attente** (pas de rafale non vidée) → le VM se recharge,
  le curseur reste sur le même bloc si son id survit ;
- **une rafale en cours** → on ne recharge pas sous l'utilisateur ; la
  sauvegarde suivante passe par la garde d'empreinte (§ 4.3) et tombe sur le
  choix de conflit.

### 3.6 Tranché dans S3 (les signaux)

- **`VaultWatcher`** possède les trois signaux d'un vault ouvert ; il naît
  dans `VaultOpener` **avant** `CoordinatedVaultFiles`, dont chaque
  coordinateur reçoit son *presenter*.
- **Anti-rebond** : `VaultChangeQueue`, un ensemble de chemins sales sous
  verrou ; 500 ms sans signal → un lot. Le vault lui-même (ou
  `presentedItemDidChange`, un déplacement ou une suppression de la racine)
  vaut « tout relire ». `PinkhaStore.refreshVault` n'en lance **qu'un à la
  fois**, hors du fil principal ; un lot arrivé pendant ce temps attend,
  fusionné aux autres (« tout » l'emporte).
- **Le *presenter*** marque aussi `presentedSubitemDidAppear` (s'il vient, il
  ne coûte rien) et `presentedSubitem(at:didResolve:)`. Rappel de S1 : il
  entend nos propres écritures ; la relecture les retrouve identiques et ne
  rend aucun id (test `ourOwnWritesAreNotNews`).
- **`NSMetadataQuery`** seulement pour `pinkha_cloud`, sur sa propre file
  série, et filtrée sur la racine du vault : la portée couvre tout
  `Documents/`, donc aussi `Snapshots/` et `Diagnostics/`.
- **Télécharger d'avance** (§ 3.2) : pour `pinkha_cloud`, à l'ouverture,
  **avant** le premier passage, une énumération demande chaque `.md`,
  `.base`, `.pinkha.yaml` non téléchargé. Les arrivées passent par les
  signaux.
- **Cycle de vie** : retrait du *presenter* (et arrêt de la requête) à
  `.background`, retour à `.active` **suivi d'une relecture complète** —
  seulement s'il avait été retiré, pour ne pas relire deux fois au
  démarrage.
- **Éditeur ouvert** : `TabManager.vaultFilesChanged(leafIds:)` →
  `LeafViewModel.reloadAfterExternalChange()`. Sans rafale en cours, la
  feuille se recharge et l'historique d'annulation est vidé (il décrivait
  l'ancien texte) ; avec une rafale, rien — la sauvegarde rencontre la
  garde (S4). Une feuille fantôme ouverte affiche l'erreur « encore dans
  iCloud » et se recharge seule quand le fichier arrive.
- **Feuilles fantômes** : rangée à 50 % d'opacité avec l'icône
  `icloud.and.arrow.down`, d'après `vault_unavailable_leaves()` lu à chaque
  `load()`.
- **Le relevé du lancement passe par Rust** : R7 a livré
  `vault_launch_record` et `evaluate_vault_launch` en parallèle de S2 ;
  `LaunchCensus.recordVault` les emploie désormais (règle Rust-first), Swift
  ne garde que le relevé précédent dans le trousseau.
- **D4 non câblé** : `NSMetadataQueryAccessibleUbiquitousExternalDocumentsScope`
  n'est pas employé ; s'il marche sur l'iPhone, il s'ajoutera.

### 3.7 Les clés iCloud d'un vault dans iCloud — mesuré (#481)

**Le problème.** #480 a cessé de demander les clés iCloud pour un vault hors
d'iCloud. Un vault **dans** iCloud — le vault Pinkha
(`<conteneur>/Documents/Library/`), ou un dossier choisi dans iCloud Drive
comme `Obsidian/<vault>` — les demandait encore pour chaque entrée de chaque
`walk` :

- `isUbiquitousItem` ;
- `ubiquitousItemDownloadingStatus` ;
- `ubiquitousItemHasUnresolvedConflicts`.

#### Ce que disent la doc et les forums

| Question | Réponse | Source |
|---|---|---|
| `enumerator(at:includingPropertiesForKeys:)` lit-il ces clés en lot ? | la doc dit seulement que les valeurs sont « *pre-fetched* » et « *cached in the corresponding NSURL objects* » ; rien sur les clés iCloud. **Mesuré : non** (tableau ci-dessous) | doc `enumerator(at:…)` ; Quinn « The Eskimo! », Swift Forums 13842 (2025) : lire les attributs pendant l'énumération passe par `getattrlistbulk` |
| `contentsOfDirectory(at:includingPropertiesForKeys:)` ? | même texte. **Mesuré : non** | doc `contentsOfDirectory(at:…)` |
| Le cache d'une URL | « *first checks if the URL instance already caches…* » ; sur le fil principal, le cache se vide au tour suivant de la boucle ; ailleurs, rien ne dit qu'il se vide (en-tête `NSURL.h`) | doc `resourceValues(forKeys:)`, `removeAllCachedResourceValues()` |
| `NSMetadataQuery` | les clés `NSMetadataUbiquitousItemDownloadingStatusKey` et `…HasUnresolvedConflictsKey` existent par résultat ; **rien ne dit** que les lire évite un aller-retour, ni qu'un prédicat sur les conflits marche. Et la requête est arrêtée en arrière-plan (§ 3.4), là où tourne l'instantané | doc `NSMetadataItem`, `results`, `resultCount` ; guide d'archive *iCloud File Management* |
| Un dossier externe | pas de requête : FB9631965, aucun correctif signalé ; en 2025 un *external container* ne voit encore que ses enfants directs | forum 689468 ; forum 783958 (extrait) |
| La forme d'un fantôme sur iOS | **fichier *dataless*** (drapeau APFS `SF_DATALESS`) dans iCloud Drive sur iOS depuis 16.4 au moins ; « *Remove Download* » dans Fichiers en crée un. Les `.X.icloud` : aucune source Apple récente ne dit qu'ils ont disparu des conteneurs d'app, et des tiers se contredisent | notes de version d'iOS 16.4 (105009536) ; TN3150 ; `sys/stat.h` d'iPhoneOS27.3 (`SF_DATALESS 0x40000000`) |
| `stat`/`lstat` d'un fichier *dataless* le télécharge-t-il ? | TN3150 le teste par `stat` et `st_flags` ; il ne prévient que pour les **dossiers** intermédiaires *dataless* | TN3150 |
| `presentedSubitem(at:didGain:)` est-il fiable ? | doc : appelé aussi pour un sous-dossier ; mais plusieurs témoignages disent que seul `presentedSubitemDidChange(at:)` vient à coup sûr | doc ; forum 689468 ; TN2336 |
| Une API en lot côté *File Provider* | aucune pour une app qui n'est pas le fournisseur | doc `NSFileProviderManager` |

Mesure tierce concordante : DigUp (PR 107, octobre 2026, macOS 27) a retiré
les mêmes clés pour la même raison, « *about 1.2 ms per entry against
0.02 ms* », et lit `SF_DATALESS` dans son `lstat` à la place.

#### Ce qu'on a mesuré (Mac)

MacBook Pro M3 Max, macOS 27.3 bêta, le 2026-12-16. Dossier jetable
`iCloud Drive/pinkha-perf-<horodatage>/` : 25 dossiers × 100 `.md` + un
README, soit **2 526 entrées**. Charge de l'hôte 60–370 (d'autres sessions
compilaient) : ce sont des fourchettes, pas des points. Trois passages par
ligne.

| Ce que demande la boucle de `walk` | Temps |
|---|---|
| clés locales seulement | **14–16 ms** |
| les trois clés, annoncées à l'énumérateur | 3,2–3,5 s |
| les trois clés, non annoncées | 2,7–8,9 s |
| `isUbiquitousItem` seule | 0,36–0,63 s |
| `ubiquitousItemDownloadingStatus` seule | 2,6–7,1 s |
| `ubiquitousItemHasUnresolvedConflicts` seule | 2,7–4,5 s |
| `contentsOfDirectory(at:includingPropertiesForKeys:)` récursif, les trois | 2,8–4,4 s |
| clés locales + `lstat` (`SF_DATALESS`) de chaque fichier | **24–30 ms** |

**Conclusions.**

1. Les annoncer à l'énumérateur ne change rien : c'est **un aller-retour par
   URL**, ~1–3 ms, quel que soit le chemin d'appel.
2. Les deux clés coûteuses le sont autant seules qu'ensemble : un appel de
   `resourceValues` = un aller-retour. Ne demander que les conflits ne fait
   rien gagner.
3. Après `brctl evict` de 41 puis 58 fichiers : **le drapeau `SF_DATALESS` et
   `notDownloaded` coïncident fichier pour fichier**, sous le vrai nom, taille
   gardée, et aucun `.X.icloud`. Le test coûte ~4 µs par fichier.

#### Ce qui a changé

Un vault dans iCloud ne demande plus les clés que là où la réponse a pu
changer. `CoordinatedVaultFiles` garde un **registre** (`ICloudStatusLedger`) :
pour chaque fichier, la dernière réponse d'iCloud et la date et la taille
pour lesquelles elle a été donnée.

| Le fichier, dans un `walk` | Ce qui est demandé |
|---|---|
| `.X.icloud` | rien : un fantôme par son nom (inchangé) |
| *dataless* (`lstat`, `SF_DATALESS`) | les clés : c'est peut-être un fantôme |
| même date et même taille que la dernière réponse, qui n'était pas un fantôme | **rien** : la réponse retenue, conflits compris |
| autre (nouveau, modifié, ancien fantôme) | les clés, puis retenues |
| un dossier | rien : ni octets à télécharger, ni versions |

- `stat(path)` demande **toujours** et met le registre à jour : c'est par là
  qu'un signal apprend la vérité (`refresh_vault(paths)` fait un `stat` par
  chemin).
- `readMany` ne demande que pour un fichier *dataless* ou que le registre
  connaît comme fantôme. `read` et `writeAtomic` (un fichier) demandent
  toujours : écrire sur un fantôme fabriquerait un conflit (§ 3.2).
- `downloadAhead` choisit ses fichiers par le nom et par `SF_DATALESS`, sans
  aller-retour.
- Le registre vit en mémoire, par vault ouvert : **le premier `walk` après
  le lancement demande tout**, comme avant. Les suivants — le `refresh` du
  retour au premier plan, celui de l'instantané en arrière-plan — ne
  demandent presque rien.

**Ce qu'un `walk` ne peut plus voir**, et qui le rattrape :

| Cas | Qui le voit |
|---|---|
| une version en conflit arrive, le fichier garde sa date (la version locale a gagné), app au premier plan | `presentedSubitem(at:didGain:)` → `stat` |
| la même chose, app en arrière-plan ou suspendue | ouvrir la feuille (`recheckVaultLeaf`, un `stat`) ; sinon le **balayage** |
| un conflit résolu ailleurs | `didResolve` ; sinon le balayage |
| une éviction | `SF_DATALESS` : le `walk` suivant demande |

**Le balayage** (`sweepConflicts`) redemande les clés de chaque fichier
retenu, hors du fil principal, et envoie les chemins dont la réponse a
changé au prochain `refresh`. Il part au retour au premier plan, **au plus
une fois toutes les 10 minutes**, et s'arrête au passage en arrière-plan
(un balayage interrompu sera repris au retour suivant). Le premier n'est
dû que 10 minutes après l'ouverture : le premier `walk` venait de tout
demander. Il ne concurrence donc ni l'instantané ni le `refresh` du retour.

**Pourquoi pas la `NSMetadataQuery`** : elle ne vaut que pour le conteneur
(FB9631965) ; elle est arrêtée en arrière-plan, là où tourne l'instantané ;
et rien de documenté ne dit que lire ses attributs évite l'aller-retour. Le
registre sert les deux sortes de vault. Si D6 montre que le premier `walk`
reste trop lent sur l'iPhone, l'étape suivante est de remplir le registre
depuis ses résultats pour le vault Pinkha.

**⚠️ non confirmé sur l'iPhone** : que le drapeau `SF_DATALESS` y marque
chaque fantôme. Le Mac le montre, TN3150 et les notes d'iOS 16.4 le
décrivent pour iOS, mais aucun appareil ne l'a montré ici. Le premier `walk`
le vérifie de lui-même : il demande tout, compare au drapeau et écrit le
compte des désaccords dans le journal (`iCloud walk: … disagreements`).
Étape D6 du § 8.3. Si un fantôme n'était pas marqué, le registre le
retiendrait tout de même comme fantôme (un fantôme n'est jamais réutilisé),
et un fichier évincé plus tard sans le drapeau resterait indexé tel quel :
l'ouvrir passe par `read`, qui demande à iCloud.

---

## 4. Conflits

### 4.1 Comment iCloud fabrique un conflit

Deux appareils écrivent le même fichier hors ligne. iCloud choisit une version
**courante** — la plus récemment modifiée — et marque les autres comme
versions **en conflit** (guide d'archive *iCloud File Management*, « *Handling
File-Version Conflicts* »). La version courante est « *the same across all
devices* » (guide *Resolving Document Version Conflicts*). Rien n'est perdu
tant que les versions en conflit ne sont pas résolues — et elles consomment le
quota iCloud tant qu'elles restent (doc `isResolved`).

### 4.2 Les voir

- **Détection** : `walk` et `stat` rendent `has_conflicts`
  (`URLResourceKey.ubiquitousItemHasUnresolvedConflictsKey`, booléen) ;
  `NSMetadataUbiquitousItemHasUnresolvedConflictsKey` pour la requête du
  conteneur ; `presentedSubitem(at:didGain:)` au fil de l'eau. L'index tient
  une table `conflicts(path)`.
- **Affichage** : un bandeau dans `LeafView` — « Cette feuille a 2 versions »
  — et un point sur la rangée dans la Library. Jamais une alerte modale au
  lancement : le guide Apple veut qu'on informe « *discreetly* ».
- **La feuille de résolution** montre chaque version **rendue** (Rust parse le
  fichier de la version, lu par une lecture coordonnée de `version.url`), avec
  `modificationDate` et `localizedNameOfSavingComputer` (« iPhone de Gloire »).
  Ce nom n'est garanti que pour une version en conflit — c'est notre cas (doc
  `localizedNameOfSavingComputer`).

### 4.3 La garde d'empreinte — le conflit que Pinkha pourrait créer lui-même

Le store réécrit une feuille **à partir de sa source précédente** pour garder
les octets des blocs intouchés (VAULT-FORMAT § 1.2). S'il relit le fichier au
moment d'écrire, et que ce fichier a changé ailleurs depuis que l'éditeur l'a
chargé, l'écriture applique le **modèle ancien** de l'éditeur sur la
**source nouvelle** : les blocs modifiés ailleurs reprennent leur ancienne
valeur, **sans conflit visible**. iCloud ne voit qu'une écriture de plus.

**La garde** (PR R4) :

- le store retient, par feuille, l'**empreinte servie** : celle du texte qu'il
  a rendu au dernier `load` (distincte de l'empreinte indexée, que les
  relectures du § 3.4 mettent à jour) ;
- `save` écrit par `write_atomic_if(path, bytes, expected = empreinte servie)` ;
- si le fichier a changé → `Changed` → `PinkhaError::Conflict { leaf_id }`
  (nouvelle variante ; FFI : `InvalidOperation` avec un détail stable, ou une
  variante FFI dédiée — R4 tranche) ;
- les **ports ne changent pas** : la garde vit dans le store ; les use cases
  et leurs signatures restent ceux d'aujourd'hui.

Le VM reçoit le conflit et propose les trois gestes du § 4.4, sa version
« mienne » étant celle en mémoire.

**Tranché dans R4** (issue #450) :

- **L'empreinte servie vit en mémoire, dans le store** (`served`, par
  feuille), pas dans l'index : elle décrit une session d'édition, pas le
  vault. **Seul le chargement de l'éditeur la pose** —
  `MarkdownVaultStore::load_for_editing`, que `get_leaf_json` appelle en mode
  vault (corrigé dans R5 : dans R4, tout `LeafRepository::load` la posait, or
  chaque appel FFI d'édition — `update_block`, `update_leaf_title`… — fait
  son propre `load` puis `save` dans Rust, si bien que la garde ne voyait
  jamais le modèle de l'éditeur). Une sauvegarde réussie la remplace.
- **La garde a deux temps.** `save` compare l'empreinte servie au texte du
  fichier au moment de sauvegarder (le modèle de l'éditeur est-il périmé ?) ;
  puis **toute** écriture de feuille passe par
  `write_atomic_if(expected = empreinte du texte dont elle repart)` (le
  fichier a-t-il bougé entre la lecture et l'écriture ?). Le second temps
  vaut aussi pour les réécritures internes (épingle, renommage, rétroliens).
- **Les réécritures de Pinkha ne cassent pas la session** : épingler ou
  renommer depuis la Library réécrit le fichier ; si l'éditeur avait servi
  le texte d'où part cette réécriture, son empreinte servie suit. Si le
  fichier avait changé ailleurs entre-temps, elle ne suit pas : la sauvegarde
  suivante de l'éditeur est un conflit, comme il se doit.
- **FFI** : `PinkhaError::Conflict { leaf_id }` passe pour l'instant en
  `InvalidOperation` (détail stable : « leaf <id> changed elsewhere since it
  was loaded »), jamais `Storage` (réessayer réécrirait la version périmée).
  Une variante FFI dédiée arrive avec le trait étranger (R5).
- **« Garder les deux »**, deux formes, le suffixe du titre écrit par l'app
  dans la langue de l'utilisateur :
  - `keep_both(leaf, suffix)` — la version de l'éditeur, nouvelle feuille à
    côté de l'originale (nouvel `id`, ni épingle, ni ordre manuel, ni
    `notion_id`) ; l'originale n'est pas touchée ;
  - `keep_version_copy(id, text, suffix)` — le texte d'une autre version
    (S4 : `NSFileVersion`), à côté de l'originale, **octet pour octet** sauf
    son `id` (neuf) et son titre (suffixé).

### 4.4 Résoudre

| Geste | Opérations, dans l'ordre (guide *Resolving Document Version Conflicts* + doc `NSFileVersion`) |
|---|---|
| **Garder la version actuelle** | écriture coordonnée sur le fichier : `NSFileVersion.removeOtherVersionsOfItem(at:)`, puis chaque version en conflit `isResolved = true` |
| **Garder l'autre** | écriture coordonnée : `version.replaceItem(at: url)`, `removeOtherVersionsOfItem(at:)`, `isResolved = true` **en dernier** |
| **Garder les deux** | écrire l'autre version comme **nouvelle feuille** (même dossier, nom suffixé « (conflit, iPhone de Gloire) », **`id` retiré** donc neuf au premier enregistrement), puis comme « garder l'actuelle » |

Règles :

- `removeOtherVersionsOfItem` se fait **dans** une écriture coordonnée (sa
  doc le demande) ;
- ne jamais mettre `isResolved` à `false` : « *the system raises an
  exception* » ;
- **après** toute résolution : relire le fichier, réindexer, **invalider les
  identifiants de blocs gardés** (`block_ids`) de cette feuille si l'empreinte a
  changé, recharger le VM. La réécriture exacte à l'octet repart de la source
  **résolue**, jamais de celle d'avant ;
- « Garder les deux » doit retirer l'`id` : deux fichiers au même `id` sont
  départagés par la date (VAULT-FORMAT § 5.1) et la copie recevrait un id
  provisoire **instable** (dérivé de son chemin).

Le conflit de la garde du § 4.3 (pas un `NSFileVersion`, une course entre
l'éditeur et le disque) offre les mêmes trois gestes : « actuelle » = le
disque, « l'autre » = la mémoire, « les deux » = la mémoire en nouvelle
feuille.

### 4.5 Tranché dans S4 (les conflits dans l'app)

- **Le conflit de la garde n'offre que deux gestes** : « Garder les deux »
  (la mémoire en nouvelle feuille, suffixe « ma version » ; geste par défaut,
  et ce que vaut fermer l'alerte) et « Prendre l'autre version » (le disque ;
  la modification non enregistrée est abandonnée). « La mémoire écrase le
  disque » n'est **pas** offert : c'est exactement l'écrasement silencieux
  que la garde existe pour empêcher, et « les deux » garde déjà la mémoire.
- ~~**Un conflit arrive aussi sous la forme `NotFound(id_de_bloc)`.**~~
  **Résolu côté Rust (issue #474).** Mesuré dans
  `VaultConflictIntegrationTests` : chaque appel d'édition FFI relit le
  fichier **actuel** ; quand il a changé ailleurs, les ids de blocs sont
  redistribués (§ 4.4) et `update_block` manquait son bloc **avant**
  d'atteindre la garde. Swift lisait donc, sur un vault, un `NotFound` qui
  ne nommait pas la feuille comme le même conflit — lecture ambiguë, un vrai
  `NotFound` lui ressemblait. Désormais :
  - **Où** : `PinkhaApi::edit_leaf`, au FFI — la racine de composition, qui
    décide déjà que `get_leaf_json` est le chargement de l'éditeur
    (`load_for_editing`) ; la comparaison elle-même vit dans le store
    (`ensure_unchanged_since_served`), et **les ports ne changent pas**
    (§ 4.3). Un trait `LeafRepository` ne sait pas distinguer la lecture
    d'une édition de celle d'une recherche ou d'un partage ; refuser dans
    `load` casserait celles-ci.
  - **Quoi** : avant d'appliquer l'édition, l'empreinte servie est comparée
    à celle du fichier ; différentes → `Conflict { leaf_id }`, rien lu ni
    écrit. Si l'édition échoue quand même (le fichier a bougé entre la
    vérification et sa propre lecture), la vérification est refaite : un
    fichier changé fait de l'erreur un `Conflict`. La garde de `save`
    reste, pour la même course quand l'édition réussit.
  - **Les 24 points d'entrée couverts** — ceux qui chargent la feuille, la
    changent et la sauvent par `LeafRepository::save`, donc ceux que la
    garde de `save` refusait déjà : `update_leaf_title`, `_cover`, `_icon`,
    `_accent_color`, `_locked`, `_published_at`, `_text_direction`,
    `_theme`, `_reader_settings`, `update_leaf_parent`, `insert_block_tree`,
    `add_block`, `add_child_block`, `update_block`, `set_block_color`,
    `set_block_background_color`, `set_block_text_direction`,
    `delete_block`, `duplicate_block`, `reorder_blocks`,
    `reorder_child_blocks`, `move_block`, `indent_block`, `outdent_block`.
  - **Hors de la vérification, comme R4 l'a voulu** : épingler, l'ordre
    manuel, ranger sur une étagère, composter / restaurer / purger. Ce sont
    les réécritures de la Library : elles passent par leurs propres
    méthodes du port, repartent du fichier tel qu'il est, ne perdent rien —
    et une feuille servie il y a longtemps ne doit pas les bloquer, puisque
    l'empreinte servie ne s'efface pas à la fermeture de l'éditeur.
  - **Un second défaut, trouvé par le test de propriété** : après un
    changement extérieur, la première lecture rendait les ids dérivés, les
    suivantes les remappaient avec la carte `block_ids` de l'ancien texte —
    l'éditeur rouvert manquait ses blocs alors que rien n'avait changé
    depuis. `block_ids` ne vaut plus que pour le texte pour lequel il a été
    fait (VAULT-FORMAT § 20.9).
  - **Swift** : `LeafViewModel.report` ne lit plus `NotFound` comme un
    conflit ; un `NotFound` veut de nouveau dire « introuvable ».
- **La version de l'éditeur** (`editorLeafJson`) part du JSON chargé, avec le
  titre, la couverture, l'icône et les blocs en mémoire, ré-imbriqués depuis
  leurs profondeurs (l'inverse de `flattenBlocks`) ; Rust la lit avec
  `keep_both_leaf`.
- **L'ordre de résolution des versions iCloud suit la page `isResolved`** :
  chaque version marquée résolue, **puis** `removeOtherVersionsOfItem` (« set
  this property to true …; you must then remove any versions »), le tout dans
  une écriture coordonnée ; pour « garder l'autre », `replaceItem` d'abord.
  Le tableau du § 4.4 inversait les deux derniers temps.
- **« Garder les deux » pour les versions iCloud** copie chaque version
  (texte lu par une lecture coordonnée de `version.url`) par
  `keep_version_copy`, suffixe « conflit, <appareil> », **avant** de résoudre
  quoi que ce soit : une copie qui échoue ne résout ni ne retire rien.
- **Fermer la feuille des versions sans choisir garde les deux** (§ 9,
  risque 8).
- **La feuille montre un aperçu en texte** (les premières lignes, sans le
  *frontmatter*), pas la version rendue : rendre un texte qui n'est pas dans
  le vault demanderait un parseur exposé au FFI. À reprendre si D7 montre que
  l'aperçu ne suffit pas à reconnaître une version.
- **Signalement discret** : un point sur la rangée de la Library, une pastille
  en bas de l'éditeur (`overlay`, qui ne touche pas la zone sûre — cf. le gel
  de la barre de navigation dans CLAUDE.md), jamais une alerte au lancement.
- **Rust** : un seul ajout, `vault_leaf_path(id)` (le store l'avait,
  le FFI non) — `NSFileVersion` demande l'URL du fichier.

---

## 5. La corbeille du système

### 5.1 Ce qu'on sait

- `FileManager.trashItem(at:resultingItemURL:)` : iOS 11+, « *Moves an item to
  the trash* » ; `resultingItemURL` donne l'emplacement, nom éventuellement
  changé. **La page n'a aucune discussion** : rien sur iCloud Drive, rien sur
  iOS.
- Forum 818723 (mars 2026, réponse acceptée de DTS) :
  - un fichier supprimé **dans Fichiers** depuis iCloud Drive va dans
    `/var/mobile/Library/Mobile Documents/.Trash/` et apparaît dans
    « Supprimés récemment » ;
  - pour le dossier `Documents/` du bac à sable d'une app, c'est
    `Documents/.Trash/` — et **seulement** à cet endroit : un `.Trash` dans un
    sous-dossier n'apparaît pas ;
  - DTS : « *file provider deletion state is a characteristic of the object
    "record" itself, not necessarily its location* » — et « *make sure you're
    using file coordination for all of this* ».
- Le guide d'archive : supprimer un document iCloud « *removes it from a
  user's iCloud account and from all of that user's computers and devices* ».

**Ce qu'on ne sait pas** : si `trashItem` appelé par Pinkha sur un fichier
d'iCloud Drive (a) le met dans « Supprimés récemment » comme Fichiers, (b)
échoue (`featureUnsupported`), (c) le déplace dans un `.Trash` sans le marquer
supprimé côté iCloud (il resterait alors synchronisé, invisible), ou (d)
autre chose. ⚠️ non confirmé, d'où le protocole.

**Une question voisine, à vérifier dans le même passage** : notre Compost
s'appelle `.trash/` (minuscules, celui d'Obsidian). Sur le Mac (APFS
insensible à la casse par défaut), `.trash` et `.Trash` sont le même nom.
Puisqu'un `.Trash` n'est spécial qu'à la racine de `Documents/` (forum
818723), le vault en sous-dossier (`Documents/Library/.trash/`, § 2.1) ne
devrait pas devenir la corbeille du système. ⚠️ À vérifier (cas T7).

### 5.2 L'implémentation, quel que soit le résultat

```swift
coordinate(writingItemAt: url, options: .forDeleting) { url in
    var result: NSURL?
    try FileManager.default.trashItem(at: url, resultingItemURL: &result)
    return result?.path   // → TrashOutcome.location
}
```

Échec → `Unsupported` ou `Other` → le store laisse l'élément dans `.trash/` et
rend `TrashUnavailable` (#437). **Jamais de repli sur une suppression.**

### 5.3 Protocole instrumenté sur l'appareil

> La sonde a été retirée de l'app le 2027-01-02, avant la sortie publique.
> Son code est dans l'historique : `git log -- '*TrashProbe*'`.

**Outil.** Un écran de diagnostic **DEBUG seulement**, ouvert par l'argument de
lancement `--vault-trash-probe`, dans `PinkhaCore` (`TrashProbe.swift`). Il
n'utilise **que** des fichiers qu'il crée lui-même, sous un dossier
`Pinkha trash probe <date>/`, et n'écrit **jamais** dans la bibliothèque ni dans
un vault existant. Il **ne passe pas par `devicectl`** pour poser des fichiers
(§ 9, règle PRO-146).

**Pour chaque cas, il consigne** (JSON dans
`<conteneur>/Documents/Diagnostics/trash-probe-<date>.json`, et `os_log`
sous la catégorie `trash-probe`) :

1. le SHA-256 du contenu avant ;
2. `ubiquitousItemDownloadingStatus` et `isUbiquitousItem(at:)` avant ;
3. le retour de `trashItem` : succès, `resultingItemURL`, ou l'erreur
   **complète** (domaine, code, `userInfo`) ;
4. si la source existe encore ;
5. si `resultingItemURL` existe, son chemin (contient-il `/.Trash/` ?), son
   SHA-256, son `isUbiquitousItem` ;
6. la durée de l'appel.

**Les cas.**

| # | Élément | Où |
|---|---|---|
| T1 | un fichier `.md` | vault Pinkha (`<conteneur>/Documents/Library/…`), téléchargé |
| T2 | un dossier avec deux `.md` | idem |
| T3 | un fichier `.md` | un dossier **choisi** dans `iCloud Drive/` (hors conteneur, par bookmark) |
| T4 | un fichier `.md` | un vault Obsidian (`iCloud Drive/Obsidian/<vault>/`) |
| T5 | un fichier `.md` | repli local (`<bac à sable>/Documents/Library/`) |
| T6 | un fichier `.md` **fantôme** (créé sur le Mac, jamais ouvert sur l'iPhone) | vault Pinkha |
| T7 | un dossier nommé `.trash` à la racine du vault | vault Pinkha — on vérifie qu'il n'apparaît **pas** dans « Supprimés récemment » sans qu'on y touche |
| T8 | T1 en **mode avion** | vault Pinkha |

**Vérifications à la main, après chaque cas** (le JSON dit quoi chercher) :

- iPhone, **Fichiers › Supprimés récemment** : l'élément y est-il ? sous quel
  nom ?
- Mac, **Finder › iCloud Drive** : a-t-il disparu ? Est-il dans la Corbeille
  du Mac ou dans les éléments supprimés d'iCloud ? (après 1 min, puis 10 min) ;
- **Restaurer** depuis « Supprimés récemment » : revient-il à sa place, et le
  SHA-256 est-il identique ?
- T8 : remettre le réseau, refaire les deux premières vérifications.

**Ce que le résultat décide.**

| Résultat | Décision |
|---|---|
| T1–T4 vont dans « Supprimés récemment » et se restaurent à l'identique | la purge passe par `trashItem` partout |
| T1/T2 oui, T3/T4 non (échec) | purge active pour le vault Pinkha ; pour un vault choisi, la purge reste refusée (`TrashUnavailable`) avec le message « Videz la corbeille depuis Obsidian ou Fichiers » |
| l'élément disparaît **sans** apparaître nulle part | **purge désactivée** partout ; `.trash/` ne se vide que depuis Fichiers ou Obsidian ; on ouvre un *Feedback* à Apple |
| T6 échoue | télécharger avant de jeter (le geste attend le téléchargement) |

---

## 6. La bascule dans l'app

### 6.1 Le réglage

- `AppSettings.libraryBackend: .classic | .vault(key)`, **`.classic` par
  défaut**. Hors des réglages visibles en phase 2 : une section « Avancé ›
  Bibliothèque en fichiers (essai) », avec le texte : « Votre bibliothèque
  actuelle n'est pas modifiée. Les feuilles créées ici n'y apparaîtront pas
  avant la migration. »
- L'activer ouvre une feuille : **Dossier Pinkha (iCloud)** · **Choisir un
  dossier…** (§ 2.2).
- Changer de mode **déconnecte puis reconnecte** : `PinkhaStore.disconnect()`
  (nouvelle) vide `api`, les listes, `TabManager`, les récents ; puis
  `connect()` relit le réglage. Les ids d'une bibliothèque n'ont aucun sens
  dans l'autre.

### 6.2 `PinkhaStore` et `PinkhaApi`

```
PinkhaStore.connect()
 ├─ .classic   → PinkhaApi(dbPath:)                           (inchangé)
 └─ .vault(k)  → VaultRegistry.open(k)  [Task.detached]
                    ├─ résoudre le bookmark / le conteneur (§ 2)
                    ├─ startAccessingSecurityScopedResource
                    ├─ CoordinatedVaultFiles(root:, presenter:)
                    └─ PinkhaApi.openVault(files:, indexPath:)  → relecture incrémentale (§ 7)
```

Côté Rust, `PinkhaApi` cesse de tenir trois stores SQLite en dur :

```rust
enum Backend {
    Classic { docs: SqliteLeafStore, dbs: SqliteBookStore, shelves: SqliteShelfStore },
    Vault { store: MarkdownVaultStore },
}
fn uow(&self) -> NoOpUnitOfWork<'_> { /* les trois ports du backend */ }
```

**Les use cases ne changent pas** : `src/ffi/` appelle déjà `self.uow()` 119
fois (compté le 2026-12-16), contre 4 accès directs aux stores dans
`library.rs` et 10 dans `extractors.rs`. Ce sont ces derniers qui touchent
SQLite :

| Méthode FFI | En mode vault |
|---|---|
| `export_library`, `snapshot_library`, `restore_library`, `library_census` | remplacées par leurs équivalents vault (§ 6.3, § 6.4) ; l'appel classique rend `InvalidOperation("…classic library only")` |
| `inspect_snapshot` | inchangée (elle lit un fichier d'instantané, pas la bibliothèque) |
| imports Notion / Bear / Craft (`extractors.rs`, `find_by_notion_id`) | **désactivés** en phase 2 (l'UI les masque) : un import écrit des milliers de fichiers d'un coup ; il attend la phase 3 et sa mesure |
| `seed_demo_library` | classique seulement (captures d'écran) |

### 6.3 Instantanés et sauvegardes

**La bibliothèque classique** ne bouge pas en mode vault. Ses instantanés
s'arrêtent (rien n'y change) ; **la rotation ne tourne pas non plus**, donc les
sept derniers instantanés restent tels quels — exactement ce qu'on veut.

**Le vault a ses instantanés** (PR R7), parce qu'iCloud propage une
suppression partout et qu'un fichier écrasé par erreur est écrasé partout :

- `snapshot_vault(dir, keep)` (Rust) : **un fichier SQLite**
  `vault-YYYYMMDD-HHMMSS.db` avec une table `files(path, bytes, modified)`
  qui contient chaque `.md`, `.base`, `.pinkha.yaml` du vault **et** de
  `.trash/`. Pas `_assets/` (les images : une réplication incrémentale à la
  `CoverBackup`, plus tard), pas `.obsidian/`. Lu par `read_many` (une
  coordination en lot). Pourquoi SQLite et pas un zip : aucune dépendance
  nouvelle, `inspect_snapshot` sait déjà ouvrir en lecture seule, et la
  restauration fichier par fichier est une requête.
- **Où** : `<conteneur>/Documents/Snapshots/Vault/<clé>/` — un sous-dossier,
  pour que la rotation des instantanés classiques (préfixe `pinkha-`,
  extension `.db`, `SNAPSHOT_PREFIX` dans `ffi/library.rs`) ne les voie jamais ;
  et **hors du vault**, frère et non enfant (§ 2.1). Repli local :
  `Application Support/Pinkha/Snapshots/Vault/<clé>/`.
- **Quand** : la même cadence que l'existant (6 h, 7 copies), au passage en
  arrière-plan. Une coordination annulée par la suspension
  (`NSUserCancelledError`, doc `NSFileCoordinator`) **abandonne**
  l'instantané : on ne fait jamais tourner la rotation sur un échec.
- **La règle de rotation existante est reprise** : le dernier instantané qui
  contient quelque chose n'est jamais supprimé (test
  `snapshot_rotation_never_drops_the_last_snapshot_with_content`, à dupliquer).
- **Restaurer** (phase 2, version prudente) : « Restaurer les feuilles
  manquantes » — pour chaque fichier de l'instantané dont l'`id` n'est **ni**
  vivant **ni** dans `.trash/`, et dont le chemin est libre, l'écrire. **Ne
  remplace jamais un fichier présent.** Plus « Exporter cet instantané en
  dossier » vers un dossier choisi, pour tout le reste.

**Tranché dans R7** (issue #455) — là où ce paragraphe se taisait :

- **Le fichier** (`infrastructure/vault_snapshot.rs`) porte plus que
  `files(path, bytes, modified)` : `kind` (`file`, ou `dir` pour une étagère
  sans `.pinkha.yaml` — le dossier *est* l'étagère), `state` (`stored`,
  `placeholder`, `unreadable`), `fingerprint` (SHA-256 des octets) et
  `item_kind` / `item_id` (la feuille, le livre ou l'étagère que l'index
  voyait à ce chemin). Plus une table `meta` (`format =
  pinkha-vault-snapshot`, `created_at`) et `PRAGMA user_version = 1`.
- **Un fantôme est listé sans octets** (`placeholder`) : il compte dans les
  chiffres de l'instantané, et l'instantané précédent garde ses octets. Un
  fichier disparu entre le `walk` et le `read_many` n'est pas listé ; tout
  autre échec de lecture est listé `unreadable`. **Seule une lecture annulée
  (`Cancelled` → `Interrupted`) abandonne l'instantané** : aucun fichier,
  aucun dossier créé, aucune rotation.
- **Les chiffres viennent des lignes**, pas d'une valeur stockée : une ligne
  par feuille, livre et étagère de l'index, fantômes compris — les mêmes
  que `vault_census`. La rotation partage la fonction de la base classique
  (`prune_snapshots`, préfixe `vault-`) ; « contenu » = quelque chose de
  visible, le compost seul n'en est pas, comme pour la base classique.
- **L'instantané se lit sous le verrou du store** (aucune écriture de Pinkha
  au milieu) ; une autre app peut écrire pendant ce temps, et chaque fichier
  reste entier — l'écriture du port est atomique (test
  `a_snapshot_taken_during_writes_is_whole_file_by_file`).
- **« Manquant »** : l'`id` n'est ni vivant ni au compost (après un
  `refresh`), **et** ces octets exacts ne sont nulle part dans le vault — ce
  qui couvre une note Obsidian sans `id` que l'utilisateur a déplacée (son id
  provisoire a changé avec son chemin) —, **et** le chemin est libre. Chaque
  fichier revient à **son** chemin de l'instantané, `.trash/` compris : une
  feuille compostée revient au compost.
- **Ne jamais remplacer, par construction** : le port n'a pas d'écriture
  « seulement si absent », et `write_atomic_if(…, None)` remplace. Les
  octets vont donc d'abord dans `.pinkha/restore/<empreinte>` (dans le vault,
  caché, jamais indexé), puis `rename` les met en place — le seul appel du
  port qui refuse de remplacer, et que l'hôte fait sous **une** coordination
  des deux chemins (§ 1.6). Un fichier apparu au dernier moment garde sa
  place (`path_taken`) ; la copie reste alors dans `.pinkha/restore/`, sous
  son empreinte, et la prochaine restauration la réutilise.
- **Empreinte** : les octets de chaque ligne sont vérifiés contre l'empreinte
  prise avec eux ; une copie abîmée n'est pas écrite (`damaged`).
- **Exporter** : `export_vault_snapshot(path, dest_dir)` écrit l'instantané
  en dossier ordinaire, sans jamais remplacer un fichier déjà là ;
  `export_vault(dest_path)` écrit un instantané unique (feuille de partage),
  l'équivalent vault d'`export_library`.
- Deux instantanés dans la même seconde : le second remplace le premier,
  comme pour la base classique ; une copie `…-before-restore` ne prend
  jamais un nom déjà pris.

**Câblé dans S6** (issue #473) — R7 n'avait aucun appelant Swift ; un vault
n'avait donc aucun filet dans l'interface :

- **Au passage en arrière-plan**, `LibrarySnapshots.runVaultIfDue` remplace
  `runIfDue` en mode vault. `LibrarySnapshots` est généralisé par
  `SnapshotSeries` (`.classic` / `.vault(key:)` : dossier, préfixe, clés de
  cadence), pas dupliqué ; la série classique garde ses clés `UserDefaults`.
  Chaque vault a sa propre cadence.
- **Jamais dans le vault** : `LibrarySnapshots.choose` écarte un dossier
  d'instantanés situé à l'intérieur de la racine du vault (liens symboliques
  résolus par `VaultPaths.relative`) — le cas d'un vault choisi sur
  `Documents/` du conteneur. iCloud d'abord, local ensuite, sinon rien
  (signalé à Sentry), jamais dedans.
- **Le temps de finir** : `beginBackgroundTask` autour de l'instantané (il
  lit chaque fichier sous coordination, pas un `VACUUM INTO`). Si le sursis
  expire, la suspension annule les lectures, Rust abandonne, et l'échec n'est
  pas compté : le passage suivant réessaie.
- **La vue** `VaultBackupView` (même entrée « Backup » du menu « … »), avec un
  modèle testable `VaultBackupModel` derrière le protocole
  `VaultBackupService` : liste (catalogue Swift, qui voit les fantômes
  `.vault-….db.icloud` que `std::fs` ne voit pas), chiffres par
  `inspect_vault_snapshot` sous `SnapshotCatalog.withLocalFile`, « Empty » et
  les instantanés sans octets non restaurables, « Restore missing leaves »
  derrière une confirmation, puis le compte rendu (restaurées, déjà là, place
  prise, abîmées, sans octets, chemins restaurés, copie `…-before-restore`).
  **Annuler** une restauration qui n'ajoute que des fichiers, c'est renvoyer
  au Compost les feuilles restaurées : la vue les nomme.
- **Export** : `export_vault` vers la feuille de partage, sous le nom d'un
  instantané (`vault-….db`) — remis dans `Snapshots/Vault/<clé>/`, il
  redevient restaurable. `export_vault_snapshot` (instantané → dossier
  ordinaire) n'a pas encore d'entrée dans l'interface : le dossier se
  choisit par `.fileImporter(allowedContentTypes: [.folder])`, à faire.
- **Relevé** : un vault `libraryVanished` propose « Choose a snapshot », qui
  ouvre cette vue.

### 6.4 Le relevé du lancement

`LaunchCensus` garde sa logique ; en mode vault, il compare au lancement
précédent **par vault** (clé du § 2.5) :

| Verdict | Condition |
|---|---|
| `libraryVanished` | il y avait N feuilles vivantes (ou fantômes), il y en a 0 |
| `vaultUnreachable` (**nouveau**) | le bookmark ne se résout plus ou l'accès est refusé — jamais confondu avec un vault vide |
| `containerReset` | inchangé |

Les fantômes **comptent** comme présents : un iPhone fraîchement restauré dont
le vault est entièrement en fantômes n'est pas un vault vide.

**Tranché dans R7** (issue #455) :

- **La décision vit en Rust** (règle Rust-first) :
  `evaluate_vault_launch(previous?, current)`, fonction libre du `namespace`
  UDL — un vault injoignable n'a pas de `PinkhaApi` à qui demander. Elle rend
  `{verdict, alarming, remember}`. Le relevé courant vient de
  `vault_launch_record(vault_key, container_marker_found)` (chiffres de
  `vault_census` + nombre de fantômes) ; pour un vault injoignable, l'hôte
  construit lui-même le relevé avec `reachable = false`.
- **Ordre** : `vaultUnreachable` d'abord (ses chiffres ne mesurent rien),
  puis `libraryVanished`, puis `containerReset` (le marqueur du conteneur de
  l'app, mesuré par l'hôte comme aujourd'hui). Un relevé d'une **autre clé**
  n'est pas une référence : `firstLaunch`.
- **`remember = false` pour un vault injoignable** : ses zéros ne doivent
  pas devenir la référence, sinon le lancement suivant ne verrait pas un
  vault réellement vidé entre-temps.
- **Où vit le relevé précédent** : chez l'hôte, dans le trousseau, sous une
  clé par vault (S2) — hors du conteneur, comme pour la base classique.

---

## 7. Performance : l'index incrémental

### 7.1 Ce qui change dans l'index

Aujourd'hui `open` appelle `rebuild()` : tout effacer, tout relire, tout
réparser (VAULT-FORMAT § 20.5). Et `load_leaf` sur un fichier introuvable
relance **toute** la reconstruction. Sur iCloud, avec des fantômes et des
fichiers qui bougent sous les pieds, c'est à la fois lent et risqué.

**Une table de plus** :

```sql
CREATE TABLE files (
  path TEXT PRIMARY KEY,
  kind TEXT NOT NULL,           -- file | dir
  modified_ms INTEGER,
  size INTEGER,
  download TEXT NOT NULL,       -- local | stale | not_downloaded | not_ubiquitous
  fingerprint TEXT              -- du texte lu (fichiers lus seulement)
);
CREATE TABLE unresolved_links (source TEXT NOT NULL, stem_key TEXT NOT NULL,
                               PRIMARY KEY (source, stem_key));
```

**`refresh(paths: Option<Vec<String>>)`** remplace `rebuild()` à l'ouverture :

1. `walk("")` — **un** appel ; ou `stat` des chemins donnés ;
2. diff avec `files` :
   - **inchangé** (date et taille égales) → rien ;
   - **nouveau ou changé** → à relire ;
   - **disparu** (absent du `walk`, et pas fantôme) → oublié de l'index ;
     s'il réapparaît ailleurs avec le même `id`, c'est un déplacement
     (logique actuelle de `commit`) ;
3. un **changement structurel** dans un dossier — un `.md` qui apparaît ou
   disparaît (il peut faire d'un dossier frère un dossier de sous-pages,
   VAULT-FORMAT § 2.2), un `.base`, un `.pinkha.yaml` — fait réindexer **ce
   dossier** (`index_folder`, qui existe) ;
4. `read_many` sur le lot à relire, parse, `commit` ;
5. **liens** : un titre qui apparaît, disparaît ou change peut résoudre (ou
   casser) un `[[Nom]]` dans une feuille **inchangée**. `unresolved_links`
   retient, pour chaque source, les noms qu'elle n'a pas pu résoudre ; et la
   table `links` donne qui visait un id. Les feuilles concernées sont
   reliées à nouveau — **depuis l'index**, sans relire leur fichier si leur
   empreinte n'a pas bougé.

**La reconstruction complète reste** : premier passage d'un vault, version de
schéma d'index différente, index illisible, ou geste « Reconstruire l'index »
dans les réglages. `finish_pending_renames` tourne après les deux.

**`load_leaf` sur un fichier introuvable** appelle `refresh` du dossier parent,
puis, seulement si l'`id` reste introuvable, `refresh(None)`.

**Tranché dans R3** (issue #446) — là où ce paragraphe se taisait :

- **Relier « depuis l'index » relit quand même le fichier source.** L'index
  ne garde pas le texte ; reparser une source (lue en lot avec le reste) est
  plus simple et plus sûr que d'y stocker chaque nom de lien. Ce qui est
  relié à nouveau : les feuilles qui liaient une feuille dont le chemin, le
  titre, l'endroit, la disponibilité ou le parent a changé ; celles dont un
  `unresolved_links` nomme un nom qui apparaît, disparaît ou change (feuilles
  **et** `.base`) ; les parents des dossiers relus (leurs sous-pages).
- **Ce qu'un refresh ne sait pas trancher, il le passe à une reconstruction
  complète** : deux fichiers (ou deux dossiers copiés) qui revendiquent un
  même `id`, un fichier dont l'`id` a changé, une étagère ou un livre oublié
  dont un autre dossier revendique l'`id`, plus de ¼ du vault changé (au-delà
  de 64 chemins). Ce sont des cas rares ; la propriété « incrémental ≡
  complet » tient parce que le refresh s'arrête là.
- **Un dossier copié dans le Finder** (même `.pinkha.yaml` ou même `.base`) :
  le premier lu garde l'`id`, la copie reçoit un `id` provisoire et garde
  l'autre dans `claimed_id` — comme une feuille (VAULT-FORMAT § 5.1).
  Avant R3, la copie écrasait silencieusement l'enregistrement de l'original.
- **Ce que Pinkha écrit** n'est pas une nouvelle : chaque écriture, déplacement
  ou retrait du store est noté dans `files` (empreinte connue, date inconnue).
  Le refresh suivant relit ces fichiers en lot, trouve les mêmes octets, et ne
  signale que les feuilles dont autre chose que la date a changé.
- **Le compost se relit entier** quand il change, ou quand la structure de la
  Library change (un élément jeté appartient au dossier que son origine nomme).
- Une seule table pour l'état iCloud : `files.has_conflicts` tient lieu de la
  table `conflicts` du § 4.2 ; `conflicted_leaves()` en donne les feuilles.
- `refresh(paths)` rend les feuilles touchées ; la reconstruction complète lit
  elle aussi en un `walk` et un `read_many`.
- Les tables `files` et `unresolved_links` portent la version 2 de l'index
  (`PRAGMA user_version`) ; un index d'une autre version se reconstruit.

**Mesuré dans R3** (M3 Max, `--release`, disque, `StdFileSystem`, 2 500
feuilles, 25 étagères, 12 liens par feuille ; test `measure_2500_leaves`,
ignoré par défaut) : premier passage **0,81 s** ; réouverture sans changement
**13 ms** ; réouverture avec 20 feuilles changées **58 ms** ; reconstruction
complète **0,73 s**. Avec des titres qui se répètent d'une étagère à l'autre
(« Note 7 » dans chacune), la résolution des liens décode chaque homonyme : le
premier passage monte à 2,1 s — à reprendre avec la mesure de l'iPhone (D6).

### 7.2 Ce que ça coûte — mesuré, puis estimé

**Mesure 1 — le store Rust** (2026-12-16, M3 Max, `--release`, disque
interne, `StdFileSystem`, test jetable non commité) : 2 500 feuilles réalistes
(frontmatter, titres, 12 paragraphes, liens, tâches, encadré) dans 25
étagères, **6,4 Mio**.

| Opération | Temps |
|---|---|
| lire + `stat` les 2 500 fichiers (`std::fs`) | 47 ms |
| `MarkdownVaultStore::open` = reconstruction complète, index neuf | **670–700 ms** |
| `rebuild_index()` sur un index chaud | 660–810 ms |
| `list()` des 2 500 feuilles (depuis l'index) | 10 ms |

→ L'essentiel n'est pas l'I/O : c'est le double parse (sans liens puis avec)
et les écritures SQLite.

**Mesure 2 — la coordination** (même machine, macOS 27 bêta, binaire Swift
`-O`, dossier temporaire local, 2 500 fichiers, deux passages) :

| Opération | Temps |
|---|---|
| 2 500 lectures sans coordination | 61–126 ms |
| 2 500 lectures, **un coordinateur par fichier** | **2,5–3,7 s** (~1–1,5 ms/lecture) |
| 2 500 lectures **sous un seul `prepare(forReadingItemsAt: [racine])`** | **185–299 ms** |
| énumérer 2 500 entrées avec date + taille, **une** lecture coordonnée du dossier | 10–11 ms |
| 100 écritures coordonnées (`.forReplacing`, atomiques) | 128–166 ms (~1,5 ms/écriture) |

→ **Le lot est indispensable** : ×12–14 sur la lecture. C'est la raison de
`read_many` et de `walk` dans le port (§ 1.2).

**Estimation pour la bibliothèque de Gloire (2 500 feuilles) sur iPhone.**
Facteur iPhone/M3 Max inconnu ; on prend ×1,5 à ×3. ⚠️ À mesurer (étape D6).

| Cas | Mac (mesuré) | iPhone (estimé) |
|---|---|---|
| premier passage, sans lot (le port d'aujourd'hui à travers FFI) | ~0,7 + 2,5–3,7 s ≈ **3,2–4,4 s** | 5–13 s |
| premier passage, **avec** `walk` + `read_many` | ~0,7 + 0,2–0,3 s ≈ **0,9–1 s** | 1,5–3 s |
| ouverture suivante, **rien n'a changé** | `walk` ~10 ms + diff ~5 ms ≈ **< 50 ms** | < 150 ms |
| ouverture suivante, 20 fichiers changés | < 100 ms | < 300 ms |
| une sauvegarde de feuille | ~1,5 ms de coordination + écriture d'index | 2–5 ms |

Plus le passage FFI de 2 500 `VaultWalkEntry` (quelques centaines de Kio de
`RustBuffer`), négligeable devant le reste. Le premier passage se fait en
`Task.detached` derrière l'écran d'ouverture ; les suivants ne se voient pas.

### 7.3 L'instantané au passage en arrière-plan — mesuré (#478)

**Le symptôme** (S6, #476) : 2,9 s pour l'instantané d'un vault de 5 fichiers
sur le simulateur iOS 27.2. Il tourne au passage en arrière-plan, sous
`beginBackgroundTask` : il doit tenir bien en deçà du sursis d'iOS (~30 s).

**Comment on a mesuré.** Des horodatages autour de chaque phase
(`refresh`, `walk`, `read_many`, empreintes, écriture SQLite, rotation,
résolution du dossier, attente du verrou du store), en trois endroits :

- **Mac** (M3 Max, `--release`, disque, `LocalVaultFiles<StdFileSystem>`) —
  test `measure_vault_snapshot` de `tests/e2e_vault_backup.rs`, ignoré par
  défaut ;
- **simulateur, premier plan** — un test d'intégration jetable, la vraie
  `CoordinatedVaultFiles`, chaque appel au port chronométré ;
- **l'app réelle sur le simulateur, en arrière-plan** — vault local amorcé
  (5 puis 2 500 feuilles), lancement à froid, puis Réglages au premier plan ;
  sortie de la console et journal `snapshot written in … s`.

Rust en debug sur le simulateur (`ensure-ffi-fresh.sh`), comme le jour du
symptôme. Simulateur jetable (`simulateur-jetable.sh`), rendu après.

#### Où passait le temps

| Phase | Mesuré | Verdict |
|---|---|---|
| clés iCloud de **chaque** entrée (`isUbiquitousItem`, `…DownloadingStatus`, `…HasUnresolvedConflicts`) | `walk` de 2 525 entrées dans l'app : **3 531 ms** avec, **26 ms** sans (premier plan) ; en arrière-plan, > 30 s avec, **27 ms** sans | **la cause** : un appel au démon iCloud par entrée, freiné en arrière-plan |
| deux `walk` par instantané (celui du `refresh`, puis celui de la capture) | 270–310 ms chacun pour 2 500 (premier plan) | le second est inutile |
| `VaultPaths.resolve` dans `readMany` : deux `realpath(3)` par fichier, dont un sur la racine | **690 ms** sur 1,5 s de `readMany` (2 500) | la racine et chaque dossier une seule fois suffisent |
| vérification iCloud de chaque fichier lu (`refusePlaceholder`) | 160–207 ms (2 500, premier plan) | même cause que la première ligne |
| résolution du dossier (`url(forUbiquityContainerIdentifier:)` + création) | 4–483 ms au passage, **hors** du temps journalisé | sur l'échéance : à faire avant |
| écriture SQLite | 2–50 ms (5) ; 10–28 ms (2 500) | sans objet |
| rotation (`inspect` du plus récent seulement, et seulement au-delà de 7) | ≤ 23 ms | sans objet |
| attente du verrou du store | 5–230 µs | sans objet |
| délai d'une coordination | aucun : l'accès commence en 2–3 ms | sans objet |

**Le temps CPU tranche.** Le fil de l'instantané consomme **16–45 ms de CPU**
à chaque passage (5 fichiers), quand le temps réel va de 35 ms à 2,9 s : les
passages lents **attendent**, ils ne calculent pas. Ce qu'ils attendent, ce
sont les réponses du démon iCloud, une par entrée et par clé — d'où un
« coût fixe » qui ne dépendait pas du nombre de fichiers mais de la charge du
système à ce moment-là. La charge de la machine hôte (moyenne de 30 à 980
pendant ces mesures, d’autres sessions compilant) l'amplifie : une app en
arrière-plan passe après tout le monde.

**Deux pistes écartées par la mesure.** Passer l'instantané en
`.userInitiated` l'a ralenti (4–19 s contre 0,09–2,4 s en `.utility`, mêmes
conditions) : la priorité reste `.utility`. Supprimer le journal SQLite et ne
synchroniser qu'une fois avant le renommage coûtait 2–6 ms de plus sur le Mac
(`sync_all` y est un `F_FULLFSYNC`) sans rien gagner ailleurs : abandonné.

#### Ce qui a changé

1. **Les clés iCloud ne sont demandées que pour un vault dans iCloud.**
   `CoordinatedVaultFiles` demande une fois, à sa création, si la racine est
   ubiquitaire ; sinon, rien de ce qu'elle contient ne l'est (un `walk` ne
   suit jamais un lien symbolique), et `walk`, `stat` et `readMany` s'en
   tiennent aux clés locales. La réponse est la même qu'avant —
   `notUbiquitous` —, l'index ne voit aucun changement.
2. **Un seul `walk` par opération du store.** `Lens` retient le `walk("")`
   jusqu'à la première écriture de Pinkha ; le `refresh` qui précède la
   capture la lui laisse (`drop_prefetch`, qui garde le `walk`, au lieu de
   `forget`).
3. **`VaultPaths.Resolver`** : `readMany` rend la racine et chaque dossier
   canoniques une fois par lot, et ne refait le chemin entier que pour un
   fichier qui est lui-même un lien symbolique. Mêmes réponses que `resolve`
   (test `theBatchResolverAgreesWithResolve`).
4. **Le dossier des instantanés est résolu à l'ouverture du vault**
   (`LibrarySnapshots.prepareVaultDestination`, depuis `VaultOpener`, hors du
   fil principal), puis de nouveau **après** chaque instantané — le suivant
   apprend ainsi qu'iCloud est arrivé, ou parti. Le passage en arrière-plan
   ne fait plus que lire la réponse.

#### Avant / après

| Cas | Avant | Après |
|---|---|---|
| Mac, 5 fichiers | 3,0–3,6 ms, 3 appels au port | 2,1–5,3 ms, **2 appels** |
| Mac, 2 500 fichiers | 83–125 ms | 91–135 ms (*) |
| simulateur, premier plan, 5 fichiers | 16–39 ms | 7–20 ms |
| simulateur, premier plan, 2 500 fichiers | **1,83–2,35 s** (`walk` 2 × 265–312 ms, `readMany` 1,11–1,56 s) | **0,65–0,69 s** (`walk` 30–42 ms, `readMany` 445–476 ms) |
| app, arrière-plan, 5 fichiers | 85 ms – **2,4 s** (+ 4–483 ms de dossier), charge de l'hôte 30–150 ; jusqu'à 17,8 s avec le seul correctif du `walk` | **14–263 ms** (+ < 1 ms de dossier), charge de l'hôte **435–980** |
| app, arrière-plan, 2 500 fichiers | **jamais fini** : le seul `walk` du `refresh` prend 27–28 s, l'app est suspendue avant d'écrire | **2,5–11,1 s**, tous écrits (charge de l'hôte 55–150) |

(*) Sur le Mac l'instantané n'a jamais été le problème : ~0,1 s pour 2 500
feuilles, un dixième de la cible d'une seconde. La différence avant/après y
tient dans le bruit ; le gain est côté hôte iOS.

#### La garde contre la régression

`a_snapshot_crosses_to_the_host_a_fixed_number_of_times`
(`tests/integration_ffi_vault_backup.rs`) compte les appels au port, pas les
millisecondes (#467) : un instantané d'un vault à jour fait **un `walk` et un
`read_many`**, rien d'autre, pour 3 comme pour 60 feuilles ; après des
modifications faites ailleurs, le même nombre d'appels pour 3 et pour 60. Les
deux `walk` d'avant la font échouer (vérifié). Côté Swift :
`aVaultOutsideICloudIsNotAskedForICloudKeys`, et le test du `Resolver`.

#### Ce qui reste

- ~~Un vault dans iCloud demande toujours les clés iCloud de chaque
  entrée~~ — traité par #481 (§ 3.7) ; mesures ci-dessous.
- ~~`readMany` reste ~0,45 s pour 2 500 fichiers au premier plan sur le
  simulateur : une coordination par fichier, exigée par Apple à l'intérieur
  du `prepare`~~ — toujours une coordination par fichier, mais accordées par
  lots (#482, § 1.6 ter) ; mesures ci-dessous.

#### Un vault dans iCloud, avant / après #481 (Mac)

La vraie `CoordinatedVaultFiles` et le vrai store Rust (`PinkhaApi`, liés à
un binaire jetable, `--release`), sur le dossier iCloud Drive jetable du
§ 3.7 : 2 526 entrées, dont 58 fichiers évincés (`brctl evict`) avant chaque
passage. « Arrière-plan » : le même binaire sous `taskpolicy -b`, la
politique d'arrière-plan de macOS (E/S et CPU bridés) — l'approximation la
plus proche, sur le Mac, d'une app iOS passée en arrière-plan. Charge de
l'hôte 12–300.

| Phase | Avant | Après |
|---|---|---|
| `walk` à froid (le premier après l'ouverture) | 5,4–7,9 s | 4,5–6,6 s (*) |
| `walk` ensuite | 2,9–5,6 s | **0,12–0,89 s** (***) |
| `refresh_vault(nil)` | 2,5–10,0 s | **0,12–0,19 s** |
| instantané (`snapshot_vault`) | 7,8–11,3 s | 3,3–4,1 s |
| dont `readMany` des 2 501 fichiers | 6,9–7,4 s | 3,6–4,3 s |
| **arrière-plan** — `walk` ensuite | 7,6–7,8 s | **0,24–0,30 s** |
| **arrière-plan** — `refresh_vault(nil)` | 6,6–23,5 s | **0,22–2,1 s** (**) |
| **arrière-plan** — instantané | 12,9–36,6 s | 4,6–15,5 s |
| **arrière-plan** — `readMany` | 7,3–9,2 s | 10,3–12,5 s |

(*) Le premier `walk` demande tout, comme avant : le registre est vide.
(**) 2,1 s : le premier `refresh` relisait les 48 fantômes arrivés entre-temps.
(***) Les 58 fichiers *dataless* sont redemandés à chaque `walk` (~1–3 ms
chacun) : 0,12–0,21 s sur cinq passages, 0,89 s sur un.

**Ce qui reste de l'instantané : les lectures coordonnées.** Mesuré à part,
dans le même dossier : 2 500 lectures coordonnées une à une dans un
`prepare` prennent **2,2–2,3 s** ; une seule lecture coordonnée du dossier
puis 2 500 lectures simples, **36 ms** ; les lectures simples seules,
66–245 ms. Dans iCloud Drive, chaque coordination parle au fournisseur de
fichiers. Remplacer la coordination par fichier par celle du dossier est une
question de correction autant que de vitesse (ce qu'Apple garantit à un
lecteur qui coordonne un dossier, et pas ses fichiers) : tranché par #482,
ci-dessous.

#### Les lectures d'un lot, avant / après #482 (Mac)

**Tranché** (§ 1.6 ter) : la lecture coordonnée du dossier **n'est pas
correcte** — elle ne fait attendre aucun écrivain des fichiers. La forme
retenue garde une lecture coordonnée **par fichier**, mais les accorde par
lots de 250 en un seul `coordinate(with:queue:byAccessor:)`.

**Les formes, mesurées seules** (binaire Swift jetable `-O`, le dossier
iCloud Drive jetable `pinkha-perf-20261216-482` : 2 500 `.md` de ~2,3 Kio en
25 étagères, 58 évincés par `brctl evict` ; 2 442 lus ; 2 ou 3 passages ;
charge de l'hôte 10–21) :

| 2 442 fichiers, iCloud Drive | premier plan | arrière-plan (`taskpolicy -b`) | correcte ? |
|---|---|---|---|
| lectures simples | 30–56 ms | 158–172 ms | non |
| une lecture coordonnée du dossier, lectures simples dedans | 33–67 ms | 79–157 ms | **non** (§ 1.6 ter) |
| `prepare` + un `coordinate(readingItemAt:)` par fichier (avant) | 2,11–3,05 s | 2,89–3,00 s | oui |
| **`coordinate(with:)`, une intention par fichier, lots de 250** (après) | **0,87–0,97 s** | **0,98–0,99 s** | oui |
| idem, un seul lot de 2 442 | 0,85–0,99 s | 1,04–1,08 s | oui |
| idem, lots de 100 | 0,98–1,09 s | — | oui |
| `prepare` + `coordinate(with:)` | 0,87–0,89 s | — | oui (`prepare` n'ajoute rien) |

Hors iCloud (dossier local, 2 500 fichiers) : `prepare` + un par fichier
151–156 ms, `coordinate(with:)` 162–165 ms — aucun gain, aucune perte. Le
gain vient du fournisseur de fichiers d'iCloud, qu'une coordination par
appel interroge.

**À travers le vrai store** (`PinkhaApi` + la vraie `CoordinatedVaultFiles`,
Rust `--release`, même dossier, 58 fichiers réévincés avant chaque passage,
deux passages en ordre inverse, 3 tours chacun ; charge de l'hôte 2,6–90) :

| Phase | Avant | Après |
|---|---|---|
| `readMany` des 2 500 fichiers | 2,21–3,12 s | **0,95–1,19 s** |
| instantané (`snapshot_vault`) | 2,30–2,51 s | **1,01–1,16 s** |
| `refresh_vault(nil)` | 0,03–0,27 s | 0,03–0,14 s (inchangé) |
| **arrière-plan** — `readMany` | 3,23–4,33 s | **1,22–1,34 s** |
| **arrière-plan** — instantané | 3,69–4,08 s | **1,56–1,95 s** |

Le premier `readMany` de chaque passage refuse les 47–57 fantômes et demande
leur téléchargement (c'est voulu, § 3.2) : les tours suivants les lisent.

**La garde** (#467 : des comptes, jamais des millisecondes) :
`readManyCoordinatesOncePerBatch` — 600 fichiers, **3** coordinations, **0**
par fichier ; un lot sans rien à lire n'en demande aucune. Et
`filesRewrittenDuringABatchAreReadWhole` : un autre fil réécrit 24 fichiers
**en place**, par morceaux de 1 Kio, sous coordination, pendant que
`readMany` tourne ; chaque fichier rendu a l'empreinte d'une des trois
versions écrites, le fantôme n'est jamais lu, aucun chemin ne manque. **Avec
la forme « dossier », ce test échoue** : 97 lectures déchirées en une
exécution (vérifié en remplaçant l'octroi, puis remis).

---

## 8. Découpage en PR

Chaque PR vise `device`, porte ses tests aux **trois niveaux** (CLAUDE.md,
« règle non négociable »), et met à jour `VAULT-FORMAT.md` § 20 ou ce
document quand elle tranche quelque chose.

> **XCUITest a été hors service du 2026-09-02 au 2026-12-16** (CLAUDE.md,
> « Sentry `debug` reste éteint », #477). Les PR de cette période ont eu la
> vérification sur l'appareil (colonne D) à la place du troisième niveau
> Swift ; il fonctionne de nouveau et peut maintenant leur être ajouté.

### 8.1 Les PR

| PR | Contenu | Unitaire | Intégration | E2E / UI | Dépend de |
|---|---|---|---|---|---|
| **R1** Rust — port élargi | `stat`, `walk`, `read_many`, octets, `write_atomic_if`, `VaultCondition` (`NotDownloaded`, `Changed`) ; défauts pour `Std`/`Memory` ; `MemoryFileSystem` sait simuler un fantôme, un conflit, un changement externe | contrat du port sur les deux FS ; défauts ≡ appels unitaires | `contract_repositories` inchangé, 150/150 | `e2e_vault_store` sur disque | #437 fusionnée |
| **R2** Rust — fantômes | `first_read` distingue `NotDownloaded` ; colonne `available` ; enregistrement provisoire ; refus d'écrire un fantôme | « un fantôme n'est pas une suppression » ; « une écriture sur un fantôme est refusée et ne touche rien » | contrat : vault à moitié fantôme, `list` les rend tous | e2e : un vault dont des fichiers « deviennent » fantômes puis reviennent, aucun id ne change | R1 |
| **R3** Rust — index incrémental | table `files`, `unresolved_links`, `refresh(paths)`, `load_leaf` ciblé, reconstruction complète gardée | diff (inchangé / changé / disparu / structurel) ; liens réparés sans relire | **propriété** : pour toute suite de changements externes, `refresh` incrémental ≡ `rebuild` complet (même index, à l'ordre près) — graine CI unique comme #434 | e2e disque + test de charge 2 500 feuilles (`#[ignore]`, mesure) | R1, R2 (même module `scan.rs` : à la suite) |
| **R4** Rust — garde d'empreinte et conflits | empreinte servie, `PinkhaError::Conflict`, `keep_both` (copie sans `id`) | une sauvegarde après un changement externe échoue sans rien écrire | contrat : la garde sur vault mémoire et disque ; SQLite non concerné | e2e : deux « appareils » (deux stores, un dossier) | R1 ; parallèle à R2/R3 |
| **R5** FFI — trait `VaultFiles` | UDL du § 1.3, `ForeignFileSystem`, `From<UnexpectedUniFFICallbackError>`, `Backend`, `open_vault`, `refresh_vault`, `vault_census`, refus des méthodes classiques | correspondance des erreurs (tableaux du § 1.4) | `tests/integration_ffi_vault.rs` : une implémentation **Rust** de `VaultFiles` (permise par `WithForeign`) qui délègue à `MemoryFileSystem` → tout le contrat à travers la frontière | e2e : `PinkhaApi::open_vault` sur disque, cycle complet | R1 (R3 pour `refresh_vault`, sinon bouchon) |
| **S1** Swift — `CoordinatedVaultFiles` | § 1.6 ; normalisation `.X.icloud` ; `rmdir` ; `trashItem` ; résolution sous la racine | Swift Testing : `NSError` → `VaultIoError`, normalisation des noms, refus de `..` | `PinkhaIntegrationTests` : `PinkhaApi.openVault` sur un dossier temporaire **à travers la vraie coordination** ; un second `NSFilePresenter` de test vérifie qu'il est notifié de nos écritures | UI : en attente | R5 |
| **S2** Swift — ouvrir un vault | `VaultRegistry` (bookmarks, conteneur, repli), `.fileImporter`, réglage, `PinkhaStore.connect/disconnect`, écran « accès perdu » | bookmark stale → recréé ; résolution impossible → `vaultUnreachable`, jamais un vault vide | bascule classique ↔ vault : la base classique est **identique à l'octet** après un aller-retour | UI : en attente | S1 |
| **S3** Swift — signaux | `VaultPresenter`, `NSMetadataQuery` (conteneur), `scenePhase`, rafales → `refresh_vault`, rechargement des VM | anti-rebond, ensemble de chemins sales, cycle de vie du presenter | un changement fait par un autre `NSFileCoordinator` (« autre processus » simulé) arrive dans `PinkhaStore` | UI : en attente | S1, R3 |
| **S4** Swift — conflits | bandeau, feuille de résolution, `NSFileVersion`, les trois gestes, conflit de la garde (R4) | ordre des opérations de résolution (appelants simulés) | une feuille changée sur disque pendant une rafale → choix proposé, rien d'écrasé | UI : en attente | R4, S3 |
| **S5** Swift — sonde corbeille | `TrashProbe` DEBUG (§ 5.3) | format du rapport | — | appareil seulement | **aucune** : peut partir dès aujourd'hui |
| **R6** purge selon la sonde | le tableau de décision du § 5.3 appliqué | — | contrat : purge refusée par vault « choisi » si décidé | — | S5 (résultats), S1 |
| **R7** instantanés du vault | `snapshot_vault`, rotation, « restaurer les manquantes », export, `LaunchCensus` par vault | rotation : jamais le dernier non vide ; restauration ne remplace jamais | instantané pris pendant une écriture : cohérent fichier par fichier | e2e : vault supprimé → restauré depuis l'instantané, toutes les feuilles par `id` | R5, R3 |
| **#481** Swift — clés iCloud d'un vault dans iCloud | registre des réponses, filtre `SF_DATALESS`, balayage des conflits, `recheckVaultLeaf` (§ 3.7) | plan du registre, échéance du balayage | `ICloudVaultKeysTests` : un iCloud simulé compte les allers-retours — zéro pour un `refresh` et un instantané d'un vault inchangé, 3 comme 60 feuilles ; fantôme jamais supprimé ; conflit qui survit à la réutilisation | D6 | #480 |
| **S6** Swift — le filet du vault dans l'app (#473) | instantané au passage en arrière-plan, `VaultBackupView` (liste, « restaurer les manquantes », export), relevé → restauration (§ 6.3, « Câblé dans S6 ») | cadence par série, dossier jamais dans le vault, modèle de la vue (service simulé) | `PinkhaApi.openVault` + `CoordinatedVaultFiles` : instantané → deux feuilles effacées → restaurées à l'octet, rien d'autre touché | UI : en attente ; D9 | R7, S2 |

### 8.2 Ce qui peut avancer en parallèle

```
jour 1 ─┬─ R1 ──┬─ R2 ── R3 ──────────┬─ S3 ── S4
        │       ├─ R4 ────────────────┘    │
        │       └─ R5 ── S1 ── S2 ─────────┘
        │                    └─ R6 ◄── résultats de S5
        └─ S5 (sonde, Swift seul) ──► passage D1 sur l'iPhone
                                  R7 après R5 + R3
```

- **S5 n'attend rien** : la sonde n'utilise que `FileManager`. La lancer
  d'abord donne la réponse du § 5 avant qu'on en ait besoin.
- R2 et R3 touchent le même module (`scan.rs`) : un seul agent, à la suite.
- R4 et R5 n'ont rien en commun après R1.

### 8.3 Vérifications sur l'iPhone de Gloire (session principale)

Chaque étape se fait sur une **build `device`** installée par
`run-on-device.sh`, avec un vault de **test** créé par l'app ou par Fichiers —
**jamais** de fichiers poussés par `devicectl` dans le conteneur (§ 9).

| # | Après | Quoi | Réussi si |
|---|---|---|---|
| D1 | S5 | protocole du § 5.3, cas T1–T8 | le JSON et les constats manuels remplissent le tableau de décision |
| D2 | S2 | choisir `iCloud Drive/Obsidian/<vault de test>` ; tuer l'app ; relancer ; écrire une feuille | l'accès revient sans redemande ; l'écriture apparaît dans Obsidian (Mac) ; le bookmark `.minimalBookmark` suffit |
| D3 | S1 | sur le Mac, créer 50 notes dans le vault Pinkha et dans le vault Obsidian ; sur l'iPhone, **sans les ouvrir**, journaliser `walk` | on sait enfin la forme d'un fantôme (`.X.icloud` ou nom réel + `notDownloaded`) dans les **deux** cas ; la Library les montre toutes, grisées |
| D4 | S3 | retester `NSMetadataQueryAccessibleUbiquitousExternalDocumentsScope` sur le vault Obsidian | on note si elle rend quelque chose sur iOS 26/27 |
| D5 | S3 | éditer une note dans Obsidian (Mac) pendant que Pinkha (iPhone) est ouvert sur une autre, puis sur la même | la Library se met à jour en < 5 s ; la feuille ouverte se recharge, ou propose le choix si l'on tapait |
| D6 | #481, #482 | protocole ci-dessous : un vault de **test** de 2 500 feuilles dans iCloud Drive, choisi sur l'iPhone ; une étagère évincée ; ouverture, arrière-plan, retour | `disagreements 0` à chaque ligne `iCloud walk` ; après le premier, `asked` = le nombre de fichiers évincés ; ligne `readMany` de l'instantané : `10 batches, 0 singles` ; `snapshot written` en arrière-plan sous 10 s ; aucun *app hang* chez Sentry |
| D7 | S4 | mode avion sur l'iPhone, éditer la même feuille sur le Mac et l'iPhone, rétablir le réseau | le conflit est montré ; chaque geste du § 4.4 donne le résultat attendu ; les versions résolues disparaissent du quota |
| D8 | S2 | activer le mode vault, l'utiliser, revenir au classique | `library_census()` classique identique à celui d'avant ; aucun instantané classique perdu |
| D9 | R7 + S6 (câblé) | passer en arrière-plan, attendre l'instantané ; le retrouver dans Fichiers (`Pinkha ▸ Snapshots ▸ Vault ▸ <clé>`) ; restaurer les manquantes (« … » › Backup) après en avoir jeté et purgé deux ; exporter et ouvrir la feuille de partage | les deux reviennent, rien d'autre n'est touché ; le compte rendu nomme les deux chemins et la copie `…-before-restore` |

#### D6 — mesurer un vault dans iCloud sur l'iPhone (#481)

Ce que le Mac ne peut pas dire : le temps d'un aller-retour au démon iCloud
sur l'iPhone, et si iOS marque chaque fantôme `SF_DATALESS`. **Jamais la
vraie bibliothèque** : un dossier de test dans iCloud Drive, choisi comme
vault. Le vault Pinkha par défaut ne se mesure qu'en lecture du journal,
sans rien y écrire.

1. **Sur le Mac**, créer le dossier de test (aucune donnée réelle) :

   ```sh
   D="$HOME/Library/Mobile Documents/com~apple~CloudDocs/pinkha-perf-$(date +%Y%m%d-%H%M%S)"
   mkdir "$D"
   for s in $(seq -w 1 25); do mkdir "$D/shelf-$s"
     for n in $(seq -w 1 100); do
       printf '# Perf leaf %s/%s\n\nTest only.\n' $s $n > "$D/shelf-$s/perf-leaf-$n.md"
     done
   done
   ```

   Attendre que le Finder ne montre plus de flèche d'envoi sur le dossier.
2. **Sur l'iPhone, dans Fichiers** : ouvrir le dossier ; sur `shelf-01`,
   appui long ▸ **Supprimer le téléchargement** (« *Remove Download* ») : ses
   100 fichiers deviennent des fantômes (TN3150).
3. **Sur le Mac**, ouvrir **Console**, choisir l'iPhone, filtrer
   `subsystem:com.gloiiire.pinkha category:vault`, lancer la diffusion.
4. **Sur l'iPhone**, build `device` (`run-on-device.sh`) ; Réglages ▸ vault ▸
   **choisir un dossier** ▸ le dossier de test. Noter le temps entre
   « Opening » et la Library affichée.
5. **Lire la ligne du premier `walk`** :
   `iCloud walk: 2525 entries, A asked, D dataless, N not downloaded,
   P placeholders, K disagreements, T ms`. Attendu : `A` = 2 500 (chaque
   fichier demandé une fois), **`K = 0`**, et soit `D = N = 100` (fantômes
   *dataless*), soit `P = 100` (fantômes `.X.icloud`, alors `A` = 2 400).
   `T` est le coût d'un aller-retour × `A` sur l'iPhone : le chiffre que le
   simulateur ne pouvait pas donner.
6. **Passer en arrière-plan** (écran d'accueil) et attendre ~30 s. Lire la
   ligne `walk` suivante (`asked` attendu = `D`, les seuls fichiers
   *dataless*) et `snapshot written in … s` (attendu sous 10 s).
   **Lire aussi la ligne de l'instantané** (#482) :
   `readMany: 2500 files, R read, G not downloaded, B batches, S singles, T ms`.
   Attendu : `R` = 2 400, `G` = 100, **`B` = 10** (une coordination par lot de
   250, jamais une par fichier), **`S` = 0** (aucun octroi refusé), et `T`
   **sous ~3 s** en arrière-plan — le Mac en fait 1,22–1,34 s sous
   `taskpolicy -b` (§ 7.3). `S > 0` dit qu'un lot a vu son octroi échouer (un fichier évincé
   entre le tri et l'octroi, ou sans réseau) : ses fichiers ont été relus un à
   un, rien n'est perdu, mais la ligne mérite d'être notée.
7. **Revenir dans l'app** : nouvelle ligne `walk`, même attendu que
   l'étape 6.
8. **Vault Pinkha par défaut** (lecture seule) : rebasculer sur lui et
   relever les mêmes lignes, sans rien modifier.
9. **Ranger** : mettre le dossier de test à la corbeille depuis le Finder
   (jamais `rm`), et revenir au vault d'avant.

**Si `K > 0`** : iOS ne marque pas certains fantômes `SF_DATALESS` ; la
ligne dit combien. Le registre ne les réutilise jamais, mais un fichier
évincé **après** le premier `walk` ne serait pas revu : il faut alors
redemander l'état de téléchargement à chaque `walk` (son coût, `T`, est
dans la même ligne). **Si `T` du premier `walk` dépasse quelques
secondes** : remplir le registre depuis la `NSMetadataQuery` pour le vault
Pinkha (§ 3.7, dernier paragraphe).

---

## 9. Risques de perte de données

**Ce qu'on garde en tête.** La bibliothèque de l'iPhone réel a disparu **trois
fois** : le 2026-09-02, entre le 2026-09-02 et le 2026-10-07, puis avant le
2026-11-30. Le sysdiagnose a montré un conteneur créé et restauré par le
service de fichiers de `devicectl`, sur un chemin où Apple connaît un bug
(FB13253099, FB13800727). D'où **la règle : on ne pousse jamais de données dans
le conteneur depuis le Mac** (CLAUDE.md, PRO-146). En phase 2 elle s'étend :
**ni vault, ni index, ni fichier de test** par `devicectl` ; les données de test
naissent dans l'app ou dans Fichiers.

| # | Risque | Effet | Parade |
|---|---|---|---|
| 1 | **Fantômes lus comme absents** | la moitié de la Library disparaît ; une écriture « recrée » un fichier | § 3.2 : un fantôme n'est pas une suppression ; écriture refusée ; test de propriété R2 |
| 2 | **Réécriture sur une source changée ailleurs** | les blocs édités ailleurs reprennent leur ancienne valeur, sans conflit visible | garde d'empreinte servie (§ 4.3), vérifiée **dans** le bloc d'écriture coordonnée |
| 3 | **iCloud propage une suppression** | un fichier détruit l'est partout | aucune suppression hors purge (#437) ; purge = `trashItem` ou refus (§ 5) ; `remove_empty_dir` par `rmdir`, jamais `removeItem` |
| 4 | **`trashItem` fait autre chose qu'annoncé sur iCloud** | une purge sans retour possible | sonde S5 **avant** d'activer la purge (R6) ; défaut : purge refusée |
| 5 | **Bookmark qui ne se résout plus** | l'app montre un vault vide ; l'utilisateur recrée ses notes ailleurs | jamais de repli silencieux ; écran « accès perdu » ; verdict `vaultUnreachable` (§ 2.3, § 6.4) |
| 6 | **Interblocage presenter ↔ coordination ↔ verrou de l'index** | l'app gèle ; le *watchdog* la tue au milieu d'une écriture | règles 1–6 du § 1.5 ; écriture atomique (temporaire + `replaceItemAt`) : un arrêt brutal laisse l'ancien texte ou le nouveau, jamais la moitié |
| 7 | **Presenter actif en arrière-plan** | l'app est tuée par le système (doc) | retrait à `.background`, retour + relecture à `.active` |
| 8 | **Résolution de conflit mal ordonnée** | une version perdue, ou des versions qui restent et mangent le quota | ordre Apple (§ 4.4) ; « garder les deux » par défaut quand l'utilisateur ferme la feuille sans choisir |
| 9 | **Deux appareils attribuent un `id` différent à la même note Obsidian** (première écriture simultanée) | conflit, puis des liens vers l'`id` perdant | à la première écriture, écrire comme `id` **l'id provisoire** déjà dérivé du chemin (`provisional_leaf_id`, UUID v5) : deux appareils écrivent le même. **Confirmé dans R2** : c'est déjà le cas — `claim_id` écrit l'`id` de l'enregistrement, qui est `provisional_leaf_id(id_path)` tant que le fichier n'en porte pas (test e2e `files_that_go_to_icloud_and_come_back…`) |
| 10 | **Instantanés du vault rangés dans le vault** | ils meurent avec lui | instantanés frères (§ 2.1, § 6.3) ; dernier non vide jamais supprimé |
| 11 | **Mode vault qui touche la base classique** | la bibliothèque de sept ans modifiée avant la migration | en mode vault `PinkhaApi` n'ouvre pas `pinkha.db` ; test S2 « identique à l'octet » ; D8 |
| 12 | **Index pris pour la vérité** | un index périmé masque un fichier | l'index reste jetable ; « Reconstruire l'index » dans les réglages ; propriété R3 incrémental ≡ complet |
| 13 | **Le vault supprimé depuis un autre appareil** (dossier jeté dans le Finder) | Library vide partout | `libraryVanished` (fantômes comptés comme présents) ; instantanés hors du vault ; « Supprimés récemment » d'iCloud |
| 14 | **Caches dans iCloud** | pas une perte, mais du quota et des conflits inutiles : le guide Apple dit « *Never store caches … in a user's iCloud storage* » | `.pinkha/passages/` (VAULT-FORMAT S7) devrait vivre dans `Caches/` de l'app, indexé par vault. À trancher avec R5 (§ 10) |
| 15 | **Casse des noms** | le guide Apple demande de supposer des noms sensibles à la casse et de ne jamais changer la casse d'un fichier | `name_key` replie déjà la casse pour comparer (VAULT-FORMAT § 3.4) ; un renommage qui ne change que la casse passe par un nom temporaire (c'est déjà ce que fait `write.rs`) |

---

## 10. Décisions (2026-12-16)

1. **Nom du dossier du vault Pinkha** : **`Documents/Library/`** — décidé
   par Gloire (Fichiers › Pinkha › Library).
2. **Imports désactivés en mode vault** pendant la phase 2 — tranché par la
   session principale : le mode vault est une option bêta, les imports y
   reviennent après la phase 2.
3. **Corbeille refusée** : déjà décidé par Gloire — l'élément reste dans
   `.trash/`, intact, et la purge renvoie une erreur ; jamais de suppression.
   Si la sonde montre que la corbeille ne marche pas pour un vault choisi, la
   purge y est refusée (proposition retenue), sans toucher aux autres vaults.
4. **Cache des versets** sorti du vault vers `Caches/` — tranché par la
   session principale, guide Apple à l'appui (un cache ne voyage pas par
   iCloud). VAULT-FORMAT S7 est à corriger dans la PR qui le déplace.

---

## 11. Sources

Lues le 2026-12-16. Pour developer.apple.com, la forme JSON
(`https://developer.apple.com/tutorials/data/documentation/<chemin>.json`),
dont le chemin reprend celui de la page ci-dessous.

**Foundation — coordination**

- `NSFileCoordinator` — https://developer.apple.com/documentation/foundation/nsfilecoordinator
- `coordinate(readingItemAt:options:error:byAccessor:)` — https://developer.apple.com/documentation/foundation/nsfilecoordinator/coordinate(readingitemat:options:error:byaccessor:)
- `coordinate(writingItemAt:options:error:byAccessor:)` — https://developer.apple.com/documentation/foundation/nsfilecoordinator/coordinate(writingitemat:options:error:byaccessor:)
- `coordinate(writingItemAt:options:writingItemAt:options:error:byAccessor:)` — https://developer.apple.com/documentation/foundation/nsfilecoordinator/coordinate(writingitemat:options:writingitemat:options:error:byaccessor:)
- `prepare(forReadingItemsAt:options:writingItemsAt:options:error:byAccessor:)` — https://developer.apple.com/documentation/foundation/nsfilecoordinator/prepare(forreadingitemsat:options:writingitemsat:options:error:byaccessor:)
- `coordinate(with:queue:byAccessor:)` — https://developer.apple.com/documentation/foundation/nsfilecoordinator/coordinate(with:queue:byaccessor:)
- `init(filePresenter:)` — https://developer.apple.com/documentation/foundation/nsfilecoordinator/init(filepresenter:)
- `item(at:didMoveTo:)` — https://developer.apple.com/documentation/foundation/nsfilecoordinator/item(at:didmoveto:)
- `item(at:willMoveTo:)` — https://developer.apple.com/documentation/foundation/nsfilecoordinator/item(at:willmoveto:)
- `ReadingOptions.withoutChanges`, `.forUploading` — https://developer.apple.com/documentation/foundation/nsfilecoordinator/readingoptions/withoutchanges, …/foruploading
- `WritingOptions.forDeleting`, `.forMoving`, `.forReplacing` — https://developer.apple.com/documentation/foundation/nsfilecoordinator/writingoptions/fordeleting, …/formoving, …/forreplacing

**Foundation — presenters**

- `NSFilePresenter` — https://developer.apple.com/documentation/foundation/nsfilepresenter
- `presentedItemOperationQueue` — https://developer.apple.com/documentation/foundation/nsfilepresenter/presenteditemoperationqueue
- `presentedItemDidChange()` — https://developer.apple.com/documentation/foundation/nsfilepresenter/presenteditemdidchange()
- `presentedSubitemDidChange(at:)` — https://developer.apple.com/documentation/foundation/nsfilepresenter/presentedsubitemdidchange(at:)
- `presentedSubitemDidAppear(at:)` — https://developer.apple.com/documentation/foundation/nsfilepresenter/presentedsubitemdidappear(at:)
- `presentedSubitem(at:didMoveTo:)` — https://developer.apple.com/documentation/foundation/nsfilepresenter/presentedsubitem(at:didmoveto:)
- `presentedSubitem(at:didGain:)` — https://developer.apple.com/documentation/foundation/nsfilepresenter/presentedsubitem(at:didgain:)
- `accommodatePresentedSubitemDeletion(at:completionHandler:)` — https://developer.apple.com/documentation/foundation/nsfilepresenter/accommodatepresentedsubitemdeletion(at:completionhandler:)
- `relinquishPresentedItem(toWriter:)` — https://developer.apple.com/documentation/foundation/nsfilepresenter/relinquishpresenteditem(towriter:)

**Foundation — iCloud, versions, corbeille**

- `NSMetadataQuery` — https://developer.apple.com/documentation/foundation/nsmetadataquery
- `searchScopes`, `operationQueue` — https://developer.apple.com/documentation/foundation/nsmetadataquery/searchscopes, …/operationqueue
- `NSMetadataQueryUbiquitousDocumentsScope` — https://developer.apple.com/documentation/foundation/nsmetadataqueryubiquitousdocumentsscope
- `NSMetadataQueryUbiquitousDataScope` — https://developer.apple.com/documentation/foundation/nsmetadataqueryubiquitousdatascope
- `NSMetadataQueryAccessibleUbiquitousExternalDocumentsScope` — https://developer.apple.com/documentation/foundation/nsmetadataqueryaccessibleubiquitousexternaldocumentsscope
- `NSMetadataQueryUpdateRemovedItemsKey` — https://developer.apple.com/documentation/foundation/nsmetadataqueryupdateremoveditemskey
- `NSMetadataUbiquitousItemDownloadingStatusKey` — https://developer.apple.com/documentation/foundation/nsmetadataubiquitousitemdownloadingstatuskey
- `NSMetadataUbiquitousItemHasUnresolvedConflictsKey` — https://developer.apple.com/documentation/foundation/nsmetadataubiquitousitemhasunresolvedconflictskey
- `URLUbiquitousItemDownloadingStatus` (`current`, `downloaded`, `notDownloaded`) — https://developer.apple.com/documentation/foundation/urlubiquitousitemdownloadingstatus
- `URLResourceValues.ubiquitousItemDownloadingStatus` — https://developer.apple.com/documentation/foundation/urlresourcevalues/ubiquitousitemdownloadingstatus
- `URLResourceKey.ubiquitousItemHasUnresolvedConflictsKey` — https://developer.apple.com/documentation/foundation/urlresourcekey/ubiquitousitemhasunresolvedconflictskey
- `FileManager.startDownloadingUbiquitousItem(at:)` — https://developer.apple.com/documentation/foundation/filemanager/startdownloadingubiquitousitem(at:)
- `FileManager.url(forUbiquityContainerIdentifier:)` — https://developer.apple.com/documentation/foundation/filemanager/url(forubiquitycontaineridentifier:)
- `FileManager.ubiquityIdentityToken` — https://developer.apple.com/documentation/foundation/filemanager/ubiquityidentitytoken
- `FileManager.trashItem(at:resultingItemURL:)` — https://developer.apple.com/documentation/foundation/filemanager/trashitem(at:resultingitemurl:)
- `FileManager.replaceItemAt(_:withItemAt:backupItemName:options:)` — https://developer.apple.com/documentation/foundation/filemanager/replaceitemat(_:withitemat:backupitemname:options:)
- `NSFileVersion` — https://developer.apple.com/documentation/foundation/nsfileversion
- `unresolvedConflictVersionsOfItem(at:)`, `currentVersionOfItem(at:)`, `removeOtherVersionsOfItem(at:)`, `replaceItem(at:options:)`, `isResolved`, `localizedNameOfSavingComputer` — https://developer.apple.com/documentation/foundation/nsfileversion/…

**Foundation — accès hors bac à sable**

- `URL.bookmarkData(options:includingResourceValuesForKeys:relativeTo:)` — https://developer.apple.com/documentation/foundation/url/bookmarkdata(options:includingresourcevaluesforkeys:relativeto:)
- `URL.init(resolvingBookmarkData:options:relativeTo:bookmarkDataIsStale:)` — https://developer.apple.com/documentation/foundation/url/init(resolvingbookmarkdata:options:relativeto:bookmarkdataisstale:)-3ic6f
- `URL.startAccessingSecurityScopedResource()` — https://developer.apple.com/documentation/foundation/url/startaccessingsecurityscopedresource()
- `NSURL.BookmarkCreationOptions.withSecurityScope` (macOS), `.minimalBookmark` — https://developer.apple.com/documentation/foundation/nsurl/bookmarkcreationoptions/withsecurityscope, …/minimalbookmark
- `NSURL.BookmarkResolutionOptions.withSecurityScope` (macOS) — https://developer.apple.com/documentation/foundation/nsurl/bookmarkresolutionoptions/withsecurityscope

**UIKit / SwiftUI**

- *Providing access to directories* — https://developer.apple.com/documentation/uikit/providing-access-to-directories
- `UIDocumentPickerViewController` — https://developer.apple.com/documentation/uikit/uidocumentpickerviewcontroller
- `init(forOpeningContentTypes:asCopy:)` — https://developer.apple.com/documentation/uikit/uidocumentpickerviewcontroller/init(foropeningcontenttypes:ascopy:)
- `fileImporter(isPresented:allowedContentTypes:allowsMultipleSelection:onCompletion:)` — https://developer.apple.com/documentation/swiftui/view/fileimporter(ispresented:allowedcontenttypes:allowsmultipleselection:oncompletion:)
- `fileDialogDefaultDirectory(_:)` — https://developer.apple.com/documentation/swiftui/view/filedialogdefaultdirectory(_:)

**Archives Apple**

- *The Role of File Coordinators and Presenters* — https://developer.apple.com/library/archive/documentation/FileManagement/Conceptual/FileSystemProgrammingGuide/FileCoordinators/FileCoordinators.html
- *iCloud File Management* — https://developer.apple.com/library/archive/documentation/FileManagement/Conceptual/FileSystemProgrammingGuide/iCloud/iCloud.html
- *Designing for Documents in iCloud* — https://developer.apple.com/library/archive/documentation/General/Conceptual/iCloudDesignGuide/Chapters/DesigningForDocumentsIniCloud.html
- *Resolving Document Version Conflicts* — https://developer.apple.com/library/archive/documentation/DataManagement/Conceptual/DocumentBasedAppPGiOS/ResolveVersionConflicts/ResolveVersionConflicts.html

**Forums Apple Developer**

- 689468 — *Querying imported files and folders* (2021–2024 ; DTS : FB9631965) — https://developer.apple.com/forums/thread/689468
- 709721 — NSMetadataQuery et bookmarks de dossier (2022, sans réponse) — https://developer.apple.com/forums/thread/709721
- 818723 — « Supprimés récemment », `.Trash`, enregistrement du *file provider* (mars 2026, DTS) — https://developer.apple.com/forums/thread/818723

**iCloud : coût des clés et fichiers *dataless*** (lus le 2026-12-16, #481)

- `FileManager.enumerator(at:includingPropertiesForKeys:options:errorHandler:)` — https://developer.apple.com/documentation/foundation/filemanager/enumerator(at:includingpropertiesforkeys:options:errorhandler:)
- `FileManager.contentsOfDirectory(at:includingPropertiesForKeys:options:)` — https://developer.apple.com/documentation/foundation/filemanager/contentsofdirectory(at:includingpropertiesforkeys:options:)
- `URL.resourceValues(forKeys:)` — https://developer.apple.com/documentation/foundation/url/resourcevalues(forkeys:)
- `NSURL.removeAllCachedResourceValues()` — https://developer.apple.com/documentation/foundation/nsurl/removeallcachedresourcevalues()
- `NSMetadataQuery.results`, `resultCount`, `NSMetadataItem` — https://developer.apple.com/documentation/foundation/nsmetadataquery/results, …/resultcount, https://developer.apple.com/documentation/foundation/nsmetadataitem
- TN3150, *Getting ready for dataless files* — https://developer.apple.com/documentation/technotes/tn3150-getting-ready-for-data-less-files
- Notes de version d'iOS et iPadOS 16.4 (105009536, fichiers *dataless* d'iCloud Drive) — https://developer.apple.com/documentation/ios-ipados-release-notes/ios-ipados-16_4-release-notes
- TN2336, *Handling version conflicts in the iCloud environment* — https://developer.apple.com/library/content/technotes/tn2336/_index.html
- `sys/stat.h` d'iPhoneOS27.3.sdk et MacOSX27.3.sdk : `SF_DATALESS 0x40000000` ; `chflags(2)`
- Quinn « The Eskimo! », *Checking if a URL is a directory* (Swift Forums, 2025) — https://forums.swift.org/t/checking-if-a-url-is-a-directory/13842
- Forum 783958 (2025, *external ubiquity container*, extrait de recherche : page non lue, 429) — https://developer.apple.com/forums/thread/783958
- DigUp PR 107 (octobre 2026, mesure tierce sur macOS 27) — https://github.com/ARahim3/DigUp/pull/107
- Eclectic Light, *macOS Sonoma has changed iCloud Drive radically* — https://eclecticlight.co/2023/10/25/macos-sonoma-has-changed-icloud-drive-radically/

**Lire un lot sous coordination** (lus le 2026-12-16, #482)

- `NSFileCoordinator.h` d'iPhoneOS27.3.sdk : commentaire de la section
  *Asynchronous File Coordination* (lecteur d'un dossier vs écrivains de son
  contenu) et doc de `prepareForReadingItemsAtURLs:…` (« *does not have
  exclusive access to the given items* »)
- `coordinate(with:queue:byAccessor:)` — https://developer.apple.com/documentation/foundation/nsfilecoordinator/coordinate(with:queue:byaccessor:)
- `NSFileAccessIntent`, `readingIntent(with:options:)` — https://developer.apple.com/documentation/foundation/nsfileaccessintent, https://developer.apple.com/documentation/foundation/nsfileaccessintent/readingintent(with:options:)
- `coordinate(readingItemAt:options:error:byAccessor:)` (règles d'attente fichier / dossier) — https://developer.apple.com/documentation/foundation/nsfilecoordinator/coordinate(readingitemat:options:error:byaccessor:)
- `prepare(forReadingItemsAt:options:writingItemsAt:options:error:byAccessor:)` — https://developer.apple.com/documentation/foundation/nsfilecoordinator/prepare(forreadingitemsat:options:writingitemsat:options:error:byaccessor:)
- `cancel()` — https://developer.apple.com/documentation/foundation/nsfilecoordinator/cancel()
- `ReadingOptions.immediatelyAvailableMetadataOnly` — https://developer.apple.com/documentation/foundation/nsfilecoordinator/readingoptions/immediatelyavailablemetadataonly
- `NSFileProviderExtension.startProvidingItem(at:completionHandler:)` — https://developer.apple.com/documentation/fileprovider/nsfileproviderextension/startprovidingitem(at:completionhandler:)
- TN3150 (`setiopolicy_np`, `IOPOL_MATERIALIZE_DATALESS_FILES_OFF`, `EDEADLK`) — https://developer.apple.com/documentation/technotes/tn3150-getting-ready-for-data-less-files
- `sys/resource.h` d'iPhoneOS27.3.sdk : `IOPOL_TYPE_VFS_MATERIALIZE_DATALESS_FILES`, `setiopolicy_np` (iOS 2.0+)
- *The Role of File Coordinators and Presenters* (archive, « *process batches of files* ») — https://developer.apple.com/library/archive/documentation/FileManagement/Conceptual/FileSystemProgrammingGuide/FileCoordinators/FileCoordinators.html
- Forum 802972, *Recursively walk a directory using File Coordination* (2025 ; lu par extraits de recherche : la page exige une vérification humaine) — https://developer.apple.com/forums/thread/802972
- Forum 734161, *NSFileCoordinator operations on a directory (and its content)* (2023, la même question, sans réponse) — https://developer.apple.com/forums/thread/734161
- Forum 764270, *Downloading files from iCloud* (DTS, 2024 : « *Applying a coordinated read on a folder … doesn't necessarily download the folder recursively* » ; conseille une coordination par fichier) — https://developer.apple.com/forums/thread/764270

**UniFFI 0.32** (le manuel en ligne a été réorganisé : lu à la source, étiquette
`v0.32.0`, version verrouillée 0.32.2)

- *Foreign traits* — https://github.com/mozilla/uniffi-rs/blob/v0.32.0/docs/manual/src/foreign_traits.md
- *Callback interfaces* — https://github.com/mozilla/uniffi-rs/blob/v0.32.0/docs/manual/src/types/callback_interfaces.md
- *Errors in UDL* — https://github.com/mozilla/uniffi-rs/blob/v0.32.0/docs/manual/src/udl/errors.md
- *Rust → Foreign calls* — https://github.com/mozilla/uniffi-rs/blob/v0.32.0/docs/manual/src/internals/foreign_calls.md
- Gabarit Swift `Protocol.swift` et `object_names` — https://github.com/mozilla/uniffi-rs/blob/v0.32.0/uniffi_bindgen/src/bindings/swift/templates/Protocol.swift, https://github.com/mozilla/uniffi-rs/blob/v0.32.0/uniffi_bindgen/src/bindings/swift/gen_swift/mod.rs

**Mesures** : § 7.2 — test Rust jetable et binaire Swift jetable, non commités,
sur le MacBook Pro M3 Max de l'auteur, macOS 27 bêta, le 2026-12-16.
