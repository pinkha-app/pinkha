//! What each tool does, as plain synchronous Rust over the vault.
//!
//! ```text
//!   rmcp server (server.rs) ── JSON-RPC, schemas, stdio
//!          │
//!   Library (this file) ───── one method per tool, small serde outputs
//!          │
//!   use cases (pinkha::application) ── search, listings, book queries
//!          │
//!   MarkdownVaultStore ── index (SQLite, in the cache) + the vault's files
//! ```
//!
//! The data work belongs to the use cases (Rust-first, nothing duplicated
//! here). This layer only picks what to show and shapes it small: ids as
//! strings, titles as plain text, book values keyed by column name.
//!
//! Every call first catches the index up with the files
//! ([`MarkdownVaultStore::refresh`], incremental), so an edit made in
//! Obsidian or in the app is visible at the next call.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use pinkha::application::book_use_cases;
use pinkha::application::error::PinkhaError;
use pinkha::application::shelf_use_cases;
use pinkha::application::use_cases;
use pinkha::domain::book::{Book, Entry, PropertyType, PropertyValue};
use pinkha::domain::leaf::{BlockContent, InlineText, LeafMeta};
use pinkha::infrastructure::no_op_unit_of_work::NoOpUnitOfWork;
use pinkha::infrastructure::vault::dates::LocalZone;
use pinkha::infrastructure::vault::store::{
    Fingerprint, MarkdownVaultStore, StdFileSystem, VaultFileSystem,
};
use schemars::JsonSchema;
use serde::Serialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::config::Config;
use crate::read_only::ReadOnlyFileSystem;

/// How many items a listing returns when the caller does not say.
pub const DEFAULT_LIMIT: usize = 50;
/// The most a listing ever returns: a tool output stays readable.
pub const MAX_LIMIT: usize = 500;
/// The most Markdown one write may add (1 MiB).
pub const MAX_MARKDOWN_BYTES: usize = 1 << 20;

/// A failure a tool reports to the model, in words it can act on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolError(pub String);

impl std::fmt::Display for ToolError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ToolError {}

impl From<PinkhaError> for ToolError {
    fn from(error: PinkhaError) -> Self {
        ToolError(match error {
            PinkhaError::NotFound(id) => format!("nothing in the vault has the id {id}"),
            PinkhaError::NotDownloaded { path } => format!(
                "`{path}` is still in iCloud and not downloaded on this Mac: \
                 open it in Finder or in Pinkha, then try again"
            ),
            PinkhaError::Conflict { leaf_id } => format!(
                "leaf {leaf_id} changed on disk during the write, which was refused: \
                 call read_leaf again"
            ),
            other => other.to_string(),
        })
    }
}

impl From<std::io::Error> for ToolError {
    fn from(error: std::io::Error) -> Self {
        PinkhaError::Io(error).into()
    }
}

pub type ToolResult<T> = Result<T, ToolError>;

// ── Outputs ─────────────────────────────────────────────────────────────────

/// A leaf, as listings show it.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct LeafSummary {
    /// The leaf's id (UUID): what read_leaf takes.
    pub id: String,
    pub title: String,
    /// The Markdown file, relative to the vault.
    pub path: Option<String>,
    /// RFC 3339 date of the last change.
    pub updated_at: String,
}

/// A list of leaves, possibly cut at `limit`.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct LeafList {
    pub leaves: Vec<LeafSummary>,
    /// How many there were before the cut.
    pub total: usize,
}

/// A shelf: a folder of the vault.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct ShelfSummary {
    pub id: String,
    pub name: String,
    /// The enclosing shelf; none at the vault's root.
    pub parent_id: Option<String>,
    /// The folder, relative to the vault.
    pub path: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct ShelfList {
    pub shelves: Vec<ShelfSummary>,
}

/// A book: a folder of leaves with properties, described by a `.base` file.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct BookSummary {
    pub id: String,
    pub title: String,
    /// The book's folder, relative to the vault.
    pub path: Option<String>,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct BookList {
    pub books: Vec<BookSummary>,
}

/// A leaf whose text matched, with the passage around the match.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct ContentHit {
    pub leaf: LeafSummary,
    pub snippet: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct SearchResults {
    /// Leaves whose title matched.
    pub leaves_by_title: Vec<LeafSummary>,
    /// Leaves whose text matched (and not their title).
    pub leaves_by_content: Vec<ContentHit>,
    pub books: Vec<BookSummary>,
    pub shelves: Vec<ShelfSummary>,
}

