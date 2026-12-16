//! The classic library as the migration sees it: a snapshot written by
//! `VACUUM INTO` from the live connection, then that file read read-only.
//! The live database is never written; the snapshot is never written
//! after `VACUUM INTO` closes it.

use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags};
use uuid::Uuid;

use crate::application::error::PinkhaError;
use crate::application::migration::{
    ClassicLibrary, SourceBook, SourceLeaf, SourceLibrary, SourceShelf,
};
use crate::domain::book::Book;
use crate::domain::leaf::Leaf;
use crate::domain::shelf::Shelf;
use crate::infrastructure::sqlite_leaf_store::SqliteLeafStore;

/// The name of a migration's snapshot: the classic prefix and extension, so
/// the Backup screen lists it and can restore it, and a suffix that says why
/// it was taken.
pub const SNAPSHOT_PREFIX: &str = "pinkha-";
pub const SNAPSHOT_SUFFIX: &str = "-before-vault";

/// The live classic library and the folder its snapshots go to.
pub struct SqliteClassicLibrary<'a> {
    store: &'a SqliteLeafStore,
    snapshot_dir: PathBuf,
}

impl<'a> SqliteClassicLibrary<'a> {
    pub fn new(store: &'a SqliteLeafStore, snapshot_dir: impl Into<PathBuf>) -> Self {
        Self {
            store,
            snapshot_dir: snapshot_dir.into(),
        }
    }
}

/// A path in `dir` that no file occupies yet: `VACUUM INTO` refuses an
/// existing file, and a snapshot never replaces another.
fn free_snapshot_path(dir: &Path) -> PathBuf {
    let stamp = chrono::Utc::now().format("%Y%m%d-%H%M%S").to_string();
    let base = format!("{SNAPSHOT_PREFIX}{stamp}{SNAPSHOT_SUFFIX}");
    let first = dir.join(format!("{base}.db"));
    if !first.exists() {
        return first;
    }
    (2u32..)
        .map(|n| dir.join(format!("{base}-{n}.db")))
        .find(|candidate| !candidate.exists())
        .unwrap_or(first)
}

impl ClassicLibrary for SqliteClassicLibrary<'_> {
    fn take_snapshot(&self) -> Result<String, PinkhaError> {
        std::fs::create_dir_all(&self.snapshot_dir)?;
        let path = free_snapshot_path(&self.snapshot_dir);
        let path = path.to_string_lossy().into_owned();
        self.store.snapshot_to(&path)?;
        Ok(path)
    }

    fn read_snapshot(&self, path: &str) -> Result<SourceLibrary, PinkhaError> {
        read_library_file(path)
    }
}

fn db(e: rusqlite::Error) -> PinkhaError {
    PinkhaError::Db(e.to_string())
}

fn uuid(text: &str) -> Result<Uuid, PinkhaError> {
    Uuid::parse_str(text).map_err(|e| PinkhaError::Db(format!("not an id: {e}")))
}

/// Everything a library file holds, the compost included, opened read-only
/// (no `-journal` or `-wal` beside a snapshot that may sync to iCloud).
pub fn read_library_file(path: &str) -> Result<SourceLibrary, PinkhaError> {
    if !Path::new(path).is_file() {
        return Err(PinkhaError::InvalidOperation(
            "no library file at the given path".to_string(),
        ));
    }
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(db)?;
    Ok(SourceLibrary {
        leaves: read_leaves(&conn)?,
        books: read_books(&conn)?,
        shelves: read_shelves(&conn)?,
    })
}

/// A leaf is what `SqliteLeafStore::load` gives: its `data`, decoded.
fn read_leaves(conn: &Connection) -> Result<Vec<SourceLeaf>, PinkhaError> {
    let mut stmt = conn
        .prepare("SELECT data, deleted_at, created_at FROM leaves ORDER BY id")
        .map_err(db)?;
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, Option<String>>(1)?,
                row.get::<_, String>(2)?,
            ))
        })
        .map_err(db)?;
    let mut out = Vec::new();
    for row in rows {
        let (data, deleted_at, listed_created_at) = row.map_err(db)?;
        let leaf: Leaf = serde_json::from_str(&data)?;
        out.push(SourceLeaf {
            leaf,
            deleted_at,
            listed_created_at,
        });
    }
    Ok(out)
}

fn read_books(conn: &Connection) -> Result<Vec<SourceBook>, PinkhaError> {
    let mut stmt = conn
        .prepare("SELECT data, deleted_at, created_at FROM books ORDER BY id")
        .map_err(db)?;
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, Option<String>>(1)?,
                row.get::<_, String>(2)?,
            ))
        })
        .map_err(db)?;
    let mut out = Vec::new();
    for row in rows {
        let (data, deleted_at, listed_created_at) = row.map_err(db)?;
        let book: Book = serde_json::from_str(&data)?;
        out.push(SourceBook {
            book,
            deleted_at,
            listed_created_at,
        });
    }
    Ok(out)
}

fn read_shelves(conn: &Connection) -> Result<Vec<SourceShelf>, PinkhaError> {
    let mut stmt = conn
        .prepare(
            "SELECT id, name, parent_id, created_at, updated_at, icon, manual_order, deleted_at
               FROM shelves ORDER BY id",
        )
        .map_err(db)?;
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, Option<String>>(5)?,
                row.get::<_, Option<i32>>(6)?,
                row.get::<_, Option<String>>(7)?,
            ))
        })
        .map_err(db)?;
    let mut out = Vec::new();
    for row in rows {
        let (id, name, parent, created_at, updated_at, icon, manual_order, deleted_at) =
            row.map_err(db)?;
        out.push(SourceShelf {
            shelf: Shelf {
                id: uuid(&id)?,
                name,
                parent_id: parent.as_deref().map(uuid).transpose()?,
                created_at,
                updated_at,
                icon,
                manual_order,
            },
            deleted_at,
        });
    }
    Ok(out)
}
