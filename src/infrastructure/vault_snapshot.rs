//! The vault snapshot file (PHASE-2-VAULT-APP § 6.3, step R7).
//!
//! One SQLite file per snapshot, `vault-YYYYMMDD-HHMMSS.db`, written next to
//! the classic snapshots and never inside the vault. Why SQLite rather than
//! a zip: no new dependency, it opens read-only without leaving a sidecar
//! (a `-journal` beside a file in iCloud Drive would sync as if it were part
//! of the backup), and restoring one file is one query.
//!
//! ```sql
//! meta  (key TEXT PRIMARY KEY, value TEXT)        -- format, created_at
//! files (path TEXT PRIMARY KEY,                   -- relative to the vault
//!        kind TEXT,                               -- 'file' | 'dir'
//!        state TEXT,                              -- 'stored' | 'placeholder' | 'unreadable'
//!        bytes BLOB,                              -- NULL unless stored
//!        fingerprint TEXT,                        -- SHA-256 of bytes
//!        modified_ms INTEGER,
//!        item_kind TEXT, item_id TEXT)            -- the leaf, book or shelf it is
//! ```
//!
//! The counts of a snapshot come from its rows, not from a stored claim: one
//! row per leaf, book and shelf the index knew — a placeholder included, so
//! a vault all in iCloud does not look empty.

use std::path::{Component, Path, PathBuf};

use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use uuid::Uuid;

use crate::application::error::PinkhaError;
use crate::infrastructure::library_file::LibraryCensus;
use crate::infrastructure::vault::store::{CaptureState, CapturedFile, EntryKind, ItemKind};

/// What `meta.format` says in every vault snapshot.
pub const FORMAT: &str = "pinkha-vault-snapshot";
/// The layout this build writes and the newest it restores.
pub const VERSION: i64 = 1;

/// What a snapshot holds, as counts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VaultSnapshotCensus {
    /// The items, as the vault census counts them (placeholders included).
    pub census: LibraryCensus,
    /// Files whose bytes the snapshot holds.
    pub files: u32,
    /// Files listed without bytes: placeholders, unreadable files.
    pub without_bytes: u32,
    /// The size of the bytes held.
    pub bytes: u64,
    /// When it was taken (RFC 3339, UTC).
    pub created_at: String,
}

fn db_err(e: rusqlite::Error) -> PinkhaError {
    PinkhaError::Db(e.to_string())
}

fn refuse(detail: impl Into<String>) -> PinkhaError {
    PinkhaError::InvalidOperation(detail.into())
}

fn kind_text(kind: EntryKind) -> &'static str {
    match kind {
        EntryKind::File => "file",
        EntryKind::Dir => "dir",
    }
}

/// Writes `files` as a snapshot at `dest`, replacing a file of that name,
/// and gives its size. Written beside it under a hidden name, then renamed:
/// a snapshot interrupted half-way never carries a snapshot's name, so
/// neither the list nor the rotation ever sees it.
pub fn write(dest: &Path, files: &[CapturedFile]) -> Result<u64, PinkhaError> {
    let name = dest
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .ok_or_else(|| refuse(format!("no file name in {}", dest.display())))?;
    let partial = dest.with_file_name(format!(".{name}.{}.partial", Uuid::new_v4().simple()));
    let written = write_into(&partial, files).and_then(|()| {
        std::fs::rename(&partial, dest).map_err(PinkhaError::Io)?;
        Ok(std::fs::metadata(dest).map_err(PinkhaError::Io)?.len())
    });
    if written.is_err() {
        // Our own half-written file, under a name nothing else uses.
        let _ = std::fs::remove_file(&partial);
        let _ = std::fs::remove_file(partial.with_extension("partial-journal"));
    }
    written
}

