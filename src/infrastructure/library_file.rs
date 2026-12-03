//! Whole-library file operations: counting what a database holds, vetting a
//! snapshot before trusting it, and restoring one into the live database.
//!
//! ## Why restore lives here, and not in a file copy
//!
//! The library on a real device was lost three times between 2026-09 and
//! 2026-12. Each time it was brought back by pushing `pinkha.db` into the
//! app's data container with `devicectl`. That data container had itself
//! been created by the same tool, and Apple has a known bug in exactly that
//! path: an app can stop seeing its own data after the container contents
//! were replaced with Xcode or `devicectl` (FB13253099, FB13800727). A
//! restore the app performs on itself removes that tool from the loop.
//!
//! It goes through SQLite's online backup API, into the *live* connection,
//! rather than swapping files on disk. Replacing `pinkha.db` under an open
//! connection would leave that connection on the old inode and the WAL
//! sidecars describing a database that no longer exists; the backup API
//! writes through the connection's own pager, so every connection to the
//! file sees the restored content on its next read.

use crate::application::error::PinkhaError;
use rusqlite::{Connection, OpenFlags};
use std::path::Path;

/// How many items a library holds. Counts only, never content: this is what
/// leaves the device in diagnostics, so it must say nothing about the notes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LibraryCensus {
    pub live_leaves: u32,
    pub composted_leaves: u32,
    pub live_books: u32,
    pub live_shelves: u32,
}

impl LibraryCensus {
    /// True when nothing the user can see is left. Compost alone does not
    /// count as content: an all-compost library looks empty on every screen.
    pub fn is_empty(&self) -> bool {
        self.live_leaves == 0 && self.live_books == 0 && self.live_shelves == 0
    }
}

fn db_err(e: rusqlite::Error) -> PinkhaError {
    PinkhaError::Db(e.to_string())
}

fn count(conn: &Connection, sql: &str) -> Result<u32, PinkhaError> {
    conn.query_row(sql, [], |r| r.get::<_, u32>(0))
        .map_err(db_err)
}

/// Counts the items of the database behind `conn`.
pub fn census(conn: &Connection) -> Result<LibraryCensus, PinkhaError> {
    Ok(LibraryCensus {
        live_leaves: count(conn, "SELECT COUNT(*) FROM leaves WHERE deleted_at IS NULL")?,
        composted_leaves: count(
            conn,
            "SELECT COUNT(*) FROM leaves WHERE deleted_at IS NOT NULL",
        )?,
        live_books: count(conn, "SELECT COUNT(*) FROM books WHERE deleted_at IS NULL")?,
        live_shelves: count(
            conn,
            "SELECT COUNT(*) FROM shelves WHERE deleted_at IS NULL",
        )?,
    })
}

/// Opens `path` read-only, refusing to create it.
///
/// Read-only matters for snapshots that live in iCloud Drive: a read-write
/// open may leave a `-journal` or `-wal` next to the file, which would then
/// sync to every device as if it were part of the backup.
fn open_read_only(path: &str) -> Result<Connection, PinkhaError> {
    if !Path::new(path).is_file() {
        return Err(PinkhaError::InvalidOperation(format!(
            "no snapshot file at {path}"
        )));
    }
    Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(db_err)
}

/// Checks that `src` is a Pinkha library this build can take in.
///
/// Every refusal is an `InvalidOperation`, not a storage error: the file is
/// wrong, retrying will not change it.
fn vet(src: &Connection, live_schema_version: i64) -> Result<(), PinkhaError> {
    let check: String = src
        .query_row("PRAGMA quick_check", [], |r| r.get(0))
        .map_err(|e| PinkhaError::InvalidOperation(format!("not a readable database: {e}")))?;
    if check != "ok" {
        return Err(PinkhaError::InvalidOperation(format!(
            "snapshot is damaged: {check}"
        )));
    }
    let tables: u32 = src
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' \
             AND name IN ('leaves', 'books', 'shelves')",
            [],
            |r| r.get(0),
        )
        .map_err(db_err)?;
    if tables != 3 {
        return Err(PinkhaError::InvalidOperation(
            "not a Pinkha library: leaves, books or shelves table missing".to_string(),
        ));
    }
    // A snapshot written by a newer build may carry columns this build does
    // not know how to keep. Restoring it and saving once would drop them.
    let version: i64 = src
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .map_err(db_err)?;
    if version > live_schema_version {
        return Err(PinkhaError::InvalidOperation(format!(
            "snapshot comes from a newer version of Pinkha \
             (schema {version}, this build knows {live_schema_version})"
        )));
    }
    Ok(())
}

fn page_size(conn: &Connection) -> Result<i64, PinkhaError> {
    conn.query_row("PRAGMA page_size", [], |r| r.get(0))
        .map_err(db_err)
}

