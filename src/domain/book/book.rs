use std::collections::HashMap;

use crate::domain::book::entry::Entry;
use crate::domain::book::property::Property;
use crate::domain::book::property::{PAGE_LINK_PROPERTY, PropertyType, PropertyValue};
use crate::domain::book::view::{View, ViewType};
use crate::domain::leaf::InlineText;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Lightweight book descriptor returned by list operations.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BookMeta {
    /// Book identifier.
    pub id: Uuid,
    /// Rich-text title.
    pub title: Vec<InlineText>,
    /// Optional cover image identifier (URL or local filename).
    /// Mirrors `LeafMeta.cover` so list rows can render a thumbnail.
    #[serde(default)]
    pub cover: Option<String>,
    /// Optional icon (emoji / filename / URL) shown next to the title.
    #[serde(default)]
    pub icon: Option<String>,
    /// ISO 8601 timestamp of the last modification, managed by the infrastructure layer.
    /// Empty when the backend does not provide it (JSON store, mock).
    #[serde(default)]
    pub updated_at: String,
    /// ISO 8601 creation timestamp, set at INSERT and never modified.
    /// Empty when the backend does not provide it (JSON store, mock).
    #[serde(default)]
    pub created_at: String,
    /// When the book was last published: see [`latest_publication`].
    /// Empty when the backend does not provide it (JSON store, mock).
    #[serde(default)]
    pub published_at: String,
    /// Position in the Books tab's Manual sort, mirrors `Book.manual_order`.
    #[serde(default)]
    pub manual_order: Option<i32>,
}

/// A Notion-style book: properties (columns), entries (rows), and views.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Book {
    /// Book identifier.
    pub id: Uuid,
    /// Rich-text title.
    pub title: Vec<InlineText>,
    /// Optional cover image identifier (URL or local filename). Renders
    /// as the book's banner in the doc-like header, same shape as
    /// `Leaf.cover`.
    #[serde(default)]
    pub cover: Option<String>,
    /// Optional emoji / filename / URL displayed next to the title in
    /// the header and in the parent list. Defaults to `None` (the UI
    /// falls back to a built-in tablecells / list icon).
    #[serde(default)]
    pub icon: Option<String>,
    /// Optional rich-text description rendered below the title in the
    /// header. Defaults empty.
    #[serde(default)]
    pub description: Vec<InlineText>,
    /// Read-only flag — when `true`, every editor surface in the UI
    /// renders blocked-out (no toolbar, no add buttons, no swipe).
    /// Mirrors `Leaf.locked` so users keep the same mental model.
    #[serde(default)]
    pub locked: bool,
    /// When set, the Date property identified here drives every entry's
    /// `published_at`: adopting the column backfills existing rows, and
    /// later edits to a cell of this column keep the row's publish date
    /// in sync. `None` = publish dates follow `created_at` unless the
    /// user overrides a row manually.
    #[serde(default)]
    pub published_at_source: Option<Uuid>,
    /// Column definitions.
    pub properties: Vec<Property>,
    /// Rows.
    pub entries: Vec<Entry>,
    /// Named views (filters + sorts + layout).
    pub views: Vec<View>,
    /// Optional override for the book's `created_at` timestamp at first
    /// INSERT. Set by importers (Notion / Bear / Craft) so an imported
    /// book carries its origin platform's creation date through to its
    /// SQLite row. `None` means the store will fall back to `now()`
    /// when persisting — after the first INSERT, the SQLite row's
    /// `created_at` is immutable (mirrors the leaf treatment).
    #[serde(default)]
    pub created_at: Option<String>,
    /// Normalised id of the Notion page database this book was imported from
    /// (`mentions::normalize_notion_id`: lowercase, no dashes). `None` for
    /// everything not imported from Notion. A re-import looks books up by
    /// it instead of creating them again (PRO-235). Mirrored in the indexed
    /// `notion_id` column, like the other denormalised fields.
    #[serde(default)]
    pub notion_id: Option<String>,
    /// Position in the Books tab's Manual sort: 0 first. `None` until the
    /// user drags books into an order; such books come after the ordered
    /// ones. Mirrored in the indexed `manual_order` column on SQLite, and
    /// in `pinkha.order` of the `.base` in a vault (VAULT-FORMAT § 9.4 bis).
    #[serde(default)]
    pub manual_order: Option<i32>,
    /// The view the reader last had open in this book. The book reopens on
    /// it, and a leaf of the book opened from anywhere pages in its order
    /// (`use_cases::page_turn`). `None`, or an id no view has any more,
    /// means the default view: the first List view, else the first view.
    /// Stored in the JSON blob on SQLite, in `pinkha.active_view` of the
    /// `.base` in a vault.
    #[serde(default)]
    pub active_view_id: Option<Uuid>,
    /// The book read after this one (#545): turning past the last leaf opens
    /// its first. The previous book is never stored, only derived from this
    /// field (`BookChain`). An id, so it survives the other book being
    /// renamed. Stored in the JSON blob on SQLite, in `pinkha.next_book` of
    /// the `.base` in a vault.
    #[serde(default)]
    pub next_book_id: Option<Uuid>,
    /// The leaves of the book show none of its columns (#673). Which columns
    /// show otherwise is each column's own `Property::in_leaf`. Stored in the
    /// JSON blob on SQLite, in `pinkha.hides_properties_in_leaves` of the
    /// `.base` in a vault.
    #[serde(default)]
    pub hides_properties_in_leaves: bool,
}

