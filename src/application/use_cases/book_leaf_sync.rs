//! Cross-domain orchestration between the book and leaf repositories.
//!
//! Lives at the application layer so it can depend on **both** `&dyn
//! LeafRepository` and `&dyn BookRepository` without coupling either
//! domain to the other. The FFI composition root wires concrete stores in.

use std::collections::HashMap;
use uuid::Uuid;

use crate::application::book_use_cases;
use crate::application::error::PinkhaError;
use crate::application::unit_of_work::UnitOfWork;
use crate::application::use_cases as leaf_use_cases;
use crate::domain::book::{Book, PropertyType, PropertyValue};
use crate::domain::leaf::InlineText;
use crate::domain::parser::parse_inline;

/// Updates a row's cells. A row bound to a leaf has the leaf's title
/// (`Book::adopt_leaf_titles`), so a new name typed in its Title cell renames
/// the leaf, and the row stores the title the leaf ends up with.
///
/// Cross-domain: it touches both the book repository (the row) and the leaf
/// repository (the title, the publish date). When the underlying
/// `UnitOfWork` is transactional, both commit or roll back together.
pub fn update_entry_propagating_title(
    uow: &dyn UnitOfWork,
    book_id: Uuid,
    entry_id: Uuid,
    mut values: HashMap<Uuid, PropertyValue>,
) -> Result<(), PinkhaError> {
    let db = uow.books().load(book_id)?;
    let entry = db
        .entries
        .iter()
        .find(|e| e.id == entry_id)
        .ok_or(PinkhaError::NotFound(entry_id))?;
    let leaf_id = db.row_leaf(entry);

    // A bound leaf can be missing: trashed or purged while its row stayed.
    // The row is then edited on its own.
    let leaf = match leaf_id.map(|id| uow.leaves().load(id)) {
        Some(Ok(leaf)) => Some(leaf),
        None | Some(Err(PinkhaError::NotFound(_))) => None,
        Some(Err(e)) => return Err(e),
    };
    let mut renamed = None;
    if let (Some(leaf), Some(column)) = (&leaf, db.title_property())
        && let Some(PropertyValue::Title(typed)) = values.get(&column)
    {
        let title = title_after_edit(&leaf.title, typed);
        if title != leaf.title {
            renamed = Some(title.clone());
        }
        values.insert(column, PropertyValue::Title(title));
    }

    let published = db.source_publish_date(&values);
    book_use_cases::update_entry(uow, book_id, entry_id, values)?;

    if let (Some(leaf), Some(title)) = (&leaf, renamed) {
        set_leaf_title_with_rows(uow, leaf.id, title)?;
    }

    // The publish date follows when the book has a source column:
    // `update_entry` already synced the row's `published_at`, and the leaf
    // agrees so that the Library's sorts match the book's.
    if let (Some(leaf), Some(published)) = (&leaf, published) {
        match leaf_use_cases::update_leaf_published_at(uow, leaf.id, published) {
            Ok(()) | Err(PinkhaError::NotFound(_)) => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

/// The leaf's title once its row's cell reads `typed`. The cell comes back
/// with every edit of the row, whichever column changed: when it still reads
/// as the leaf does, the leaf keeps its title and its styles. Plain text goes
/// through the inline shorthands, as a title typed in the leaf does.
fn title_after_edit(current: &[InlineText], typed: &[InlineText]) -> Vec<InlineText> {
    if plain(typed) == plain(current) {
        current.to_vec()
    } else if typed.iter().all(|run| run.styles.is_empty()) {
        parse_inline(&plain(typed))
    } else {
        typed.to_vec()
    }
}

fn plain(runs: &[InlineText]) -> String {
    runs.iter().map(|run| run.content.as_str()).collect()
}

/// Renames a leaf, and the rows bound to it (#542). The rows are read with
/// their leaf's title anyway (`load_book_for_reading`); keeping the stored
/// copy equal keeps every reader of the stored rows right too.
pub fn update_leaf_title_with_rows(
    uow: &dyn UnitOfWork,
    leaf_id: Uuid,
    new_title: &str,
) -> Result<(), PinkhaError> {
    set_leaf_title_with_rows(uow, leaf_id, parse_inline(new_title))
}

fn set_leaf_title_with_rows(
    uow: &dyn UnitOfWork,
    leaf_id: Uuid,
    title: Vec<InlineText>,
) -> Result<(), PinkhaError> {
    let mut leaf = uow.leaves().load(leaf_id)?;
    leaf.title = title.clone();
    uow.leaves().save(&leaf)?;

    for mut book in books_mentioning(uow, leaf_id)? {
        let Some(column) = book.title_property() else {
            continue;
        };
        let cell = PropertyValue::Title(title.clone());
        let bound: Vec<Uuid> = book
            .entries
            .iter()
            .filter(|e| book.row_leaf(e) == Some(leaf_id) && e.values.get(&column) != Some(&cell))
            .map(|e| e.id)
            .collect();
        if bound.is_empty() {
            continue;
        }
        for entry in book.entries.iter_mut().filter(|e| bound.contains(&e.id)) {
            entry.values.insert(column, cell.clone());
        }
        uow.books().save(&book)?;
    }
    Ok(())
}

/// The live books that may bind `leaf_id`, loaded as stored.
pub(super) fn books_mentioning(
    uow: &dyn UnitOfWork,
    leaf_id: Uuid,
) -> Result<Vec<Book>, PinkhaError> {
    let mut books = Vec::new();
    for meta in uow.books().candidate_books_for_leaf(leaf_id)? {
        match uow.books().load(meta.id) {
            Ok(book) => books.push(book),
            // Composted between the listing and the load.
            Err(PinkhaError::NotFound(_)) => {}
            Err(e) => return Err(e),
        }
    }
    Ok(books)
}

/// Soft-deletes a shelf together with every leaf filed in it AND every
/// sub-shelf (recursively, with their own leaves). Used by the
/// "Delete shelf & contents" confirmation — the alternative
/// `delete_shelf` keeps the contents alive by reparenting them. Returns
/// the total number of leaves deleted alongside, summed across all
/// descendant shelves.
pub fn delete_shelf_cascade(uow: &dyn UnitOfWork, shelf_id: Uuid) -> Result<u32, PinkhaError> {
    use crate::application::shelf_use_cases;
    let mut deleted: u32 = 0;
    // Walk the shelf tree breadth-first so sub-shelves' leaves are
    // gathered before their parent shelf is deleted (the SQLite
    // store's `delete_shelf` reparents sub-shelves to the parent ;
    // running the cascade in order avoids losing track of them).
    let mut queue: Vec<Uuid> = vec![shelf_id];
    let mut all_shelves: Vec<Uuid> = Vec::new();
    while let Some(current) = queue.pop() {
        all_shelves.push(current);
        let children = shelf_use_cases::list_child_shelves(uow, Some(current))?;
        for c in children {
            queue.push(c.id);
        }
    }
    // Delete deepest shelves first so the parent's `delete` doesn't
    // reparent children we're about to wipe.
    for shelf_id in all_shelves.iter().rev() {
        // Trash every leaf filed directly under this shelf.
        let leaves = leaf_use_cases::list_leaves_in_shelf(uow, Some(*shelf_id))?;
        for leaf in leaves {
            match leaf_use_cases::delete_leaf(uow, leaf.id) {
                Ok(()) => deleted += 1,
                Err(PinkhaError::NotFound(_)) => {}
                Err(e) => return Err(e),
            }
        }
        shelf_use_cases::delete_shelf(uow, *shelf_id)?;
    }
    Ok(deleted)
}

/// Soft-deletes a book together with every leaf its rows are
/// backed by (`Entry.leaf_id`). Leaves already in the trash are
/// skipped. Returns the number of leaves deleted alongside the
/// book — the UI surfaces it in the confirmation feedback.
pub fn delete_book_cascade(uow: &dyn UnitOfWork, book_id: Uuid) -> Result<u32, PinkhaError> {
    // Load before deleting — `load` only sees active books.
    let db = uow.books().load(book_id)?;
    let leaf_ids = leaves_of_live_rows(&db);
    book_use_cases::delete_book(uow, book_id)?;

    let mut deleted: u32 = 0;
    for leaf_id in leaf_ids {
        match leaf_use_cases::delete_leaf(uow, leaf_id) {
            Ok(()) => deleted += 1,
            // Already trashed or purged — nothing left to delete.
            Err(PinkhaError::NotFound(_)) => {}
            Err(e) => return Err(e),
        }
    }
    Ok(deleted)
}

/// Restores a soft-deleted book together with every leaf its
/// rows are backed by. Leaves that are not in the trash (still
/// active, or purged for good) are skipped. Returns the number of
/// leaves restored alongside the book.
pub fn restore_book_cascade(uow: &dyn UnitOfWork, book_id: Uuid) -> Result<u32, PinkhaError> {
    // Restore first — `load` only sees active books.
    book_use_cases::restore_book(uow, book_id)?;
    let db = uow.books().load(book_id)?;

    let mut restored: u32 = 0;
    for leaf_id in leaves_of_live_rows(&db) {
        match leaf_use_cases::restore_leaf(uow, leaf_id) {
            Ok(()) => restored += 1,
            // Active (nothing to restore) or purged (nothing left).
            Err(PinkhaError::NotFound(_)) => {}
            Err(e) => return Err(e),
        }
    }
    Ok(restored)
}

/// A discarded row's leaf is not one of the book's pages any more: it may
/// have moved to another book.
fn leaves_of_live_rows(book: &Book) -> Vec<Uuid> {
    book.entries
        .iter()
        .filter(|e| !e.is_deleted())
        .filter_map(|e| book.row_leaf(e))
        .collect()
}

/// Sets (or clears with `None`) the Date column that drives every row's
/// `published_at` in this book, then re-syncs all rows:
/// - adopting a column backfills `published_at` on each entry from the
///   column's cell (empty cell = empty sentinel = "follow `created_at`"),
/// - clearing resets every entry back to the sentinel.
///
/// Backing leaves follow their entry so the home view's "Published"
/// sort agrees with the book view. Rows pointing at trashed
/// leaves are skipped silently. Returns the number of entries whose
/// `published_at` changed.
pub fn set_published_at_source(
    uow: &dyn UnitOfWork,
    book_id: Uuid,
    source: Option<Uuid>,
) -> Result<u32, PinkhaError> {
    let repo = uow.books();
    let mut db = repo.load(book_id)?;

    if let Some(prop_id) = source {
        let prop = db
            .properties
            .iter()
            .find(|p| p.id == prop_id)
            .ok_or(PinkhaError::NotFound(prop_id))?;
        if !matches!(prop.type_, PropertyType::Date) {
            return Err(PinkhaError::InvalidOperation(
                "published_at_source must be a Date property".to_string(),
            ));
        }
    }
    db.published_at_source = source;

    let mut touched: u32 = 0;
    let mut leaf_updates: Vec<(Uuid, String)> = Vec::new();
    for entry in &mut db.entries {
        // With a source column the cell's date wins (empty cell = empty
        // sentinel); with the source cleared every row resets to the
        // sentinel and follows its creation date again.
        let new_published = db
            .published_at_source
            .and_then(|prop_id| match entry.values.get(&prop_id) {
                Some(PropertyValue::Date(d)) if !d.is_empty() => Some(d.clone()),
                _ => None,
            })
            .unwrap_or_default();
        if entry.published_at != new_published {
            entry.published_at = new_published.clone();
            touched += 1;
        }
        if let (Some(leaf_id), false) = (entry.leaf_id, entry.is_deleted()) {
            leaf_updates.push((leaf_id, new_published));
        }
    }
    repo.save(&db)?;

    for (leaf_id, published) in leaf_updates {
        match leaf_use_cases::update_leaf_published_at(uow, leaf_id, published) {
            Ok(()) => {}
            // The entry may point at a soft-deleted leaf — its
            // publish date will be re-derived if it ever gets restored.
            Err(PinkhaError::NotFound(_)) => {}
            Err(e) => return Err(e),
        }
    }
    Ok(touched)
}

/// Sets a leaf's publish date, and the stored date of every row bound to
/// it (#528). Rows are read with their leaf's dates anyway
/// (`load_book_for_reading`); keeping the stored copy equal keeps what is
/// derived from it at save time — the Books tab's « latest publication » —
/// right too. A book whose publish-date column drives publication is left
/// alone: there the column, not the leaf, decides.
pub fn update_leaf_published_at_with_rows(
    uow: &dyn UnitOfWork,
    leaf_id: Uuid,
    new_published_at: String,
) -> Result<(), PinkhaError> {
    leaf_use_cases::update_leaf_published_at(uow, leaf_id, new_published_at.clone())?;
    for mut book in books_mentioning(uow, leaf_id)? {
        if book.published_at_source.is_some() {
            continue;
        }
        let bound: Vec<bool> = book
            .entries
            .iter()
            .map(|e| book.row_leaf(e) == Some(leaf_id))
            .collect();
        let mut changed = false;
        for (entry, is_bound) in book.entries.iter_mut().zip(bound) {
            if is_bound && entry.published_at != new_published_at {
                entry.published_at = new_published_at.clone();
                changed = true;
            }
        }
        if changed {
            uow.books().save(&book)?;
        }
    }
    Ok(())
}

/// Creates a fresh leaf and files it as a new row of `book_id` in one
/// operation — the book "+" button and the create-note-in-book
/// sheet both go through here.
///
/// On top of the caller-provided `extra_values`, two columns are filled
/// automatically when the book defines them:
/// - the hidden [`PAGE_LINK_PROPERTY`] Text column receives the new
///   leaf's UUID (Notion-style "row = page" back-link),
/// - the Title column receives the leaf's title.
///
/// The entry also stores `leaf_id` so title edits propagate through
/// [`update_entry_propagating_title`]. Returns `(leaf_id, entry_id)`.
pub fn create_leaf_in_book(
    uow: &dyn UnitOfWork,
    book_id: Uuid,
    title: &str,
    extra_values: HashMap<Uuid, PropertyValue>,
) -> Result<(Uuid, Uuid), PinkhaError> {
    use crate::domain::book::PAGE_LINK_PROPERTY;

    // Load the schema first so a bad `book_id` fails before any write.
    let db = uow.books().load(book_id)?;

    let doc = leaf_use_cases::create_leaf(uow, title)?;

    let mut values = extra_values;
    if let Some(page_prop) = db.properties.iter().find(|p| p.name == PAGE_LINK_PROPERTY) {
        values.insert(page_prop.id, PropertyValue::Text(doc.id.to_string()));
    }
    if let Some(column) = db.title_property() {
        values.insert(column, PropertyValue::Title(doc.title.clone()));
    }

    let entry = book_use_cases::add_entry_with_leaf(uow, book_id, values, doc.id)?;
    Ok((doc.id, entry.id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::book_repository::BookRepository;
    use crate::application::repository::LeafRepository;
    use crate::application::unit_of_work::test_support::MockUnitOfWork;
    use crate::domain::book::{Book, Property, PropertyType};
    use crate::domain::leaf::{InlineText, Leaf};

    use std::collections::HashMap;

    // ── Minimal in-memory mocks ────────────────────────────────────────────

    struct MockDocRepo {
        docs: std::sync::Mutex<HashMap<Uuid, Leaf>>,
    }
    impl MockDocRepo {
        fn new() -> Self {
            Self {
                docs: std::sync::Mutex::new(HashMap::new()),
            }
        }
        fn seed(&self, doc: Leaf) {
            self.docs.lock().unwrap().insert(doc.id, doc);
        }
    }
    impl LeafRepository for MockDocRepo {
        fn save(&self, doc: &Leaf) -> Result<(), PinkhaError> {
            self.docs.lock().unwrap().insert(doc.id, doc.clone());
            Ok(())
        }
        fn load(&self, id: Uuid) -> Result<Leaf, PinkhaError> {
            self.docs
                .lock()
                .unwrap()
                .get(&id)
                .cloned()
                .ok_or(PinkhaError::NotFound(id))
        }
        fn list(&self) -> Result<Vec<crate::domain::leaf::LeafMeta>, PinkhaError> {
            Ok(self
                .docs
                .lock()
                .unwrap()
                .values()
                .map(crate::domain::leaf::LeafMeta::from)
                .collect())
        }
        fn delete(&self, id: Uuid) -> Result<(), PinkhaError> {
            self.docs
                .lock()
                .unwrap()
                .remove(&id)
                .map(|_| ())
                .ok_or(PinkhaError::NotFound(id))
        }
        fn move_to_shelf(&self, _: Uuid, _: Option<Uuid>) -> Result<(), PinkhaError> {
            Ok(())
        }
        fn list_by_shelf(
            &self,
            _: Option<Uuid>,
        ) -> Result<Vec<crate::domain::leaf::LeafMeta>, PinkhaError> {
            self.list()
        }
    }

    struct MockDbRepo {
        dbs: std::sync::Mutex<HashMap<Uuid, Book>>,
    }
    impl MockDbRepo {
        fn new() -> Self {
            Self {
                dbs: std::sync::Mutex::new(HashMap::new()),
            }
        }
        fn seed(&self, db: Book) {
            self.dbs.lock().unwrap().insert(db.id, db);
        }
    }
    impl BookRepository for MockDbRepo {
        fn save(&self, db: &Book) -> Result<(), PinkhaError> {
            self.dbs.lock().unwrap().insert(db.id, db.clone());
            Ok(())
        }
        fn load(&self, id: Uuid) -> Result<Book, PinkhaError> {
            self.dbs
                .lock()
                .unwrap()
                .get(&id)
                .cloned()
                .ok_or(PinkhaError::NotFound(id))
        }
        fn list_meta(&self) -> Result<Vec<crate::domain::book::BookMeta>, PinkhaError> {
            Ok(self
                .dbs
                .lock()
                .unwrap()
                .values()
                .map(|db| db.meta())
                .collect())
        }
        fn delete(&self, id: Uuid) -> Result<(), PinkhaError> {
            self.dbs
                .lock()
                .unwrap()
                .remove(&id)
                .map(|_| ())
                .ok_or(PinkhaError::NotFound(id))
        }
    }

    fn span(text: &str) -> Vec<InlineText> {
        vec![InlineText {
            content: text.into(),
            styles: vec![],
        }]
    }

    fn seed_book_with_title_prop(repo: &MockDbRepo) -> (Uuid, Uuid) {
        let title_prop = Property::new("Name", PropertyType::Title);
        let title_prop_id = title_prop.id;
        let db = Book::new(span("Tasks"), vec![title_prop]);
        let book_id = db.id;
        repo.seed(db);
        (book_id, title_prop_id)
    }

    // ── Tests ──────────────────────────────────────────────────────────────

    #[test]
    fn renames_leaf_when_entry_is_backed_by_one() {
        let docs = MockDocRepo::new();
        let dbs = MockDbRepo::new();
        let (book_id, title_prop_id) = seed_book_with_title_prop(&dbs);

        // Seed a leaf the entry points to.
        let doc = Leaf::new(span("Old title"));
        let leaf_id = doc.id;
        docs.seed(doc);

        // Add a row linked to that leaf.
        let initial_values: HashMap<Uuid, PropertyValue> =
            HashMap::from([(title_prop_id, PropertyValue::Title(span("Old title")))]);
        let entry = book_use_cases::add_entry_with_leaf(
            &MockUnitOfWork::with_books(&dbs),
            book_id,
            initial_values,
            leaf_id,
        )
        .unwrap();

        // Rename the row.
        let new_values: HashMap<Uuid, PropertyValue> =
            HashMap::from([(title_prop_id, PropertyValue::Title(span("Brand new title")))]);
        update_entry_propagating_title(
            &MockUnitOfWork {
                docs: Some(&docs),
                dbs: Some(&dbs),
                shelves: None,
            },
            book_id,
            entry.id,
            new_values,
        )
        .unwrap();

        // Leaf was renamed under the hood.
        let updated_leaf = docs.load(leaf_id).unwrap();
        let plain: String = updated_leaf
            .title
            .iter()
            .map(|s| s.content.as_str())
            .collect();
        assert_eq!(plain, "Brand new title");
    }

    #[test]
    fn leaves_leaf_alone_when_entry_has_no_leaf_link() {
        let docs = MockDocRepo::new();
        let dbs = MockDbRepo::new();
        let (book_id, title_prop_id) = seed_book_with_title_prop(&dbs);

        // Standalone leaf — must not be touched even with the same UUID space.
        let doc = Leaf::new(span("Untouched"));
        let leaf_id = doc.id;
        docs.seed(doc);

        // Row with no leaf_id (standalone tabular data).
        let initial_values: HashMap<Uuid, PropertyValue> =
            HashMap::from([(title_prop_id, PropertyValue::Title(span("row title")))]);
        let entry =
            book_use_cases::add_entry(&MockUnitOfWork::with_books(&dbs), book_id, initial_values)
                .unwrap();

        let new_values: HashMap<Uuid, PropertyValue> =
            HashMap::from([(title_prop_id, PropertyValue::Title(span("renamed row")))]);
        update_entry_propagating_title(
            &MockUnitOfWork {
                docs: Some(&docs),
                dbs: Some(&dbs),
                shelves: None,
            },
            book_id,
            entry.id,
            new_values,
        )
        .unwrap();

        // Original doc unchanged — sanity check.
        let untouched = docs.load(leaf_id).unwrap();
        let plain: String = untouched.title.iter().map(|s| s.content.as_str()).collect();
        assert_eq!(plain, "Untouched");
    }

    #[test]
    fn no_op_when_values_do_not_include_title_property() {
        let docs = MockDocRepo::new();
        let dbs = MockDbRepo::new();
        let (book_id, title_prop_id) = seed_book_with_title_prop(&dbs);

        let doc = Leaf::new(span("Stable title"));
        let leaf_id = doc.id;
        docs.seed(doc);

        let initial_values: HashMap<Uuid, PropertyValue> =
            HashMap::from([(title_prop_id, PropertyValue::Title(span("Stable title")))]);
        let entry = book_use_cases::add_entry_with_leaf(
            &MockUnitOfWork::with_books(&dbs),
            book_id,
            initial_values,
            leaf_id,
        )
        .unwrap();

        // Update some non-Title property (the same Title slot left out entirely).
        let new_values: HashMap<Uuid, PropertyValue> = HashMap::new();
        update_entry_propagating_title(
            &MockUnitOfWork {
                docs: Some(&docs),
                dbs: Some(&dbs),
                shelves: None,
            },
            book_id,
            entry.id,
            new_values,
        )
        .unwrap();

        // Leaf title is untouched.
        let untouched = docs.load(leaf_id).unwrap();
        let plain: String = untouched.title.iter().map(|s| s.content.as_str()).collect();
        assert_eq!(plain, "Stable title");
    }

    #[test]
    fn returns_not_found_for_unknown_entry() {
        let docs = MockDocRepo::new();
        let dbs = MockDbRepo::new();
        let (book_id, _) = seed_book_with_title_prop(&dbs);

        let res = update_entry_propagating_title(
            &MockUnitOfWork {
                docs: Some(&docs),
                dbs: Some(&dbs),
                shelves: None,
            },
            book_id,
            Uuid::new_v4(),
            HashMap::new(),
        );
        assert!(matches!(res, Err(PinkhaError::NotFound(_))));
    }
}
