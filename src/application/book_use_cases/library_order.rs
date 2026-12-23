//! The order of the Books tab: one sort key chosen by the user, applied to
//! the list of books (not to the rows inside a book, which is `query`).

use std::cmp::Ordering;

use uuid::Uuid;

use crate::application::error::PinkhaError;
use crate::application::text_fold::reading_order;
use crate::application::unit_of_work::UnitOfWork;
use crate::domain::book::{BookMeta, compare_dates};

/// What the Books tab sorts on — the Library's keys, minus « Last opened »
/// (books keep no opening history), plus « Manual ».
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BookSortKey {
    /// The user's drag-and-drop order. Ignores the direction.
    Manual,
    /// The title, as a reader orders it (#408): case and accents ignored.
    Name,
    Created,
    Updated,
    /// See [`crate::domain::book::latest_publication`].
    Published,
}

/// Every live book, in the order `key` and `ascending` give.
pub fn list_books_sorted(
    uow: &dyn UnitOfWork,
    key: BookSortKey,
    ascending: bool,
) -> Result<Vec<BookMeta>, PinkhaError> {
    let mut metas = uow.books().list_meta()?;
    sort_books(&mut metas, key, ascending);
    Ok(metas)
}

/// Persists the order the user dragged the books into: first id first.
pub fn set_book_manual_order(
    uow: &dyn UnitOfWork,
    ordered_ids: &[Uuid],
) -> Result<(), PinkhaError> {
    uow.books().set_manual_order(ordered_ids)
}

/// What a sortable item of the Library or the Books tab exposes to the sort.
pub trait SortableItem {
    fn sort_id(&self) -> Uuid;
    fn sort_title(&self) -> String;
    fn created_at(&self) -> &str;
    fn updated_at(&self) -> &str;
    fn published_at(&self) -> &str;
    fn manual_order(&self) -> Option<i32>;
}

impl SortableItem for BookMeta {
    fn sort_id(&self) -> Uuid {
        self.id
    }
    fn sort_title(&self) -> String {
        self.title.iter().map(|r| r.content.as_str()).collect()
    }
    fn created_at(&self) -> &str {
        &self.created_at
    }
    fn updated_at(&self) -> &str {
        &self.updated_at
    }
    fn published_at(&self) -> &str {
        &self.published_at
    }
    fn manual_order(&self) -> Option<i32> {
        self.manual_order
    }
}

/// One item of the Library (a leaf or a book) as its sort sees it. The
/// Library hands over what it already shows; Rust only orders it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryItem {
    pub id: Uuid,
    pub title: String,
    pub created_at: String,
    pub updated_at: String,
    pub published_at: String,
    pub manual_order: Option<i32>,
}

impl SortableItem for LibraryItem {
    fn sort_id(&self) -> Uuid {
        self.id
    }
    fn sort_title(&self) -> String {
        self.title.clone()
    }
    fn created_at(&self) -> &str {
        &self.created_at
    }
    fn updated_at(&self) -> &str {
        &self.updated_at
    }
    fn published_at(&self) -> &str {
        &self.published_at
    }
    fn manual_order(&self) -> Option<i32> {
        self.manual_order
    }
}

/// Sorts `metas` in place. See [`sort_items`].
pub fn sort_books(metas: &mut [BookMeta], key: BookSortKey, ascending: bool) {
    sort_items(metas, key, ascending);
}