impl Book {
    /// The view the book shows when it opens: the last active one if it
    /// still exists, else the default view.
    pub fn reading_view(&self) -> Option<&View> {
        self.active_view_id
            .and_then(|id| self.views.iter().find(|v| v.id == id))
            .or_else(|| self.default_view())
    }

    /// The leaf a row stands for — **the** rule, for every caller (#526):
    /// its `leaf_id`, else the hidden page-link cell (`__pinkha_page__`).
    ///
    /// The two links exist side by side for historical reasons, and each
    /// path writes a different one: an import writes both, « create leaf in
    /// book » writes `leaf_id` and the cell only if the book already had the
    /// column, « bind to book » writes `leaf_id` alone, and a vault has no
    /// such column at all. The book screen used to read the cell only, so a
    /// row bound any other way could not be opened.
    pub fn row_leaf(&self, entry: &Entry) -> Option<Uuid> {
        entry.leaf_id.or_else(|| {
            let page_link = self
                .properties
                .iter()
                .find(|p| p.name == PAGE_LINK_PROPERTY)?;
            match entry.values.get(&page_link.id) {
                Some(PropertyValue::Text(text)) => Uuid::parse_str(text.trim()).ok(),
                _ => None,
            }
        })
    }

    /// The column that names the rows, when the book has one.
    pub fn title_property(&self) -> Option<Uuid> {
        self.properties
            .iter()
            .find(|p| matches!(p.type_, PropertyType::Title))
            .map(|p| p.id)
    }

