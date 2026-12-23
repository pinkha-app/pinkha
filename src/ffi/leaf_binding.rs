//! Binding a leaf to a book on the [`PinkhaApi`] facade: which book holds it,
//! what moving it would do, and the move itself.

use std::collections::HashMap;

use uuid::Uuid;

use crate::application::use_cases;
use crate::domain::book::PropertyValue;

use super::types::{BookMetaFfi, book_meta_to_ffi};
use super::validation::{parse_json, parse_uuid, to_json};
use super::{PinkhaApi, PinkhaError};

/// A cell the new book has no column for. `value_json` is a `PropertyValue`.
#[derive(Debug, Clone)]
pub struct LeftBehindCellFfi {
    pub column: String,
    pub value_json: String,
}

/// What binding a leaf to a book would do.
#[derive(Debug, Clone)]
pub struct LeafBindingPreviewFfi {
    pub already_bound: bool,
    /// The cells the row would start with: a UUID -> `PropertyValue` map.
    pub values_json: String,
    pub left_behind: Vec<LeftBehindCellFfi>,
}

impl PinkhaApi {
    /// The live books the leaf is a row of, however it was bound: one at
    /// most, but for data older than that rule.
    pub fn books_of_leaf(&self, leaf_id: String) -> Result<Vec<BookMetaFfi>, PinkhaError> {
        let uuid = parse_uuid(&leaf_id)?;
        let books = use_cases::books_of_leaf(&self.uow(), uuid).map_err(PinkhaError::from)?;
        Ok(books.iter().map(|b| book_meta_to_ffi(b.meta())).collect())
    }

    /// Says what [`Self::attach_leaf_to_book`] would do, without doing it.
    pub fn preview_leaf_binding(
        &self,
        book_id: String,
        leaf_id: String,
    ) -> Result<LeafBindingPreviewFfi, PinkhaError> {
        let book_uuid = parse_uuid(&book_id)?;
        let leaf_uuid = parse_uuid(&leaf_id)?;
        let preview = use_cases::preview_binding(&self.uow(), book_uuid, leaf_uuid)
            .map_err(PinkhaError::from)?;
        Ok(LeafBindingPreviewFfi {
            already_bound: preview.already_bound,
            values_json: to_json(&preview.values)?,
            left_behind: preview
                .left_behind
                .into_iter()
                .map(|cell| {
                    Ok(LeftBehindCellFfi {
                        value_json: to_json(&cell.value)?,
                        column: cell.column,
                    })
                })
                .collect::<Result<_, PinkhaError>>()?,
        })
    }

    /// Makes an existing leaf a row of a book, moving it out of the book it
    /// was in. Bound there already: that row is returned as it is. The row
    /// keeps the leaf's own title and dates. Returns the row's UUID.
    pub fn attach_leaf_to_book(
        &self,
        book_id: String,
        leaf_id: String,
        values_json: String,
    ) -> Result<String, PinkhaError> {
        let book_uuid = parse_uuid(&book_id)?;
        let leaf_uuid = parse_uuid(&leaf_id)?;
        let values: HashMap<Uuid, PropertyValue> = parse_json(&values_json)?;
        let row = use_cases::bind_leaf_to_book(&self.uow(), book_uuid, leaf_uuid, values)
            .map_err(PinkhaError::from)?;
        Ok(row.id.to_string())
    }
}