/// Sorts Library or Books-tab items in place — one rule for both (#526).
///
/// - Manual: ordered items by their index, then the items never placed by
///   hand, oldest first — a new book arrives at the end of the arrangement,
///   as a newly pinned leaf does in the Pinned section. `ascending` is
///   ignored: reversing a hand-made order would surprise.
/// - Name: an untitled item sorts last in both directions, as an empty cell
///   does in a book's own views.
/// - Dates: compared as instants; a bare day is the start of that day in the
///   reader's zone ([`compare_dates`]).
///
/// **Ties** — two items published the same day, say — fall back to the
/// creation instant, then the manual order (placed items first), then the
/// id, in the sort's direction: « oldest first » puts the oldest-created
/// first among same-day items, and the order never flickers between loads.
pub fn sort_items<T: SortableItem>(items: &mut [T], key: BookSortKey, ascending: bool) {
    let descending = !ascending && key != BookSortKey::Manual;
    let directed = |ord: Ordering| if descending { ord.reverse() } else { ord };
    items.sort_by(|a, b| {
        let primary = match key {
            BookSortKey::Manual => manual(a, b),
            BookSortKey::Name => {
                let (ta, tb) = (a.sort_title(), b.sort_title());
                match (ta.trim().is_empty(), tb.trim().is_empty()) {
                    (true, false) => Ordering::Greater,
                    (false, true) => Ordering::Less,
                    _ => directed(reading_order(&ta, &tb)),
                }
            }
            BookSortKey::Created => directed(compare_dates(a.created_at(), b.created_at())),
            BookSortKey::Updated => directed(compare_dates(a.updated_at(), b.updated_at())),
            BookSortKey::Published => directed(compare_dates(a.published_at(), b.published_at())),
        };
        primary.then_with(|| directed(compare_item_ties(a, b)))
    });
}

/// Creation instant, then manual order (placed items first), then id.
pub fn compare_item_ties<T: SortableItem>(a: &T, b: &T) -> Ordering {
    compare_dates(a.created_at(), b.created_at())
        .then_with(|| match (a.manual_order(), b.manual_order()) {
            (Some(x), Some(y)) => x.cmp(&y),
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            (None, None) => Ordering::Equal,
        })
        .then_with(|| a.sort_id().cmp(&b.sort_id()))
}

fn manual<T: SortableItem>(a: &T, b: &T) -> Ordering {
    match (a.manual_order(), b.manual_order()) {
        (Some(x), Some(y)) => x.cmp(&y),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => compare_dates(a.created_at(), b.created_at()),
    }
}

