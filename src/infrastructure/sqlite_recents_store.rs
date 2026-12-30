//! The Recents tab in a SQLite file of its own, one per library.
//!
//! Its own file, not a table of `pinkha.db`: restoring a backup replaces
//! that whole database, vault mode never opens it, and a vault's index is
//! rebuilt at will. It also keeps the library's schema version out of it —
//! this file has its own, [`SCHEMA_VERSION`].

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use rusqlite::{Connection, OptionalExtension, Transaction, params};
use uuid::Uuid;

use crate::application::error::PinkhaError;
use crate::application::recents_repository::RecentsRepository;
use crate::application::resilience::retry_with_backoff;
use crate::domain::recents::{ReadingPlace, RecentCard, RecentGroup, RecentOrder, Recents};

const SCHEMA_VERSION: i64 = 2;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS recent_groups (
    id             TEXT PRIMARY KEY,
    position       INTEGER NOT NULL,
    name           TEXT NOT NULL,
    created_at     TEXT NOT NULL,
    active_card_id TEXT,
    is_current     INTEGER NOT NULL DEFAULT 0,
    sort_order     TEXT NOT NULL DEFAULT 'last_opened'
);
CREATE TABLE IF NOT EXISTS recent_cards (
    id        TEXT PRIMARY KEY,
    group_id  TEXT NOT NULL REFERENCES recent_groups(id) ON DELETE CASCADE,
    position  INTEGER NOT NULL,
    leaf_id   TEXT NOT NULL,
    opened_at TEXT NOT NULL,
    is_pinned INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS recent_places (
    card_id TEXT NOT NULL REFERENCES recent_cards(id) ON DELETE CASCADE,
    leaf_id TEXT NOT NULL,
    place   TEXT NOT NULL,
    PRIMARY KEY (card_id, leaf_id)
);";

pub struct SqliteRecentsStore {
    conn: Mutex<Connection>,
}

impl SqliteRecentsStore {
    /// Opens the file at `path`, or makes it. A file that is there but
    /// cannot be read is set aside, never written over: losing the open
    /// tabs must not stop the app, nor destroy what could explain it.
    pub fn new(path: &str) -> Result<Self, PinkhaError> {
        let conn = match Self::open(path) {
            Err(PinkhaError::Db(_)) if Path::new(path).is_file() => {
                set_aside(Path::new(path))?;
                Self::open(path)?
            }
            opened => opened?,
        };
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    fn open(path: &str) -> Result<Connection, PinkhaError> {
        let conn = Connection::open(path).map_err(db)?;
        conn.execute_batch(
            "PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA foreign_keys=ON;",
        )
        .map_err(db)?;
        conn.execute_batch(SCHEMA).map_err(db)?;
        add_sort_order(&conn)?;
        conn.pragma_update(None, "user_version", SCHEMA_VERSION)
            .map_err(db)?;
        // A file that opens can still hold something else than our tables.
        read(&conn)?;
        Ok(conn)
    }
}

impl RecentsRepository for SqliteRecentsStore {
    fn load(&self) -> Result<Recents, PinkhaError> {
        retry_with_backoff(|| {
            let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
            let (groups, current) = read(&conn)?;
            Ok(Recents::restored(groups, current, &now()))
        })
    }

    fn save(&self, recents: &Recents) -> Result<(), PinkhaError> {
        retry_with_backoff(|| {
            let mut conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
            let tx = conn.transaction().map_err(db)?;
            // The cards and the places go with their group.
            tx.execute("DELETE FROM recent_groups", []).map_err(db)?;
            write(&tx, recents)?;
            tx.commit().map_err(db)
        })
    }

    fn save_place(
        &self,
        card_id: Uuid,
        leaf_id: Uuid,
        place: Option<&ReadingPlace>,
    ) -> Result<(), PinkhaError> {
        let place = place.map(serde_json::to_string).transpose()?;
        retry_with_backoff(|| {
            let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
            let known = conn
                .query_row(
                    "SELECT 1 FROM recent_cards WHERE id = ?1",
                    params![card_id.to_string()],
                    |_| Ok(()),
                )
                .optional()
                .map_err(db)?;
            if known.is_none() {
                return Ok(());
            }
            // Deleted first, so the last place noted is the last row: that
            // is the order a card forgets them in.
            conn.execute(
                "DELETE FROM recent_places WHERE card_id = ?1 AND leaf_id = ?2",
                params![card_id.to_string(), leaf_id.to_string()],
            )
            .map_err(db)?;
            if let Some(place) = &place {
                insert_place(&conn, card_id, leaf_id, place)?;
            }
            Ok(())
        })
    }
}

/// Files of version 1 have no such column.
fn add_sort_order(conn: &Connection) -> Result<(), PinkhaError> {
    let is_there: bool = conn
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM pragma_table_info('recent_groups')
                             WHERE name = 'sort_order')",
            [],
            |row| row.get(0),
        )
        .map_err(db)?;
    if !is_there {
        conn.execute_batch(
            "ALTER TABLE recent_groups
               ADD COLUMN sort_order TEXT NOT NULL DEFAULT 'last_opened'",
        )
        .map_err(db)?;
    }
    Ok(())
}

