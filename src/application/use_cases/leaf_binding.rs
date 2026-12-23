//! Binding a leaf to a book (#542). **A leaf is in one book**: binding it to
//! another one moves it there, in both backends — in a vault a file is in one
//! folder (VAULT-FORMAT § 9.8), and SQLite agrees.
//!
//! The row it leaves is discarded, not destroyed: it keeps its cells, stays
//! out of every view, and serves again when the leaf comes back.

use std::collections::HashMap;

use uuid::Uuid;

use crate::application::error::PinkhaError;
use crate::application::unit_of_work::UnitOfWork;
use crate::application::use_cases::book_leaf_sync::books_mentioning;
use crate::domain::book::{Book, Entry, PAGE_LINK_PROPERTY, Property, PropertyType, PropertyValue};

type Cells = HashMap<Uuid, PropertyValue>;

/// A cell of the current row the new book has no column for.
#[derive(Debug, Clone, PartialEq)]
pub struct LeftBehind {
    pub column: String,
    pub value: PropertyValue,
}

/// What binding a leaf to a book would do, before doing it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct BindingPreview {
    /// The leaf already is a row of that book: nothing would change.
    pub already_bound: bool,
    /// The cells the new row would start with, by the new book's columns:
    /// the current row's, matched by column name and type.
    pub values: Cells,
    pub left_behind: Vec<LeftBehind>,
}

/// The live books holding `leaf_id`, by the one rule of `Book::row_leaf`,
/// oldest first. One at most, but for data from before that rule: a leaf in
/// two books keeps both rows, and both are named.
pub fn books_of_leaf(uow: &dyn UnitOfWork, leaf_id: Uuid) -> Result<Vec<Book>, PinkhaError> {
    let mut books = books_mentioning(uow, leaf_id)?;
    books.retain(|book| book.rows_of_leaf(leaf_id).next().is_some());
    books.sort_by(|a, b| a.created_at.cmp(&b.created_at).then(a.id.cmp(&b.id)));
    Ok(books)
}

/// Says what [`bind_leaf_to_book`] would do.
pub fn preview_binding(
    uow: &dyn UnitOfWork,
    book_id: Uuid,
    leaf_id: Uuid,
) -> Result<BindingPreview, PinkhaError> {
    let homes = books_of_leaf(uow, leaf_id)?;
    if homes.iter().any(|home| home.id == book_id) {
        return Ok(BindingPreview {
            already_bound: true,
            ..Default::default()
        });
    }
    let target = uow.books().load(book_id)?;
    let (values, left_behind) = landing_cells(uow, &target, &homes, leaf_id)?;
    Ok(BindingPreview {
        already_bound: false,
        values,
        left_behind,
    })
}

/// Makes `leaf_id` a row of `book_id`, and returns the row.
///
/// - Already there: the existing row, untouched — never a second one.
/// - In another book: moved. Cells follow into the columns of the same name
///   and type; `values` wins over them, an `Empty` included. The books are
///   saved together.
///
/// The row takes the leaf's title and dates, not the moment it was filed: a
/// leaf written in March and filed in December still sorts as March.
pub fn bind_leaf_to_book(
    uow: &dyn UnitOfWork,
    book_id: Uuid,
    leaf_id: Uuid,
    values: Cells,
) -> Result<Entry, PinkhaError> {
    let leaf = uow.leaves().load_meta(leaf_id)?;
    let mut homes = books_of_leaf(uow, leaf_id)?;
    if let Some(row) = homes
        .iter()
        .find(|home| home.id == book_id)
        .and_then(|home| home.rows_of_leaf(leaf_id).next())
    {
        return Ok(row.clone());
    }

    let mut target = uow.books().load(book_id)?;
    let (mut cells, _) = landing_cells(uow, &target, &homes, leaf_id)?;
    cells.extend(values);
    if let Some(column) = target.title_property()
        && !leaf.title.is_empty()
    {
        cells.insert(column, PropertyValue::Title(leaf.title));
    }
    offer_selected_options(&mut target, &cells);

    let former = former_row(&target, leaf_id).map(|row| row.id);
    let mut row = Entry::with_leaf(cells, leaf_id);
    if !leaf.created_at.is_empty() {
        row.created_at = leaf.created_at;
    }
    // Empty keeps meaning « follows its creation ». A date in the book's
    // publish-date column still wins.
    row.published_at = target
        .source_publish_date(&row.values)
        .unwrap_or(leaf.published_at);
    match former.and_then(|id| target.entries.iter_mut().find(|e| e.id == id)) {
        Some(former) => {
            row.id = former.id;
            *former = row.clone();
        }
        None => target.entries.push(row.clone()),
    }

    let left_at = chrono::Utc::now().to_rfc3339();
    for home in &mut homes {
        let leaving: Vec<Uuid> = home.rows_of_leaf(leaf_id).map(|e| e.id).collect();
        for entry in home.entries.iter_mut().filter(|e| leaving.contains(&e.id)) {
            entry.deleted_at = Some(left_at.clone());
        }
    }
    let mut changed = vec![target];
    changed.append(&mut homes);
    uow.books().save_together(&changed)?;
    Ok(row)
}

