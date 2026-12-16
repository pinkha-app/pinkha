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

/// Sorts `metas` in place.
///
/// - Manual: ordered books by their index, then the books never placed by
///   hand, oldest first — a new book arrives at the end of the arrangement,
///   as a newly pinned leaf does in the Pinned section. `ascending` is
///   ignored: reversing a hand-made order would surprise.
/// - Name: an untitled book sorts last in both directions, as an empty cell
///   does in a book's own views.
/// - Dates: compared as instants. Ties fall back to the name, then the id,
///   so the order never flickers between two loads.
pub fn sort_books(metas: &mut [BookMeta], key: BookSortKey, ascending: bool) {
    let directed = |ord: Ordering| if ascending { ord } else { ord.reverse() };
    metas.sort_by(|a, b| {
        let primary = match key {
            BookSortKey::Manual => manual(a, b),
            BookSortKey::Name => match (title(a).trim().is_empty(), title(b).trim().is_empty()) {
                (true, false) => Ordering::Greater,
                (false, true) => Ordering::Less,
                _ => directed(reading_order(&title(a), &title(b))),
            },
            BookSortKey::Created => directed(compare_dates(&a.created_at, &b.created_at)),
            BookSortKey::Updated => directed(compare_dates(&a.updated_at, &b.updated_at)),
            BookSortKey::Published => directed(compare_dates(&a.published_at, &b.published_at)),
        };
        primary
            .then_with(|| reading_order(&title(a), &title(b)))
            .then_with(|| a.id.cmp(&b.id))
    });
}

fn manual(a: &BookMeta, b: &BookMeta) -> Ordering {
    match (a.manual_order, b.manual_order) {
        (Some(x), Some(y)) => x.cmp(&y),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => compare_dates(&a.created_at, &b.created_at),
    }
}

fn title(meta: &BookMeta) -> String {
    meta.title.iter().map(|r| r.content.as_str()).collect()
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

    #[test]
    fn equal_dates_fall_back_to_the_name() {
        let mut m = vec![
            meta("b", "2026-01-01T00:00:00Z", "", ""),
            meta("a", "2026-01-01T00:00:00Z", "", ""),
        ];
        sort_books(&mut m, BookSortKey::Created, false);
        assert_eq!(names(&m), ["a", "b"]);
    }
}
