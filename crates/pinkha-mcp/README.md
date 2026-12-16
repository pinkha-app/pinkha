# pinkha-mcp

A local [Model Context Protocol](https://modelcontextprotocol.io/specification/2026-07-28) server that lets **Claude Desktop** read a Pinkha vault: the folder of Markdown files that holds a Pinkha library (also readable by Obsidian).

- **Transport**: stdio. Claude Desktop starts the binary and talks to it over stdin/stdout; logs go to stderr.
- **SDK**: [`rmcp`](https://docs.rs/rmcp), the official Rust SDK. It serves both the current stateless revision (2026-07-28) and the older `initialize` handshake.
- **Data**: the vault is opened with `MarkdownVaultStore` (the same store the app uses) over the real filesystem. Its index is a SQLite cache **outside** the vault, rebuildable from the files. Each call first catches the index up with the files, so edits made in Obsidian, in the app or by iCloud show up at the next call.
- **Read-only by default**, enforced at the filesystem port: without `--allow-writes` the server cannot change, move or delete a single file.

## Build and install

```bash
# from the repository root
cargo install --path crates/pinkha-mcp
# installs ~/.cargo/bin/pinkha-mcp
```

Or build without installing: `cargo build --release -p pinkha-mcp` (the binary lands in `target/release/pinkha-mcp`).

## Run

```bash
pinkha-mcp <vault-folder> [--allow-writes] [--cache-dir <folder>]
```

| Argument | Meaning |
|---|---|
| `<vault-folder>` | The vault. Pinkha's own folder on a Mac is `~/Library/Mobile Documents/iCloud~com~gloiiire~pinkha/Documents/Library`; a vault shared with Obsidian is `~/Library/Mobile Documents/iCloud~md~obsidian/Documents/<vault>`. |
| `--allow-writes` | Also expose `create_leaf` and `append_to_leaf`. |
| `--cache-dir <folder>` | Where the index lives. Default: `~/Library/Caches/pinkha-mcp` on macOS, `$XDG_CACHE_HOME/pinkha-mcp` (or `~/.cache/pinkha-mcp`) elsewhere. One subfolder per vault. A folder inside the vault is refused. |

The first launch reads the whole vault to build the index; later launches only read what changed.

## Claude Desktop

Claude Desktop reads its servers from `claude_desktop_config.json` (Settings → Developer → Edit Config):

- macOS: `~/Library/Application Support/Claude/claude_desktop_config.json`
- Windows: `%APPDATA%\Claude\claude_desktop_config.json`

Add a `pinkha` entry, with absolute paths:

```json
{
  "mcpServers": {
    "pinkha": {
      "command": "/Users/YOU/.cargo/bin/pinkha-mcp",
      "args": [
        "/Users/YOU/Library/Mobile Documents/iCloud~com~gloiiire~pinkha/Documents/Library"
      ]
    }
  }
}
```

Add `"--allow-writes"` to `args` to let Claude create leaves and append to them. Quit and reopen Claude Desktop; the tools appear under the `pinkha` connector. The server's stderr is written to `~/Library/Logs/Claude/mcp-server-pinkha.log`.

> iCloud may keep some files only in the cloud. The server reads them with plain file I/O, so it relies on macOS to download such a file when it is read: slow the first time, and impossible offline. For a vault Claude reads often, set the folder to « Keep Downloaded » in Finder (macOS 15+).

## Tools

| Tool | What it gives |
|---|---|
| `search` | Leaves by title, leaves by text (with a snippet), books and shelves matching a query — the app's search (`super_search`): accents, case and dashes are ignored. |
| `list_shelves` | Every shelf (folder), with its parent and path. |
| `list_books` | Every book (a folder of leaves with properties, described by a `.base` file). |
| `list_leaves` | The leaves of a shelf, or those at the vault's root. |
| `recent_leaves` | The most recently changed leaves, newest first. |
| `read_leaf` | A leaf's Markdown file **exactly as it is on disk**, with its SHA-256 fingerprint. |
| `query_book` | A book's rows through one of its views (filters, sorts, rollups): each row's leaf and its values keyed by column name. |
| `create_leaf` | *(with `--allow-writes`)* A new leaf in a shelf or at the root, with an optional Markdown body. |
| `append_to_leaf` | *(with `--allow-writes`)* Markdown added at the end of a leaf. It asks back the fingerprint `read_leaf` gave and writes nothing if the file changed since. |

Every result is JSON, both as `structuredContent` (with an `outputSchema`) and as text. A failure (bad id, a file still in iCloud, a stale fingerprint) is a tool error with a message the model can act on.

**What the server never does**: delete, trash or purge anything, touch `.obsidian/`, or serve the Compost (`.trash/`). Writes go through the store's guards: a leaf is rewritten from its previous text, so untouched blocks keep their bytes, and a save refuses if the file changed during the write. A locked leaf is refused.

## Tests

```bash
cargo test -p pinkha-mcp
```

Unit tests per tool on a copy of `utilities/docs/vault-samples/`; integration tests that drive the real binary over stdio in both protocol eras; end-to-end tests that edit, add and move files on disk behind a running server.
