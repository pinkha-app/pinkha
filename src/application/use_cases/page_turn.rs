//! Which book a leaf turns the pages of, wherever it was opened from.
//!
//! A leaf opened from a book view pages through the rows that view shows —
//! the book already holds them, sorted by [`book_use_cases::query`]. Opened
//! from anywhere else (the Library, Search, a link, a shelf, the tab
//! switcher), this module answers in one crossing: the book it is bound to,
//! and that book's leaves in the order **the book shows them right now** —
//! the view the reader last had active there (`Book::active_view_id`, kept
//! by `set_active_view`), with its sort, direction, date grouping and
//! filters. Change the sort in the book, and the next opening anywhere
//! follows it.
//!
//! Books can follow one another (#545). Past either end of a book, the page
//! turn crosses into the neighbour [`BookChain`] gives. Only the books on
//! each side are read, never the whole chain: the reader who crosses asks
//! again from where they land ([`leaf_context_in_book`]).

use crate::application::book_use_cases;
use crate::application::error::PinkhaError;
use crate::application::unit_of_work::UnitOfWork;
use crate::domain::book::{
    Book, BookChain, BookMeta, ChainDirection, Entry, PropertyType, PropertyValue,
};
use std::collections::HashSet;
use uuid::Uuid;

/// One leaf of a book, as the page turn announces it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageStop {
    pub leaf_id: Uuid,
    /// The row's Title cell, flattened to plain text.
    pub title: String,
}

/// The leaf a page turn lands on when it leaves one book for another.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BookCrossing {
    pub book_id: Uuid,
    /// The book's title, flattened to plain text.
    pub book_title: String,
    pub stop: PageStop,
}

/// Where a page turn goes past either end of a book.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BookCrossings {
    /// The last leaf of the book before.
    pub previous: Option<BookCrossing>,
    /// The first leaf of the book after.
    pub next: Option<BookCrossing>,
}

/// The book a leaf belongs to, and where the leaf sits in its pages.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeafBookContext {
    pub book_id: Uuid,
    /// Every leaf of the book, in reading order, each once.
    pub stops: Vec<PageStop>,
    /// The position of the asked leaf in `stops`.
    pub index: usize,
    pub crossings: BookCrossings,
}

/// The book `leaf_id` is bound to (a live row whose `leaf_id`, or whose
/// page-link cell, names it), with that book's leaves in reading order.
/// `None` when no live book binds it.
///
/// **Several books.** A leaf may be a row of more than one book. The one
/// chosen is the **oldest book** — smallest `created_at`, then smallest id
/// for books created in the same instant. It does not move when the leaf is
/// bound elsewhere later, nor when a book is edited, so the same leaf always
/// turns through the same pages.
pub fn leaf_book_context(
    uow: &dyn UnitOfWork,
    leaf_id: Uuid,
) -> Result<Option<LeafBookContext>, PinkhaError> {
    let mut candidates = uow.books().candidate_books_for_leaf(leaf_id)?;
    sort_oldest_first(&mut candidates);

    for meta in candidates {
        let book = match book_use_cases::load_book_for_reading(uow, meta.id) {
            Ok(book) => book,
            // Composted between the listing and the load: not a home any more.
            Err(PinkhaError::NotFound(_)) => continue,
            Err(e) => return Err(e),
        };
        if let Some(context) = context_in(&book, leaf_id) {
            return with_crossings(uow, context).map(Some);
        }
    }
    Ok(None)
}

/// [`leaf_book_context`] in a book already known — the one a page turn just
/// crossed into, which is not always the oldest book of the leaf. `None`
/// when that book does not bind the leaf.
pub fn leaf_context_in_book(
    uow: &dyn UnitOfWork,
    leaf_id: Uuid,
    book_id: Uuid,
) -> Result<Option<LeafBookContext>, PinkhaError> {
    let book = book_use_cases::load_book_for_reading(uow, book_id)?;
    context_in(&book, leaf_id)
        .map(|context| with_crossings(uow, context))
        .transpose()
}

/// Where the page turn goes past either end of `book_id`. A neighbour that
/// shows no leaf, or that is in the compost, is stepped over by following
/// its own link.
pub fn book_crossings(uow: &dyn UnitOfWork, book_id: Uuid) -> Result<BookCrossings, PinkhaError> {
    let chain = book_use_cases::book_chain(uow)?;
    Ok(BookCrossings {
        previous: crossing(uow, &chain, book_id, ChainDirection::Previous),
        next: crossing(uow, &chain, book_id, ChainDirection::Next),
    })
}

