use crate::application::error::PinkhaError;
use crate::domain::book::{Book, BookLink, BookMeta, PropertyValue};
use std::collections::HashMap;
use uuid::Uuid;

/// Persistence contract for books.
///
/// Any storage backend (SQLite, JSON, in-memory mock) must implement this trait.
/// Book use cases depend exclusively on this abstraction — never on a concrete store.
pub trait BookRepository: Send + Sync {
    /// The live book imported from this Notion id, if any (PRO-235).
    ///
    /// `notion_id` is normalised (`normalize_notion_id`). Composted copies
    /// are ignored: the user threw them away, a re-import brings a fresh one.
    /// The default answers "never imported", which is what the in-memory
    /// test doubles mean; the SQLite store overrides it.
    fn find_by_notion_id(&self, _notion_id: &str) -> Result<Option<Uuid>, PinkhaError> {
        Ok(None)
    }

    /// Persists a book, creating or replacing it as needed.
    fn save(&self, db: &Book) -> Result<(), PinkhaError>;

    /// Saves several books as one change: all of them or none, on a store
    /// that has transactions. The default saves them in order; a caller that
    /// moves a row puts the book that receives it first, so that a failure
    /// in between never leaves the row nowhere.
    fn save_together(&self, books: &[Book]) -> Result<(), PinkhaError> {
        books.iter().try_for_each(|book| self.save(book))
    }

    /// Loads a full book including all properties, entries, and views.
    fn load(&self, id: Uuid) -> Result<Book, PinkhaError>;

    /// Returns lightweight metadata for all books (no entries loaded).
    fn list_meta(&self) -> Result<Vec<BookMeta>, PinkhaError>;

    /// The live books that may bind `leaf_id` — a superset: callers still
    /// load each one and look for the row. The default is every book; the
    /// SQLite store narrows it to the books whose stored data mentions the
    /// id, so opening a leaf does not decode the whole library.
    fn candidate_books_for_leaf(&self, _leaf_id: Uuid) -> Result<Vec<BookMeta>, PinkhaError> {
        self.list_meta()
    }

    /// The cells `leaf_id` would bring to `book` by itself, before it is one
    /// of its rows. A vault keeps cells in the leaf's own file, where those
    /// of a book it left are still written; elsewhere they are in the book.
    fn cells_kept_by_leaf(
        &self,
        _book: &Book,
        _leaf_id: Uuid,
    ) -> Result<HashMap<Uuid, PropertyValue>, PinkhaError> {
        Ok(HashMap::new())
    }

    /// Soft-deletes (or permanently removes) a book by ID.
    fn delete(&self, id: Uuid) -> Result<(), PinkhaError>;

    /// Returns metadata for soft-deleted books (in the trash), newest first.
    fn list_deleted(&self) -> Result<Vec<BookMeta>, PinkhaError> {
        Ok(vec![])
    }

    /// Restores a soft-deleted book by clearing its `deleted_at`. Returns
    /// `NotFound` when the id doesn't match a soft-deleted book.
    fn restore(&self, _id: Uuid) -> Result<(), PinkhaError> {
        Err(PinkhaError::InvalidOperation(
            "restore not supported by this repository".into(),
        ))
    }

    /// Permanently removes a soft-deleted book. Implementations should
    /// refuse when the book is still live.
    fn purge(&self, _id: Uuid) -> Result<(), PinkhaError> {
        Err(PinkhaError::InvalidOperation(
            "purge not supported by this repository".into(),
        ))
    }

    /// Rewrites the Books tab's manual order: the first id gets 0, the
    /// second 1, and so on. Ids of missing or discarded books are skipped.
    /// Parallel to [`crate::application::repository::LeafRepository::set_manual_order`].
    fn set_manual_order(&self, _ordered_ids: &[Uuid]) -> Result<(), PinkhaError> {
        Err(PinkhaError::InvalidOperation(
            "set_manual_order not supported by this repository".into(),
        ))
    }

    /// The link of every book to its next one, composted books included when
    /// the store has a compost. Stores override it to answer without
    /// decoding every book.
    fn book_links(&self) -> Result<Vec<BookLink>, PinkhaError> {
        self.list_meta()?
            .into_iter()
            .map(|meta| {
                Ok(BookLink {
                    book_id: meta.id,
                    next: self.load(meta.id)?.next_book_id,
                    live: true,
                })
            })
            .collect()
    }

    /// Writes `Book::next_book_id` alone. Stores override it to reach a
    /// composted book without restoring it, and to leave `updated_at` as it
    /// was: placing a book in a chain is not editing it, as for
    /// [`Self::set_manual_order`].
    fn set_next_book(&self, id: Uuid, next: Option<Uuid>) -> Result<(), PinkhaError> {
        let mut book = self.load(id)?;
        book.next_book_id = next;
        self.save(&book)
    }
}
