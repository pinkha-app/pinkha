//! The index: a SQLite file the store can always throw away and rebuild by
//! reading the vault (`PINKHA-CLOUD.md` § 2, « SQLite devient un index »).
//!
//! It holds, per leaf, shelf and book, where its file is and what `list()`,
//! the library snapshot, search and sorts need without opening the file.
//! Each record is kept whole as JSON in a `data` column; the columns beside
//! it exist only to be queried. Two tables are not rebuilt from the files,
//! because the files cannot carry them, and losing them is what N1 and
//! § 9.1 already allow:
//!
//! - `block_ids`: the id a block had in the app, for the position-derived id
//!   the next read gives it (§ 8.2), so a block keeps its id across a save —
//!   valid for the text it was made for only (`block_ids_text`);
//! - `entries`: the id a book row had in the app when it differs from its
//!   leaf's id (in the vault, `Entry.id` = `Leaf.id`, § 9.1).
//!
//! The index never lives in the vault: a SQLite file synchronised by iCloud
//! gets corrupted, and `.pinkha/` is for caches the app can refetch (§ 2.6).

use std::collections::{BTreeMap, HashMap};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OptionalExtension, params};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::application::block_text::BlockText;
use crate::application::error::PinkhaError;
use crate::domain::book::{BookMeta, PropertyValue};
use crate::domain::leaf::{InlineText, LeafMeta};
use crate::domain::shelf::{Shelf, ShelfMeta};

use super::fs::{Download, EntryKind, FileStat};

/// The version of the index's schema. An index of another version is
/// rebuilt from the files at opening (PHASE-2-VAULT-APP § 7.1).
///
/// 17: a `.base` says which columns its leaves show (#673). No record holds
/// it: a book is read from its file.
/// 18: the text of each block is kept, so that a search reads no file (#813).
/// 16: a leaf's pictures, PDFs and videos are indexed (#659).
/// 12: a formula is its TeX, without its dollars.
/// 13: a comment and a note are their text.
/// 11: callouts are read.
/// 10: tags are indexed.
/// 9: a highlight is its text, without its signs.
/// 8: emphasis, reference links and bare addresses are read as the specs say.
/// 7: footnotes are indexed by their text, not by their source.
/// 6: sub-lists, quoted blocks and pictures are read where they were text.
/// 5: tables are indexed by the text of their cells, not by their source.
/// 4: inline code is a style of its own (VAULT-FORMAT § 24), so titles and
/// search texts indexed before hold its backticks.
/// 3: `BookRecord.next_book_id`. An older Pinkha may have indexed a `.base`
/// whose link another device wrote, and the file has not changed since.
pub const INDEX_VERSION: i32 = 18;

/// Where an item is: in the library, or in the compost.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Place {
    Live,
    Compost,
}