fn write_into(path: &Path, files: &[CapturedFile]) -> Result<(), PinkhaError> {
    let mut conn = Connection::open(path).map_err(db_err)?;
    conn.execute_batch(
        "CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
         CREATE TABLE files (
             path TEXT PRIMARY KEY,
             kind TEXT NOT NULL,
             state TEXT NOT NULL,
             bytes BLOB,
             fingerprint TEXT,
             modified_ms INTEGER,
             item_kind TEXT,
             item_id TEXT
         );",
    )
    .map_err(db_err)?;
    let tx = conn.transaction().map_err(db_err)?;
    tx.execute(
        "INSERT INTO meta (key, value) VALUES ('format', ?1), ('created_at', ?2)",
        params![FORMAT, chrono::Utc::now().to_rfc3339()],
    )
    .map_err(db_err)?;
    {
        let mut insert = tx
            .prepare(
                "INSERT INTO files (path, kind, state, bytes, fingerprint, modified_ms, \
                 item_kind, item_id) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            )
            .map_err(db_err)?;
        for file in files {
            insert
                .execute(params![
                    file.path,
                    kind_text(file.kind),
                    file.state.as_str(),
                    file.bytes,
                    file.fingerprint,
                    file.modified_ms,
                    file.item.map(|(kind, _)| kind.as_str()),
                    file.item.map(|(_, id)| id.to_string()),
                ])
                .map_err(db_err)?;
        }
    }
    tx.execute_batch(&format!("PRAGMA user_version = {VERSION}"))
        .map_err(db_err)?;
    tx.commit().map_err(db_err)?;
    conn.close().map_err(|(_, e)| db_err(e))
}

/// Opens `path` read-only, refusing to create it.
fn open_read_only(path: &str) -> Result<Connection, PinkhaError> {
    if !Path::new(path).is_file() {
        return Err(refuse(format!("no snapshot file at {path}")));
    }
    Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(db_err)
}

/// Checks that `conn` is a vault snapshot (and, with a `ceiling`, one this
/// build can restore). Every refusal is `InvalidOperation`: the file is
/// wrong, and retrying will not change it.
fn vet(conn: &Connection, ceiling: Option<i64>) -> Result<(), PinkhaError> {
    let check: String = conn
        .query_row("PRAGMA quick_check", [], |r| r.get(0))
        .map_err(|e| refuse(format!("not a readable database: {e}")))?;
    if check != "ok" {
        return Err(refuse(format!("snapshot is damaged: {check}")));
    }
    let format: Option<String> = conn
        .query_row("SELECT value FROM meta WHERE key = 'format'", [], |r| {
            r.get(0)
        })
        .optional()
        .unwrap_or(None);
    if format.as_deref() != Some(FORMAT) {
        return Err(refuse("not a Pinkha vault snapshot"));
    }
    if let Some(ceiling) = ceiling {
        let version: i64 = conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .map_err(db_err)?;
        if version > ceiling {
            return Err(refuse(format!(
                "snapshot comes from a newer version of Pinkha \
                 (layout {version}, this build knows {ceiling})"
            )));
        }
    }
    Ok(())
}

fn count(conn: &Connection, condition: &str) -> Result<u32, PinkhaError> {
    conn.query_row(
        &format!("SELECT COUNT(*) FROM files WHERE {condition}"),
        [],
        |r| r.get::<_, u32>(0),
    )
    .map_err(db_err)
}

/// What the snapshot at `path` holds, opened read-only. A snapshot from a
/// newer build is inspected all the same: seeing its counts is how a user
/// would notice it.
pub fn inspect(path: &str) -> Result<VaultSnapshotCensus, PinkhaError> {
    let conn = open_read_only(path)?;
    vet(&conn, None)?;
    const LIVE: &str = "substr(path, 1, 7) <> '.trash/'";
    const COMPOST: &str = "substr(path, 1, 7) = '.trash/'";
    Ok(VaultSnapshotCensus {
        census: LibraryCensus {
            live_leaves: count(&conn, &format!("item_kind = 'leaf' AND {LIVE}"))?,
            composted_leaves: count(&conn, &format!("item_kind = 'leaf' AND {COMPOST}"))?,
            live_books: count(&conn, &format!("item_kind = 'book' AND {LIVE}"))?,
            live_shelves: count(&conn, &format!("item_kind = 'shelf' AND {LIVE}"))?,
        },
        files: count(&conn, "kind = 'file' AND bytes IS NOT NULL")?,
        without_bytes: count(&conn, "kind = 'file' AND bytes IS NULL")?,
        bytes: conn
            .query_row(
                "SELECT COALESCE(SUM(length(bytes)), 0) FROM files",
                [],
                |r| r.get::<_, i64>(0),
            )
            .map(|n| u64::try_from(n).unwrap_or(0))
            .map_err(db_err)?,
        created_at: conn
            .query_row("SELECT value FROM meta WHERE key = 'created_at'", [], |r| {
                r.get(0)
            })
            .optional()
            .map_err(db_err)?
            .unwrap_or_default(),
    })
}

/// True when the snapshot at `path` holds something the user would see —
/// the rule the rotation keeps (compost alone does not count, as for the
/// classic snapshots). An unreadable snapshot holds nothing.
pub fn has_content(path: &Path) -> bool {
    inspect(&path.to_string_lossy())
        .map(|c| !c.census.is_empty())
        .unwrap_or(false)
}

/// A vault path from a snapshot, refused unless it stays inside the vault.
fn checked_path(path: &str) -> Result<&str, PinkhaError> {
    let escapes = path.is_empty()
        || path.contains('\\')
        || Path::new(path)
            .components()
            .any(|c| !matches!(c, Component::Normal(_)));
    if escapes {
        return Err(refuse(format!(
            "snapshot names a path outside the vault: {path}"
        )));
    }
    Ok(path)
}

/// Every row of the snapshot at `path`, vetted: a snapshot of a newer
/// layout, or one that names a path outside the vault, is refused whole.
pub fn read(path: &str) -> Result<Vec<CapturedFile>, PinkhaError> {
    let conn = open_read_only(path)?;
    vet(&conn, Some(VERSION))?;
    let mut select = conn
        .prepare(
            "SELECT path, kind, state, bytes, fingerprint, modified_ms, item_kind, item_id \
             FROM files ORDER BY path",
        )
        .map_err(db_err)?;
    let rows = select
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, Option<Vec<u8>>>(3)?,
                r.get::<_, Option<String>>(4)?,
                r.get::<_, Option<i64>>(5)?,
                r.get::<_, Option<String>>(6)?,
                r.get::<_, Option<String>>(7)?,
            ))
        })
        .map_err(db_err)?;
    let mut out = Vec::new();
    for row in rows {
        let (path, kind, state, bytes, fingerprint, modified_ms, item_kind, item_id) =
            row.map_err(db_err)?;
        checked_path(&path)?;
        let kind = match kind.as_str() {
            "file" => EntryKind::File,
            "dir" => EntryKind::Dir,
            other => return Err(refuse(format!("unknown kind `{other}` for {path}"))),
        };
        let state = CaptureState::parse(&state)
            .ok_or_else(|| refuse(format!("unknown state `{state}` for {path}")))?;
        let item = match (item_kind.as_deref().and_then(ItemKind::parse), item_id) {
            (Some(kind), Some(id)) => Uuid::parse_str(&id).ok().map(|id| (kind, id)),
            _ => None,
        };
        out.push(CapturedFile {
            path,
            kind,
            state,
            bytes,
            fingerprint,
            modified_ms,
            item,
        });
    }
    Ok(out)
}