/// Counts what the snapshot at `path` holds, without modifying it.
///
/// The interface lists snapshots with these numbers. On 2026-10-07 an
/// automatic snapshot of an already-wiped library was a valid, empty
/// database: by name and date alone it looked as good as any other.
pub fn inspect(path: &str) -> Result<LibraryCensus, PinkhaError> {
    let src = open_read_only(path)?;
    // No schema ceiling here: inspecting a newer snapshot is harmless, and
    // seeing its counts is how a user would notice it exists.
    vet(&src, i64::MAX)?;
    census(&src)
}

/// Replaces the content of the database behind `live` with the snapshot at
/// `src_path`, then returns what the live database now holds.
///
/// The caller is expected to take a safety copy of the live database first;
/// this function does not, so that it stays a single responsibility and the
/// copy's destination stays the caller's decision.
pub fn restore_into(live: &mut Connection, src_path: &str) -> Result<LibraryCensus, PinkhaError> {
    let live_version: i64 = live
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .map_err(db_err)?;
    let src = open_read_only(src_path)?;
    vet(&src, live_version)?;

    // SQLite cannot change the page size of a WAL database: the backup
    // would fail halfway with SQLITE_READONLY. Every Pinkha database uses
    // the default size, so a mismatch means a foreign file — say so plainly.
    let (src_page, live_page) = (page_size(&src)?, page_size(live)?);
    if src_page != live_page {
        return Err(PinkhaError::InvalidOperation(format!(
            "snapshot page size {src_page} differs from the library's {live_page}"
        )));
    }

    {
        let backup = rusqlite::backup::Backup::new(&src, live).map_err(db_err)?;
        // Whole database in one step: the library is a few megabytes, and a
        // single step means no other connection can observe a half-copied
        // database between steps. SQLite spells "everything" as -1;
        // rusqlite only accepts a positive count, so ask for more pages
        // than any library will ever have.
        backup
            .run_to_completion(i32::MAX, std::time::Duration::ZERO, None)
            .map_err(db_err)?;
    }

    // An older snapshot comes back with an older schema. Bring it up to date
    // before anyone reads it; the migrations are idempotent by design.
    crate::infrastructure::migrations::apply_migrations(live)?;
    census(live)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infrastructure::migrations::apply_migrations;

    fn temp_path(tag: &str) -> String {
        std::env::temp_dir()
            .join(format!("pinkha-libfile-{tag}-{}.db", uuid::Uuid::new_v4()))
            .to_string_lossy()
            .into_owned()
    }

    /// A migrated database on disk, in WAL mode like the live one.
    fn library(path: &str) -> Connection {
        let mut conn = Connection::open(path).expect("open");
        conn.execute_batch("PRAGMA journal_mode=WAL;").expect("wal");
        apply_migrations(&mut conn).expect("migrate");
        conn
    }

    fn insert_leaf(conn: &Connection, title: &str, deleted: bool) {
        conn.execute(
            "INSERT INTO leaves (id, title_text, title_json, updated_at, created_at, deleted_at, data) \
             VALUES (?1, ?2, '[]', '2026-01-01', '2026-01-01', ?3, '{}')",
            rusqlite::params![
                uuid::Uuid::new_v4().to_string(),
                title,
                if deleted { Some("2026-01-02") } else { None }
            ],
        )
        .expect("insert leaf");
    }

    /// Writes a snapshot of `conn` the way production does.
    fn snapshot(conn: &Connection) -> String {
        let dest = temp_path("snap");
        conn.execute("VACUUM INTO ?1", [&dest])
            .expect("vacuum into");
        dest
    }

    fn cleanup(paths: &[&str]) {
        for p in paths {
            for suffix in ["", "-wal", "-shm"] {
                let _ = std::fs::remove_file(format!("{p}{suffix}"));
            }
        }
    }

    #[test]
    fn census_separates_live_leaves_from_compost() {
        let path = temp_path("census");
        let conn = library(&path);
        insert_leaf(&conn, "a", false);
        insert_leaf(&conn, "b", false);
        insert_leaf(&conn, "c", true);
        let c = census(&conn).expect("census");
        assert_eq!(c.live_leaves, 2);
        assert_eq!(c.composted_leaves, 1);
        assert!(!c.is_empty());
        cleanup(&[&path]);
    }

    #[test]
    fn a_compost_only_library_counts_as_empty() {
        let path = temp_path("compost-only");
        let conn = library(&path);
        insert_leaf(&conn, "gone", true);
        assert!(census(&conn).expect("census").is_empty());
        cleanup(&[&path]);
    }

    #[test]
    fn inspect_reads_a_snapshot_without_creating_sidecars() {
        let path = temp_path("inspect-src");
        let conn = library(&path);
        insert_leaf(&conn, "kept", false);
        let snap = snapshot(&conn);

        let c = inspect(&snap).expect("inspect");
        assert_eq!(c.live_leaves, 1);
        // A read-write open would leave these behind — in iCloud Drive they
        // would sync to every device alongside the snapshot.
        assert!(!Path::new(&format!("{snap}-wal")).exists());
        assert!(!Path::new(&format!("{snap}-journal")).exists());
        cleanup(&[&path, &snap]);
    }

    #[test]
    fn inspect_refuses_a_missing_file_instead_of_creating_it() {
        let missing = temp_path("missing");
        assert!(matches!(
            inspect(&missing),
            Err(PinkhaError::InvalidOperation(_))
        ));
        assert!(
            !Path::new(&missing).exists(),
            "inspect must never create a file"
        );
    }

    #[test]
    fn inspect_refuses_a_file_that_is_not_a_library() {
        let path = temp_path("garbage");
        std::fs::write(&path, b"this is not a database at all, just bytes").expect("write");
        assert!(matches!(
            inspect(&path),
            Err(PinkhaError::InvalidOperation(_))
        ));
        cleanup(&[&path]);
    }

    #[test]
    fn inspect_refuses_a_foreign_sqlite_database() {
        let path = temp_path("foreign");
        Connection::open(&path)
            .expect("open")
            .execute_batch("CREATE TABLE notes (id TEXT);")
            .expect("create");
        assert!(matches!(
            inspect(&path),
            Err(PinkhaError::InvalidOperation(_))
        ));
        cleanup(&[&path]);
    }

    #[test]
    fn restore_replaces_the_live_content_with_the_snapshot() {
        let (src_path, live_path) = (temp_path("src"), temp_path("live"));
        let src = library(&src_path);
        for t in ["one", "two", "three"] {
            insert_leaf(&src, t, false);
        }
        let snap = snapshot(&src);

        let mut live = library(&live_path);
        insert_leaf(&live, "lone survivor", false);

        let after = restore_into(&mut live, &snap).expect("restore");
        assert_eq!(
            after.live_leaves, 3,
            "the snapshot's leaves, not the old ones"
        );
        let titles: Vec<String> = live
            .prepare("SELECT title_text FROM leaves ORDER BY title_text")
            .expect("prepare")
            .query_map([], |r| r.get(0))
            .expect("query")
            .collect::<Result<_, _>>()
            .expect("rows");
        assert_eq!(titles, ["one", "three", "two"]);
        cleanup(&[&src_path, &live_path, &snap]);
    }

    /// Other connections to the same file — the book and shelf stores — must
    /// see the restored content without being reopened.
    #[test]
    fn a_second_connection_sees_the_restored_content() {
        let (src_path, live_path) = (temp_path("src2"), temp_path("live2"));
        let src = library(&src_path);
        insert_leaf(&src, "restored", false);
        let snap = snapshot(&src);

        let mut live = library(&live_path);
        let other = Connection::open(&live_path).expect("second connection");
        assert_eq!(census(&other).expect("before").live_leaves, 0);

        restore_into(&mut live, &snap).expect("restore");
        assert_eq!(census(&other).expect("after").live_leaves, 1);
        cleanup(&[&src_path, &live_path, &snap]);
    }

    #[test]
    fn restore_keeps_the_live_database_in_wal_mode() {
        let (src_path, live_path) = (temp_path("src3"), temp_path("live3"));
        let src = library(&src_path);
        let snap = snapshot(&src); // VACUUM INTO writes a rollback-journal file
        let mut live = library(&live_path);

        restore_into(&mut live, &snap).expect("restore");
        let mode: String = live
            .query_row("PRAGMA journal_mode", [], |r| r.get(0))
            .expect("mode");
        assert_eq!(mode, "wal");
        cleanup(&[&src_path, &live_path, &snap]);
    }

    #[test]
    fn restore_refuses_a_snapshot_from_a_newer_schema() {
        let (src_path, live_path) = (temp_path("src4"), temp_path("live4"));
        let src = library(&src_path);
        src.pragma_update(None, "user_version", 9_999)
            .expect("bump");
        let snap = snapshot(&src);
        let mut live = library(&live_path);
        insert_leaf(&live, "untouched", false);

        assert!(matches!(
            restore_into(&mut live, &snap),
            Err(PinkhaError::InvalidOperation(_))
        ));
        assert_eq!(
            census(&live).expect("census").live_leaves,
            1,
            "refusal leaves the library as it was"
        );
        cleanup(&[&src_path, &live_path, &snap]);
    }

    #[test]
    fn restore_brings_an_older_schema_up_to_date() {
        let (src_path, live_path) = (temp_path("src5"), temp_path("live5"));
        let src = library(&src_path);
        insert_leaf(&src, "old", false);
        // Simulate a snapshot from before the last migrations.
        src.pragma_update(None, "user_version", 1)
            .expect("downgrade");
        let snap = snapshot(&src);
        let mut live = library(&live_path);
        let current: i64 = live
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .expect("version");

        restore_into(&mut live, &snap).expect("restore");
        let after: i64 = live
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .expect("version");
        assert_eq!(after, current);
        cleanup(&[&src_path, &live_path, &snap]);
    }
}
