use crate::application::book_repository::BookRepository;
use crate::application::error::PinkhaError;
use crate::application::resilience::retry_with_backoff;
use crate::domain::book::{Book, BookMeta};
use crate::domain::leaf::InlineText;
use crate::infrastructure::migrations::apply_book_migrations;
use rusqlite::{Connection, OptionalExtension, params};
use std::sync::Mutex;
use uuid::Uuid;

/// SQLite-backed book store.
///
/// Mirrors [`SqliteLeafStore`] but for [`Book`] records. Uses WAL mode,
/// exponential-backoff retries on transient SQLite errors, and soft deletes
/// (`deleted_at` timestamp) so that records remain recoverable and CRDT-ready.
pub struct SqliteBookStore {
    conn: Mutex<Connection>,
}

impl SqliteBookStore {
    /// Opens (or creates) a SQLite book at `path`, enables WAL mode, and
    /// applies all pending schema migrations.
    pub fn new(path: &str) -> Result<Self, PinkhaError> {
        let mut conn = Connection::open(path).map_err(|e| PinkhaError::Db(e.to_string()))?;
        conn.execute_batch("PRAGMA journal_mode=WAL;")
            .map_err(|e| PinkhaError::Db(e.to_string()))?;
        apply_book_migrations(&mut conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    /// Creates an in-memory store — useful for unit tests.
    pub fn in_memory() -> Result<Self, PinkhaError> {
        Self::new(":memory:")
    }
}

impl BookRepository for SqliteBookStore {
    fn find_by_notion_id(&self, notion_id: &str) -> Result<Option<Uuid>, PinkhaError> {
        retry_with_backoff(|| {
            let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
            // Most recently touched first: should two live rows ever share an
            // origin (an import from before this lookup existed), the one the
            // user last worked on wins.
            let found: Option<String> = conn
                .query_row(
                    "SELECT id FROM books WHERE notion_id = ?1 AND deleted_at IS NULL
                      ORDER BY updated_at DESC LIMIT 1",
                    params![notion_id],
                    |row| row.get(0),
                )
                .optional()
                .map_err(|e| PinkhaError::Db(e.to_string()))?;
            found
                .map(|s| Uuid::parse_str(&s).map_err(|e| PinkhaError::Db(e.to_string())))
                .transpose()
        })
    }

    fn save(&self, db: &Book) -> Result<(), PinkhaError> {
        // Pre-compute outside the retry closure: no extra cost on retries.
        let data = serde_json::to_string(db)?;
        let title_text: String = db
            .title
            .iter()
            .map(|i| i.content.as_str())
            .collect::<Vec<_>>()
            .join("");
        let title_json = serde_json::to_string(&db.title)?;
        let now = chrono::Utc::now().to_rfc3339();
        let id = db.id.to_string();

        let cover = db.cover.clone();
        let icon = db.icon.clone();
        // `created_at` on the row is set only at the very first INSERT
        // and frozen on every subsequent UPSERT. Importers can pin the
        // origin platform's creation timestamp via `db.created_at`
        // (e.g. Notion's `created_time`) — `None` falls back to `now()`
        // for native pinkha books.
        let created_at = db.created_at.clone().unwrap_or_else(|| now.clone());
        let notion_id = db.notion_id.clone();
        retry_with_backoff(|| {
            let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
            conn.execute(
                "INSERT INTO books (id, title_text, title_json, cover, icon, updated_at, created_at, data, notion_id)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                 ON CONFLICT(id) DO UPDATE SET
                    title_text = excluded.title_text,
                    title_json = excluded.title_json,
                    cover      = excluded.cover,
                    icon       = excluded.icon,
                    updated_at = excluded.updated_at,
                    data       = excluded.data,
                    notion_id  = excluded.notion_id,
                    deleted_at = NULL",
                params![id, title_text, title_json, cover, icon, now, created_at, data, notion_id],
            )
            .map_err(|e| PinkhaError::Db(e.to_string()))?;
            Ok(())
        })
    }

    fn load(&self, id: Uuid) -> Result<Book, PinkhaError> {
        retry_with_backoff(|| {
            let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
            let result = conn.query_row(
                "SELECT data FROM books WHERE id = ?1 AND deleted_at IS NULL",
                params![id.to_string()],
                |row| row.get::<_, String>(0),
            );
            match result {
                Ok(data) => Ok(serde_json::from_str(&data)?),
                Err(rusqlite::Error::QueryReturnedNoRows) => Err(PinkhaError::NotFound(id)),
                Err(e) => Err(PinkhaError::Db(e.to_string())),
            }
        })
    }

    fn list_meta(&self) -> Result<Vec<BookMeta>, PinkhaError> {
        retry_with_backoff(|| {
            let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
            let mut stmt = conn
                .prepare("SELECT id, title_json, cover, icon, updated_at, created_at FROM books WHERE deleted_at IS NULL")
                .map_err(|e| PinkhaError::Db(e.to_string()))?;
            let rows = stmt
                .query_map([], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, Option<String>>(2)?,
                        row.get::<_, Option<String>>(3)?,
                        row.get::<_, String>(4)?,
                        row.get::<_, String>(5)?,
                    ))
                })
                .map_err(|e| PinkhaError::Db(e.to_string()))?;
            let mut metas = Vec::new();
            for row in rows {
                let (id_str, title_json, cover, icon, updated_at, created_at) =
                    row.map_err(|e| PinkhaError::Db(e.to_string()))?;
                let id = Uuid::parse_str(&id_str).map_err(|_| {
                    PinkhaError::InvalidOperation(format!("invalid UUID: {id_str}"))
                })?;
                let title: Vec<InlineText> = serde_json::from_str(&title_json)?;
                metas.push(BookMeta {
                    id,
                    title,
                    cover,
                    icon,
                    updated_at,
                    created_at,
                });
            }
            Ok(metas)
        })
    }

    fn delete(&self, id: Uuid) -> Result<(), PinkhaError> {
        retry_with_backoff(|| {
            let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
            let affected = conn
                .execute(
                    "UPDATE books SET deleted_at = ?1 WHERE id = ?2 AND deleted_at IS NULL",
                    params![chrono::Utc::now().to_rfc3339(), id.to_string()],
                )
                .map_err(|e| PinkhaError::Db(e.to_string()))?;
            if affected == 0 {
                return Err(PinkhaError::NotFound(id));
            }
            Ok(())
        })
    }

    fn list_deleted(&self) -> Result<Vec<BookMeta>, PinkhaError> {
        retry_with_backoff(|| {
            let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
            let mut stmt = conn
                .prepare(
                    "SELECT id, title_json, cover, icon, updated_at, created_at FROM books
                     WHERE deleted_at IS NOT NULL ORDER BY deleted_at DESC",
                )
                .map_err(|e| PinkhaError::Db(e.to_string()))?;
            let rows = stmt
                .query_map([], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, Option<String>>(2)?,
                        row.get::<_, Option<String>>(3)?,
                        row.get::<_, String>(4)?,
                        row.get::<_, String>(5)?,
                    ))
                })
                .map_err(|e| PinkhaError::Db(e.to_string()))?;
            let mut metas = Vec::new();
            for row in rows {
                let (id_str, title_json, cover, icon, updated_at, created_at) =
                    row.map_err(|e| PinkhaError::Db(e.to_string()))?;
                let id = Uuid::parse_str(&id_str).map_err(|_| {
                    PinkhaError::InvalidOperation(format!("invalid UUID: {id_str}"))
                })?;
                let title: Vec<InlineText> = serde_json::from_str(&title_json)?;
                metas.push(BookMeta {
                    id,
                    title,
                    cover,
                    icon,
                    updated_at,
                    created_at,
                });
            }
            Ok(metas)
        })
    }

    fn restore(&self, id: Uuid) -> Result<(), PinkhaError> {
        retry_with_backoff(|| {
            let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
            let affected = conn
                .execute(
                    "UPDATE books SET deleted_at = NULL, updated_at = ?1
                     WHERE id = ?2 AND deleted_at IS NOT NULL",
                    params![chrono::Utc::now().to_rfc3339(), id.to_string()],
                )
                .map_err(|e| PinkhaError::Db(e.to_string()))?;
            if affected == 0 {
                return Err(PinkhaError::NotFound(id));
            }
            Ok(())
        })
    }

    fn purge(&self, id: Uuid) -> Result<(), PinkhaError> {
        retry_with_backoff(|| {
            let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
            let affected = conn
                .execute(
                    "DELETE FROM books WHERE id = ?1 AND deleted_at IS NOT NULL",
                    params![id.to_string()],
                )
                .map_err(|e| PinkhaError::Db(e.to_string()))?;
            if affected == 0 {
                return Err(PinkhaError::InvalidOperation(format!(
                    "book {id} must be soft-deleted before it can be purged"
                )));
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::book::Book;

    fn store() -> SqliteBookStore {
        SqliteBookStore::in_memory().unwrap()
    }

    fn title(s: &str) -> Vec<InlineText> {
        vec![InlineText {
            content: s.to_string(),
            styles: vec![],
        }]
    }

    fn db(name: &str) -> Book {
        Book::new(title(name), vec![])
    }

    // ── PRO-235 : find a re-imported book by its Notion origin ──────────

    #[test]
    fn an_imported_book_is_found_by_its_notion_id() {
        let store = store();
        let mut book = db("De Notion");
        book.notion_id = Some("db42".into());
        store.save(&book).unwrap();
        store.save(&db("Natif")).unwrap();

        assert_eq!(store.find_by_notion_id("db42").unwrap(), Some(book.id));
        assert_eq!(
            store.load(book.id).unwrap().notion_id.as_deref(),
            Some("db42")
        );
        assert_eq!(store.find_by_notion_id("inconnu").unwrap(), None);
    }

    #[test]
    fn a_composted_book_is_not_found_by_its_notion_id() {
        let store = store();
        let mut book = db("Jeté");
        book.notion_id = Some("db42".into());
        store.save(&book).unwrap();
        store.delete(book.id).unwrap();
        assert_eq!(store.find_by_notion_id("db42").unwrap(), None);
    }

    #[test]
    fn test_save_puis_load() {
        let store = store();
        let d = db("Projets");
        store.save(&d).unwrap();
        let loaded = store.load(d.id).unwrap();
        assert_eq!(loaded.id, d.id);
        assert_eq!(loaded.title, d.title);
    }

    #[test]
    fn test_load_inexistant_retourne_non_trouve() {
        let store = store();
        assert!(matches!(
            store.load(Uuid::new_v4()),
            Err(PinkhaError::NotFound(_))
        ));
    }

    #[test]
    fn test_list_meta_retourne_books_actives() {
        let store = store();
        store.save(&db("Tâches")).unwrap();
        store.save(&db("Projets")).unwrap();
        assert_eq!(store.list_meta().unwrap().len(), 2);
    }

    #[test]
    fn test_delete_soft_masque_du_listing_et_du_load() {
        let store = store();
        let d = db("À supprimer");
        store.save(&d).unwrap();
        store.delete(d.id).unwrap();
        assert!(store.list_meta().unwrap().is_empty());
        assert!(matches!(store.load(d.id), Err(PinkhaError::NotFound(_))));
    }

    #[test]
    fn test_delete_inexistant_retourne_non_trouve() {
        let store = store();
        assert!(matches!(
            store.delete(Uuid::new_v4()),
            Err(PinkhaError::NotFound(_))
        ));
    }

    #[test]
    fn test_save_ecrase_version_precedente() {
        let store = store();
        let mut d = db("Ancien");
        store.save(&d).unwrap();
        d.title = title("Nouveau");
        store.save(&d).unwrap();
        let loaded = store.load(d.id).unwrap();
        assert_eq!(loaded.title[0].content, "Nouveau");
    }

    #[test]
    fn test_save_restaure_apres_suppression() {
        let store = store();
        let d = db("Restauré");
        store.save(&d).unwrap();
        store.delete(d.id).unwrap();
        store.save(&d).unwrap();
        assert!(store.load(d.id).is_ok());
        assert_eq!(store.list_meta().unwrap().len(), 1);
    }

    #[test]
    fn test_list_meta_contient_created_at() {
        let store = store();
        store.save(&db("Test")).unwrap();
        let metas = store.list_meta().unwrap();
        assert!(!metas[0].created_at.is_empty());
        assert!(metas[0].created_at.starts_with("20"));
    }

    #[test]
    fn test_created_at_ne_change_pas_apres_save() {
        let store = store();
        let d = db("Test");
        store.save(&d).unwrap();
        let created_at_initial = store.list_meta().unwrap()[0].created_at.clone();
        store.save(&d).unwrap();
        let created_at_after = store.list_meta().unwrap()[0].created_at.clone();
        assert_eq!(created_at_initial, created_at_after);
    }

    #[test]
    fn test_list_meta_contient_updated_at() {
        let store = store();
        store.save(&db("Test")).unwrap();
        let metas = store.list_meta().unwrap();
        assert!(!metas[0].updated_at.is_empty());
        assert!(metas[0].updated_at.starts_with("20")); // ISO 8601
    }

    #[test]
    fn test_list_meta_sans_deserialiser_les_entries() {
        let store = store();
        use crate::domain::book::{Entry, Property, PropertyType, PropertyValue};
        use std::collections::HashMap;
        let prop = Property::new("Nom", PropertyType::Text);
        let prop_id = prop.id;
        let mut d = Book::new(title("DB riche"), vec![prop]);
        let mut values = HashMap::new();
        values.insert(prop_id, PropertyValue::Text("entrée test".to_string()));
        d.entries.push(Entry::new(values));
        store.save(&d).unwrap();
        let metas = store.list_meta().unwrap();
        assert_eq!(metas[0].title[0].content, "DB riche");
    }
}