/// A leaf's Markdown file, exactly as it is on disk.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct LeafMarkdown {
    pub id: String,
    pub title: String,
    pub path: String,
    /// SHA-256 of the file: what append_to_leaf asks back, to refuse a
    /// write over a file that changed since it was read.
    pub fingerprint: String,
    pub markdown: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct ViewSummary {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct PropertySummary {
    pub name: String,
    /// title, text, number, select, multi_select, date, checkbox, url,
    /// relation or rollup.
    pub kind: String,
}

/// One row of a book: a leaf and its property values.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct BookRow {
    pub id: String,
    /// The leaf that holds the row, readable with read_leaf.
    pub leaf_id: Option<String>,
    pub path: Option<String>,
    /// Column name → value. Empty cells are left out; a relation is a list
    /// of `{id, title}`, the rows it points to.
    pub values: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct BookRows {
    pub book: BookSummary,
    /// The view whose filters and sorts were applied; none when the book
    /// has no view (rows in file order).
    pub view: Option<ViewSummary>,
    pub views: Vec<ViewSummary>,
    pub properties: Vec<PropertySummary>,
    pub rows: Vec<BookRow>,
    /// How many rows the view holds before the cut at `limit`.
    pub total: usize,
}

/// What a write left on disk.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct Written {
    pub id: String,
    pub path: String,
    /// The file's new fingerprint, for a next append_to_leaf.
    pub fingerprint: String,
}

// ── The library ─────────────────────────────────────────────────────────────

/// The vault, its index, and whether writes are allowed.
pub struct Library {
    store: MarkdownVaultStore,
    files: Arc<dyn VaultFileSystem>,
    writable: bool,
}

impl Library {
    /// Opens the vault of `config` on the real disk. Without
    /// `allow_writes`, the files are reached through [`ReadOnlyFileSystem`].
    pub fn open(config: &Config) -> ToolResult<Self> {
        std::fs::create_dir_all(&config.cache_dir).map_err(|e| {
            ToolError(format!(
                "cannot create the cache folder `{}`: {e}",
                config.cache_dir.display()
            ))
        })?;
        let disk = StdFileSystem::new(config.vault.clone());
        let files: Arc<dyn VaultFileSystem> = if config.allow_writes {
            Arc::new(disk)
        } else {
            Arc::new(ReadOnlyFileSystem::new(disk))
        };
        let cache: Arc<dyn VaultFileSystem> =
            Arc::new(StdFileSystem::new(config.cache_dir.join("cache")));
        Self::open_on(
            files,
            &config.index_path(),
            Some(cache),
            config.allow_writes,
        )
    }

    /// Opens the vault behind `files`, with its index at `index_path`
    /// (`":memory:"` for one that lives as long as the library).
    pub fn open_on(
        files: Arc<dyn VaultFileSystem>,
        index_path: &Path,
        cache: Option<Arc<dyn VaultFileSystem>>,
        writable: bool,
    ) -> ToolResult<Self> {
        let store = MarkdownVaultStore::open_with_cache(
            files.clone(),
            &index_path.to_string_lossy(),
            Box::new(LocalZone),
            cache,
        )?;
        Ok(Self {
            store,
            files,
            writable,
        })
    }

    pub fn writable(&self) -> bool {
        self.writable
    }