fn name_of(order: RecentOrder) -> &'static str {
    match order {
        RecentOrder::LastOpened => "last_opened",
        RecentOrder::Book => "book",
        RecentOrder::ByHand => "by_hand",
    }
}

/// A name this version does not know is the default order.
fn order_named(name: &str) -> RecentOrder {
    [RecentOrder::Book, RecentOrder::ByHand]
        .into_iter()
        .find(|order| name_of(*order) == name)
        .unwrap_or_default()
}

type Kept = (Vec<RecentGroup>, Option<Uuid>);

fn read(conn: &Connection) -> Result<Kept, PinkhaError> {
    let mut statement = conn
        .prepare(
            "SELECT id, name, created_at, active_card_id, is_current, sort_order
               FROM recent_groups ORDER BY position",
        )
        .map_err(db)?;
    let rows = statement
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, Option<String>>(3)?,
                row.get::<_, bool>(4)?,
                row.get::<_, String>(5)?,
            ))
        })
        .map_err(db)?;
    let mut groups = Vec::new();
    let mut current = None;
    for row in rows {
        let (id, name, created_at, active, is_current, order) = row.map_err(db)?;
        // One damaged row costs that row, not the tab.
        let Ok(id) = Uuid::parse_str(&id) else {
            continue;
        };
        if is_current {
            current = Some(id);
        }
        groups.push(RecentGroup {
            id,
            name,
            cards: read_cards(conn, id)?,
            active_card_id: active.and_then(|id| Uuid::parse_str(&id).ok()),
            created_at,
            order: order_named(&order),
        });
    }
    Ok((groups, current))
}

fn read_cards(conn: &Connection, group_id: Uuid) -> Result<Vec<RecentCard>, PinkhaError> {
    let mut statement = conn
        .prepare_cached(
            "SELECT id, leaf_id, opened_at, is_pinned
               FROM recent_cards WHERE group_id = ?1 ORDER BY position",
        )
        .map_err(db)?;
    let rows = statement
        .query_map(params![group_id.to_string()], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, bool>(3)?,
            ))
        })
        .map_err(db)?;
    let mut cards = Vec::new();
    for row in rows {
        let (id, leaf_id, opened_at, is_pinned) = row.map_err(db)?;
        let (Ok(id), Ok(leaf_id)) = (Uuid::parse_str(&id), Uuid::parse_str(&leaf_id)) else {
            continue;
        };
        cards.push(RecentCard::restored(
            id,
            leaf_id,
            opened_at,
            is_pinned,
            read_places(conn, id)?,
        ));
    }
    Ok(cards)
}

