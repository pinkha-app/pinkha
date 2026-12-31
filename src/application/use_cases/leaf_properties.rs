//! What a leaf shows under its title (#673): the row it is in its book, column
//! by column, and its publish date when no column of the book tells it.
//!
//! The leaf asks once, when it opens. Which column shows is the book's choice
//! (`Book::hides_properties_in_leaves`, `Property::in_leaf`); the others are
//! given too, for the page that lists and edits them all.

use std::collections::HashMap;

use uuid::Uuid;

use crate::application::book_use_cases;
use crate::application::error::PinkhaError;
use crate::application::unit_of_work::UnitOfWork;
use crate::application::use_cases::book_leaf_sync::update_entry_propagating_title;
use crate::application::use_cases::leaf_binding::books_of_leaf;
use crate::domain::book::{
    Book, Entry, Property, PropertyType, PropertyValue, ShownInLeaf, is_same_date,
};

/// One column of the leaf's row.
#[derive(Debug, Clone, PartialEq)]
pub struct LeafProperty {
    pub property: Property,
    pub value: PropertyValue,
    /// Under the title; otherwise behind « N more ».
    pub is_shown: bool,
    /// The names of the rows a relation points at: the value holds ids.
    pub related: Vec<String>,
}

/// The row a leaf is in its book.
#[derive(Debug, Clone, PartialEq)]
pub struct LeafRow {
    pub book_id: Uuid,
    pub entry_id: Uuid,
    pub is_locked: bool,
    /// The book shows nothing in its leaves.
    pub is_hidden: bool,
    pub properties: Vec<LeafProperty>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct LeafProperties {
    pub row: Option<LeafRow>,
    /// The date the leaf counts as published, when nothing else says it: no
    /// column of the book gives it. A loose leaf states it only when it was
    /// set by hand.
    pub published_at: Option<String>,
}

/// Reads what `leaf_id` shows under its title.
pub fn leaf_properties(uow: &dyn UnitOfWork, leaf_id: Uuid) -> Result<LeafProperties, PinkhaError> {
    let leaf = uow.leaves().load_meta(leaf_id)?;
    let was_set =
        !leaf.published_at.is_empty() && !is_same_date(&leaf.published_at, &leaf.created_at);
    // The oldest book, as for the page turn, for a leaf that old data left in
    // two of them.
    let Some(book) = books_of_leaf(uow, leaf_id)?.into_iter().next() else {
        return Ok(LeafProperties {
            row: None,
            published_at: was_set.then_some(leaf.published_at),
        });
    };
    let effective = if leaf.published_at.is_empty() {
        leaf.created_at
    } else {
        leaf.published_at
    };
    let published_at = book.published_at_source.is_none().then_some(effective);
    let Some(entry) = book.rows_of_leaf(leaf_id).next().cloned() else {
        return Err(PinkhaError::NotFound(leaf_id));
    };
    Ok(LeafProperties {
        row: Some(row_of(uow, &book, entry)?),
        published_at,
    })
}

fn row_of(uow: &dyn UnitOfWork, book: &Book, entry: Entry) -> Result<LeafRow, PinkhaError> {
    let entry_id = entry.id;
    // A rollup over a book that is gone leaves the leaf its other columns.
    let entry = match book_use_cases::evaluate_rollups(uow, book, vec![entry.clone()]) {
        Ok(mut computed) => computed.pop().unwrap_or(entry),
        Err(PinkhaError::NotFound(_)) => entry,
        Err(e) => return Err(e),
    };
    let properties = book
        .properties
        .iter()
        .filter(|property| property.belongs_in_leaf())
        .map(|property| {
            let value = entry
                .values
                .get(&property.id)
                .cloned()
                .unwrap_or(PropertyValue::Empty);
            LeafProperty {
                is_shown: !book.hides_properties_in_leaves
                    && property.in_leaf.shows(value.holds_something()),
                related: related_names(uow, property, &value),
                property: property.clone(),
                value,
            }
        })
        .collect();
    Ok(LeafRow {
        book_id: book.id,
        entry_id,
        is_locked: book.locked,
        is_hidden: book.hides_properties_in_leaves,
        properties,
    })
}

fn related_names(uow: &dyn UnitOfWork, property: &Property, value: &PropertyValue) -> Vec<String> {
    let (PropertyType::Relation { book_id }, PropertyValue::Relation(rows)) =
        (&property.type_, value)
    else {
        return Vec::new();
    };
    if rows.is_empty() {
        return Vec::new();
    }
    let Ok(book) = book_use_cases::load_book_for_reading(uow, *book_id) else {
        return Vec::new();
    };
    rows.iter()
        .filter_map(|id| book.entries.iter().find(|e| e.id == *id && !e.is_deleted()))
        .filter_map(|e| book.row_title(e))
        .map(|runs| runs.iter().map(|run| run.content.as_str()).collect())
        .collect()
}

/// Writes one cell of a row, and leaves the others as they are stored: the
/// page that edits it may have been open for a while.
pub fn update_entry_value(
    uow: &dyn UnitOfWork,
    book_id: Uuid,
    entry_id: Uuid,
    property_id: Uuid,
    value: PropertyValue,
) -> Result<(), PinkhaError> {
    let book = uow.books().load(book_id)?;
    let entry = book
        .entries
        .iter()
        .find(|e| e.id == entry_id)
        .ok_or(PinkhaError::NotFound(entry_id))?;
    if !book.properties.iter().any(|p| p.id == property_id) {
        return Err(PinkhaError::NotFound(property_id));
    }
    let mut values: HashMap<Uuid, PropertyValue> = entry.values.clone();
    values.insert(property_id, value);
    update_entry_propagating_title(uow, book_id, entry_id, values)
}

/// Shows or hides the properties of a book in all its leaves.
pub fn set_properties_hidden_in_leaves(
    uow: &dyn UnitOfWork,
    book_id: Uuid,
    hidden: bool,
) -> Result<(), PinkhaError> {
    let mut book = uow.books().load(book_id)?;
    book.hides_properties_in_leaves = hidden;
    uow.books().save(&book)
}

/// Says when the leaves of a book show one of its columns.
pub fn set_property_in_leaf(
    uow: &dyn UnitOfWork,
    book_id: Uuid,
    property_id: Uuid,
    shown: ShownInLeaf,
) -> Result<(), PinkhaError> {
    let mut book = uow.books().load(book_id)?;
    let property = book
        .properties
        .iter_mut()
        .find(|p| p.id == property_id)
        .ok_or(PinkhaError::NotFound(property_id))?;
    property.in_leaf = shown;
    uow.books().save(&book)
}
