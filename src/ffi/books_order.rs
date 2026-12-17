//! The Books tab's sort on the [`PinkhaApi`] facade: the books come back
//! already sorted, so Swift only displays them (Rust-first).

use crate::application::book_use_cases::{self, BookSortKey};

use super::types::{BookMetaFfi, book_meta_to_ffi};
use super::validation::parse_uuids;
use super::{PinkhaApi, PinkhaError};

/// What the Books tab sorts on. Mirrors [`BookSortKey`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BookSortKeyFfi {
    Manual,
    Name,
    Created,
    Updated,
    Published,
}

impl From<BookSortKeyFfi> for BookSortKey {
    fn from(key: BookSortKeyFfi) -> Self {
        match key {
            BookSortKeyFfi::Manual => Self::Manual,
            BookSortKeyFfi::Name => Self::Name,
            BookSortKeyFfi::Created => Self::Created,
            BookSortKeyFfi::Updated => Self::Updated,
            BookSortKeyFfi::Published => Self::Published,
        }
    }
}

impl PinkhaApi {
    /// Every live book, sorted by `key`. `ascending` is ignored by
    /// `Manual`.
    pub fn list_books_sorted(
        &self,
        key: BookSortKeyFfi,
        ascending: bool,
    ) -> Result<Vec<BookMetaFfi>, PinkhaError> {
        let metas = book_use_cases::list_books_sorted(&self.uow(), key.into(), ascending)
            .map_err(PinkhaError::from)?;
        Ok(metas.into_iter().map(book_meta_to_ffi).collect())
    }

    /// Persists the Books tab's manual order: the first id gets 0, the next
    /// 1, and so on.
    pub fn set_books_manual_order(&self, ordered_ids: Vec<String>) -> Result<(), PinkhaError> {
        let uuids = parse_uuids(ordered_ids)?;
        book_use_cases::set_book_manual_order(&self.uow(), &uuids).map_err(PinkhaError::from)
    }
}