fn read_places(conn: &Connection, card_id: Uuid) -> Result<Vec<(Uuid, ReadingPlace)>, PinkhaError> {
    let mut statement = conn
        .prepare_cached(
            "SELECT leaf_id, place FROM recent_places WHERE card_id = ?1 ORDER BY rowid",
        )
        .map_err(db)?;
    let rows = statement
        .query_map(params![card_id.to_string()], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .map_err(db)?;
    let mut places = Vec::new();
    for row in rows {
        let (leaf_id, place) = row.map_err(db)?;
        if let (Ok(leaf_id), Ok(place)) = (Uuid::parse_str(&leaf_id), serde_json::from_str(&place))
        {
            places.push((leaf_id, place));
        }
    }
    Ok(places)
}

fn write(tx: &Transaction<'_>, recents: &Recents) -> Result<(), PinkhaError> {
    for (position, group) in recents.groups().iter().enumerate() {
        tx.prepare_cached(
            "INSERT INTO recent_groups
                 (id, position, name, created_at, active_card_id, is_current, sort_order)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        )
        .and_then(|mut statement| {
            statement.execute(params![
                group.id.to_string(),
                position as i64,
                group.name,
                group.created_at,
                group.active_card_id.map(|id| id.to_string()),
                group.id == recents.current_group_id(),
                name_of(group.order),
            ])
        })
        .map_err(db)?;
        for (position, card) in group.cards.iter().enumerate() {
            tx.prepare_cached(
                "INSERT INTO recent_cards (id, group_id, position, leaf_id, opened_at, is_pinned)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            )
            .and_then(|mut statement| {
                statement.execute(params![
                    card.id.to_string(),
                    group.id.to_string(),
                    position as i64,
                    card.leaf_id.to_string(),
                    card.opened_at,
                    card.is_pinned,
                ])
            })
            .map_err(db)?;
            for (leaf_id, place) in card.places() {
                insert_place(tx, card.id, *leaf_id, &serde_json::to_string(place)?)?;
            }
        }
    }
    Ok(())
}

fn insert_place(
    conn: &Connection,
    card_id: Uuid,
    leaf_id: Uuid,
    place: &str,
) -> Result<(), PinkhaError> {
    conn.prepare_cached("INSERT INTO recent_places (card_id, leaf_id, place) VALUES (?1, ?2, ?3)")
        .and_then(|mut statement| {
            statement.execute(params![card_id.to_string(), leaf_id.to_string(), place])
        })
        .map(|_| ())
        .map_err(db)
}

/// Renames the file, and the sidecars that would be replayed into the next.
fn set_aside(path: &Path) -> Result<(), PinkhaError> {
    let stamp = chrono::Utc::now().format("%Y%m%d-%H%M%S%3f");
    for sidecar in ["", "-wal", "-shm"] {
        let from = PathBuf::from(format!("{}{sidecar}", path.display()));
        if from.exists() {
            let to = format!("{}.unreadable-{stamp}{sidecar}", path.display());
            std::fs::rename(from, to)?;
        }
    }
    Ok(())
}

fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn db(error: rusqlite::Error) -> PinkhaError {
    PinkhaError::Db(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_of_the_first_version_gets_the_default_order_and_keeps_one_chosen() {
        let (_dir, path) = file();
        let old = Connection::open(&path).expect("open");
        old.execute_batch(
            "CREATE TABLE recent_groups (
                 id TEXT PRIMARY KEY, position INTEGER NOT NULL, name TEXT NOT NULL,
                 created_at TEXT NOT NULL, active_card_id TEXT,
                 is_current INTEGER NOT NULL DEFAULT 0);
             INSERT INTO recent_groups
                 VALUES ('00000000-0000-0000-0000-000000000000', 0, '', '2026-01-01', NULL, 1);",
        )
        .expect("old file");
        drop(old);
        let store = SqliteRecentsStore::new(&path).expect("store");
        let mut recents = store.load().expect("load");
        assert_eq!(recents.current().order, RecentOrder::LastOpened);
        recents.set_order(RecentOrder::ByHand);
        store.save(&recents).expect("save");
        drop(store);
        let again = SqliteRecentsStore::new(&path).expect("again");
        assert_eq!(
            again.load().expect("load").current().order,
            RecentOrder::ByHand
        );
    }
    use crate::domain::recents::BlockPlace;

    struct TempDir(PathBuf);

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn file() -> (TempDir, String) {
        let dir = std::env::temp_dir().join(format!("pinkha-recents-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("dir");
        let path = dir.join("recents.db").to_string_lossy().into_owned();
        (TempDir(dir), path)
    }

    fn place(character: u32) -> ReadingPlace {
        ReadingPlace {
            block: Some(BlockPlace {
                id: Uuid::new_v4(),
                index: 7,
                character: Some(character),
                quote: "à l’aube".into(),
                nearby: vec![Uuid::new_v4()],
            }),
            shift: 0.25,
        }
    }

    #[test]
    fn everything_survives_a_relaunch() {
        let (_dir, path) = file();
        let leaf = Uuid::new_v4();
        let mut kept = SqliteRecentsStore::new(&path)
            .and_then(|store| store.load())
            .expect("first launch");
        let card = kept.open(leaf, "2026-01-01T00:00:00.000Z");
        kept.set_place(card, leaf, Some(place(3)));
        kept.set_pinned(card, true);
        kept.add_group("Étude", "2026-01-01T00:00:01.000Z");
        kept.open(leaf, "2026-01-01T00:00:02.000Z");
        kept.open(Uuid::new_v4(), "2026-01-01T00:00:03.000Z");
        SqliteRecentsStore::new(&path)
            .and_then(|store| store.save(&kept))
            .expect("save");
        let read = SqliteRecentsStore::new(&path)
            .and_then(|store| store.load())
            .expect("relaunch");
        assert_eq!(read, kept);
    }

    #[test]
    fn a_place_is_noted_without_touching_the_rest() {
        let (_dir, path) = file();
        let store = SqliteRecentsStore::new(&path).expect("open");
        let mut recents = store.load().expect("load");
        let leaf = Uuid::new_v4();
        let card = recents.open(leaf, "2026-01-01T00:00:00.000Z");
        store.save(&recents).expect("save");

        let noted = place(12);
        store.save_place(card, leaf, Some(&noted)).expect("place");
        store
            .save_place(Uuid::new_v4(), leaf, Some(&noted))
            .expect("closed card");
        let read = store.load().expect("load");
        assert_eq!(read.card(card).and_then(RecentCard::place), Some(&noted));

        store.save_place(card, leaf, None).expect("back to the top");
        assert_eq!(store.load().expect("load"), recents);
    }

    #[test]
    fn an_unreadable_file_is_set_aside_not_written_over() {
        let (dir, path) = file();
        std::fs::write(&path, "not a database, but someone's bytes").expect("write");
        let store = SqliteRecentsStore::new(&path).expect("open");
        assert!(store.load().expect("load").current().is_main());
        let aside = std::fs::read_dir(&dir.0)
            .expect("dir")
            .filter_map(Result::ok)
            .find(|file| file.file_name().to_string_lossy().contains("unreadable"))
            .expect("set aside");
        let bytes = std::fs::read_to_string(aside.path()).expect("read");
        assert_eq!(bytes, "not a database, but someone's bytes");
    }

    #[test]
    fn a_damaged_row_costs_that_row_only() {
        let (_dir, path) = file();
        let store = SqliteRecentsStore::new(&path).expect("open");
        let mut recents = store.load().expect("load");
        let leaf = Uuid::new_v4();
        let card = recents.open(leaf, "2026-01-01T00:00:00.000Z");
        recents.set_place(card, leaf, Some(place(1)));
        recents.open(Uuid::new_v4(), "2026-01-01T00:00:00.000Z");
        store.save(&recents).expect("save");
        {
            let conn = store.conn.lock().expect("lock");
            conn.execute("UPDATE recent_places SET place = 'nonsense'", [])
                .expect("damage");
            conn.execute(
                "UPDATE recent_cards SET leaf_id = 'nonsense' WHERE position = 1",
                [],
            )
            .expect("damage");
        }
        let read = store.load().expect("load");
        assert_eq!(read.current().cards.len(), 1);
        assert_eq!(read.current().active_card_id, Some(card));
        assert_eq!(read.card(card).and_then(RecentCard::place), None);
    }
}
