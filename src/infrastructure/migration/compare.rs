//! `≅` for whole items: the leaf comparison of `leaf_format::equivalence`
//! (VAULT-FORMAT § 1.1), and its extension to books (N7, N8) and shelves.
//! Each comparison also says which classes of equivalence it relied on —
//! the fields that differ as written but read the same — for the report.
//! A difference names a field, never its content.

use std::collections::{HashMap, HashSet};

use crate::application::migration::{Comparison, Normalisation};
use crate::domain::book::{Book, Entry, PropertyType, PropertyValue};
use crate::domain::leaf::{Block, BlockContent, InlineStyle, InlineText, Leaf};
use crate::domain::shelf::Shelf;
use crate::infrastructure::vault::book_format::values_equivalent;
use crate::infrastructure::vault::dates::same_date;
use crate::infrastructure::vault::leaf_format::canonical_colour;
use crate::infrastructure::vault::leaf_format::equivalence::{inline_equivalent, leaf_difference};

/// N5: absent ≡ empty.
fn same_optional(a: &Option<String>, b: &Option<String>) -> bool {
    a.as_deref().unwrap_or_default() == b.as_deref().unwrap_or_default()
}

fn same_optional_date(a: &Option<String>, b: &Option<String>) -> bool {
    match (
        a.as_deref().filter(|s| !s.is_empty()),
        b.as_deref().filter(|s| !s.is_empty()),
    ) {
        (Some(a), Some(b)) => same_date(a, b),
        (None, None) => true,
        _ => false,
    }
}

/// The classes a comparison relied on, each counted once per item.
#[derive(Default)]
struct Used(Vec<Normalisation>);

impl Used {
    fn add(&mut self, n: Normalisation) {
        if !self.0.contains(&n) {
            self.0.push(n);
        }
    }

    fn optional(&mut self, a: &Option<String>, b: &Option<String>) {
        if a != b {
            self.add(Normalisation::EmptyIsAbsent);
        }
    }

    fn date(&mut self, a: &Option<String>, b: &Option<String>) {
        if a != b {
            self.add(Normalisation::InstantsToTheSecond);
        }
    }

    fn runs(&mut self, a: &[InlineText], b: &[InlineText]) {
        if a == b {
            return;
        }
        let non_canonical = a.iter().chain(b).any(|run| {
            run.styles.iter().any(|style| match style {
                InlineStyle::Color(name) => canonical_colour(name) != *name,
                _ => false,
            })
        });
        if non_canonical {
            self.add(Normalisation::ColourNames);
        }
        let carriage = a.iter().any(|run| run.content.contains('\r'));
        if carriage {
            self.add(Normalisation::LineEndings);
        }
        self.add(Normalisation::RichTextRuns);
    }
}

pub fn compare_leaf(expected: &Leaf, actual: &Leaf) -> Comparison {
    let difference = leaf_difference(expected, actual, &HashSet::new());
    let mut used = Used::default();
    if difference.is_none() {
        used.runs(&expected.title, &actual.title);
        used.optional(&expected.icon, &actual.icon);
        used.optional(&expected.cover, &actual.cover);
        used.optional(&expected.accent_color, &actual.accent_color);
        used.optional(&expected.text_direction, &actual.text_direction);
        used.optional(&expected.theme, &actual.theme);
        used.optional(&expected.notion_id, &actual.notion_id);
        used.date(&expected.created_at, &actual.created_at);
        used.date(&expected.pinned_at, &actual.pinned_at);
        if expected.published_at != actual.published_at {
            if expected.published_at.is_empty() || actual.published_at.is_empty() {
                used.add(Normalisation::PublishedFollowsCreated);
            } else {
                used.add(Normalisation::InstantsToTheSecond);
            }
        }
        blocks_used(&expected.blocks, &actual.blocks, &mut used);
    }
    Comparison {
        difference,
        used: used.0,
    }
}

fn block_runs(content: &BlockContent) -> Option<&[InlineText]> {
    match content {
        BlockContent::Text(runs)
        | BlockContent::BulletedListItem(runs)
        | BlockContent::NumberedListItem(runs)
        | BlockContent::Heading { text: runs, .. }
        | BlockContent::Quote { text: runs, .. }
        | BlockContent::Todo { text: runs, .. }
        | BlockContent::Image { caption: runs, .. } => Some(runs),
        _ => None,
    }
}