#[cfg(test)]
fn title(meta: &BookMeta) -> String {
    meta.sort_title()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::leaf::InlineText;

    fn meta(name: &str, created: &str, updated: &str, published: &str) -> BookMeta {
        BookMeta {
            id: Uuid::new_v4(),
            title: vec![InlineText {
                content: name.into(),
                styles: vec![],
            }],
            cover: None,
            icon: None,
            updated_at: updated.into(),
            created_at: created.into(),
            published_at: published.into(),
            manual_order: None,
        }
    }

    fn names(metas: &[BookMeta]) -> Vec<String> {
        metas.iter().map(title).collect()
    }

    fn sample() -> Vec<BookMeta> {
        vec![
            meta(
                "zèbre",
                "2026-01-03T00:00:00Z",
                "2026-02-01T00:00:00Z",
                "2026-03-02T00:00:00Z",
            ),
            meta(
                "Été",
                "2026-01-01T00:00:00Z",
                "2026-02-03T00:00:00Z",
                "2026-03-01T00:00:00Z",
            ),
            meta(
                "abricot",
                "2026-01-02T00:00:00Z",
                "2026-02-02T00:00:00Z",
                "2026-03-03T00:00:00Z",
            ),
        ]
    }

    #[test]
    fn name_ignores_case_and_accents() {
        let mut m = sample();
        sort_books(&mut m, BookSortKey::Name, true);
        assert_eq!(names(&m), ["abricot", "Été", "zèbre"]);
        sort_books(&mut m, BookSortKey::Name, false);
        assert_eq!(names(&m), ["zèbre", "Été", "abricot"]);
    }

    #[test]
    fn an_untitled_book_sorts_last_both_ways() {
        let mut m = sample();
        m.push(meta("", "2026-01-04T00:00:00Z", "", ""));
        sort_books(&mut m, BookSortKey::Name, true);
        assert_eq!(names(&m).last().map(String::as_str), Some(""));
        sort_books(&mut m, BookSortKey::Name, false);
        assert_eq!(names(&m).last().map(String::as_str), Some(""));
    }

    #[test]
    fn created() {
        let mut m = sample();
        sort_books(&mut m, BookSortKey::Created, true);
        assert_eq!(names(&m), ["Été", "abricot", "zèbre"]);
        sort_books(&mut m, BookSortKey::Created, false);
        assert_eq!(names(&m), ["zèbre", "abricot", "Été"]);
    }

    #[test]
    fn updated() {
        let mut m = sample();
        sort_books(&mut m, BookSortKey::Updated, false);
        assert_eq!(names(&m), ["Été", "abricot", "zèbre"]);
    }

    #[test]
    fn published() {
        let mut m = sample();
        sort_books(&mut m, BookSortKey::Published, false);
        assert_eq!(names(&m), ["abricot", "zèbre", "Été"]);
    }

    #[test]
    fn published_compares_instants_across_offsets() {
        let mut m = vec![
            meta("Paris", "", "", "2026-12-16T09:30:00+01:00"),
            meta("UTC", "", "", "2026-12-16T09:00:00Z"),
        ];
        sort_books(&mut m, BookSortKey::Published, true);
        assert_eq!(names(&m), ["Paris", "UTC"]);
    }

    #[test]
    fn manual_puts_placed_books_first_and_ignores_direction() {
        let mut m = sample();
        m[0].manual_order = Some(1); // zèbre
        m[2].manual_order = Some(0); // abricot
        sort_books(&mut m, BookSortKey::Manual, true);
        assert_eq!(names(&m), ["abricot", "zèbre", "Été"]);
        sort_books(&mut m, BookSortKey::Manual, false);
        assert_eq!(names(&m), ["abricot", "zèbre", "Été"]);
    }

    #[test]
    fn manual_without_any_placement_is_oldest_first() {
        let mut m = sample();
        sort_books(&mut m, BookSortKey::Manual, true);
        assert_eq!(names(&m), ["Été", "abricot", "zèbre"]);
    }

    /// #526: published the same bare day, the creation instant decides, in
    /// the sort's direction.
    #[test]
    fn same_day_publications_follow_their_creation() {
        let mut m = vec![
            meta("evening", "2026-12-15T20:00:00Z", "", "2026-12-15"),
            meta("morning", "2026-12-15T08:00:00Z", "", "2026-12-15"),
            meta("noon", "2026-12-15T12:00:00Z", "", "2026-12-15"),
        ];
        sort_books(&mut m, BookSortKey::Published, true);
        assert_eq!(names(&m), ["morning", "noon", "evening"]);
        sort_books(&mut m, BookSortKey::Published, false);
        assert_eq!(names(&m), ["evening", "noon", "morning"]);
    }

    #[test]
    fn equal_instants_fall_back_to_the_manual_order_then_the_id() {
        let at = "2026-01-01T00:00:00Z";
        let mut m = vec![
            meta("loose", at, "", ""),
            meta("second", at, "", ""),
            meta("first", at, "", ""),
        ];
        m[1].manual_order = Some(1);
        m[2].manual_order = Some(0);
        sort_books(&mut m, BookSortKey::Created, true);
        assert_eq!(names(&m), ["first", "second", "loose"]);

        let mut twins = vec![meta("x", at, "", ""), meta("y", at, "", "")];
        let lower = twins.iter().map(|b| b.id).min();
        sort_books(&mut twins, BookSortKey::Created, true);
        assert_eq!(twins.first().map(|b| b.id), lower);
        let reversed: Vec<_> = twins.iter().rev().map(|b| b.id).collect();
        sort_books(&mut twins, BookSortKey::Created, false);
        assert_eq!(twins.iter().map(|b| b.id).collect::<Vec<_>>(), reversed);
    }
}