    /// The name a row stores in its Title cell.
    pub fn row_title<'e>(&self, entry: &'e Entry) -> Option<&'e [InlineText]> {
        match entry.values.get(&self.title_property()?) {
            Some(PropertyValue::Title(runs)) => Some(runs),
            _ => None,
        }
    }

    /// Writes [`Self::row_leaf`] into each row's `leaf_id`, so whatever reads
    /// the rows — the book screen above all — finds the leaf in one place.
    pub fn resolve_row_leaves(&mut self) {
        let resolved: Vec<Option<Uuid>> = self.entries.iter().map(|e| self.row_leaf(e)).collect();
        for (entry, leaf) in self.entries.iter_mut().zip(resolved) {
            entry.leaf_id = leaf;
        }
    }

    /// A row bound to a leaf has **the leaf's dates** (#528): its creation is
    /// when the leaf was written, not when it was filed in the book, and its
    /// publication is the leaf's own (empty = follows creation) — unless the
    /// book's `published_at_source` column drives publication, as before.
    /// Unbound, tabular rows keep their own dates.
    ///
    /// `leaf_dates(id)` gives `(created_at, published_at)` of a leaf, `None`
    /// when it cannot be read (the row keeps its dates). Returns whether a
    /// row changed.
    pub fn adopt_leaf_dates(
        &mut self,
        mut leaf_dates: impl FnMut(Uuid) -> Option<(String, String)>,
    ) -> bool {
        let leaves: Vec<Option<Uuid>> = self.entries.iter().map(|e| self.row_leaf(e)).collect();
        let source_drives_publication = self.published_at_source.is_some();
        let mut changed = false;
        for (entry, leaf) in self.entries.iter_mut().zip(leaves) {
            let Some((created, published)) = leaf.and_then(&mut leaf_dates) else {
                continue;
            };
            if !created.is_empty() && entry.created_at != created {
                entry.created_at = created;
                changed = true;
            }
            if !source_drives_publication && entry.published_at != published {
                entry.published_at = published;
                changed = true;
            }
        }
        changed
    }

    /// A row bound to a leaf has **the leaf's title** (#542): renaming the
    /// leaf anywhere renames the row. An unnamed leaf leaves the row's name
    /// as it is, rather than hide a name nothing else holds.
    ///
    /// `leaf_title(id)` gives the leaf's title, `None` when it cannot be read.
    /// Returns whether a row changed.
    pub fn adopt_leaf_titles(
        &mut self,
        mut leaf_title: impl FnMut(Uuid) -> Option<Vec<InlineText>>,
    ) -> bool {
        let Some(column) = self.title_property() else {
            return false;
        };
        let leaves: Vec<Option<Uuid>> = self.entries.iter().map(|e| self.row_leaf(e)).collect();
        let mut changed = false;
        for (entry, leaf) in self.entries.iter_mut().zip(leaves) {
            let Some(title) = leaf.and_then(&mut leaf_title).filter(|t| !t.is_empty()) else {
                continue;
            };
            let title = PropertyValue::Title(title);
            if entry.values.get(&column) != Some(&title) {
                entry.values.insert(column, title);
                changed = true;
            }
        }
        changed
    }

    /// The live rows bound to `leaf_id`.
    pub fn rows_of_leaf(&self, leaf_id: Uuid) -> impl Iterator<Item = &Entry> {
        self.entries
            .iter()
            .filter(move |e| !e.is_deleted() && self.row_leaf(e) == Some(leaf_id))
    }

    /// The first List view, else the first view — mobile-first, the rule the
    /// book screen has always applied when nothing was remembered.
    pub fn default_view(&self) -> Option<&View> {
        self.views
            .iter()
            .find(|v| matches!(v.type_, ViewType::List))
            .or_else(|| self.views.first())
    }
}

/// When a book was last published: the latest publish date among its live
/// rows, read the way the book's own « Published » sort reads them (a row
/// without a publish date follows its creation). A book without rows has
/// published nothing yet and follows its own creation date — as a leaf
/// without a publish date does.
///
/// `rows` yields `(published_at, created_at)` for each live row. Dates are
/// compared as instants, so `…+01:00` and `…Z` order correctly; a date
/// that does not parse loses to one that does.
pub fn latest_publication<'a>(
    book_created_at: &str,
    rows: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> String {
    rows.into_iter()
        .map(|(published, created)| {
            if published.is_empty() {
                created
            } else {
                published
            }
        })
        .filter(|date| !date.is_empty())
        .max_by(|a, b| compare_dates(a, b))
        .unwrap_or(book_created_at)
        .to_string()
}

/// Orders two RFC 3339 timestamps or `YYYY-MM-DD` dates by the instant they
/// name; text that parses as neither sorts before any date, then by bytes.
///
/// **A bare day is the start of that day in the reader's time zone** (the
/// device's, `chrono::Local`): « 2026-12-15 » sorts before every moment of
/// the 15th as the reader lives it, and after every moment of the 14th. A
/// date-only publish date (typed by hand, or imported) and a timestamped
/// one on the same day therefore compare the way the reader expects. Equal
/// instants are not settled here: callers break the tie (#526).
pub fn compare_dates(a: &str, b: &str) -> std::cmp::Ordering {
    compare_dates_in(a, b, &chrono::Local)
}

