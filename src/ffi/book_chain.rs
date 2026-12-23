//! Next and previous book (#545) on the [`PinkhaApi`] facade.

use crate::application::book_use_cases::{self, BookLinkEffect};
use crate::application::use_cases;

use super::types::{BookCrossingsFfi, BookMetaFfi, book_meta_to_ffi};
use super::validation::parse_uuid;
use super::{PinkhaApi, PinkhaError};

/// The books read just before and just after one.
#[derive(Debug, Clone)]
pub struct BookNeighboursFfi {
    pub previous: Option<BookMetaFfi>,
    pub next: Option<BookMetaFfi>,
}

/// « `second` follows `first` », a link that exists now.
#[derive(Debug, Clone)]
pub struct LinkedBooksFfi {
    pub first: BookMetaFfi,
    pub second: BookMetaFfi,
}

/// Mirrors [`BookLinkEffect`]: `replaced` is empty when `loops` is true.
#[derive(Debug, Clone)]
pub struct BookLinkEffectFfi {
    pub loops: bool,
    pub replaced: Vec<LinkedBooksFfi>,
}

impl PinkhaApi {
    /// Where the page turn goes past either end of a book.
    pub fn book_crossings(&self, book_id: String) -> Result<BookCrossingsFfi, PinkhaError> {
        let book = parse_uuid(&book_id)?;
        use_cases::book_crossings(&self.uow(), book)
            .map(Into::into)
            .map_err(PinkhaError::from)
    }

    /// The books linked before and after one.
    pub fn book_neighbours(&self, book_id: String) -> Result<BookNeighboursFfi, PinkhaError> {
        let book = parse_uuid(&book_id)?;
        let around =
            book_use_cases::book_neighbours(&self.uow(), book).map_err(PinkhaError::from)?;
        Ok(BookNeighboursFfi {
            previous: around.previous.map(book_meta_to_ffi),
            next: around.next.map(book_meta_to_ffi),
        })
    }

    /// What [`Self::link_books`] would do with the same books.
    pub fn book_link_effect(
        &self,
        first_id: String,
        second_id: String,
    ) -> Result<BookLinkEffectFfi, PinkhaError> {
        let (first, second) = (parse_uuid(&first_id)?, parse_uuid(&second_id)?);
        let effect = book_use_cases::book_link_effect(&self.uow(), first, second)
            .map_err(PinkhaError::from)?;
        Ok(match effect {
            BookLinkEffect::Loops => BookLinkEffectFfi {
                loops: true,
                replaced: vec![],
            },
            BookLinkEffect::Replaces(pairs) => BookLinkEffectFfi {
                loops: false,
                replaced: pairs
                    .into_iter()
                    .map(|pair| LinkedBooksFfi {
                        first: book_meta_to_ffi(pair.first),
                        second: book_meta_to_ffi(pair.second),
                    })
                    .collect(),
            },
        })
    }

    /// Makes `second_id` the next book of `first_id`.
    pub fn link_books(&self, first_id: String, second_id: String) -> Result<(), PinkhaError> {
        let (first, second) = (parse_uuid(&first_id)?, parse_uuid(&second_id)?);
        book_use_cases::link_books(&self.uow(), first, second).map_err(PinkhaError::from)
    }

    /// Leaves a book without a next one.
    pub fn unlink_next_book(&self, book_id: String) -> Result<(), PinkhaError> {
        let book = parse_uuid(&book_id)?;
        book_use_cases::unlink_next_book(&self.uow(), book).map_err(PinkhaError::from)
    }

    /// Leaves a book without a previous one.
    pub fn unlink_previous_book(&self, book_id: String) -> Result<(), PinkhaError> {
        let book = parse_uuid(&book_id)?;
        book_use_cases::unlink_previous_book(&self.uow(), book).map_err(PinkhaError::from)
    }
}