impl Place {
    fn as_str(self) -> &'static str {
        match self {
            Place::Live => "live",
            Place::Compost => "compost",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LeafRecord {
    pub id: Uuid,
    pub path: String,
    pub place: Place,
    /// False while the id is provisional (§ 5.2).
    pub has_stored_id: bool,
    /// The path a provisional id was derived from: reading the file again
    /// after a move must give the same id.
    pub id_path: String,
    pub shelf_id: Option<Uuid>,
    pub parent_leaf_id: Option<Uuid>,
    /// The book the leaf is a row of; for a composted leaf, the book whose
    /// folder it was discarded from (a deleted row).
    pub book_id: Option<Uuid>,
    pub title: Vec<InlineText>,
    pub cover: Option<String>,
    pub icon: Option<String>,
    pub created_at: String,
    pub published_at: String,
    pub updated_at: String,
    pub pinned_at: Option<String>,
    pub manual_order: Option<i32>,
    pub notion_id: Option<String>,
    pub deleted_at: Option<String>,
    /// The blocks as plain text, for search.
    pub body_text: String,
    /// The tags of the text and of the `tags` property.
    #[serde(default)]
    pub tags: Vec<String>,
    /// The files its pictures, PDFs and videos name: bare names
    /// (`<uuid>.png`, files of `_assets/`) and paths of the vault
    /// (`Folder/photo.png`). What a catch-up and a fetch look for (#659).
    #[serde(default)]
    pub files: Vec<String>,
    /// A row's values by column id (the Title column excepted).
    pub row_values: HashMap<Uuid, PropertyValue>,
    /// The file's text as last read or written, hashed: a different text on
    /// disk means the file changed outside the app.
    pub fingerprint: String,
    /// For a discarded leaf: the folder it lived in, when known. Pinkha
    /// mirrors that path in `.trash/`; Obsidian, as far as we know, does not
    /// (unverified), so the index remembers it (§ 20).
    #[serde(default)]
    pub origin_dir: Option<String>,
    /// False while the file is an iCloud placeholder (PHASE-2 § 3.2): the
    /// record is what the index knew before, or a provisional one, and the
    /// file is neither read nor written until it downloads.
    #[serde(default = "available_by_default")]
    pub available: bool,
    /// The id its file states, when another file holds that id and this
    /// one was given a provisional one (§ 5.1).
    #[serde(default)]
    pub claimed_id: Option<Uuid>,
}

fn available_by_default() -> bool {
    true
}

impl LeafRecord {
    pub fn meta(&self) -> LeafMeta {
        LeafMeta {
            id: self.id,
            cover: self.cover.clone(),
            icon: self.icon.clone(),
            title: self.title.clone(),
            updated_at: self.updated_at.clone(),
            created_at: self.created_at.clone(),
            // As in the SQLite store: empty means "follows created_at".
            published_at: if self.published_at.is_empty() {
                self.created_at.clone()
            } else {
                self.published_at.clone()
            },
            shelf_id: self.shelf_id,
            parent_leaf_id: self.parent_leaf_id,
            pinned_at: self.pinned_at.clone(),
            manual_order: self.manual_order,
        }
    }

    pub fn title_text(&self) -> String {
        self.title.iter().map(|r| r.content.as_str()).collect()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShelfRecord {
    pub id: Uuid,
    /// The folder.
    pub path: String,
    pub place: Place,
    /// False while the folder has no `.pinkha.yaml` (made in Obsidian).
    pub has_file: bool,
    pub parent_id: Option<Uuid>,
    pub name: String,
    pub icon: Option<String>,
    pub manual_order: Option<i32>,
    pub created_at: String,
    pub updated_at: String,
    pub deleted_at: Option<String>,
    /// The id its file states, when another folder holds that id and this
    /// one was given a provisional one (a copy made in Finder, § 5.1).
    #[serde(default)]
    pub claimed_id: Option<Uuid>,
}

impl ShelfRecord {
    pub fn shelf(&self) -> Shelf {
        Shelf {
            id: self.id,
            name: self.name.clone(),
            parent_id: self.parent_id,
            created_at: self.created_at.clone(),
            updated_at: self.updated_at.clone(),
            icon: self.icon.clone(),
            manual_order: self.manual_order,
        }
    }

    pub fn meta(&self) -> ShelfMeta {
        ShelfMeta::from(&self.shelf())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BookRecord {
    pub id: Uuid,
    /// The folder.
    pub path: String,
    /// The `.base` file.
    pub base_path: String,
    pub place: Place,
    pub title: Vec<InlineText>,
    pub cover: Option<String>,
    pub icon: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub deleted_at: Option<String>,
    pub notion_id: Option<String>,
    /// The id its file states, when another folder holds that id and this
    /// one was given a provisional one (a copy made in Finder, § 5.1).
    #[serde(default)]
    pub claimed_id: Option<Uuid>,
    /// `pinkha.order` of the `.base`: the Books tab's manual order.
    #[serde(default)]
    pub manual_order: Option<i32>,
    /// `pinkha.next_book` of the `.base`: the book read after this one.
    #[serde(default)]
    pub next_book_id: Option<Uuid>,
}

impl BookRecord {
    /// The book's metadata. Its publication date needs its rows, which the
    /// record does not hold: it follows the creation date until the store
    /// fills it in (`Vault::book_meta`).
    pub fn meta(&self) -> BookMeta {
        BookMeta {
            id: self.id,
            title: self.title.clone(),
            cover: self.cover.clone(),
            icon: self.icon.clone(),
            updated_at: self.updated_at.clone(),
            created_at: self.created_at.clone(),
            published_at: self.created_at.clone(),
            manual_order: self.manual_order,
        }
    }
}

/// How the app knows a book row, when the vault cannot say it (§ 9.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntryAlias {
    pub entry_id: Uuid,
    pub leaf_id: Uuid,
    /// The row was a table row without a leaf of its own in the app.
    pub tabular: bool,
}

pub struct Index {
    conn: Connection,
    /// How many [`Index::transaction`] calls are running: SQLite has no
    /// nested `BEGIN`, so an inner one joins the outer one.
    depth: std::cell::Cell<u32>,
}

fn db(e: rusqlite::Error) -> PinkhaError {
    PinkhaError::Db(e.to_string())
}

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS leaves (
    id TEXT PRIMARY KEY,
    path TEXT NOT NULL UNIQUE,
    place TEXT NOT NULL,
    stem_key TEXT NOT NULL,
    shelf_id TEXT,
    parent_leaf_id TEXT,
    book_id TEXT,
    notion_id TEXT,
    search_text TEXT NOT NULL,
    data TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS leaves_stem ON leaves(stem_key);
CREATE INDEX IF NOT EXISTS leaves_book ON leaves(book_id);
CREATE INDEX IF NOT EXISTS leaves_shelf ON leaves(shelf_id);
CREATE TABLE IF NOT EXISTS shelves (
    id TEXT PRIMARY KEY,
    path TEXT NOT NULL UNIQUE,
    place TEXT NOT NULL,
    data TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS books (
    id TEXT PRIMARY KEY,
    path TEXT NOT NULL UNIQUE,
    place TEXT NOT NULL,
    base_key TEXT NOT NULL,
    notion_id TEXT,
    data TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS links (
    source TEXT NOT NULL,
    target TEXT NOT NULL,
    PRIMARY KEY (source, target)
);
CREATE INDEX IF NOT EXISTS links_target ON links(target);
CREATE TABLE IF NOT EXISTS block_ids (
    leaf_id TEXT NOT NULL,
    derived TEXT NOT NULL,
    kept TEXT NOT NULL,
    PRIMARY KEY (leaf_id, derived)
);
CREATE TABLE IF NOT EXISTS block_ids_text (
    leaf_id TEXT PRIMARY KEY,
    fingerprint TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS block_texts (
    leaf_id TEXT PRIMARY KEY,
    folded TEXT NOT NULL,
    data TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS entries (
    book_id TEXT NOT NULL,
    position INTEGER NOT NULL,
    entry_id TEXT NOT NULL,
    leaf_id TEXT NOT NULL,
    tabular INTEGER NOT NULL,
    PRIMARY KEY (book_id, entry_id)
);
CREATE TABLE IF NOT EXISTS files (
    path TEXT PRIMARY KEY,
    kind TEXT NOT NULL,
    modified_ms INTEGER,
    size INTEGER,
    download TEXT NOT NULL,
    has_conflicts INTEGER NOT NULL DEFAULT 0,
    fingerprint TEXT
);
CREATE TABLE IF NOT EXISTS unresolved_links (
    source TEXT NOT NULL,
    stem_key TEXT NOT NULL,
    PRIMARY KEY (source, stem_key)
);
CREATE INDEX IF NOT EXISTS unresolved_key ON unresolved_links(stem_key);
";

/// What the index knew of a file at the last refresh: enough to tell,
/// from a `walk`, that it did not change (§ 7.1). `modified_ms` is `None`
/// for a file Pinkha just wrote: its date is not known yet, its bytes are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileRow {
    pub kind: EntryKind,
    pub modified_ms: Option<i64>,
    pub size: Option<u64>,
    pub download: Download,
    pub has_conflicts: bool,
    /// The SHA-256 of the bytes last read or written, when known.
    pub fingerprint: Option<String>,
}

/// Milliseconds since the Unix epoch, as the host passes dates (§ 1.3).
pub fn millis(time: Option<SystemTime>) -> Option<i64> {
    let since = time?.duration_since(UNIX_EPOCH).ok()?;
    i64::try_from(since.as_millis()).ok()
}

impl FileRow {
    pub fn of(stat: &FileStat, fingerprint: Option<String>) -> Self {
        Self {
            kind: stat.kind,
            modified_ms: millis(stat.modified),
            size: stat.size,
            download: stat.download,
            has_conflicts: stat.has_conflicts,
            fingerprint,
        }
    }

    /// True when `stat` says what this row says: the file did not change.
    pub fn matches(&self, stat: &FileStat) -> bool {
        self.kind == stat.kind
            && self.modified_ms.is_some()
            && self.modified_ms == millis(stat.modified)
            && self.size == stat.size
            && self.download == stat.download
            && self.has_conflicts == stat.has_conflicts
    }
}

fn kind_text(kind: EntryKind) -> &'static str {
    match kind {
        EntryKind::File => "file",
        EntryKind::Dir => "dir",
    }
}

fn to_json<T: Serialize>(value: &T) -> Result<String, PinkhaError> {
    Ok(serde_json::to_string(value)?)
}

fn from_json<T: DeserializeOwned>(text: &str) -> Result<T, PinkhaError> {
    Ok(serde_json::from_str(text)?)
}

fn uuid_text(id: Option<Uuid>) -> Option<String> {
    id.map(|u| u.to_string())
}

impl Index {
    /// Opens (or creates) the index at `path`; `":memory:"` for one that
    /// lives as long as the store.
    pub fn open(path: &str) -> Result<Self, PinkhaError> {
        let conn = Connection::open(path).map_err(db)?;
        if path != ":memory:" {
            conn.execute_batch("PRAGMA journal_mode=WAL;").map_err(db)?;
        }
        conn.execute_batch(SCHEMA).map_err(db)?;
        Ok(Self {
            conn,
            depth: std::cell::Cell::new(0),
        })
    }

    /// A second connection to the index at `path`, which only reads: it sees
    /// the last committed state while a refresh is running, without waiting
    /// for it. `None` for `":memory:"`, which is one connection's own.
    pub fn open_reader(path: &str) -> Result<Option<Self>, PinkhaError> {
        if path == ":memory:" {
            return Ok(None);
        }
        let conn = Connection::open(path).map_err(db)?;
        conn.execute_batch("PRAGMA query_only=ON;").map_err(db)?;
        Ok(Some(Self {
            conn,
            depth: std::cell::Cell::new(0),
        }))
    }

    /// Forgets every item, before a rebuild. The block ids and the row
    /// aliases stay: the files cannot give them back.
    pub fn clear_items(&self) -> Result<(), PinkhaError> {
        self.conn
            .execute_batch(
                "DELETE FROM leaves; DELETE FROM shelves; DELETE FROM books; DELETE FROM links;
                 DELETE FROM unresolved_links;",
            )
            .map_err(db)
    }

    /// The schema version this index was last built with (0: never).
    pub fn version(&self) -> Result<i32, PinkhaError> {
        self.conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .map_err(db)
    }

    pub fn set_version(&self, version: i32) -> Result<(), PinkhaError> {
        self.conn
            .execute_batch(&format!("PRAGMA user_version = {version}"))
            .map_err(db)
    }

    // ------------------------------------------------------------ files

    pub fn put_file(&self, path: &str, row: &FileRow) -> Result<(), PinkhaError> {
        self.conn
            .execute(
                "INSERT OR REPLACE INTO files
                    (path, kind, modified_ms, size, download, has_conflicts, fingerprint)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    path,
                    kind_text(row.kind),
                    row.modified_ms,
                    row.size.and_then(|s| i64::try_from(s).ok()),
                    row.download.as_str(),
                    row.has_conflicts,
                    row.fingerprint,
                ],
            )
            .map_err(db)?;
        Ok(())
    }

    /// The row of one path.
    pub fn file(&self, path: &str) -> Result<Option<FileRow>, PinkhaError> {
        Ok(self.files_where("path = ?1", path, "")?.remove(path))
    }

    /// The rows at `scope` and under it; every row for `""`.
    pub fn files_within(&self, scope: &str) -> Result<BTreeMap<String, FileRow>, PinkhaError> {
        let prefix = format!("{scope}/");
        self.files_where(
            "?1 = '' OR path = ?1 OR substr(path, 1, length(?2)) = ?2",
            scope,
            &prefix,
        )
    }

    fn files_where(
        &self,
        condition: &str,
        first: &str,
        second: &str,
    ) -> Result<BTreeMap<String, FileRow>, PinkhaError> {
        let sql = format!(
            "SELECT path, kind, modified_ms, size, download, has_conflicts, fingerprint
             FROM files WHERE {condition}"
        );
        let mut stmt = self.conn.prepare(&sql).map_err(db)?;
        let bound: Vec<&dyn rusqlite::ToSql> = if condition.contains("?2") {
            vec![&first, &second]
        } else {
            vec![&first]
        };
        let rows = stmt
            .query_map(bound.as_slice(), |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, Option<i64>>(2)?,
                    row.get::<_, Option<i64>>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, bool>(5)?,
                    row.get::<_, Option<String>>(6)?,
                ))
            })
            .map_err(db)?;
        let mut out = BTreeMap::new();
        for row in rows {
            let (path, kind, modified_ms, size, download, has_conflicts, fingerprint) =
                row.map_err(db)?;
            out.insert(
                path,
                FileRow {
                    kind: if kind == "dir" {
                        EntryKind::Dir
                    } else {
                        EntryKind::File
                    },
                    modified_ms,
                    size: size.and_then(|s| u64::try_from(s).ok()),
                    download: Download::parse(&download),
                    has_conflicts,
                    fingerprint,
                },
            );
        }
        Ok(out)
    }

    /// Forgets the rows at `scope` and under it; every row for `""`.
    pub fn forget_files_within(&self, scope: &str) -> Result<(), PinkhaError> {
        let prefix = format!("{scope}/");
        self.conn
            .execute(
                "DELETE FROM files
                 WHERE ?1 = '' OR path = ?1 OR substr(path, 1, length(?2)) = ?2",
                params![scope, prefix],
            )
            .map_err(db)?;
        Ok(())
    }

    /// Pinkha moved `from` to `to`: the rows follow, their dates unknown
    /// (the next refresh checks their bytes against their fingerprints).
    pub fn move_files(&self, from: &str, to: &str) -> Result<(), PinkhaError> {
        let moved = self.files_within(from)?;
        self.forget_files_within(from)?;
        self.forget_files_within(to)?;
        for (path, mut row) in moved {
            row.modified_ms = None;
            let rest = &path[from.len()..];
            self.put_file(&format!("{to}{rest}"), &row)?;
        }
        Ok(())
    }

    // ------------------------------------------------------------ unresolved links

    /// The names a leaf's links could not resolve, by name key (§ 7.1): a
    /// leaf of that name appearing makes the source resolve again.
    pub fn set_unresolved(&self, source: Uuid, keys: &[String]) -> Result<(), PinkhaError> {
        self.conn
            .execute(
                "DELETE FROM unresolved_links WHERE source = ?1",
                params![source.to_string()],
            )
            .map_err(db)?;
        for key in keys {
            self.conn
                .execute(
                    "INSERT OR IGNORE INTO unresolved_links (source, stem_key) VALUES (?1, ?2)",
                    params![source.to_string(), key],
                )
                .map_err(db)?;
        }
        Ok(())
    }

    pub fn unresolved_of(&self, source: Uuid) -> Result<Vec<String>, PinkhaError> {
        let mut stmt = self
            .conn
            .prepare("SELECT stem_key FROM unresolved_links WHERE source = ?1 ORDER BY stem_key")
            .map_err(db)?;
        let rows = stmt
            .query_map(params![source.to_string()], |row| row.get::<_, String>(0))
            .map_err(db)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(db)?);
        }
        Ok(out)
    }

    /// The leaves with a link they could not resolve to one of `keys`.
    pub fn sources_missing(&self, keys: &[String]) -> Result<Vec<Uuid>, PinkhaError> {
        let mut stmt = self
            .conn
            .prepare("SELECT source FROM unresolved_links WHERE stem_key = ?1")
            .map_err(db)?;
        let mut out: Vec<Uuid> = Vec::new();
        for key in keys {
            let rows = stmt
                .query_map(params![key], |row| row.get::<_, String>(0))
                .map_err(db)?;
            for row in rows {
                if let Ok(id) = Uuid::parse_str(&row.map_err(db)?)
                    && !out.contains(&id)
                {
                    out.push(id);
                }
            }
        }
        Ok(out)
    }

    // ------------------------------------------------------------ leaves

    pub fn put_leaf(&self, record: &LeafRecord) -> Result<(), PinkhaError> {
        let fold = |text: &str| {
            crate::application::text_fold::Folded::new(text)
                .as_str()
                .to_string()
        };
        let search = format!(
            "{}\n{}",
            fold(&record.title_text()),
            fold(&record.body_text)
        );
        let stem = super::paths::leaf_stem(super::paths::file_name(&record.path))
            .map(super::paths::name_key)
            .unwrap_or_default();
        self.conn
            .execute(
                "DELETE FROM leaves WHERE path = ?1 AND id <> ?2",
                params![record.path, record.id.to_string()],
            )
            .map_err(db)?;
        self.conn
            .execute(
                "INSERT OR REPLACE INTO leaves
                    (id, path, place, stem_key, shelf_id, parent_leaf_id, book_id, notion_id, search_text, data)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![
                    record.id.to_string(),
                    record.path,
                    record.place.as_str(),
                    stem,
                    uuid_text(record.shelf_id),
                    uuid_text(record.parent_leaf_id),
                    uuid_text(record.book_id),
                    record.notion_id,
                    search,
                    to_json(record)?,
                ],
            )
            .map_err(db)?;
        Ok(())
    }

    fn leaves_where(
        &self,
        condition: &str,
        args: &[&dyn rusqlite::ToSql],
    ) -> Result<Vec<LeafRecord>, PinkhaError> {
        let sql = format!("SELECT data FROM leaves WHERE {condition} ORDER BY path");
        let mut stmt = self.conn.prepare(&sql).map_err(db)?;
        let rows = stmt
            .query_map(args, |row| row.get::<_, String>(0))
            .map_err(db)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(from_json(&row.map_err(db)?)?);
        }
        Ok(out)
    }

    pub fn leaf(&self, id: Uuid) -> Result<Option<LeafRecord>, PinkhaError> {
        Ok(self
            .leaves_where("id = ?1", &[&id.to_string()])?
            .into_iter()
            .next())
    }

    pub fn leaf_at(&self, path: &str) -> Result<Option<LeafRecord>, PinkhaError> {
        Ok(self.leaves_where("path = ?1", &[&path])?.into_iter().next())
    }

    pub fn leaves(&self, place: Place) -> Result<Vec<LeafRecord>, PinkhaError> {
        self.leaves_where("place = ?1", &[&place.as_str()])
    }

    pub fn live_leaves_in_shelf(
        &self,
        shelf: Option<Uuid>,
    ) -> Result<Vec<LeafRecord>, PinkhaError> {
        match shelf {
            Some(id) => self.leaves_where("place = 'live' AND shelf_id = ?1", &[&id.to_string()]),
            None => self.leaves_where("place = 'live' AND shelf_id IS NULL", &[]),
        }
    }

    /// The rows of a book, live and composted.
    pub fn rows_of(&self, book: Uuid) -> Result<Vec<LeafRecord>, PinkhaError> {
        self.leaves_where("book_id = ?1", &[&book.to_string()])
    }

    /// `(published_at, created_at)` of each row of `book` in `place` — what
    /// a book's publication date needs, without decoding whole records
    /// (their text included) for every book of every listing.
    pub fn row_dates(
        &self,
        book: Uuid,
        place: Place,
    ) -> Result<Vec<(String, String)>, PinkhaError> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT coalesce(json_extract(data, '$.published_at'), ''),
                        coalesce(json_extract(data, '$.created_at'), '')
                   FROM leaves WHERE book_id = ?1 AND place = ?2",
            )
            .map_err(db)?;
        let rows = stmt
            .query_map(params![book.to_string(), place.as_str()], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })
            .map_err(db)?;
        rows.collect::<Result<_, _>>().map_err(db)
    }

    /// The leaves whose file is in `dir` or below.
    pub fn leaves_under(&self, dir: &str) -> Result<Vec<LeafRecord>, PinkhaError> {
        if dir.is_empty() {
            return self.leaves_where("1 = 1", &[]);
        }
        let prefix = format!("{dir}/");
        self.leaves_where("substr(path, 1, length(?1)) = ?1", &[&prefix])
    }

    pub fn live_leaves_with_stem(&self, stem_key: &str) -> Result<Vec<LeafRecord>, PinkhaError> {
        self.leaves_where("place = 'live' AND stem_key = ?1", &[&stem_key])
    }

    pub fn live_leaf_by_notion_id(&self, notion_id: &str) -> Result<Option<Uuid>, PinkhaError> {
        let mut found = self.leaves_where("place = 'live' AND notion_id = ?1", &[&notion_id])?;
        found.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
        Ok(found.first().map(|r| r.id))
    }

    /// Live leaves whose title or text contains `folded` (already folded).
    pub fn search_live_leaves(&self, folded: &str) -> Result<Vec<LeafRecord>, PinkhaError> {
        self.leaves_where("place = 'live' AND instr(search_text, ?1) > 0", &[&folded])
    }

    pub fn set_block_texts(&self, leaf: Uuid, texts: &[BlockText]) -> Result<(), PinkhaError> {
        let folded: Vec<String> = texts.iter().map(BlockText::folded).collect();
        self.conn
            .execute(
                "INSERT OR REPLACE INTO block_texts (leaf_id, folded, data) VALUES (?1, ?2, ?3)",
                params![leaf.to_string(), folded.join("\n"), to_json(&texts)?],
            )
            .map_err(db)?;
        Ok(())
    }

    /// The blocks of the live leaves where one of `folded` appears, under
    /// the ids the app knows them by.
    pub fn block_texts_holding(
        &self,
        folded: [&str; 2],
    ) -> Result<Vec<(Uuid, Vec<BlockText>)>, PinkhaError> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT leaves.id, json_extract(leaves.data, '$.fingerprint'), block_texts.data
                   FROM block_texts JOIN leaves ON leaves.id = block_texts.leaf_id
                  WHERE leaves.place = 'live'
                    AND (instr(block_texts.folded, ?1) > 0 OR instr(block_texts.folded, ?2) > 0)",
            )
            .map_err(db)?;
        let rows = stmt
            .query_map(params![folded[0], folded[1]], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })
            .map_err(db)?;
        let mut out = Vec::new();
        for row in rows {
            let (id, fingerprint, data) = row.map_err(db)?;
            let Ok(id) = Uuid::parse_str(&id) else {
                continue;
            };
            let mut texts: Vec<BlockText> = from_json(&data)?;
            let kept = self.block_ids(id, &fingerprint)?;
            for text in &mut texts {
                if let Some(kept) = kept.get(&text.block_id) {
                    text.block_id = *kept;
                }
            }
            out.push((id, texts));
        }
        Ok(out)
    }

    pub fn remove_leaf(&self, id: Uuid) -> Result<(), PinkhaError> {
        self.conn
            .execute(
                "DELETE FROM block_texts WHERE leaf_id = ?1",
                params![id.to_string()],
            )
            .map_err(db)?;
        self.conn
            .execute("DELETE FROM leaves WHERE id = ?1", params![id.to_string()])
            .map_err(db)?;
        self.conn
            .execute(
                "DELETE FROM links WHERE source = ?1",
                params![id.to_string()],
            )
            .map_err(db)?;
        self.conn
            .execute(
                "DELETE FROM unresolved_links WHERE source = ?1",
                params![id.to_string()],
            )
            .map_err(db)?;
        Ok(())
    }

    // ------------------------------------------------------------ links

    pub fn set_links(&self, source: Uuid, targets: &[Uuid]) -> Result<(), PinkhaError> {
        self.conn
            .execute(
                "DELETE FROM links WHERE source = ?1",
                params![source.to_string()],
            )
            .map_err(db)?;
        for target in targets {
            self.conn
                .execute(
                    "INSERT OR IGNORE INTO links (source, target) VALUES (?1, ?2)",
                    params![source.to_string(), target.to_string()],
                )
                .map_err(db)?;
        }
        Ok(())
    }

    /// What a leaf's file links to.
    pub fn links_from(&self, source: Uuid) -> Result<Vec<Uuid>, PinkhaError> {
        let mut stmt = self
            .conn
            .prepare("SELECT target FROM links WHERE source = ?1 ORDER BY target")
            .map_err(db)?;
        let rows = stmt
            .query_map(params![source.to_string()], |row| row.get::<_, String>(0))
            .map_err(db)?;
        let mut out = Vec::new();
        for row in rows {
            if let Ok(id) = Uuid::parse_str(&row.map_err(db)?) {
                out.push(id);
            }
        }
        Ok(out)
    }

    /// Every link and every unresolved name, sorted: for tests comparing
    /// two indexes.
    pub fn all_links(&self) -> Result<Vec<(String, String)>, PinkhaError> {
        let mut out = Vec::new();
        for sql in [
            "SELECT source, target FROM links ORDER BY source, target",
            "SELECT source, '?' || stem_key FROM unresolved_links ORDER BY source, stem_key",
        ] {
            let mut stmt = self.conn.prepare(sql).map_err(db)?;
            let rows = stmt
                .query_map([], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                })
                .map_err(db)?;
            for row in rows {
                out.push(row.map_err(db)?);
            }
        }
        Ok(out)
    }

    /// The leaves whose file links to one of `targets`.
    pub fn sources_linking_to(&self, targets: &[Uuid]) -> Result<Vec<Uuid>, PinkhaError> {
        let mut out: Vec<Uuid> = Vec::new();
        let mut stmt = self
            .conn
            .prepare("SELECT source FROM links WHERE target = ?1")
            .map_err(db)?;
        for target in targets {
            let rows = stmt
                .query_map(params![target.to_string()], |row| row.get::<_, String>(0))
                .map_err(db)?;
            for row in rows {
                if let Ok(id) = Uuid::parse_str(&row.map_err(db)?)
                    && !out.contains(&id)
                {
                    out.push(id);
                }
            }
        }
        Ok(out)
    }

    // ------------------------------------------------------------ block ids

    /// Remembers `derived → kept` for the leaf's text whose fingerprint is
    /// `text`: the ids a read of **that** text derives, mapped back to the
    /// ids the app holds.
    pub fn set_block_ids(
        &self,
        leaf: Uuid,
        text: &str,
        map: &HashMap<Uuid, Uuid>,
    ) -> Result<(), PinkhaError> {
        self.conn
            .execute(
                "DELETE FROM block_ids WHERE leaf_id = ?1",
                params![leaf.to_string()],
            )
            .map_err(db)?;
        for (derived, kept) in map {
            self.conn
                .execute(
                    "INSERT INTO block_ids (leaf_id, derived, kept) VALUES (?1, ?2, ?3)",
                    params![leaf.to_string(), derived.to_string(), kept.to_string()],
                )
                .map_err(db)?;
        }
        self.conn
            .execute(
                "INSERT OR REPLACE INTO block_ids_text (leaf_id, fingerprint) VALUES (?1, ?2)",
                params![leaf.to_string(), text],
            )
            .map_err(db)?;
        Ok(())
    }

    /// The `derived → kept` map of the leaf, when it was made for the text
    /// whose fingerprint is `text`; empty otherwise. A text changed
    /// elsewhere puts its blocks at other positions: the old map would give
    /// their ids to other blocks, and a load that saw the change would
    /// disagree with the next one (§ 4.4: invalidate the kept ids).
    pub fn block_ids(&self, leaf: Uuid, text: &str) -> Result<HashMap<Uuid, Uuid>, PinkhaError> {
        let made_for: Option<String> = self
            .conn
            .query_row(
                "SELECT fingerprint FROM block_ids_text WHERE leaf_id = ?1",
                params![leaf.to_string()],
                |row| row.get(0),
            )
            .optional()
            .map_err(db)?;
        if made_for.as_deref() != Some(text) {
            return Ok(HashMap::new());
        }
        let mut stmt = self
            .conn
            .prepare("SELECT derived, kept FROM block_ids WHERE leaf_id = ?1")
            .map_err(db)?;
        let rows = stmt
            .query_map(params![leaf.to_string()], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
            .map_err(db)?;
        let mut out = HashMap::new();
        for row in rows {
            let (derived, kept) = row.map_err(db)?;
            if let (Ok(d), Ok(k)) = (Uuid::parse_str(&derived), Uuid::parse_str(&kept)) {
                out.insert(d, k);
            }
        }
        Ok(out)
    }

    // ------------------------------------------------------------ entries

    pub fn set_entry_aliases(&self, book: Uuid, aliases: &[EntryAlias]) -> Result<(), PinkhaError> {
        self.conn
            .execute(
                "DELETE FROM entries WHERE book_id = ?1",
                params![book.to_string()],
            )
            .map_err(db)?;
        for (position, alias) in aliases.iter().enumerate() {
            self.conn
                .execute(
                    "INSERT OR REPLACE INTO entries (book_id, position, entry_id, leaf_id, tabular)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![
                        book.to_string(),
                        position as i64,
                        alias.entry_id.to_string(),
                        alias.leaf_id.to_string(),
                        alias.tabular,
                    ],
                )
                .map_err(db)?;
        }
        Ok(())
    }

    /// The book's rows as the app knows them, in the app's order.
    pub fn entry_aliases(&self, book: Uuid) -> Result<Vec<EntryAlias>, PinkhaError> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT entry_id, leaf_id, tabular FROM entries WHERE book_id = ?1 ORDER BY position",
            )
            .map_err(db)?;
        let rows = stmt
            .query_map(params![book.to_string()], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, bool>(2)?,
                ))
            })
            .map_err(db)?;
        let mut out = Vec::new();
        for row in rows {
            let (entry, leaf, tabular) = row.map_err(db)?;
            if let (Ok(entry_id), Ok(leaf_id)) = (Uuid::parse_str(&entry), Uuid::parse_str(&leaf)) {
                out.push(EntryAlias {
                    entry_id,
                    leaf_id,
                    tabular,
                });
            }
        }
        Ok(out)
    }

    // ------------------------------------------------------------ shelves

    pub fn put_shelf(&self, record: &ShelfRecord) -> Result<(), PinkhaError> {
        self.conn
            .execute(
                "DELETE FROM shelves WHERE path = ?1 AND id <> ?2",
                params![record.path, record.id.to_string()],
            )
            .map_err(db)?;
        self.conn
            .execute(
                "INSERT OR REPLACE INTO shelves (id, path, place, data) VALUES (?1, ?2, ?3, ?4)",
                params![
                    record.id.to_string(),
                    record.path,
                    record.place.as_str(),
                    to_json(record)?
                ],
            )
            .map_err(db)?;
        Ok(())
    }

    fn shelves_where(
        &self,
        condition: &str,
        args: &[&dyn rusqlite::ToSql],
    ) -> Result<Vec<ShelfRecord>, PinkhaError> {
        let sql = format!("SELECT data FROM shelves WHERE {condition} ORDER BY path");
        let mut stmt = self.conn.prepare(&sql).map_err(db)?;
        let rows = stmt
            .query_map(args, |row| row.get::<_, String>(0))
            .map_err(db)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(from_json(&row.map_err(db)?)?);
        }
        Ok(out)
    }

    pub fn shelf(&self, id: Uuid) -> Result<Option<ShelfRecord>, PinkhaError> {
        Ok(self
            .shelves_where("id = ?1", &[&id.to_string()])?
            .into_iter()
            .next())
    }

    pub fn shelf_at(&self, path: &str) -> Result<Option<ShelfRecord>, PinkhaError> {
        Ok(self
            .shelves_where("path = ?1", &[&path])?
            .into_iter()
            .next())
    }

    pub fn shelves(&self, place: Place) -> Result<Vec<ShelfRecord>, PinkhaError> {
        self.shelves_where("place = ?1", &[&place.as_str()])
    }

    pub fn shelves_under(&self, dir: &str) -> Result<Vec<ShelfRecord>, PinkhaError> {
        let prefix = format!("{dir}/");
        self.shelves_where("substr(path, 1, length(?1)) = ?1", &[&prefix])
    }

    pub fn remove_shelf(&self, id: Uuid) -> Result<(), PinkhaError> {
        self.conn
            .execute("DELETE FROM shelves WHERE id = ?1", params![id.to_string()])
            .map_err(db)?;
        Ok(())
    }

    // ------------------------------------------------------------ books

    pub fn put_book(&self, record: &BookRecord) -> Result<(), PinkhaError> {
        let base_key = super::paths::name_key(super::paths::file_name(&record.base_path));
        self.conn
            .execute(
                "DELETE FROM books WHERE path = ?1 AND id <> ?2",
                params![record.path, record.id.to_string()],
            )
            .map_err(db)?;
        self.conn
            .execute(
                "INSERT OR REPLACE INTO books (id, path, place, base_key, notion_id, data)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    record.id.to_string(),
                    record.path,
                    record.place.as_str(),
                    base_key,
                    record.notion_id,
                    to_json(record)?
                ],
            )
            .map_err(db)?;
        Ok(())
    }

    fn books_where(
        &self,
        condition: &str,
        args: &[&dyn rusqlite::ToSql],
    ) -> Result<Vec<BookRecord>, PinkhaError> {
        let sql = format!("SELECT data FROM books WHERE {condition} ORDER BY path");
        let mut stmt = self.conn.prepare(&sql).map_err(db)?;
        let rows = stmt
            .query_map(args, |row| row.get::<_, String>(0))
            .map_err(db)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(from_json(&row.map_err(db)?)?);
        }
        Ok(out)
    }

    pub fn book(&self, id: Uuid) -> Result<Option<BookRecord>, PinkhaError> {
        Ok(self
            .books_where("id = ?1", &[&id.to_string()])?
            .into_iter()
            .next())
    }

    pub fn book_at(&self, folder: &str) -> Result<Option<BookRecord>, PinkhaError> {
        Ok(self
            .books_where("path = ?1", &[&folder])?
            .into_iter()
            .next())
    }

    pub fn books(&self, place: Place) -> Result<Vec<BookRecord>, PinkhaError> {
        self.books_where("place = ?1", &[&place.as_str()])
    }

    pub fn live_books_with_base(&self, base_key: &str) -> Result<Vec<BookRecord>, PinkhaError> {
        self.books_where("place = 'live' AND base_key = ?1", &[&base_key])
    }

    pub fn books_under(&self, dir: &str) -> Result<Vec<BookRecord>, PinkhaError> {
        let prefix = format!("{dir}/");
        self.books_where("substr(path, 1, length(?1)) = ?1", &[&prefix])
    }

    pub fn live_book_by_notion_id(&self, notion_id: &str) -> Result<Option<Uuid>, PinkhaError> {
        let mut found = self.books_where("place = 'live' AND notion_id = ?1", &[&notion_id])?;
        found.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
        Ok(found.first().map(|r| r.id))
    }

    pub fn remove_book(&self, id: Uuid) -> Result<(), PinkhaError> {
        self.conn
            .execute("DELETE FROM books WHERE id = ?1", params![id.to_string()])
            .map_err(db)?;
        Ok(())
    }

    /// Runs `work` in one transaction: an index update is all or nothing.
    /// Inside another transaction, `work` joins it.
    pub fn transaction<T>(
        &self,
        work: impl FnOnce() -> Result<T, PinkhaError>,
    ) -> Result<T, PinkhaError> {
        self.attempt(|| work().map(Some))?
            .ok_or_else(|| PinkhaError::Db("transaction abandoned".into()))
    }

    /// Like [`Index::transaction`], but `Ok(None)` abandons the work too:
    /// everything it changed is rolled back.
    pub fn attempt<T>(
        &self,
        work: impl FnOnce() -> Result<Option<T>, PinkhaError>,
    ) -> Result<Option<T>, PinkhaError> {
        if self.depth.get() > 0 {
            return work();
        }
        self.conn.execute_batch("BEGIN").map_err(db)?;
        self.depth.set(1);
        let outcome = work();
        self.depth.set(0);
        match outcome {
            Ok(Some(value)) => {
                self.conn.execute_batch("COMMIT").map_err(db)?;
                Ok(Some(value))
            }
            Ok(None) => {
                self.conn.execute_batch("ROLLBACK").map_err(db)?;
                Ok(None)
            }
            Err(e) => {
                let _ = self.conn.execute_batch("ROLLBACK");
                Err(e)
            }
        }
    }
}