/// [`compare_dates`] with an explicit zone for bare days — for tests, which
/// must not depend on the machine's zone.
pub fn compare_dates_in<Z: chrono::TimeZone>(a: &str, b: &str, zone: &Z) -> std::cmp::Ordering {
    instant_of(a, zone)
        .cmp(&instant_of(b, zone))
        .then_with(|| a.cmp(b))
}

/// Whether two dates name the same moment, however they are written.
pub fn is_same_date(a: &str, b: &str) -> bool {
    a == b || {
        let instant = instant_of(a, &chrono::Local);
        instant.is_some() && instant == instant_of(b, &chrono::Local)
    }
}

fn instant_of<Z: chrono::TimeZone>(text: &str, zone: &Z) -> Option<chrono::DateTime<chrono::Utc>> {
    if let Ok(at) = chrono::DateTime::parse_from_rfc3339(text) {
        return Some(at.with_timezone(&chrono::Utc));
    }
    let midnight = chrono::NaiveDate::parse_from_str(text, "%Y-%m-%d")
        .ok()?
        .and_hms_opt(0, 0, 0)?;
    // `earliest`: on a day whose midnight is skipped or doubled by a clock
    // change, the start of the day is its first instant.
    zone.from_local_datetime(&midnight)
        .earliest()
        .map(|at| at.with_timezone(&chrono::Utc))
}

impl Book {
    /// Creates a new book with a default List view and no entries.
    /// List is the mobile-first default — vertical cards with title +
    /// inline metadata are friendlier on iPhone than a horizontally
    /// scrolling table.
    pub fn new(title: Vec<InlineText>, properties: Vec<Property>) -> Self {
        let default_view = View::new("List", ViewType::List);
        Self {
            id: Uuid::new_v4(),
            title,
            cover: None,
            icon: None,
            description: vec![],
            locked: false,
            published_at_source: None,
            properties,
            entries: vec![],
            views: vec![default_view],
            created_at: None,
            notion_id: None,
            manual_order: None,
            active_view_id: None,
            next_book_id: None,
            hides_properties_in_leaves: false,
        }
    }

    /// [`latest_publication`] of this book, from its live entries.
    pub fn publication_date(&self, book_created_at: &str) -> String {
        latest_publication(
            book_created_at,
            self.entries
                .iter()
                .filter(|e| e.deleted_at.is_none())
                .map(|e| (e.published_at.as_str(), e.created_at.as_str())),
        )
    }

    /// Publish date driven by the `published_at_source` column for the
    /// given values map. `None` when no source column is configured.
    /// `Some("")` when the source is configured but the cell is empty or
    /// not a date — the empty sentinel means "follow `created_at`".
    pub fn source_publish_date(&self, values: &HashMap<Uuid, PropertyValue>) -> Option<String> {
        let prop_id = self.published_at_source?;
        Some(match values.get(&prop_id) {
            Some(PropertyValue::Date(d)) if !d.is_empty() => d.clone(),
            _ => String::new(),
        })
    }