/// Writes every file a snapshot holds into `dest_dir`, as a plain folder
/// (« export this snapshot as a folder », § 6.3), and gives how many files
/// were written. A file already at a path is **kept**: nothing is replaced,
/// the export only adds.
pub fn export_to_folder(path: &str, dest_dir: &str) -> Result<u32, PinkhaError> {
    let files = read(path)?;
    let root = PathBuf::from(dest_dir);
    std::fs::create_dir_all(&root).map_err(PinkhaError::Io)?;
    let mut written = 0u32;
    for file in files {
        let target = root.join(&file.path);
        match (file.kind, file.bytes) {
            (EntryKind::Dir, _) => std::fs::create_dir_all(&target).map_err(PinkhaError::Io)?,
            (EntryKind::File, Some(bytes)) => {
                if let Some(parent) = target.parent() {
                    std::fs::create_dir_all(parent).map_err(PinkhaError::Io)?;
                }
                let created = std::fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&target);
                match created {
                    Ok(mut out) => {
                        std::io::Write::write_all(&mut out, &bytes).map_err(PinkhaError::Io)?;
                        written += 1;
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                    Err(e) => return Err(PinkhaError::Io(e)),
                }
            }
            (EntryKind::File, None) => {}
        }
    }
    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infrastructure::vault::store::Fingerprint;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("pinkha-vault-snap-{tag}-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("dir");
        dir
    }

    fn stored(path: &str, text: &str, item: Option<(ItemKind, Uuid)>) -> CapturedFile {
        CapturedFile {
            path: path.to_string(),
            kind: EntryKind::File,
            state: CaptureState::Stored,
            bytes: Some(text.as_bytes().to_vec()),
            fingerprint: Some(Fingerprint::of(text.as_bytes()).into_string()),
            modified_ms: Some(1),
            item,
        }
    }

    fn sample() -> Vec<CapturedFile> {
        vec![
            stored(
                ".trash/Old.md",
                "old",
                Some((ItemKind::Leaf, Uuid::new_v4())),
            ),
            stored("A.md", "a", Some((ItemKind::Leaf, Uuid::new_v4()))),
            stored("Books/B.base", "b", Some((ItemKind::Book, Uuid::new_v4()))),
            stored(
                "S/.pinkha.yaml",
                "s",
                Some((ItemKind::Shelf, Uuid::new_v4())),
            ),
            CapturedFile {
                path: "Cloud.md".to_string(),
                kind: EntryKind::File,
                state: CaptureState::Placeholder,
                bytes: None,
                fingerprint: None,
                modified_ms: None,
                item: Some((ItemKind::Leaf, Uuid::new_v4())),
            },
            CapturedFile {
                path: "Empty".to_string(),
                kind: EntryKind::Dir,
                state: CaptureState::Stored,
                bytes: None,
                fingerprint: None,
                modified_ms: None,
                item: Some((ItemKind::Shelf, Uuid::new_v4())),
            },
        ]
    }

    #[test]
    fn a_snapshot_round_trips_and_counts_its_rows() {
        let dir = temp_dir("round");
        let dest = dir.join("vault-20261216-120000.db");
        let files = sample();
        let size = write(&dest, &files).expect("write");
        assert!(size > 0);
        let names: Vec<String> = std::fs::read_dir(&dir)
            .expect("dir")
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            names,
            vec!["vault-20261216-120000.db".to_string()],
            "no sidecar"
        );

        let mut expected = files.clone();
        expected.sort_by(|a, b| a.path.cmp(&b.path));
        assert_eq!(read(&dest.to_string_lossy()).expect("read"), expected);

        let census = inspect(&dest.to_string_lossy()).expect("inspect");
        assert_eq!(census.census.live_leaves, 2, "A and the placeholder");
        assert_eq!(census.census.composted_leaves, 1);
        assert_eq!(census.census.live_books, 1);
        assert_eq!(census.census.live_shelves, 2, "S and the folder Empty");
        assert_eq!((census.files, census.without_bytes), (4, 1));
        assert_eq!(census.bytes, 6, "old + a + b + s");
        assert!(!census.created_at.is_empty());
        assert!(has_content(&dest));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn compost_alone_is_no_content() {
        let dir = temp_dir("compost");
        let dest = dir.join("vault-x.db");
        write(
            &dest,
            &[stored(
                ".trash/Old.md",
                "old",
                Some((ItemKind::Leaf, Uuid::new_v4())),
            )],
        )
        .expect("write");
        assert!(!has_content(&dest));
        assert!(!has_content(&dir.join("missing.db")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn other_files_are_refused() {
        let dir = temp_dir("refuse");
        let garbage = dir.join("garbage.db");
        std::fs::write(&garbage, b"not a database").expect("write");
        let p = garbage.to_string_lossy().into_owned();
        assert!(matches!(inspect(&p), Err(PinkhaError::InvalidOperation(_))));
        assert!(matches!(read(&p), Err(PinkhaError::InvalidOperation(_))));

        // A classic library snapshot is not a vault snapshot.
        let classic = dir.join("pinkha-x.db");
        let conn = Connection::open(&classic).expect("db");
        conn.execute_batch("CREATE TABLE leaves (id TEXT);")
            .expect("table");
        drop(conn);
        assert!(matches!(
            inspect(&classic.to_string_lossy()),
            Err(PinkhaError::InvalidOperation(_))
        ));
        assert!(matches!(
            inspect(&dir.join("none.db").to_string_lossy()),
            Err(PinkhaError::InvalidOperation(_))
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_newer_layout_is_inspected_but_not_read() {
        let dir = temp_dir("newer");
        let dest = dir.join("vault-x.db");
        write(&dest, &sample()).expect("write");
        let conn = Connection::open(&dest).expect("open");
        conn.execute_batch(&format!("PRAGMA user_version = {}", VERSION + 1))
            .expect("bump");
        drop(conn);
        let p = dest.to_string_lossy().into_owned();
        assert!(inspect(&p).is_ok());
        assert!(matches!(read(&p), Err(PinkhaError::InvalidOperation(_))));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_path_outside_the_vault_refuses_the_whole_snapshot() {
        for bad in ["../escape.md", "/etc/x.md", "a/../../b.md", "", "a\\b.md"] {
            let dir = temp_dir("escape");
            let dest = dir.join("vault-x.db");
            write(&dest, &[stored(bad, "x", None)]).expect("write");
            assert!(
                matches!(
                    read(&dest.to_string_lossy()),
                    Err(PinkhaError::InvalidOperation(_))
                ),
                "{bad:?}"
            );
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn an_export_writes_the_files_and_never_replaces_one() {
        let dir = temp_dir("export");
        let dest = dir.join("vault-x.db");
        write(&dest, &sample()).expect("write");
        let out = dir.join("out");
        std::fs::create_dir_all(&out).expect("out");
        std::fs::write(out.join("A.md"), b"mine").expect("existing");

        let written =
            export_to_folder(&dest.to_string_lossy(), &out.to_string_lossy()).expect("export");
        assert_eq!(written, 3, "A.md was already there");
        assert_eq!(std::fs::read(out.join("A.md")).expect("kept"), b"mine");
        assert_eq!(
            std::fs::read(out.join(".trash/Old.md")).expect("old"),
            b"old"
        );
        assert_eq!(std::fs::read(out.join("S/.pinkha.yaml")).expect("s"), b"s");
        assert!(out.join("Empty").is_dir());
        assert!(!out.join("Cloud.md").exists(), "no bytes, no file");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failed_write_leaves_nothing_behind() {
        let dir = temp_dir("fail");
        // The destination is a folder: the final rename fails.
        let dest = dir.join("vault-x.db");
        std::fs::create_dir_all(dest.join("inside")).expect("blocker");
        assert!(write(&dest, &sample()).is_err());
        let names: Vec<String> = std::fs::read_dir(&dir)
            .expect("dir")
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, vec!["vault-x.db".to_string()], "only the blocker");
        assert!(write(Path::new("/"), &sample()).is_err(), "no file name");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