/// A book that cannot be read — its file not downloaded yet, say — ends the
/// chain on that side: the reader keeps turning the pages of their own book.
fn crossing(
    uow: &dyn UnitOfWork,
    chain: &BookChain,
    from: Uuid,
    direction: ChainDirection,
) -> Option<BookCrossing> {
    for book_id in chain.beyond(from, direction) {
        let book = match book_use_cases::load_book_for_reading(uow, book_id) {
            Ok(book) => book,
            // Composted since the chain was read.
            Err(PinkhaError::NotFound(_)) => continue,
            Err(_) => return None,
        };
        let mut stops = page_order(&book, true).into_iter();
        let mut readable = |stop: &PageStop| !is_gone(uow, stop.leaf_id);
        let stop = match direction {
            ChainDirection::Next => stops.find(&mut readable),
            ChainDirection::Previous => stops.rfind(&mut readable),
        };
        if let Some(stop) = stop {
            return Some(BookCrossing {
                book_id,
                book_title: book.title.iter().map(|s| s.content.as_str()).collect(),
                stop,
            });
        }
    }
    None
}

/// Adds the ends of the book to a context, and drops the rows whose leaf is
/// in the compost: one of them at an end would stand between the reader and
/// the next book.
fn with_crossings(
    uow: &dyn UnitOfWork,
    mut context: LeafBookContext,
) -> Result<LeafBookContext, PinkhaError> {
    let asked = context.stops[context.index].leaf_id;
    context
        .stops
        .retain(|stop| stop.leaf_id == asked || !is_gone(uow, stop.leaf_id));
    context.index = context
        .stops
        .iter()
        .position(|stop| stop.leaf_id == asked)
        .unwrap_or(0);
    context.crossings = book_crossings(uow, context.book_id)?;
    Ok(context)
}

fn is_gone(uow: &dyn UnitOfWork, leaf_id: Uuid) -> bool {
    matches!(
        uow.leaves().load_meta(leaf_id),
        Err(PinkhaError::NotFound(_))
    )
}

/// The page context of `leaf_id` inside `book`, or `None` when no live row
/// of the book is bound to it.
pub fn context_in(book: &Book, leaf_id: Uuid) -> Option<LeafBookContext> {
    if !book
        .entries
        .iter()
        .any(|e| !e.is_deleted() && book.row_leaf(e) == Some(leaf_id))
    {
        return None;
    }

    let mut stops = page_order(book, true);
    if !stops.iter().any(|s| s.leaf_id == leaf_id) {
        // The active view filters this leaf out. It is still in the book,
        // and the reader opened it: page through the same view, unfiltered,
        // rather than refuse to turn at all.
        stops = page_order(book, false);
    }
    let index = stops.iter().position(|s| s.leaf_id == leaf_id)?;
    Some(LeafBookContext {
        book_id: book.id,
        stops,
        index,
        crossings: BookCrossings::default(),
    })
}

/// The book's leaves in the order the book shows them right now: its last
/// active view (`Book::reading_view`), with that view's sort, direction,
/// date grouping and filters.
pub fn page_order(book: &Book, filtered: bool) -> Vec<PageStop> {
    let entries = match book.reading_view() {
        Some(view) => book_use_cases::reading_order(book, view, filtered),
        // A book without any view shows its rows as stored.
        None => book
            .entries
            .iter()
            .filter(|e| !e.is_deleted())
            .cloned()
            .collect(),
    };
    let title = title_property(book);
    let mut seen = HashSet::new();
    entries
        .iter()
        .filter_map(|entry| {
            // One rule for every reader of a row: `Book::row_leaf`.
            let leaf_id = book.row_leaf(entry)?;
            // A leaf bound twice would make "next" loop between its rows.
            seen.insert(leaf_id).then(|| PageStop {
                leaf_id,
                title: title.map(|id| cell_text(entry, id)).unwrap_or_default(),
            })
        })
        .collect()
}

fn sort_oldest_first(books: &mut [BookMeta]) {
    books.sort_by(|a, b| a.created_at.cmp(&b.created_at).then(a.id.cmp(&b.id)));
}

fn title_property(book: &Book) -> Option<Uuid> {
    book.properties
        .iter()
        .find(|p| matches!(p.type_, PropertyType::Title))
        .map(|p| p.id)
}