    /// Returns a lightweight `BookMeta` snapshot. `updated_at` is left
    /// empty: only a store knows when it last wrote the book.
    pub fn meta(&self) -> BookMeta {
        let created_at = self.created_at.clone().unwrap_or_default();
        BookMeta {
            id: self.id,
            title: self.title.clone(),
            cover: self.cover.clone(),
            icon: self.icon.clone(),
            updated_at: String::new(),
            published_at: self.publication_date(&created_at),
            created_at,
            manual_order: self.manual_order,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::leaf::InlineText;

    fn title(s: &str) -> Vec<InlineText> {
        vec![InlineText {
            content: s.to_string(),
            styles: vec![],
        }]
    }

    #[test]
    fn test_new_book_a_vue_list_par_defaut() {
        let db = Book::new(title("Projets"), vec![]);
        assert_eq!(db.views.len(), 1);
        assert_eq!(db.views[0].type_, ViewType::List);
        assert_eq!(db.views[0].name, "List");
    }

    #[test]
    fn test_new_book_header_defaults_are_empty() {
        let db = Book::new(title("Empty"), vec![]);
        assert_eq!(db.cover, None);
        assert_eq!(db.icon, None);
        assert!(db.description.is_empty());
    }

    #[test]
    fn test_meta_extrait_id_et_title() {
        let db = Book::new(title("Tâches"), vec![]);
        let meta = db.meta();
        assert_eq!(meta.id, db.id);
        assert_eq!(meta.title, db.title);
    }

    fn row(published: &str, created: &str) -> Entry {
        let mut e = Entry::new(HashMap::new());
        e.published_at = published.into();
        e.created_at = created.into();
        e
    }

    #[test]
    fn a_book_without_rows_was_published_when_it_was_created() {
        let db = Book::new(title("Vide"), vec![]);
        assert_eq!(
            db.publication_date("2026-01-01T00:00:00Z"),
            "2026-01-01T00:00:00Z"
        );
    }

    #[test]
    fn a_book_was_published_when_its_latest_row_was() {
        let mut db = Book::new(title("Journal"), vec![]);
        db.entries = vec![
            row("2026-03-01T10:00:00+01:00", "2026-01-01T00:00:00Z"),
            // No publish date: follows its creation, the latest of all.
            row("", "2026-04-02T00:00:00Z"),
            row("2026-02-01", "2026-01-01T00:00:00Z"),
        ];
        assert_eq!(
            db.publication_date("2025-01-01T00:00:00Z"),
            "2026-04-02T00:00:00Z"
        );
    }

    #[test]
    fn a_deleted_row_publishes_nothing() {
        let mut db = Book::new(title("Journal"), vec![]);
        let mut gone = row("2027-01-01T00:00:00Z", "2026-01-01T00:00:00Z");
        gone.deleted_at = Some("2027-01-02T00:00:00Z".into());
        db.entries = vec![gone, row("2026-05-01T00:00:00Z", "2026-01-01T00:00:00Z")];
        assert_eq!(db.publication_date(""), "2026-05-01T00:00:00Z");
    }

    #[test]
    fn dates_compare_as_instants_not_as_text() {
        // 09:30 in Paris is 08:30Z: earlier than 09:00Z, though it reads later.
        assert_eq!(
            compare_dates("2026-12-16T09:30:00+01:00", "2026-12-16T09:00:00Z"),
            std::cmp::Ordering::Less
        );
        assert_eq!(
            latest_publication(
                "",
                [
                    ("2026-12-16T09:30:00+01:00", ""),
                    ("2026-12-16T09:00:00Z", "")
                ]
            ),
            "2026-12-16T09:00:00Z"
        );
        // A bare day is its midnight in the reader's zone.
        let utc = chrono::Utc;
        assert_eq!(
            compare_dates_in("2026-12-16", "2026-12-15T23:59:00Z", &utc),
            std::cmp::Ordering::Greater
        );
    }

    #[test]
    fn a_bare_day_starts_at_the_readers_midnight() {
        use std::cmp::Ordering::{Greater, Less};
        let paris = chrono::FixedOffset::east_opt(3600).expect("valid offset");
        // In Paris the 15th begins at 23:00Z on the 14th.
        assert_eq!(
            compare_dates_in("2026-12-15", "2026-12-14T23:30:00Z", &paris),
            Less
        );
        assert_eq!(
            compare_dates_in("2026-12-15", "2026-12-14T22:30:00Z", &paris),
            Greater
        );
        // Same day, with and without a time: the bare day comes first.
        assert_eq!(
            compare_dates_in("2026-12-15", "2026-12-15T08:00:00+01:00", &paris),
            Less
        );
        let new_york = chrono::FixedOffset::west_opt(5 * 3600).expect("valid offset");
        // 03:00Z on the 15th is still the 14th in New York.
        assert_eq!(
            compare_dates_in("2026-12-15", "2026-12-15T03:00:00Z", &new_york),
            Greater
        );
    }

    #[test]
    fn test_new_book_sans_entries() {
        let db = Book::new(title("Empty"), vec![]);
        assert!(db.entries.is_empty());
    }
}
