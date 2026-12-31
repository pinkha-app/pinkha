//! What a book's column holds, at a glance: how many rows fill it, and what
//! its values add up to for its kind — a total for numbers, a span for
//! dates, a count per option for selections.

use uuid::Uuid;

use crate::application::error::PinkhaError;
use crate::application::unit_of_work::UnitOfWork;
use crate::domain::book::{Book, PropertyType, PropertyValue};

/// The summary of one column, over the rows still in the book.
#[derive(Debug, Clone, PartialEq)]
pub struct ColumnSummary {
    /// Rows of the book, compost excluded.
    pub rows: usize,
    /// Rows with a value in this column. `None` for a rollup, whose values
    /// are computed on reading and never stored.
    pub filled: Option<usize>,
    pub details: ColumnDetails,
}

/// The part of a summary that depends on the column's kind.
#[derive(Debug, Clone, PartialEq)]
pub enum ColumnDetails {
    /// Title, text, URL, relation, rollup: the counts say it all.
    Counts,
    /// `None` until one row holds a number.
    Numbers(Option<NumberStats>),
    /// The earliest and latest dates, as stored. `None` until one row holds one.
    Dates(Option<(String, String)>),
    /// Every declared option in its declared order, then any value found in
    /// a row that the column no longer declares.
    Options(Vec<OptionCount>),
    Checkbox {
        checked: usize,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct NumberStats {
    pub sum: f64,
    pub average: f64,
    pub minimum: f64,
    pub maximum: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OptionCount {
    pub name: String,
    pub count: usize,
}

/// Loads the book and summarizes the column `prop_id`.
pub fn column_summary(
    uow: &dyn UnitOfWork,
    book_id: Uuid,
    prop_id: Uuid,
) -> Result<ColumnSummary, PinkhaError> {
    let book = uow.books().load(book_id)?;
    summarize_column(&book, prop_id)
}

/// Pure half of [`column_summary`].
pub fn summarize_column(book: &Book, prop_id: Uuid) -> Result<ColumnSummary, PinkhaError> {
    let property = book
        .properties
        .iter()
        .find(|p| p.id == prop_id)
        .ok_or(PinkhaError::NotFound(prop_id))?;
    let values: Vec<&PropertyValue> = book
        .entries
        .iter()
        .filter(|e| !e.is_deleted())
        .map(|e| e.values.get(&prop_id).unwrap_or(&PropertyValue::Empty))
        .collect();
    let rows = values.len();

    if matches!(property.type_, PropertyType::Rollup { .. }) {
        return Ok(ColumnSummary {
            rows,
            filled: None,
            details: ColumnDetails::Counts,
        });
    }

    let filled = values.iter().filter(|v| is_filled(v)).count();
    let details = match &property.type_ {
        PropertyType::Number => ColumnDetails::Numbers(number_stats(&values)),
        PropertyType::Date => ColumnDetails::Dates(date_span(&values)),
        PropertyType::Selection(declared) | PropertyType::SelectionMultiple(declared) => {
            ColumnDetails::Options(option_counts(declared, &values))
        }
        PropertyType::Checkbox => ColumnDetails::Checkbox {
            checked: values
                .iter()
                .filter(|v| matches!(v, PropertyValue::Checkbox(true)))
                .count(),
        },
        _ => ColumnDetails::Counts,
    };
    Ok(ColumnSummary {
        rows,
        filled: Some(filled),
        details,
    })
}

/// A blank title, an empty string or an empty choice fill nothing. A
/// checkbox always holds a value: unticked is an answer.
fn is_filled(value: &PropertyValue) -> bool {
    match value {
        PropertyValue::Empty => false,
        PropertyValue::Title(runs) => runs.iter().any(|r| !r.content.trim().is_empty()),
        PropertyValue::Text(s) | PropertyValue::Url(s) | PropertyValue::Date(s) => {
            !s.trim().is_empty()
        }
        PropertyValue::Selection(choice) => choice.is_some(),
        PropertyValue::SelectionMultiple(choices) => !choices.is_empty(),
        PropertyValue::Relation(ids) => !ids.is_empty(),
        PropertyValue::Number(_) | PropertyValue::Checkbox(_) => true,
    }
}

fn number_stats(values: &[&PropertyValue]) -> Option<NumberStats> {
    let numbers: Vec<f64> = values
        .iter()
        .filter_map(|v| match v {
            PropertyValue::Number(n) if n.is_finite() => Some(*n),
            _ => None,
        })
        .collect();
    if numbers.is_empty() {
        return None;
    }
    let sum: f64 = numbers.iter().sum();
    Some(NumberStats {
        sum,
        average: sum / numbers.len() as f64,
        minimum: numbers.iter().copied().fold(f64::INFINITY, f64::min),
        maximum: numbers.iter().copied().fold(f64::NEG_INFINITY, f64::max),
    })
}

/// Same order as sorting the column: ISO 8601 strings compared as text.
fn date_span(values: &[&PropertyValue]) -> Option<(String, String)> {
    let mut dates = values.iter().filter_map(|v| match v {
        PropertyValue::Date(d) if !d.trim().is_empty() => Some(d.as_str()),
        _ => None,
    });
    let first = dates.next()?;
    let (earliest, latest) = dates.fold((first, first), |(lo, hi), d| (lo.min(d), hi.max(d)));
    Some((earliest.to_string(), latest.to_string()))
}

fn option_counts(declared: &[String], values: &[&PropertyValue]) -> Vec<OptionCount> {
    let mut counts: Vec<OptionCount> = declared
        .iter()
        .map(|name| OptionCount {
            name: name.clone(),
            count: 0,
        })
        .collect();
    let chosen = values.iter().flat_map(|v| match v {
        PropertyValue::Selection(Some(s)) => vec![s.as_str()],
        PropertyValue::SelectionMultiple(choices) => choices.iter().map(String::as_str).collect(),
        _ => vec![],
    });
    for name in chosen {
        match counts.iter_mut().find(|c| c.name == name) {
            Some(c) => c.count += 1,
            None => counts.push(OptionCount {
                name: name.to_string(),
                count: 1,
            }),
        }
    }
    counts
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::book::{Aggregate, Entry, Property};
    use std::collections::HashMap;

    fn book_with(property: Property, values: Vec<PropertyValue>) -> Book {
        let id = property.id;
        let mut book = Book::new(vec![], vec![property]);
        for value in values {
            let mut cells = HashMap::new();
            cells.insert(id, value);
            book.entries.push(Entry::new(cells));
        }
        book
    }

    #[test]
    fn numbers_add_up_and_blanks_do_not_count() {
        let prop = Property::new("Pages", PropertyType::Number);
        let id = prop.id;
        let book = book_with(
            prop,
            vec![
                PropertyValue::Number(100.0),
                PropertyValue::Number(300.0),
                PropertyValue::Empty,
            ],
        );
        let summary = summarize_column(&book, id).expect("column exists");
        assert_eq!(summary.rows, 3);
        assert_eq!(summary.filled, Some(2));
        assert_eq!(
            summary.details,
            ColumnDetails::Numbers(Some(NumberStats {
                sum: 400.0,
                average: 200.0,
                minimum: 100.0,
                maximum: 300.0,
            }))
        );
    }

    #[test]
    fn a_number_column_nobody_filled_has_no_stats() {
        let prop = Property::new("Pages", PropertyType::Number);
        let id = prop.id;
        let book = book_with(prop, vec![PropertyValue::Empty]);
        let summary = summarize_column(&book, id).expect("column exists");
        assert_eq!(summary.details, ColumnDetails::Numbers(None));
    }

    #[test]
    fn dates_give_their_span() {
        let prop = Property::new("Read on", PropertyType::Date);
        let id = prop.id;
        let book = book_with(
            prop,
            vec![
                PropertyValue::Date("2025-03-01".into()),
                PropertyValue::Date("2024-11-20".into()),
                PropertyValue::Date(String::new()),
                PropertyValue::Date("2026-01-05".into()),
            ],
        );
        let summary = summarize_column(&book, id).expect("column exists");
        assert_eq!(summary.filled, Some(3));
        assert_eq!(
            summary.details,
            ColumnDetails::Dates(Some(("2024-11-20".into(), "2026-01-05".into())))
        );
    }

    #[test]
    fn options_keep_their_order_and_list_strays_last() {
        let prop = Property::new(
            "Tags",
            PropertyType::SelectionMultiple(vec!["Essay".into(), "Poem".into(), "Letter".into()]),
        );
        let id = prop.id;
        let book = book_with(
            prop,
            vec![
                PropertyValue::SelectionMultiple(vec!["Poem".into(), "Essay".into()]),
                PropertyValue::SelectionMultiple(vec!["Poem".into(), "Removed".into()]),
                PropertyValue::SelectionMultiple(vec![]),
            ],
        );
        let summary = summarize_column(&book, id).expect("column exists");
        assert_eq!(summary.filled, Some(2));
        let counts: Vec<(&str, usize)> = match &summary.details {
            ColumnDetails::Options(c) => c.iter().map(|c| (c.name.as_str(), c.count)).collect(),
            other => panic!("expected options, got {other:?}"),
        };
        assert_eq!(
            counts,
            vec![("Essay", 1), ("Poem", 2), ("Letter", 0), ("Removed", 1)]
        );
    }

    #[test]
    fn an_unticked_box_is_filled_but_not_checked() {
        let prop = Property::new("Done", PropertyType::Checkbox);
        let id = prop.id;
        let book = book_with(
            prop,
            vec![
                PropertyValue::Checkbox(true),
                PropertyValue::Checkbox(false),
                PropertyValue::Empty,
            ],
        );
        let summary = summarize_column(&book, id).expect("column exists");
        assert_eq!(summary.filled, Some(2));
        assert_eq!(summary.details, ColumnDetails::Checkbox { checked: 1 });
    }

    #[test]
    fn composted_rows_are_left_out() {
        let prop = Property::new("Notes", PropertyType::Text);
        let id = prop.id;
        let mut book = book_with(
            prop,
            vec![
                PropertyValue::Text("kept".into()),
                PropertyValue::Text("gone".into()),
            ],
        );
        book.entries[1].deleted_at = Some("2026-12-30T12:00:00Z".into());
        let summary = summarize_column(&book, id).expect("column exists");
        assert_eq!(summary.rows, 1);
        assert_eq!(summary.filled, Some(1));
    }

    #[test]
    fn a_rollup_does_not_claim_a_fill_count() {
        let prop = Property::new(
            "Total",
            PropertyType::Rollup {
                relation_prop_id: Uuid::new_v4(),
                target_prop_id: Uuid::new_v4(),
                aggregate: Aggregate::Sum,
            },
        );
        let id = prop.id;
        let book = book_with(prop, vec![PropertyValue::Empty]);
        let summary = summarize_column(&book, id).expect("column exists");
        assert_eq!(summary.filled, None);
        assert_eq!(summary.details, ColumnDetails::Counts);
    }

    #[test]
    fn an_unknown_column_is_not_found() {
        let book = Book::new(vec![], vec![]);
        let missing = Uuid::new_v4();
        assert!(matches!(
            summarize_column(&book, missing),
            Err(PinkhaError::NotFound(id)) if id == missing
        ));
    }
}
