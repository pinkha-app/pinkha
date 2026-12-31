# Pinkha

A personal note-taking app for iPhone and iPad: the fluidity of Craft, the
structure of Notion. Native SwiftUI on top of a Rust core.

[![CI](https://github.com/pinkha-app/pinkha/actions/workflows/ci.yml/badge.svg)](https://github.com/pinkha-app/pinkha/actions/workflows/ci.yml)
[![chaqaq on crates.io](https://img.shields.io/crates/v/chaqaq.svg)](https://crates.io/crates/chaqaq)
[![realm-codec on crates.io](https://img.shields.io/crates/v/realm-codec.svg)](https://crates.io/crates/realm-codec)

| | |
|---|---|
| **Try it** | [TestFlight public beta](https://testflight.apple.com/join/hGhCJJBM) |
| **Runs on** | iPhone and iPad, iOS 26.1 or later |
| **Version** | 1.0, not on the App Store yet |
| **Author** | Gloire Bikouta |

---

## The words Pinkha uses

Pinkha names things after a physical library rather than after a database.
The same words are used in the app, in the code and in the database tables.

| Pinkha | Means | Notion / Apple Notes |
|---|---|---|
| **Leaf** | a rich-text document | page, note |
| **Book** | a collection of leaves, with properties and views | database |
| **Shelf** | holds books and leaves | folder |
| **Library** | everything, the home tab | workspace |
| **Compost** | where discarded leaves wait | trash |

Full mapping and the action verbs (*take*, *bind*, *shelve*…):
[`utilities/docs/VOCABULARY.md`](utilities/docs/VOCABULARY.md).

---

## What the app does today

### Writing

- **Blocks**: text, six heading levels, quote, callout, to-do (open, in progress, done, cancelled), bulleted and
  numbered lists, code, table, formula, Mermaid diagram, comment, footnote, divider, sub-page, embedded book, web embed, passage of another leaf, image,
  PDF, video, verse. Blocks nest.
- **Inline styles**: bold, italic, underline, strikethrough, links, nine
  colours, highlight, formulas, inline notes, and comments that no shared or published leaf shows. Block colour too.
- **Markdown shortcuts while typing**: `# ` to `###### ` `> ` `!! ` `[ ] ` `- ` `* ` `1. ` `---`, three backticks for a code block, `` `code` `` for inline code. `| a | b |` then Return starts a table. `[text](url)` makes a link, `![text](url)` a picture, `[^1]` a footnote, `==text==` a highlight (`==🔴text==` for a colour), `#word` a tag, `[!warning] ` a callout with a title, `$x^2$` a formula, `$$` one on its own lines, `%%text%%` a comment, `%%` then Return one on its own lines, `^[text]` an inline note. Undo gives the typed characters back.
- **Slash menu**: `/` at the start of a block or after a space changes the block's type; it filters as you type, in English or French, accents ignored.
- **Undo and redo**, 1,000 levels. A burst of typing is one step.
- **Locked leaves**: lock a leaf to read it safely. Two settings, off by
  default, lock a leaf by itself when you leave it and show locked leaves in
  full text, without any controls; leaving that full text unlocks the leaf.
- **Images**: from Photos, the camera, Files or the pasteboard, kept at full
  resolution; resized by dragging their edge, a caption, full screen with zoom. HEIC photos are
  stored as JPEG, which Obsidian can show. No image or cover keeps where it
  was taken: GPS and place names are removed, without recompressing a JPEG.
- **Links to a heading**: long-press a heading to copy its link. It opens the
  leaf there; alone on its line, it can show the passage itself. In a vault,
  Obsidian's `[[Note#Heading]]`, `[[#Heading]]` and `![[Note#^block]]` do the
  same.
- **PDFs**: one page in the leaf, the whole document full screen, its white
  paper turned dark in dark mode unless you say otherwise.
- **Verses of La Bible ONT**: pick a passage from
  [ontbible.com](https://ontbible.com)'s public corpus. The block shows it the
  way the ONT reader does, keeps the text for offline reading, refreshes itself
  when the ONT publishes a new version, and always credits « La Bible ONT »
  with a link to the passage.
- **Icons**: any emoji or any SF Symbol. Long-press a people emoji to choose
  its skin tone; the picker remembers the last one, as the emoji keyboard does.

### Organising

- **Books** with typed properties (title, text, number, select, multi-select,
  date, checkbox, URL, relation, rollup) and views (table, board, calendar,
  gallery, list), each with its own filters and sort. The Books tab sorts
  them like the Library: by hand, name, creation, last change, or the date
  their latest page was published.
- **Properties in the leaf**: a leaf of a book shows its properties under its
  title and edits them there. The book chooses which: always, when filled, never.
- **Turning pages**: inside a book, swipe to the previous or next leaf. Give a
  book a next book, and the swipe goes on into it.
- **Shelves** nest. Leaves can be pinned, sorted by hand or by date.
- **Desk**: every leaf you open is kept as a card showing its page where you
  stopped reading. Cards live in groups; swipe one away, carry it to another
  place, pin it, select several across groups, sort them by book or by last
  opened. A leaf opens again at the exact line, in each group at its own.
- **Search** across leaves, books and shelves at once. It forgives accents,
  apostrophes and transliteration.

### Keeping it safe

| Protection | How |
|---|---|
| Automatic snapshots | every 6 hours, on going to the background; the last 7 kept, in iCloud Drive (visible in the Files app) or on the device when iCloud is off |
| Never lose the last good copy | the newest snapshot that still holds something is never rotated out |
| Restore from inside the app | *Library → … → Backup*; the current library is saved first, so a restore can be undone |
| Export | one `.zip`: a standard SQLite file, the images, a plain-text README |
| Launch check | each launch compares the library with the previous one and reports a vanished library |

### Moving in and out

- **Import** from Notion (sign in with Notion), Bear and Craft. All three are
  optional.
- **Share a leaf** as a `.pinkha` file (the leaf, its sub-pages, its images),
  which another Pinkha opens as a fresh copy. No server, no account.
- **Share as text** sends Markdown.
- **Publish to the web** (in progress, the server is not deployed yet): a
  leaf becomes a public page, readable by anyone with the link, with no
  account. Update it or unpublish it from any of your devices. See
  `utilities/docs/PUBLISH-API.md`.

---

## How it is built

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="utilities/docs/diagrams/architecture-dark.svg">
  <img src="utilities/docs/diagrams/architecture-light.svg" alt="The SwiftUI app, for iPhone and iPad, is split into six Swift packages that hold no data logic. It calls the Rust core through the UniFFI bridge, PinkhaApi: one call per user action, with large values crossing as JSON. Inside the Rust core, the use cases (leaves, books, shelves, search, share, trash, verses) use the domain, pure types with no storage, which re-exports chaqaq, the rich-text engine published on crates.io. The core reads and writes the library in SQLite on the device. When the app goes to the background, SQLite is snapshotted to iCloud Drive, every 6 hours, with the cover images. The core also reaches two optional outside services: notion-proxy, an AWS Lambda that keeps the Notion secret out of the app, for the Notion import; and ontbible.com/corpus/ for verse blocks.">
</picture>

**One rule above the others: data work belongs to Rust, never to Swift.**
Searching, filtering, bulk changes, anything that touches storage is a Rust use
case behind one FFI call. Swift formats and displays.

### The Rust side — Clean Architecture

The dependency rule runs one way:

```
ffi  →  infrastructure  →  application  →  domain  →  chaqaq
```

| Layer | Folder | Holds |
|---|---|---|
| **domain** | `src/domain/` | `Leaf`, `Block`, `Book`, `Shelf`: pure types, no storage |
| **application** | `src/application/` | repository traits (ports) and use cases |
| **infrastructure** | `src/infrastructure/` | SQLite stores, the ONT corpus client, the Markdown vault (in progress) |
| **extractors** | `src/extractors/` | Notion, Bear, Craft imports |
| **ffi** | `src/ffi/`, `src/pinkha.udl` | `PinkhaApi`: the composition root, the only place that knows concrete stores |

Use cases depend on traits (`&dyn LeafRepository`), never on a store. That is
what lets a second storage engine arrive without touching them (see below).

### The Swift side — six packages

| Package | Role |
|---|---|
| `PinkhaFFI` | the generated bindings and Codable mirrors of the Rust types |
| `PinkhaCore` | the store, settings, backups, error handling |
| `PinkhaDesignSystem` | shared UI components |
| `PinkhaRichText` | the rich-text editor (a `UITextView` bridged to SwiftUI) |
| `PinkhaComposer` | sheets and creation flows |
| `PinkhaFeatures` | Leaf, Book, Library, Search and Import screens |

The app target itself holds only the composition root (`app/Sources/App/`).

### The workspace

| Crate | What it is | |
|---|---|---|
| `pinkha` | the core of the app | |
| [`chaqaq`](https://crates.io/crates/chaqaq) | rich-text editing engine: styles, Unicode cursor and selection, undo/redo, inline Markdown parser | MIT OR Apache-2.0 |
| [`realm-codec`](https://crates.io/crates/realm-codec) | reads and writes Realm v9 files; powers the Craft import | MIT OR Apache-2.0 |
| `pinkha-mcp` | a local MCP server, so that Claude can read a Pinkha library | MIT OR Apache-2.0 |

---

## In progress: a Markdown vault

> **This is a work in progress. Today, the library lives in SQLite.**

Pinkha is moving towards a folder of Markdown files as the source of truth,
readable in Obsidian. SQLite would then only be an index, rebuilt from the
files.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="utilities/docs/diagrams/vault-dark.svg">
  <img src="utilities/docs/diagrams/vault-light.svg" alt="The target design, in progress. The SwiftUI app, over the same Rust core, will reach the MarkdownVaultStore; wiring the app to it is phase 2, in progress. The MarkdownVaultStore, merged in phase 1, passes the same contract as the SQLite stores. It keeps a SQLite index current, an index only, rebuilt from the files. It writes the vault and never deletes a file. The vault is a folder of Markdown: Shelf/Leaf.md, Book/*.base, and a .trash folder that is the Compost. Obsidian, a text editor or the Files app open the same files. The vault lives in iCloud Drive or in a folder the user picks.">
</picture>

| Phase | What | State |
|---|---|---|
| 0 | the file format, checked in Obsidian | done — [`VAULT-FORMAT.md`](utilities/docs/VAULT-FORMAT.md) |
| 1 | Rust: leaf and book codecs, `MarkdownVaultStore`, `.trash/` as the Compost | merged, not used by the app yet |
| 2 | the app on the vault, behind an option, off by default | in progress — [`PHASE-2-VAULT-APP.md`](utilities/docs/PHASE-2-VAULT-APP.md) |
| 3 | migrating an existing library to files | planned |
| 4 | Claude reading the vault locally | planned |

The whole plan: [`utilities/docs/PINKHA-CLOUD.md`](utilities/docs/PINKHA-CLOUD.md).

---

## Tests

| Level | Rust | Swift |
|---|---|---|
| Unit | in each module (`#[cfg(test)]`) | `app/Tests/Unit/` — Swift Testing |
| Integration | `tests/integration_*`, plus one contract suite every store must pass | `app/Tests/Integration/` — Swift through the real FFI, on a temporary database |
| End to end | `tests/e2e_*` | `app/Tests/UI/` — XCUITest, run locally (it needs a logged-in graphical session, so not in CI) |

About 1,090 Rust tests and 570 Swift tests. CI gates Rust line coverage at 89%
and fails if the generated Swift bindings are out of date.

---

## Getting started

```bash
cargo test                      # every Rust test
cargo test -p chaqaq            # the editor crate only

./build-xcframework.sh          # build the Rust core for iOS (needed before Xcode)

cd app && xcodegen generate && ruby ../utilities/scripts/patch-app-icon.rb
open Pinkha.xcodeproj
```

The app needs `app/Config/Secrets.xcconfig` (not in the repository). Copy
[`app/Config/Secrets.xcconfig.example`](app/Config/Secrets.xcconfig.example)
and fill it in.

After changing `src/pinkha.udl` or `src/ffi/`, regenerate the bindings:

```bash
cargo build
cargo run --bin uniffi-bindgen -- generate --library target/debug/libpinkha.dylib \
    --language swift --out-dir swift-bindings/
mv swift-bindings/pinkha.swift app/Packages/PinkhaFFI/Sources/PinkhaFFI/
```

### Contributor setup

```bash
./utilities/scripts/setup-aliases.sh          # git aliases: new-feature, new-fix…
./utilities/scripts/install-hooks.sh          # pre-commit: cargo fmt + clippy
./utilities/scripts/generate-shell-aliases.sh && source ~/.zpinkha-alias.zsh
```

| Command | Does |
|---|---|
| `pinkha-iphone` | build, install and launch on the connected iPhone |
| `pinkha-sim` | the same on a simulator |
| `pinkha-both` | both at once |
| `pinkha-alias` | regenerate the commands after adding a script |

Every executable script in `utilities/scripts/` and `.github/scripts/` gets a
`pinkha-<name>` command.

---

## From a branch to the App Store

Each permanent branch names who receives the build.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="utilities/docs/diagrams/delivery-dark.svg">
  <img src="utilities/docs/diagrams/delivery-light.svg" alt="A short-lived branch (feature, fix, docs…) is merged by pull request, with CI green, into device: the developer's own iPhone, with no upload to Apple. device is promoted to dev, TestFlight's internal group; dev to beta-test, TestFlight's invited testers after beta review; and beta-test to app-store, submitted to App Review and then to the public.">
</picture>

- **`device` exists because Apple limits uploads per day.** Work collects there
  for free; only a promotion spends an upload.
- **No step is skipped.** `branch-policy.yml` enforces the order.
- **Delivery** is one workflow, `livraison.yml`, on a self-hosted runner with
  Xcode 27. It talks to App Store Connect through
  [`pommier`](https://github.com/gloiiire/pommier). Builds are numbered by date
  (`YYMMDD.hhmm`, UTC).

---

## CI and security

| Job | Checks |
|---|---|
| Rust tests | clippy with warnings as errors, bindings up to date, tests, 89% coverage |
| Swift tests | unit and integration tests on a throwaway simulator (self-hosted runner) |
| Cargo audit | known vulnerabilities in dependencies |
| Delivery scripts | the Python delivery scripts' own tests |
| Delivery dry run | `pommier` against App Store Connect, read-only |

Branch protection, secret scanning with push protection, and Dependabot are on.

The Notion import signs in with OAuth. Notion's client secret never ships in the
app: a small proxy, [`notion-proxy`](https://github.com/pinkha-app/notion-proxy)
on AWS Lambda, exchanges the code for the user's token, which the app keeps in
the Keychain.

---

## License

- **Pinkha**: not decided yet.
- **chaqaq**, **realm-codec**, **pinkha-mcp**: MIT OR Apache-2.0.
