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
//!   the next read gives it (§ 8.2), so a block keeps its id across a save;
//! - `entries`: the id a book row had in the app when it differs from its
//!   leaf's id (in the vault, `Entry.id` = `Leaf.id`, § 9.1).
//!
//! The index never lives in the vault: a SQLite file synchronised by iCloud
//! gets corrupted, and `.pinkha/` is for caches the app can refetch (§ 2.6).

use std::collections::HashMap;

use rusqlite::{Connection, params};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::application::error::PinkhaError;
use crate::domain::book::{BookMeta, PropertyValue};
use crate::domain::leaf::{InlineText, LeafMeta};
use crate::domain::shelf::{Shelf, ShelfMeta};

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
}

impl BookRecord {
    pub fn meta(&self) -> BookMeta {
        BookMeta {
            id: self.id,
            title: self.title.clone(),
            cover: self.cover.clone(),
            icon: self.icon.clone(),
            updated_at: self.updated_at.clone(),
            created_at: self.created_at.clone(),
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
CREATE TABLE IF NOT EXISTS entries (
    book_id TEXT NOT NULL,
    position INTEGER NOT NULL,
    entry_id TEXT NOT NULL,
    leaf_id TEXT NOT NULL,
    tabular INTEGER NOT NULL,
    PRIMARY KEY (book_id, entry_id)
);
";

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
        Ok(Self { conn })
    }

    /// Forgets every item, before a rebuild. The block ids and the row
    /// aliases stay: the files cannot give them back.
    pub fn clear_items(&self) -> Result<(), PinkhaError> {
        self.conn
            .execute_batch(
                "DELETE FROM leaves; DELETE FROM shelves; DELETE FROM books; DELETE FROM links;",
            )
            .map_err(db)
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

    pub fn remove_leaf(&self, id: Uuid) -> Result<(), PinkhaError> {
        self.conn
            .execute("DELETE FROM leaves WHERE id = ?1", params![id.to_string()])
            .map_err(db)?;
        self.conn
            .execute(
                "DELETE FROM links WHERE source = ?1",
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

    pub fn set_block_ids(&self, leaf: Uuid, map: &HashMap<Uuid, Uuid>) -> Result<(), PinkhaError> {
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
        Ok(())
    }

    pub fn block_ids(&self, leaf: Uuid) -> Result<HashMap<Uuid, Uuid>, PinkhaError> {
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
    pub fn transaction<T>(
        &self,
        work: impl FnOnce() -> Result<T, PinkhaError>,
    ) -> Result<T, PinkhaError> {
        self.conn.execute_batch("BEGIN").map_err(db)?;
        match work() {
            Ok(value) => {
                self.conn.execute_batch("COMMIT").map_err(db)?;
                Ok(value)
            }
            Err(e) => {
                let _ = self.conn.execute_batch("ROLLBACK");
                Err(e)
            }
        }
    }
}