/// The row the leaf had in `book` before it left it.
fn former_row(book: &Book, leaf_id: Uuid) -> Option<&Entry> {
    book.entries
        .iter()
        .filter(|e| e.is_deleted() && book.row_leaf(e) == Some(leaf_id))
        .max_by(|a, b| a.deleted_at.cmp(&b.deleted_at))
}

/// The cells a leaf brings to `target`: those it had there once, then those
/// of the rows it leaves.
fn landing_cells(
    uow: &dyn UnitOfWork,
    target: &Book,
    homes: &[Book],
    leaf_id: Uuid,
) -> Result<(Cells, Vec<LeftBehind>), PinkhaError> {
    let mut cells = uow.books().cells_kept_by_leaf(target, leaf_id)?;
    if let Some(row) = former_row(target, leaf_id) {
        cells.extend(row.values.clone());
    }
    let mut left_behind = Vec::new();
    for home in homes {
        for row in home.rows_of_leaf(leaf_id) {
            for column in home.properties.iter().filter(|p| carries_a_cell(p)) {
                let Some(value) = row.values.get(&column.id).filter(|v| holds_something(v)) else {
                    continue;
                };
                match target.properties.iter().find(|p| same_column(p, column)) {
                    Some(landing) => {
                        cells.insert(landing.id, value.clone());
                    }
                    None => left_behind.push(LeftBehind {
                        column: column.name.clone(),
                        value: value.clone(),
                    }),
                }
            }
        }
    }
    Ok((cells, left_behind))
}

/// The Title is the leaf's, a rollup is computed, the page link is internal.
fn carries_a_cell(column: &Property) -> bool {
    column.name != PAGE_LINK_PROPERTY
        && !matches!(
            column.type_,
            PropertyType::Title | PropertyType::Rollup { .. }
        )
}

fn same_column(a: &Property, b: &Property) -> bool {
    let same_type = match (&a.type_, &b.type_) {
        (PropertyType::Relation { book_id: a }, PropertyType::Relation { book_id: b }) => a == b,
        (a, b) => std::mem::discriminant(a) == std::mem::discriminant(b),
    };
    same_type && a.name.trim().to_lowercase() == b.name.trim().to_lowercase()
}

/// An unticked box reads the same as no cell at all.
fn holds_something(value: &PropertyValue) -> bool {
    match value {
        PropertyValue::Empty | PropertyValue::Selection(None) | PropertyValue::Checkbox(false) => {
            false
        }
        PropertyValue::Title(runs) => runs.iter().any(|run| !run.content.is_empty()),
        PropertyValue::Text(text)
        | PropertyValue::Date(text)
        | PropertyValue::Url(text)
        | PropertyValue::Selection(Some(text)) => !text.is_empty(),
        PropertyValue::SelectionMultiple(options) => !options.is_empty(),
        PropertyValue::Relation(rows) => !rows.is_empty(),
        PropertyValue::Number(_) | PropertyValue::Checkbox(true) => true,
    }
}

/// An option that came with the leaf becomes one the new book offers;
/// otherwise its cell would show a choice no menu lists.
fn offer_selected_options(book: &mut Book, cells: &Cells) {
    for column in &mut book.properties {
        let chosen: &[String] = match cells.get(&column.id) {
            Some(PropertyValue::Selection(Some(option))) => std::slice::from_ref(option),
            Some(PropertyValue::SelectionMultiple(options)) => options,
            _ => continue,
        };
        if let PropertyType::Selection(offered) | PropertyType::SelectionMultiple(offered) =
            &mut column.type_
        {
            for option in chosen {
                if !offered.contains(option) {
                    offered.push(option.clone());
                }
            }
        }
    }
}