/// Called only on two trees `≅` already found equivalent: same shape.
fn blocks_used(expected: &[Block], actual: &[Block], used: &mut Used) {
    for (e, a) in expected.iter().zip(actual) {
        if e.id != a.id {
            used.add(Normalisation::BlockIds);
        }
        if let (Some(x), Some(y)) = (block_runs(&e.content), block_runs(&a.content)) {
            used.runs(x, y);
        }
        if let (BlockContent::Quote { icon: i, .. }, BlockContent::Quote { icon: j, .. }) =
            (&e.content, &a.content)
        {
            used.optional(i, j);
        }
        if let (BlockContent::Code { text: x, .. }, BlockContent::Code { text: y, .. }) =
            (&e.content, &a.content)
            && x != y
            && x.contains('\r')
        {
            used.add(Normalisation::LineEndings);
        }
        if e.color != a.color || e.background_color != a.background_color {
            let named =
                |c: &Option<String>| c.as_deref().filter(|c| !c.is_empty()).map(str::to_string);
            if named(&e.color) == named(&a.color)
                && named(&e.background_color) == named(&a.background_color)
            {
                used.add(Normalisation::EmptyIsAbsent);
            } else {
                used.add(Normalisation::ColourNames);
            }
        }
        used.optional(&e.text_direction, &a.text_direction);
        blocks_used(&e.children, &a.children, used);
    }
}

fn keyed(type_: &PropertyType) -> bool {
    !matches!(type_, PropertyType::Title | PropertyType::Rollup { .. })
}

fn type_name(type_: &PropertyType) -> &'static str {
    match type_ {
        PropertyType::Title => "title",
        PropertyType::Text => "text",
        PropertyType::Number => "number",
        PropertyType::Selection(_) => "selection",
        PropertyType::SelectionMultiple(_) => "selection_multiple",
        PropertyType::Date => "date",
        PropertyType::Checkbox => "checkbox",
        PropertyType::Url => "url",
        PropertyType::Relation { .. } => "relation",
        PropertyType::Rollup { .. } => "rollup",
    }
}

fn title_runs(entry: &Entry, column: Option<uuid::Uuid>) -> Vec<InlineText> {
    column
        .and_then(|c| entry.values.get(&c))
        .and_then(|v| match v {
            PropertyValue::Title(runs) => Some(runs.clone()),
            _ => None,
        })
        .unwrap_or_default()
}

pub fn compare_book(expected: &Book, actual: &Book) -> Comparison {
    let mut used = Used::default();
    let check = |same: bool, what: &str| (!same).then(|| what.to_string());
    let difference = check(inline_equivalent(&expected.title, &actual.title), "title")
        .or_else(|| check(same_optional(&expected.icon, &actual.icon), "icon"))
        .or_else(|| check(same_optional(&expected.cover, &actual.cover), "cover"))
        .or_else(|| {
            check(
                inline_equivalent(&expected.description, &actual.description),
                "description",
            )
        })
        .or_else(|| check(expected.locked == actual.locked, "locked"))
        .or_else(|| check(expected.manual_order == actual.manual_order, "manual_order"))
        .or_else(|| check(expected.next_book_id == actual.next_book_id, "next_book_id"))
        .or_else(|| {
            check(
                expected.published_at_source == actual.published_at_source,
                "published_at_source",
            )
        })
        .or_else(|| {
            check(
                same_optional_date(&expected.created_at, &actual.created_at),
                "created_at",
            )
        })
        .or_else(|| {
            check(
                same_optional(&expected.notion_id, &actual.notion_id),
                "notion_id",
            )
        })
        .or_else(|| properties_difference(expected, actual))
        .or_else(|| check(expected.views == actual.views, "views"))
        .or_else(|| entries_difference(expected, actual, &mut used));
    if difference.is_none() {
        used.runs(&expected.title, &actual.title);
        used.optional(&expected.icon, &actual.icon);
        used.optional(&expected.cover, &actual.cover);
        used.date(&expected.created_at, &actual.created_at);
    }
    Comparison {
        difference,
        used: used.0,
    }
}