    fn uow(&self) -> NoOpUnitOfWork<'_> {
        NoOpUnitOfWork::new(&self.store, &self.store, &self.store)
    }

    /// Catches the index up with what changed on disk since the last call.
    fn refresh(&self) -> ToolResult<()> {
        self.store.refresh(None)?;
        Ok(())
    }

    fn leaf_summary(&self, meta: LeafMeta) -> ToolResult<LeafSummary> {
        Ok(LeafSummary {
            path: self.store.leaf_path(meta.id)?,
            id: meta.id.to_string(),
            title: plain(&meta.title),
            updated_at: meta.updated_at,
        })
    }

    fn leaf_list(&self, metas: Vec<LeafMeta>, limit: Option<usize>) -> ToolResult<LeafList> {
        let total = metas.len();
        let leaves = metas
            .into_iter()
            .take(clamp(limit))
            .map(|m| self.leaf_summary(m))
            .collect::<ToolResult<_>>()?;
        Ok(LeafList { leaves, total })
    }

    fn shelf_summary(&self, meta: pinkha::domain::shelf::ShelfMeta) -> ToolResult<ShelfSummary> {
        Ok(ShelfSummary {
            path: self.store.shelf_path(meta.id)?,
            id: meta.id.to_string(),
            name: meta.name,
            parent_id: meta.parent_id.map(|p| p.to_string()),
        })
    }

    fn book_summary(&self, meta: pinkha::domain::book::BookMeta) -> ToolResult<BookSummary> {
        Ok(BookSummary {
            path: self.store.book_path(meta.id)?,
            id: meta.id.to_string(),
            title: plain(&meta.title),
            updated_at: meta.updated_at,
        })
    }

    // ── Reading ─────────────────────────────────────────────────────────────

    /// Titles, text, books and shelves matching `query`, as the app's search
    /// finds them (accents, case and dashes folded): `super_search`.
    pub fn search(&self, query: &str, limit: Option<usize>) -> ToolResult<SearchResults> {
        let query = query.trim();
        if query.is_empty() {
            return Err(ToolError("the query is empty".to_string()));
        }
        self.refresh()?;
        let found = use_cases::super_search(&self.uow(), query)?;
        let limit = clamp(limit);
        Ok(SearchResults {
            leaves_by_title: found
                .leaves_by_title
                .into_iter()
                .take(limit)
                .map(|m| self.leaf_summary(m))
                .collect::<ToolResult<_>>()?,
            leaves_by_content: found
                .leaves_by_content
                .into_iter()
                .take(limit)
                .map(|hit| {
                    Ok(ContentHit {
                        leaf: self.leaf_summary(hit.doc)?,
                        snippet: hit.snippet,
                    })
                })
                .collect::<ToolResult<_>>()?,
            books: found
                .books
                .into_iter()
                .take(limit)
                .map(|m| self.book_summary(m))
                .collect::<ToolResult<_>>()?,
            shelves: found
                .shelves
                .into_iter()
                .take(limit)
                .map(|m| self.shelf_summary(m))
                .collect::<ToolResult<_>>()?,
        })
    }

    /// Every shelf (folder), with its parent.
    pub fn list_shelves(&self) -> ToolResult<ShelfList> {
        self.refresh()?;
        let shelves = shelf_use_cases::list_shelves(&self.uow())?
            .into_iter()
            .map(|m| self.shelf_summary(m))
            .collect::<ToolResult<_>>()?;
        Ok(ShelfList { shelves })
    }

    /// Every book.
    pub fn list_books(&self) -> ToolResult<BookList> {
        self.refresh()?;
        let books = book_use_cases::list_books(&self.uow())?
            .into_iter()
            .map(|m| self.book_summary(m))
            .collect::<ToolResult<_>>()?;
        Ok(BookList { books })
    }

    /// The leaves of a shelf, or of the vault's root when `shelf_id` is none.
    pub fn list_leaves(
        &self,
        shelf_id: Option<&str>,
        limit: Option<usize>,
    ) -> ToolResult<LeafList> {
        let shelf = shelf_id.map(parse_id).transpose()?;
        self.refresh()?;
        let uow = self.uow();
        let metas = match shelf {
            Some(id) => {
                // A shelf that does not exist is an error, not an empty shelf.
                shelf_use_cases::get_shelf(&uow, id)?;
                use_cases::list_leaves_in_shelf(&uow, Some(id))?
            }
            None => use_cases::list_root_leaves(&uow)?,
        };
        self.leaf_list(metas, limit)
    }

    /// The most recently changed leaves, newest first.
    pub fn recent_leaves(&self, limit: Option<usize>) -> ToolResult<LeafList> {
        self.refresh()?;
        let mut metas = use_cases::list_leaves(&self.uow())?;
        metas.sort_by(|a, b| {
            b.updated_at
                .cmp(&a.updated_at)
                .then_with(|| plain(&a.title).cmp(&plain(&b.title)))
        });
        self.leaf_list(metas, Some(limit.unwrap_or(10)))
    }

    /// A leaf's file, byte for byte: the file is the source of truth, and
    /// it is what Obsidian shows too.
    pub fn read_leaf(&self, id: &str) -> ToolResult<LeafMarkdown> {
        let id = parse_id(id)?;
        self.refresh()?;
        let meta = use_cases::get_leaf_meta(&self.uow(), id)?;
        let path = self.live_leaf_path(id)?;
        let bytes = self.files.read_bytes(&path)?;
        let markdown = String::from_utf8(bytes.clone())
            .map_err(|_| ToolError(format!("`{path}` is not UTF-8 text")))?;
        Ok(LeafMarkdown {
            id: id.to_string(),
            title: plain(&meta.title),
            fingerprint: Fingerprint::of(&bytes).into_string(),
            path,
            markdown,
        })
    }

    /// A book's rows through one of its views (its filters and sorts, then
    /// its rollups): the first view unless `view_id` names another.
    pub fn query_book(
        &self,
        book_id: &str,
        view_id: Option<&str>,
        limit: Option<usize>,
    ) -> ToolResult<BookRows> {
        let book_id = parse_id(book_id)?;
        let view_id = view_id.map(parse_id).transpose()?;
        self.refresh()?;
        let uow = self.uow();
        let book = book_use_cases::get_book(&uow, book_id)?;
        let view = match view_id {
            Some(id) => Some(
                book.views
                    .iter()
                    .find(|v| v.id == id)
                    .ok_or_else(|| ToolError(format!("book {book_id} has no view {id}")))?,
            ),
            None => book.views.first(),
        };
        let entries: Vec<Entry> = match view {
            Some(view) => book_use_cases::query_with_rollups(&uow, book_id, view.id)?,
            None => book
                .entries
                .iter()
                .filter(|e| !e.is_deleted())
                .cloned()
                .collect(),
        };
        let total = entries.len();
        let rows = entries
            .iter()
            .take(clamp(limit))
            .map(|entry| self.book_row(&book, entry))
            .collect::<ToolResult<_>>()?;
        let summary = match book_use_cases::list_books(&uow)?
            .into_iter()
            .find(|m| m.id == book.id)
        {
            Some(meta) => self.book_summary(meta)?,
            None => return Err(PinkhaError::NotFound(book.id).into()),
        };
        Ok(BookRows {
            book: summary,
            view: view.map(|v| ViewSummary {
                id: v.id.to_string(),
                name: v.name.clone(),
            }),
            views: book
                .views
                .iter()
                .map(|v| ViewSummary {
                    id: v.id.to_string(),
                    name: v.name.clone(),
                })
                .collect(),
            properties: book
                .properties
                .iter()
                .map(|p| PropertySummary {
                    name: p.name.clone(),
                    kind: property_kind(&p.type_).to_string(),
                })
                .collect(),
            rows,
            total,
        })
    }

    fn book_row(&self, book: &Book, entry: &Entry) -> ToolResult<BookRow> {
        let mut values = BTreeMap::new();
        for property in &book.properties {
            let value = match entry.values.get(&property.id) {
                Some(PropertyValue::Relation(ids)) => Some(self.related(ids)),
                Some(value) => value_json(value),
                None => None,
            };
            if let Some(value) = value {
                values.insert(property.name.clone(), value);
            }
        }
        let path = match entry.leaf_id {
            Some(leaf) => self.store.leaf_path(leaf)?,
            None => None,
        };
        Ok(BookRow {
            id: entry.id.to_string(),
            leaf_id: entry.leaf_id.map(|l| l.to_string()),
            path,
            values,
        })
    }

    /// The rows a relation points to, with their titles: in a vault each
    /// row is a leaf, under the same id. A row that is gone keeps its id.
    fn related(&self, ids: &[Uuid]) -> Value {
        let uow = self.uow();
        Value::Array(
            ids.iter()
                .map(|id| match use_cases::get_leaf_meta(&uow, *id) {
                    Ok(meta) => json!({ "id": id.to_string(), "title": plain(&meta.title) }),
                    Err(_) => json!({ "id": id.to_string() }),
                })
                .collect(),
        )
    }

    // ── Writing (only with --allow-writes) ──────────────────────────────────

    fn ensure_writable(&self) -> ToolResult<()> {
        if self.writable {
            Ok(())
        } else {
            Err(ToolError(
                "pinkha-mcp is read-only: start it with --allow-writes".to_string(),
            ))
        }
    }

    /// A new leaf titled `title`, in a shelf or at the root, its body the
    /// given Markdown.
    pub fn create_leaf(
        &self,
        title: &str,
        shelf_id: Option<&str>,
        markdown: Option<&str>,
    ) -> ToolResult<Written> {
        self.ensure_writable()?;
        let title = title.trim();
        if title.is_empty() {
            return Err(ToolError("the title is empty".to_string()));
        }
        let shelf = shelf_id.map(parse_id).transpose()?;
        let body = markdown.map(checked_markdown).transpose()?.flatten();
        self.refresh()?;
        let uow = self.uow();
        if let Some(shelf) = shelf {
            shelf_use_cases::get_shelf(&uow, shelf)?;
        }
        let leaf = use_cases::create_leaf(&uow, title)?;
        if shelf.is_some() {
            use_cases::move_leaf_to_shelf(&uow, leaf.id, shelf)?;
        }
        if let Some(markdown) = body {
            use_cases::add_block(&uow, leaf.id, BlockContent::Raw { markdown })?;
        }
        self.written(leaf.id)
    }

    /// Adds Markdown at the end of a leaf. `fingerprint` is the one
    /// read_leaf gave: when the file changed since, nothing is written.
    pub fn append_to_leaf(
        &self,
        id: &str,
        markdown: &str,
        fingerprint: &str,
    ) -> ToolResult<Written> {
        self.ensure_writable()?;
        let id = parse_id(id)?;
        let markdown = checked_markdown(markdown)?
            .ok_or_else(|| ToolError("the Markdown to append is empty".to_string()))?;
        self.refresh()?;
        let path = self.live_leaf_path(id)?;
        let on_disk = Fingerprint::of(&self.files.read_bytes(&path)?).into_string();
        if on_disk != fingerprint.trim() {
            return Err(ToolError(format!(
                "`{path}` changed since it was read (Obsidian, the app or iCloud wrote it): \
                 nothing was written; call read_leaf again"
            )));
        }
        // Served as the editor's text: the save below goes through the
        // store's guard, which refuses if the file changes in between.
        let leaf = self.store.load_for_editing(id)?;
        if leaf.locked {
            return Err(ToolError(format!("leaf {id} is locked in Pinkha")));
        }
        // The Markdown is written as is, byte for byte (a raw block): the
        // next read parses it like any text typed in Obsidian.
        use_cases::add_block(&self.uow(), id, BlockContent::Raw { markdown })?;
        self.written(id)
    }

    fn written(&self, id: Uuid) -> ToolResult<Written> {
        let path = self.live_leaf_path(id)?;
        let fingerprint = Fingerprint::of(&self.files.read_bytes(&path)?).into_string();
        Ok(Written {
            id: id.to_string(),
            path,
            fingerprint,
        })
    }

    /// The file of a live leaf. A leaf in the Compost (`.trash/`) is not
    /// served: it is not part of the library.
    fn live_leaf_path(&self, id: Uuid) -> ToolResult<String> {
        match self.store.leaf_path(id)? {
            Some(path) if !path.starts_with(".trash/") => Ok(path),
            _ => Err(PinkhaError::NotFound(id).into()),
        }
    }
}

