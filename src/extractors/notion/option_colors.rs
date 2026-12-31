//! Brings the colours of the options from Notion, and nothing else (#717).
//!
//! Books imported before their Notion id was kept are unknown to a new
//! import, which would copy them. Here a book is found by its id or, failing
//! that, by its title; no page is read and no row or leaf is written.

use std::collections::BTreeMap;

use uuid::Uuid;

use super::client::NotionClient;
use super::mapper::map_option_colors;
use super::{list_books_v2025, normalize_notion_id};
use crate::application::book_use_cases;
use crate::application::error::PinkhaError;
use crate::application::unit_of_work::UnitOfWork;
use crate::domain::book::PropertyType;
use crate::extractors::ExtractorError;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ColorsFound {
    /// Options that got a colour.
    pub options: u32,
    /// Titles of the books with options that Notion does not show, or shows
    /// more than once.
    pub unmatched: Vec<String>,
}

/// Gives the options of every book the colour they have at Notion. An option
/// that has one already keeps it.
pub async fn import_option_colors(
    token: &str,
    uow: &dyn UnitOfWork,
) -> Result<ColorsFound, ExtractorError> {
    let databases: Vec<(String, String)> = list_books_v2025(token)
        .await?
        .into_iter()
        .map(|database| (database.id, database.title))
        .collect();
    let client = NotionClient::new(token)?;
    let mut found = ColorsFound::default();
    for meta in uow.books().list_meta()? {
        let book = uow.books().load(meta.id)?;
        let has_options = book.properties.iter().any(|p| {
            matches!(
                p.type_,
                PropertyType::Selection(_) | PropertyType::SelectionMultiple(_)
            )
        });
        if !has_options {
            continue;
        }
        let title: String = book.title.iter().map(|run| run.content.as_str()).collect();
        let Some(database) = matching(book.notion_id.as_deref(), &title, &databases) else {
            found.unmatched.push(title);
            continue;
        };
        let schema = match client.get_book(database).await {
            Ok(schema) => schema,
            // Listed, but not readable: the other books still get theirs.
            Err(ExtractorError::Http {
                status: 400 | 403 | 404,
                ..
            }) => {
                found.unmatched.push(title);
                continue;
            }
            Err(e) => return Err(e),
        };
        let columns = schema
            .properties
            .iter()
            .map(|(name, column)| (name.clone(), map_option_colors(column)))
            .collect();
        found.options += color_options(uow, book.id, &columns)?;
    }
    Ok(found)
}

/// The Notion database a book comes from: the one with its id, or the only
/// one with its title.
fn matching<'a>(
    notion_id: Option<&str>,
    title: &str,
    databases: &'a [(String, String)],
) -> Option<&'a str> {
    if let Some(notion_id) = notion_id {
        let of_id = databases
            .iter()
            .find(|(id, _)| normalize_notion_id(id) == notion_id);
        if let Some((id, _)) = of_id {
            return Some(id);
        }
    }
    let key = |title: &str| title.trim().to_lowercase();
    let mut same_title = databases.iter().filter(|(_, t)| key(t) == key(title));
    match (same_title.next(), same_title.next()) {
        (Some((id, _)), None) if !title.trim().is_empty() => Some(id),
        _ => None,
    }
}

/// Colours the options a book has, by column name then option name. Returns
/// how many got a colour.
pub fn color_options(
    uow: &dyn UnitOfWork,
    book_id: Uuid,
    columns: &BTreeMap<String, BTreeMap<String, String>>,
) -> Result<u32, PinkhaError> {
    let mut colored = 0;
    for property in uow.books().load(book_id)?.properties {
        let (PropertyType::Selection(options) | PropertyType::SelectionMultiple(options)) =
            &property.type_
        else {
            continue;
        };
        let Some(colors) = columns.get(&property.name) else {
            continue;
        };
        let missing: BTreeMap<_, _> = colors
            .iter()
            .filter(|(option, _)| {
                options.contains(option) && !property.option_colors.contains_key(*option)
            })
            .map(|(option, color)| (option.clone(), color.clone()))
            .collect();
        colored += missing.len() as u32;
        book_use_cases::adopt_option_colors(uow, book_id, property.id, missing)?;
    }
    Ok(colored)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn databases() -> Vec<(String, String)> {
        [
            ("11111111-2222-3333-4444-555555555555", "Journal"),
            ("66666666-2222-3333-4444-555555555555", "Twice"),
            ("77777777-2222-3333-4444-555555555555", "twice "),
            ("88888888-2222-3333-4444-555555555555", ""),
        ]
        .map(|(id, title)| (id.to_string(), title.to_string()))
        .to_vec()
    }

    #[test]
    fn a_book_is_found_by_its_id_even_renamed() {
        let id = normalize_notion_id("11111111-2222-3333-4444-555555555555");
        let databases = databases();
        assert_eq!(
            matching(Some(&id), "Renamed", &databases),
            Some("11111111-2222-3333-4444-555555555555")
        );
    }

    #[test]
    fn without_an_id_only_one_database_of_that_title_will_do() {
        let databases = databases();
        assert_eq!(
            matching(None, " journal", &databases),
            Some("11111111-2222-3333-4444-555555555555")
        );
        assert_eq!(matching(None, "Twice", &databases), None);
        assert_eq!(matching(None, "Other", &databases), None);
        assert_eq!(matching(None, "", &databases), None);
    }
}
