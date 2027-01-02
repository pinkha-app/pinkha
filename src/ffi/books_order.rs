//! The Books tab's sort on the [`PinkhaApi`] facade: the books come back
//! already sorted, so Swift only displays them (Rust-first).

use crate::application::book_use_cases::{self, BookSortKey, LibraryItem};

use super::types::{BookMetaFfi, book_meta_to_ffi};
use super::validation::{parse_uuid, parse_uuids};
use super::{PinkhaApi, PinkhaError};

/// One Library item as its sort sees it. Dates are RFC 3339 or bare days.
#[derive(Debug, Clone)]
pub struct LibraryOrderItemFfi {
    pub id: String,
    pub title: String,
    pub created_at: String,
    pub updated_at: String,
    pub published_at: String,
    pub manual_order: Option<i32>,
}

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

fn parse_items(items: Vec<LibraryOrderItemFfi>) -> Result<Vec<LibraryItem>, PinkhaError> {
    items
        .into_iter()
        .map(|item| {
            Ok(LibraryItem {
                id: parse_uuid(&item.id)?,
                title: item.title,
                created_at: item.created_at,
                updated_at: item.updated_at,
                published_at: item.published_at,
                manual_order: item.manual_order,
            })
        })
        .collect()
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

    /// The Library's items (leaves and books) in the order `key` gives —
    /// the same rule, ties included, as the Books tab and a book's own
    /// date sorts (#526). Returns the ids, first first.
    pub fn order_library_items(
        &self,
        items: Vec<LibraryOrderItemFfi>,
        key: BookSortKeyFfi,
        ascending: bool,
    ) -> Result<Vec<String>, PinkhaError> {
        let mut items = parse_items(items)?;
        book_use_cases::sort_items(&mut items, key.into(), ascending);
        Ok(items.into_iter().map(|item| item.id.to_string()).collect())
    }

    /// The Library's items in the order made by hand for one screen; those
    /// never placed come first, newest first. Returns the ids.
    pub fn arrange_library_items(
        &self,
        items: Vec<LibraryOrderItemFfi>,
        arrangement: Vec<String>,
    ) -> Result<Vec<String>, PinkhaError> {
        let ids = book_use_cases::arrange(parse_items(items)?, &parse_uuids(arrangement)?);
        Ok(ids.iter().map(ToString::to_string).collect())
    }

    /// The arrangement once the rows on screen read `shown`; what is not on
    /// screen keeps its place.
    pub fn rearrange_library_items(
        &self,
        arrangement: Vec<String>,
        shown: Vec<String>,
    ) -> Result<Vec<String>, PinkhaError> {
        let ids = book_use_cases::rearrange(&parse_uuids(arrangement)?, &parse_uuids(shown)?);
        Ok(ids.iter().map(ToString::to_string).collect())
    }

    /// Persists the Books tab's manual order: the first id gets 0, the next
    /// 1, and so on.
    pub fn set_books_manual_order(&self, ordered_ids: Vec<String>) -> Result<(), PinkhaError> {
        let uuids = parse_uuids(ordered_ids)?;
        book_use_cases::set_book_manual_order(&self.uow(), &uuids).map_err(PinkhaError::from)
    }
}