// ── Small helpers ───────────────────────────────────────────────────────────

fn clamp(limit: Option<usize>) -> usize {
    limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT)
}

fn parse_id(id: &str) -> ToolResult<Uuid> {
    Uuid::parse_str(id.trim())
        .map_err(|_| ToolError(format!("`{id}` is not an id (a UUID from a listing)")))
}

fn plain(runs: &[InlineText]) -> String {
    runs.iter().map(|r| r.content.as_str()).collect()
}

/// The Markdown of a write, trimmed of blank lines around it; `None` when
/// nothing is left.
fn checked_markdown(markdown: &str) -> ToolResult<Option<String>> {
    if markdown.len() > MAX_MARKDOWN_BYTES {
        return Err(ToolError(format!(
            "the Markdown is {} bytes; at most {MAX_MARKDOWN_BYTES} per write",
            markdown.len()
        )));
    }
    let trimmed = markdown.trim_matches(|c| c == '\n' || c == '\r');
    Ok((!trimmed.trim().is_empty()).then(|| trimmed.to_string()))
}

fn property_kind(kind: &PropertyType) -> &'static str {
    match kind {
        PropertyType::Title => "title",
        PropertyType::Text => "text",
        PropertyType::Number => "number",
        PropertyType::Selection(_) => "select",
        PropertyType::SelectionMultiple(_) => "multi_select",
        PropertyType::Date => "date",
        PropertyType::Checkbox => "checkbox",
        PropertyType::Url => "url",
        PropertyType::Relation { .. } => "relation",
        PropertyType::Rollup { .. } => "rollup",
    }
}

/// A cell as plain JSON; `None` for an empty one.
fn value_json(value: &PropertyValue) -> Option<Value> {
    match value {
        PropertyValue::Title(runs) => Some(json!(plain(runs))),
        PropertyValue::Text(text) | PropertyValue::Date(text) | PropertyValue::Url(text) => {
            (!text.is_empty()).then(|| json!(text))
        }
        PropertyValue::Number(n) => Some(json!(n)),
        PropertyValue::Selection(choice) => choice.as_ref().map(|c| json!(c)),
        PropertyValue::SelectionMultiple(choices) => Some(json!(choices)),
        PropertyValue::Checkbox(b) => Some(json!(b)),
        PropertyValue::Relation(ids) => Some(json!(
            ids.iter()
                .map(|id| json!({ "id": id.to_string() }))
                .collect::<Vec<_>>()
        )),
        PropertyValue::Empty => None,
    }
}

#[cfg(test)]
mod tests;