fn cell_text(entry: &Entry, property_id: Uuid) -> String {
    match entry.values.get(&property_id) {
        Some(PropertyValue::Title(spans)) => spans.iter().map(|s| s.content.as_str()).collect(),
        Some(PropertyValue::Text(text)) => text.clone(),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::book_repository::BookRepository;
    use crate::application::unit_of_work::test_support::MockUnitOfWork;
    use crate::domain::book::PAGE_LINK_PROPERTY;
    use crate::domain::book::{
        DateGranularity, DateGrouping, DateGroupingSource, Filter, FilterCondition, Order,
        Property, Sort, SortSource, View, ViewType,
    };
    use crate::domain::leaf::InlineText;
    use std::collections::HashMap;
    use std::sync::Mutex;

    #[derive(Default)]
    struct Books {
        rows: Mutex<Vec<(Book, String)>>,
    }

    impl Books {
        fn put(&self, book: Book, created_at: &str) {
            self.rows
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push((book, created_at.into()));
        }
    }

    impl BookRepository for Books {
        fn save(&self, _: &Book) -> Result<(), PinkhaError> {
            Ok(())
        }
        fn load(&self, id: Uuid) -> Result<Book, PinkhaError> {
            let rows = self.rows.lock().unwrap_or_else(|e| e.into_inner());
            rows.iter()
                .find(|(b, _)| b.id == id)
                .map(|(b, _)| b.clone())
                .ok_or(PinkhaError::NotFound(id))
        }
        fn list_meta(&self) -> Result<Vec<BookMeta>, PinkhaError> {
            let rows = self.rows.lock().unwrap_or_else(|e| e.into_inner());
            Ok(rows
                .iter()
                .map(|(b, created_at)| BookMeta {
                    id: b.id,
                    title: b.title.clone(),
                    cover: None,
                    icon: None,
                    updated_at: String::new(),
                    created_at: created_at.clone(),
                    published_at: String::new(),
                    manual_order: None,
                })
                .collect())
        }
        fn delete(&self, _: Uuid) -> Result<(), PinkhaError> {
            Ok(())
        }
    }

    /// Leaves the rows may be bound to, with their own dates.
    #[derive(Default)]
    struct Leaves {
        docs: Mutex<HashMap<Uuid, crate::domain::leaf::Leaf>>,
    }

    impl Leaves {
        fn put(&self, id: Uuid, created_at: &str, published_at: &str) {
            let mut leaf = crate::domain::leaf::Leaf::new(vec![]);
            leaf.id = id;
            leaf.created_at = Some(created_at.into());
            leaf.published_at = published_at.into();
            self.docs
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(id, leaf);
        }
    }

    impl crate::application::repository::LeafRepository for Leaves {
        fn save(&self, _: &crate::domain::leaf::Leaf) -> Result<(), PinkhaError> {
            Ok(())
        }
        fn load(&self, id: Uuid) -> Result<crate::domain::leaf::Leaf, PinkhaError> {
            let docs = self.docs.lock().unwrap_or_else(|e| e.into_inner());
            docs.get(&id).cloned().ok_or(PinkhaError::NotFound(id))
        }
        fn list(&self) -> Result<Vec<crate::domain::leaf::LeafMeta>, PinkhaError> {
            Ok(vec![])
        }
        /// Like the real stores, which read the creation date from storage.
        fn load_meta(&self, id: Uuid) -> Result<crate::domain::leaf::LeafMeta, PinkhaError> {
            let leaf = self.load(id)?;
            let mut meta = crate::domain::leaf::LeafMeta::from(&leaf);
            meta.created_at = leaf.created_at.unwrap_or_default();
            Ok(meta)
        }
        fn delete(&self, _: Uuid) -> Result<(), PinkhaError> {
            Ok(())
        }
        fn move_to_shelf(&self, _: Uuid, _: Option<Uuid>) -> Result<(), PinkhaError> {
            Ok(())
        }
        fn list_by_shelf(
            &self,
            _: Option<Uuid>,
        ) -> Result<Vec<crate::domain::leaf::LeafMeta>, PinkhaError> {
            Ok(vec![])
        }
    }

    struct Fixture {
        book: Book,
        title: Uuid,
        rank: Uuid,
        page: Uuid,
    }

    fn book(name: &str) -> Fixture {
        let title = Property::new("Name", PropertyType::Title);
        let rank = Property::new("Rank", PropertyType::Number);
        let page = Property::new(PAGE_LINK_PROPERTY, PropertyType::Text);
        let ids = (title.id, rank.id, page.id);
        let book = Book::new(
            vec![InlineText {
                content: name.into(),
                styles: vec![],
            }],
            vec![title, rank, page],
        );
        Fixture {
            book,
            title: ids.0,
            rank: ids.1,
            page: ids.2,
        }
    }

    impl Fixture {
        /// A row bound to a fresh leaf, through `leaf_id`.
        fn bind(&mut self, title: &str, rank: f64) -> Uuid {
            let leaf = Uuid::new_v4();
            self.bind_leaf(leaf, title, rank);
            leaf
        }

        fn bind_leaf(&mut self, leaf: Uuid, title: &str, rank: f64) {
            let mut values = HashMap::new();
            values.insert(
                self.title,
                PropertyValue::Title(vec![InlineText {
                    content: title.into(),
                    styles: vec![],
                }]),
            );
            values.insert(self.rank, PropertyValue::Number(rank));
            self.book.entries.push(Entry::with_leaf(values, leaf));
        }

        fn titles(&self) -> Vec<String> {
            page_order(&self.book, true)
                .into_iter()
                .map(|s| s.title)
                .collect()
        }

        fn list_view(&mut self) -> &mut View {
            let index = self
                .book
                .views
                .iter()
                .position(|v| matches!(v.type_, ViewType::List))
                .expect("Book::new gives a List view");
            &mut self.book.views[index]
        }
    }

    fn sort_by(property_id: Uuid, order: Order) -> Sort {
        Sort {
            property_id,
            order,
            source: SortSource::Property,
        }
    }

    #[test]
    fn follows_the_default_view_sort() {
        let mut f = book("Journal");
        f.bind("Cherry", 3.0);
        f.bind("Apple", 1.0);
        f.bind("Banana", 2.0);
        assert_eq!(f.titles(), ["Cherry", "Apple", "Banana"], "stored order");

        let rank = f.rank;
        f.list_view().sorts = vec![sort_by(rank, Order::Descending)];
        assert_eq!(f.titles(), ["Cherry", "Banana", "Apple"]);
    }

    #[test]
    fn the_default_view_is_the_first_list_view() {
        let mut f = book("Journal");
        f.bind("B", 2.0);
        f.bind("A", 1.0);
        // A Table sorted ascending, placed first: the book still opens on
        // its List view, which is unsorted.
        let mut table = View::new("Table", ViewType::Table);
        table.sorts = vec![sort_by(f.rank, Order::Ascending)];
        f.book.views.insert(0, table);
        assert_eq!(f.titles(), ["B", "A"]);

        // Without a List view, the first view rules.
        f.book.views.retain(|v| !matches!(v.type_, ViewType::List));
        assert_eq!(f.titles(), ["A", "B"]);
    }

    #[test]
    fn the_last_active_view_wins_over_the_default_one() {
        let mut f = book("Journal");
        f.bind("B", 2.0);
        f.bind("A", 1.0);
        let mut table = View::new("Table", ViewType::Table);
        table.sorts = vec![sort_by(f.rank, Order::Ascending)];
        let table_id = table.id;
        f.book.views.push(table);
        assert_eq!(f.titles(), ["B", "A"], "default List view");

        f.book.active_view_id = Some(table_id);
        assert_eq!(
            f.titles(),
            ["A", "B"],
            "the reader left the book on its Table"
        );

        // A view since deleted falls back to the default one.
        f.book.views.retain(|v| v.id != table_id);
        assert_eq!(f.titles(), ["B", "A"]);
    }

    #[test]
    fn only_a_list_view_reads_its_date_groups() {
        let mut f = book("Journal");
        for (title, date) in [("Old", "2024-01-01"), ("New", "2026-01-01")] {
            f.bind(title, 0.0);
            if let Some(entry) = f.book.entries.last_mut() {
                entry.created_at = format!("{date}T00:00:00Z");
            }
        }
        let grouping = DateGrouping {
            source: DateGroupingSource::Created,
            granularity: DateGranularity::Year,
            ascending: false,
        };
        let mut table = View::new("Table", ViewType::Table);
        table.date_grouping = Some(grouping);
        f.book.active_view_id = Some(table.id);
        f.book.views.push(table);
        // The Table draws no date tree: its rows stay as stored.
        assert_eq!(f.titles(), ["Old", "New"]);
    }

    #[test]
    fn a_filtered_view_pages_only_through_what_it_shows() {
        let mut f = book("Journal");
        let first = f.bind("Kept 1", 1.0);
        let hidden = f.bind("Hidden", 50.0);
        f.bind("Kept 2", 2.0);
        let title = f.title;
        f.list_view().filters = vec![Filter {
            property_id: title,
            condition: FilterCondition::Contains("Kept".into()),
        }];
        assert_eq!(f.titles(), ["Kept 1", "Kept 2"]);

        let context = context_in(&f.book, first).expect("bound");
        assert_eq!(context.stops.len(), 2);
        assert_eq!(context.index, 0);

        // Opened anyway — from the Library: the filter does not strand it.
        let context = context_in(&f.book, hidden).expect("still bound");
        assert_eq!(context.stops.len(), 3);
        assert_eq!(context.stops[context.index].title, "Hidden");
    }

    #[test]
    fn date_grouping_reads_bucket_after_bucket() {
        let mut f = book("Journal");
        let dates = ["2024-03-01", "2026-01-01", "2025-06-01"];
        for (i, date) in dates.iter().enumerate() {
            f.bind(date, i as f64);
            if let Some(entry) = f.book.entries.last_mut() {
                entry.created_at = format!("{date}T00:00:00Z");
            }
        }
        f.list_view().date_grouping = Some(DateGrouping {
            source: DateGroupingSource::Created,
            granularity: DateGranularity::Year,
            ascending: false,
        });
        assert_eq!(f.titles(), ["2026-01-01", "2025-06-01", "2024-03-01"]);
    }

    #[test]
    fn a_page_link_cell_alone_binds_the_leaf() {
        let mut f = book("Imported");
        let leaf = Uuid::new_v4();
        let mut values = HashMap::new();
        values.insert(f.page, PropertyValue::Text(leaf.to_string().to_uppercase()));
        f.book.entries.push(Entry::new(values));
        let context = context_in(&f.book, leaf).expect("bound by its cell");
        assert_eq!(context.stops[0].leaf_id, leaf);
    }

    #[test]
    fn deleted_rows_and_duplicates_are_skipped() {
        let mut f = book("Journal");
        let a = f.bind("A", 1.0);
        let gone = f.bind("Gone", 2.0);
        f.bind_leaf(a, "A again", 3.0);
        if let Some(entry) = f.book.entries.iter_mut().find(|e| e.leaf_id == Some(gone)) {
            entry.deleted_at = Some("2026-12-01T00:00:00Z".into());
        }
        assert_eq!(f.titles(), ["A"]);
        assert!(context_in(&f.book, gone).is_none());
    }

    #[test]
    fn an_unbound_leaf_has_no_context() {
        let mut f = book("Journal");
        f.bind("A", 1.0);
        let books = Books::default();
        books.put(f.book, "2026-01-01T00:00:00Z");
        let leaves = Leaves::default();
        let uow = MockUnitOfWork::with_leaves_and_books(&leaves, &books);
        assert_eq!(leaf_book_context(&uow, Uuid::new_v4()).ok(), Some(None));
    }

    #[test]
    fn a_leaf_in_two_books_turns_through_the_oldest() {
        let mut young = book("Young");
        let mut old = book("Old");
        let shared = Uuid::new_v4();
        young.bind_leaf(shared, "Shared", 1.0);
        young.bind("Young only", 2.0);
        let old_only = old.bind("Old only", 1.0);
        old.bind_leaf(shared, "Shared", 2.0);
        let old_id = old.book.id;

        let books = Books::default();
        // Listed youngest first: the rule must not depend on listing order.
        books.put(young.book, "2026-05-01T00:00:00Z");
        books.put(old.book, "2025-01-01T00:00:00Z");
        let leaves = Leaves::default();
        for leaf in [shared, old_only] {
            leaves.put(leaf, "2025-01-01T00:00:00Z", "");
        }
        let uow = MockUnitOfWork::with_leaves_and_books(&leaves, &books);

        let context = leaf_book_context(&uow, shared)
            .ok()
            .flatten()
            .expect("bound twice");
        assert_eq!(context.book_id, old_id);
        assert_eq!(context.index, 1);
        assert_eq!(context.stops[0].title, "Old only");
    }

    /// « 7 Sha'el »'s three rows (#528): leaves written Dec 12, 14 and 15,
    /// filed in the book on Dec 15 seconds apart in the reverse order, with
    /// the filing instant stamped on each row. Returns the book and the
    /// leaves in writing order.
    fn filed_late(leaves: &Leaves) -> (Fixture, [Uuid; 3]) {
        let mut f = book("7 Sha'el");
        let written = [
            ("Robot", "2026-12-12T20:45:23Z", "2026-12-15T13:26:50Z"),
            ("De Dieu", "2026-12-14T16:29:14Z", "2026-12-15T13:26:42Z"),
            ("J'avais", "2026-12-15T13:18:24Z", "2026-12-15T13:26:23Z"),
        ];
        let mut ids = [Uuid::nil(); 3];
        // Filed J'avais first, Robot last — the stored order.
        for (i, (title, leaf_created, filed)) in written.iter().enumerate().rev() {
            let id = f.bind(title, 0.0);
            ids[i] = id;
            leaves.put(id, leaf_created, "");
            if let Some(entry) = f.book.entries.last_mut() {
                entry.created_at = (*filed).into();
                entry.published_at = String::new();
            }
        }
        let list = f.list_view();
        list.sorts = vec![Sort {
            property_id: Uuid::nil(),
            order: Order::Ascending,
            source: SortSource::Published,
        }];
        (f, ids)
    }

    #[test]
    fn a_row_filed_after_its_leaf_was_written_sorts_by_the_leaf() {
        let leaves = Leaves::default();
        let (f, ids) = filed_late(&leaves);
        let books = Books::default();
        books.put(f.book, "2026-01-01T00:00:00Z");
        let uow = MockUnitOfWork::with_leaves_and_books(&leaves, &books);

        let context = leaf_book_context(&uow, ids[1])
            .ok()
            .flatten()
            .expect("bound");
        let titles: Vec<&str> = context.stops.iter().map(|s| s.title.as_str()).collect();
        assert_eq!(titles, ["Robot", "De Dieu", "J'avais"], "writing order");
    }

    #[test]
    fn the_publish_date_column_still_drives_publication() {
        let leaves = Leaves::default();
        let (mut f, ids) = filed_late(&leaves);
        let day = Property::new("Day", PropertyType::Date);
        let day_id = day.id;
        f.book.properties.push(day);
        f.book.published_at_source = Some(day_id);
        // The column says J'avais first, Robot last.
        for (id, date) in ids.iter().zip(["2026-12-20", "2026-12-19", "2026-12-18"]) {
            if let Some(entry) = f.book.entries.iter_mut().find(|e| e.leaf_id == Some(*id)) {
                entry.published_at = date.into();
            }
        }
        f.book.adopt_leaf_dates(|id| {
            use crate::application::repository::LeafRepository;
            leaves
                .load_meta(id)
                .ok()
                .map(|m| (m.created_at, m.published_at))
        });
        assert_eq!(f.titles(), ["J'avais", "De Dieu", "Robot"]);
        // Creation is still the leaf's.
        let robot = f.book.entries.iter().find(|e| e.leaf_id == Some(ids[0]));
        assert_eq!(
            robot.map(|e| e.created_at.as_str()),
            Some("2026-12-12T20:45:23Z")
        );
    }

    #[test]
    fn a_tabular_row_keeps_its_own_dates() {
        let mut f = book("Table");
        let mut row = Entry::new(HashMap::new());
        row.created_at = "2026-03-01T00:00:00Z".into();
        row.published_at = "2026-03-02".into();
        f.book.entries.push(row);
        let changed = f
            .book
            .adopt_leaf_dates(|_| Some(("2020-01-01T00:00:00Z".into(), "".into())));
        assert!(!changed);
        assert_eq!(f.book.entries[0].created_at, "2026-03-01T00:00:00Z");
        assert_eq!(f.book.entries[0].published_at, "2026-03-02");
    }

    #[test]
    fn books_created_together_are_told_apart_by_id() {
        let mut metas: Vec<BookMeta> = (0..4)
            .map(|_| BookMeta {
                id: Uuid::new_v4(),
                title: vec![],
                cover: None,
                icon: None,
                updated_at: String::new(),
                created_at: "2026-01-01T00:00:00Z".into(),
                published_at: String::new(),
                manual_order: None,
            })
            .collect();
        sort_oldest_first(&mut metas);
        assert!(metas.windows(2).all(|w| w[0].id < w[1].id));
    }
}