fn properties_difference(expected: &Book, actual: &Book) -> Option<String> {
    if expected.properties.len() != actual.properties.len() {
        return Some(format!(
            "properties: {} columns, {} expected",
            actual.properties.len(),
            expected.properties.len()
        ));
    }
    for (i, (e, a)) in expected
        .properties
        .iter()
        .zip(&actual.properties)
        .enumerate()
    {
        if e.id != a.id {
            return Some(format!("properties[{i}]: id"));
        }
        if e.name != a.name {
            return Some(format!("properties[{i}]: name"));
        }
        if e.type_ != a.type_ {
            return Some(format!(
                "properties[{i}]: type ({} read back as {})",
                type_name(&e.type_),
                type_name(&a.type_)
            ));
        }
        if e != a {
            return Some(format!("properties[{i}]"));
        }
    }
    None
}

fn entries_difference(expected: &Book, actual: &Book, used: &mut Used) -> Option<String> {
    if expected.entries.len() != actual.entries.len() {
        return Some(format!(
            "entries: {} rows, {} expected",
            actual.entries.len(),
            expected.entries.len()
        ));
    }
    let actual_by_id: HashMap<uuid::Uuid, (usize, &Entry)> = actual
        .entries
        .iter()
        .enumerate()
        .map(|(i, e)| (e.id, (i, e)))
        .collect();
    let title_column = expected
        .properties
        .iter()
        .find(|p| p.type_ == PropertyType::Title)
        .map(|p| p.id);
    let empty = PropertyValue::Empty;
    for (i, e) in expected.entries.iter().enumerate() {
        let Some((j, a)) = actual_by_id.get(&e.id) else {
            return Some("entries: missing row".to_string());
        };
        if i != *j {
            used.add(Normalisation::Order);
        }
        if e.leaf_id != a.leaf_id {
            return Some("entries: leaf_id".to_string());
        }
        if !same_date(&e.created_at, &a.created_at) {
            return Some("entries: created_at".to_string());
        }
        if e.created_at != a.created_at {
            used.add(Normalisation::InstantsToTheSecond);
        }
        let published = |entry: &Entry| {
            if entry.published_at.is_empty() {
                entry.created_at.clone()
            } else {
                entry.published_at.clone()
            }
        };
        if !same_date(&published(e), &published(a)) {
            return Some("entries: published_at".to_string());
        }
        if e.published_at != a.published_at {
            used.add(if e.published_at.is_empty() || a.published_at.is_empty() {
                Normalisation::PublishedFollowsCreated
            } else {
                Normalisation::InstantsToTheSecond
            });
        }
        if e.deleted_at.is_some() != a.deleted_at.is_some() {
            return Some("entries: deleted".to_string());
        }
        let (x, y) = (title_runs(e, title_column), title_runs(a, title_column));
        if !inline_equivalent(&x, &y) {
            return Some("entries: title".to_string());
        }
        used.runs(&x, &y);
        for property in expected.properties.iter().filter(|p| keyed(&p.type_)) {
            let x = e.values.get(&property.id).unwrap_or(&empty);
            let y = a.values.get(&property.id).unwrap_or(&empty);
            if !values_equivalent(x, y) {
                return Some(format!(
                    "entries: value of a {} column",
                    type_name(&property.type_)
                ));
            }
            if x != y {
                used.add(Normalisation::EmptyCells);
            }
        }
    }
    None
}

pub fn compare_shelf(expected: &Shelf, actual: &Shelf) -> Comparison {
    let mut used = Used::default();
    let check = |same: bool, what: &str| (!same).then(|| what.to_string());
    let difference = check(expected.name == actual.name, "name")
        .or_else(|| check(expected.parent_id == actual.parent_id, "parent_id"))
        .or_else(|| check(same_optional(&expected.icon, &actual.icon), "icon"))
        .or_else(|| check(expected.manual_order == actual.manual_order, "manual_order"))
        .or_else(|| {
            check(
                same_date(&expected.created_at, &actual.created_at),
                "created_at",
            )
        });
    if difference.is_none() {
        used.optional(&expected.icon, &actual.icon);
        if expected.created_at != actual.created_at {
            used.add(Normalisation::InstantsToTheSecond);
        }
    }
    Comparison {
        difference,
        used: used.0,
    }
}
