//! Finding the copies old Notion re-imports left behind (PRO-236).
//!
//! Before PRO-235, every re-import created the same pages and books again.
//! Those copies carry no Notion origin, so the import cannot recognise them;
//! this module finds them by what they **contain**.
//!
//! ## Same title is not enough
//!
//! Two leaves are copies when their title **and** their content match. The
//! content is compared without what every import draws afresh:
//!
//! ```text
//!   block ids                  {"id": "…"}            dropped
//!   sub-page and book links    Leaf { id: … }         uuid → <id>
//!   mention links              pinkha://leaf/<uuid>   uuid → <id>
//!   downloaded cover names     <leaf-uuid>.jpg        uuid → <id>
//! ```
//!
//! Everything else counts: text, styles, block types, colours, nesting.
//! Leaves with no content are never grouped: several empty « Untitled »
//! leaves are drafts, not copies of an import.
//!
//! ## What resolving does
//!
//! The user keeps one copy; the others go to the Compost, never purged. The
//! copy offered first is the one the user most likely cares about:
//!
//! ```text
//!   1. filed or pinned      on a shelf, or pinned: the user organised it
//!   2. Notion origin        a re-import after PRO-235 will find it
//!   3. latest change        if the user edited one copy, it is that one
//! ```
//!
//! **Not the oldest.** Imports stamp every copy with the Notion page's own
//! creation date, so all copies of a page share it: « oldest » ranks nothing. If a discarded copy carries the Notion origin and
//! the kept one does not, the kept one takes it over, or the next re-import
//! would create a copy again.

use std::collections::HashMap;

use serde_json::Value;
use uuid::Uuid;

use super::trash::BulkOutcome;
use crate::application::error::PinkhaError;
use crate::application::unit_of_work::UnitOfWork;
use crate::domain::book::Book;
use crate::domain::leaf::Leaf;

/// One copy in a group, with what the user needs to choose which to keep.
#[derive(Debug, Clone, PartialEq)]
pub struct DuplicateMember {
    pub id: Uuid,
    pub created_at: Option<String>,
    /// Last change, RFC 3339. The tie-breaker of the ranking.
    pub updated_at: String,
    pub shelf_id: Option<Uuid>,
    pub parent_leaf_id: Option<Uuid>,
    pub pinned: bool,
    /// Already carries its Notion origin (imported after PRO-235).
    pub has_notion_origin: bool,
}

/// Copies of the same leaf or book, the one to keep by default first.
#[derive(Debug, Clone, PartialEq)]
pub struct DuplicateGroup {
    pub title: String,
    pub members: Vec<DuplicateMember>,
}

// ── Fingerprints ─────────────────────────────────────────────────────────────

/// Replaces every UUID (8-4-4-4-12 hex) in `text` with `<id>`.
fn mask_uuids(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let shape = [8, 4, 4, 4, 12];
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    'scan: while i < chars.len() {
        let mut j = i;
        for (k, len) in shape.iter().enumerate() {
            for _ in 0..*len {
                if j >= chars.len() || !chars[j].is_ascii_hexdigit() {
                    out.push(chars[i]);
                    i += 1;
                    continue 'scan;
                }
                j += 1;
            }
            if k < shape.len() - 1 {
                if j >= chars.len() || chars[j] != '-' {
                    out.push(chars[i]);
                    i += 1;
                    continue 'scan;
                }
                j += 1;
            }
        }
        out.push_str("<id>");
        i = j;
    }
    out
}

/// Drops `id` keys and masks UUIDs everywhere in a JSON tree.
fn normalise(value: Value) -> Value {
    match value {
        Value::Object(map) => Value::Object(
            map.into_iter()
                .filter(|(k, _)| k != "id")
                .map(|(k, v)| (k, normalise(v)))
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.into_iter().map(normalise).collect()),
        Value::String(s) => Value::String(mask_uuids(&s)),
        other => other,
    }
}

fn plain_title(title: &[crate::domain::leaf::InlineText]) -> String {
    title.iter().map(|t| t.content.as_str()).collect()
}

/// What two copies of a leaf share, or `None` for a leaf with no content.
pub(crate) fn leaf_fingerprint(leaf: &Leaf) -> Result<Option<String>, PinkhaError> {
    if leaf.blocks.is_empty() {
        return Ok(None);
    }
    let blocks = normalise(serde_json::to_value(&leaf.blocks)?);
    Ok(Some(format!("{}\u{0}{}", plain_title(&leaf.title), blocks)))
}

/// What two copies of a book share: title, columns, and its live rows —
/// values read by column name, since each copy has its own column ids.
pub(crate) fn book_fingerprint(book: &Book) -> Result<Option<String>, PinkhaError> {
    let live: Vec<_> = book
        .entries
        .iter()
        .filter(|e| e.deleted_at.is_none())
        .collect();
    if live.is_empty() {
        return Ok(None);
    }
    let names: HashMap<Uuid, &str> = book
        .properties
        .iter()
        .map(|p| (p.id, p.name.as_str()))
        .collect();
    let mut columns: Vec<String> = Vec::with_capacity(book.properties.len());
    for p in &book.properties {
        columns.push(format!(
            "{}:{}",
            p.name,
            normalise(serde_json::to_value(&p.type_)?)
        ));
    }
    columns.sort();
    let mut rows: Vec<String> = Vec::with_capacity(live.len());
    for entry in live {
        let mut cells: Vec<String> = Vec::with_capacity(entry.values.len());
        for (prop, value) in &entry.values {
            let name = names.get(prop).copied().unwrap_or("?");
            cells.push(format!(
                "{name}={}",
                normalise(serde_json::to_value(value)?)
            ));
        }
        cells.sort();
        rows.push(cells.join("\u{1}"));
    }
    rows.sort();
    Ok(Some(format!(
        "{}\u{0}{}\u{0}{}",
        plain_title(&book.title),
        columns.join("\u{1}"),
        rows.join("\u{2}")
    )))
}

// ── Finding ──────────────────────────────────────────────────────────────────

/// Ranks copies: the one to keep by default comes first (module doc).
fn rank(a: &DuplicateMember, b: &DuplicateMember) -> std::cmp::Ordering {
    let organised = |m: &DuplicateMember| m.pinned || m.shelf_id.is_some();
    organised(b)
        .cmp(&organised(a))
        .then(b.has_notion_origin.cmp(&a.has_notion_origin))
        .then(b.updated_at.cmp(&a.updated_at))
}

/// Groups members by fingerprint, keeps groups of two or more, ranked.
fn group(mut found: Vec<(String, String, DuplicateMember)>) -> Vec<DuplicateGroup> {
    found.sort_by(|a, b| rank(&a.2, &b.2));
    let mut by_print: HashMap<String, DuplicateGroup> = HashMap::new();
    let mut order: Vec<String> = Vec::new();
    for (print, title, member) in found {
        by_print
            .entry(print.clone())
            .or_insert_with(|| {
                order.push(print.clone());
                DuplicateGroup {
                    title,
                    members: Vec::new(),
                }
            })
            .members
            .push(member);
    }
    let mut groups: Vec<DuplicateGroup> = order
        .into_iter()
        .filter_map(|p| by_print.remove(&p))
        .filter(|g| g.members.len() >= 2)
        .collect();
    groups.sort_by_key(|g| g.title.to_lowercase());
    groups
}

/// Live leaves that are copies of one another, by title and content.
pub fn find_duplicate_leaves(uow: &dyn UnitOfWork) -> Result<Vec<DuplicateGroup>, PinkhaError> {
    let mut found = Vec::new();
    for meta in uow.leaves().list()? {
        let leaf = uow.leaves().load(meta.id)?;
        if let Some(print) = leaf_fingerprint(&leaf)? {
            found.push((
                print,
                plain_title(&leaf.title),
                DuplicateMember {
                    id: leaf.id,
                    created_at: Some(meta.created_at.clone()).filter(|s| !s.is_empty()),
                    updated_at: meta.updated_at.clone(),
                    shelf_id: leaf.shelf_id,
                    parent_leaf_id: leaf.parent_leaf_id,
                    pinned: leaf.pinned_at.is_some(),
                    has_notion_origin: leaf.notion_id.is_some(),
                },
            ));
        }
    }
    Ok(group(found))
}

/// Live books that are copies of one another, by title, columns and rows.
pub fn find_duplicate_books(uow: &dyn UnitOfWork) -> Result<Vec<DuplicateGroup>, PinkhaError> {
    let mut found = Vec::new();
    for meta in uow.books().list_meta()? {
        let book = uow.books().load(meta.id)?;
        if let Some(print) = book_fingerprint(&book)? {
            found.push((
                print,
                plain_title(&book.title),
                DuplicateMember {
                    id: book.id,
                    created_at: Some(meta.created_at.clone()).filter(|s| !s.is_empty()),
                    updated_at: meta.updated_at.clone(),
                    shelf_id: None,
                    parent_leaf_id: None,
                    pinned: false,
                    has_notion_origin: book.notion_id.is_some(),
                },
            ));
        }
    }
    Ok(group(found))
}

// ── Resolving ────────────────────────────────────────────────────────────────

fn refuse(detail: &str) -> PinkhaError {
    PinkhaError::InvalidOperation(format!("duplicates: {detail}"))
}

/// Keeps `keep`, sends `discard` to the Compost. Refuses unless every one of
/// them is a live copy of `keep` — the list comes from a screen the user
/// looked at, and the library may have changed since.
pub fn resolve_duplicate_leaves(
    uow: &dyn UnitOfWork,
    keep: Uuid,
    discard: &[Uuid],
) -> Result<BulkOutcome, PinkhaError> {
    if discard.contains(&keep) {
        return Err(refuse("the kept leaf is also in the discard list"));
    }
    let mut kept = uow.leaves().load(keep)?;
    let print = leaf_fingerprint(&kept)?.ok_or_else(|| refuse("the kept leaf has no content"))?;
    let mut copies = Vec::with_capacity(discard.len());
    for id in discard {
        let copy = uow.leaves().load(*id)?;
        if leaf_fingerprint(&copy)?.as_deref() != Some(print.as_str()) {
            return Err(refuse("a discarded leaf is not a copy of the kept one"));
        }
        copies.push(copy);
    }
    if kept.notion_id.is_none()
        && let Some(origin) = copies.iter().find_map(|c| c.notion_id.clone())
    {
        kept.notion_id = Some(origin);
        uow.leaves().save(&kept)?;
    }
    for copy in &copies {
        uow.leaves().delete(copy.id)?;
    }
    Ok(BulkOutcome {
        affected: copies.len() as u32,
        skipped: 0,
    })
}

/// Same as [`resolve_duplicate_leaves`], for books. A book goes to the
/// Compost alone: its rows' leaves are copies of their own, resolved in the
/// leaf groups.
pub fn resolve_duplicate_books(
    uow: &dyn UnitOfWork,
    keep: Uuid,
    discard: &[Uuid],
) -> Result<BulkOutcome, PinkhaError> {
    if discard.contains(&keep) {
        return Err(refuse("the kept book is also in the discard list"));
    }
    let mut kept = uow.books().load(keep)?;
    let print = book_fingerprint(&kept)?.ok_or_else(|| refuse("the kept book has no rows"))?;
    let mut copies = Vec::with_capacity(discard.len());
    for id in discard {
        let copy = uow.books().load(*id)?;
        if book_fingerprint(&copy)?.as_deref() != Some(print.as_str()) {
            return Err(refuse("a discarded book is not a copy of the kept one"));
        }
        copies.push(copy);
    }
    if kept.notion_id.is_none()
        && let Some(origin) = copies.iter().find_map(|c| c.notion_id.clone())
    {
        kept.notion_id = Some(origin);
        uow.books().save(&kept)?;
    }
    for copy in &copies {
        uow.books().delete(copy.id)?;
    }
    Ok(BulkOutcome {
        affected: copies.len() as u32,
        skipped: 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::book_repository::BookRepository;
    use crate::application::repository::LeafRepository;
    use crate::domain::book::{Entry, Property, PropertyType, PropertyValue};
    use crate::domain::leaf::{BlockContent, InlineText};
    use crate::infrastructure::no_op_unit_of_work::NoOpUnitOfWork;
    use crate::infrastructure::sqlite_book_store::SqliteBookStore;
    use crate::infrastructure::sqlite_leaf_store::SqliteLeafStore;

    fn text(s: &str) -> Vec<InlineText> {
        vec![InlineText {
            content: s.to_string(),
            styles: vec![],
        }]
    }

    fn leaf(title: &str, body: &[&str]) -> Leaf {
        let mut l = Leaf::new(text(title));
        for line in body {
            l.add_block(BlockContent::Text(text(line)));
        }
        l
    }

    struct Library {
        docs: SqliteLeafStore,
        dbs: SqliteBookStore,
    }

    impl Library {
        fn new() -> Self {
            Self {
                docs: SqliteLeafStore::in_memory().unwrap(),
                dbs: SqliteBookStore::in_memory().unwrap(),
            }
        }
        fn uow(&self) -> NoOpUnitOfWork<'_> {
            NoOpUnitOfWork::with_leaves_books(&self.docs, &self.dbs)
        }
    }

    // ── Fingerprint ──────────────────────────────────────────────────────

    #[test]
    fn mask_uuids_hides_every_uuid_and_nothing_else() {
        let id = Uuid::new_v4();
        assert_eq!(
            mask_uuids(&format!("voir pinkha://leaf/{id} et {id}.jpg")),
            "voir pinkha://leaf/<id> et <id>.jpg"
        );
        assert_eq!(
            mask_uuids("café 2026-12-09 deadbeef"),
            "café 2026-12-09 deadbeef"
        );
    }

    /// Two imports draw new block ids and new link targets: still copies.
    #[test]
    fn copies_of_one_import_share_a_fingerprint() {
        let a = leaf("Lisbonne", &["Cinq jours, pas de voiture."]);
        let mut b = leaf("Lisbonne", &["Cinq jours, pas de voiture."]);
        b.add_block(BlockContent::Leaf { id: Uuid::new_v4() });
        let mut a2 = a.clone();
        a2.add_block(BlockContent::Leaf { id: Uuid::new_v4() });
        assert_ne!(a2.blocks[0].id, b.blocks[0].id, "fresh block ids");
        assert_eq!(
            leaf_fingerprint(&a2).unwrap(),
            leaf_fingerprint(&b).unwrap()
        );
    }

    /// The author's rule: same name is not enough, the content must match.
    #[test]
    fn same_title_different_content_is_not_a_copy() {
        let a = leaf("Journal", &["Lundi : pluie."]);
        let b = leaf("Journal", &["Mardi : soleil."]);
        assert_ne!(leaf_fingerprint(&a).unwrap(), leaf_fingerprint(&b).unwrap());
    }

    #[test]
    fn same_content_different_title_is_not_a_copy() {
        let a = leaf("Lundi", &["Pluie."]);
        let b = leaf("Mardi", &["Pluie."]);
        assert_ne!(leaf_fingerprint(&a).unwrap(), leaf_fingerprint(&b).unwrap());
    }

    #[test]
    fn an_empty_leaf_has_no_fingerprint() {
        assert_eq!(leaf_fingerprint(&leaf("Untitled", &[])).unwrap(), None);
    }

    // ── Finding ──────────────────────────────────────────────────────────

    #[test]
    fn finds_copies_and_ignores_singles_empties_and_the_compost() {
        let lib = Library::new();
        let a = leaf("Lisbonne", &["Cinq jours."]);
        let b = leaf("Lisbonne", &["Cinq jours."]);
        let composted = leaf("Lisbonne", &["Cinq jours."]);
        lib.docs.save(&a).unwrap();
        lib.docs.save(&b).unwrap();
        lib.docs.save(&composted).unwrap();
        lib.docs.delete(composted.id).unwrap();
        lib.docs.save(&leaf("Seule", &["Unique."])).unwrap();
        lib.docs.save(&leaf("Untitled", &[])).unwrap();
        lib.docs.save(&leaf("Untitled", &[])).unwrap();

        let groups = find_duplicate_leaves(&lib.uow()).unwrap();
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].title, "Lisbonne");
        let ids: Vec<Uuid> = groups[0].members.iter().map(|m| m.id).collect();
        assert_eq!(ids.len(), 2);
        assert!(ids.contains(&a.id) && ids.contains(&b.id));
    }

    /// The copy the user filed comes first, then the one Notion can find,
    /// then the latest edited.
    #[test]
    fn the_copy_to_keep_comes_first() {
        let lib = Library::new();
        let plain = leaf("Page", &["Texte."]);
        let mut with_origin = leaf("Page", &["Texte."]);
        with_origin.notion_id = Some("abcd".into());
        let mut filed = leaf("Page", &["Texte."]);
        filed.shelf_id = Some(Uuid::new_v4());
        for l in [&plain, &with_origin, &filed] {
            lib.docs.save(l).unwrap();
        }
        let members = &find_duplicate_leaves(&lib.uow()).unwrap()[0].members;
        assert_eq!(members[0].id, filed.id);
        assert_eq!(members[1].id, with_origin.id);
        assert_eq!(members[2].id, plain.id);
    }

    // ── Resolving ────────────────────────────────────────────────────────

    #[test]
    fn resolving_composts_the_copies_and_hands_over_the_notion_origin() {
        let lib = Library::new();
        let keep = leaf("Page", &["Texte."]);
        let mut copy = leaf("Page", &["Texte."]);
        copy.notion_id = Some("abcd".into());
        lib.docs.save(&keep).unwrap();
        lib.docs.save(&copy).unwrap();

        let outcome = resolve_duplicate_leaves(&lib.uow(), keep.id, &[copy.id]).unwrap();
        assert_eq!(outcome.affected, 1);
        assert!(
            lib.docs.load(copy.id).is_err(),
            "the copy is in the Compost"
        );
        assert_eq!(
            lib.docs.list_deleted().unwrap().len(),
            1,
            "composted, not purged"
        );
        assert_eq!(
            lib.docs.load(keep.id).unwrap().notion_id.as_deref(),
            Some("abcd")
        );
        assert_eq!(lib.docs.find_by_notion_id("abcd").unwrap(), Some(keep.id));
    }

    /// The list comes from a screen; if it no longer matches, nothing moves.
    #[test]
    fn resolving_refuses_a_leaf_that_is_not_a_copy() {
        let lib = Library::new();
        let keep = leaf("Journal", &["Lundi."]);
        let other = leaf("Journal", &["Mardi."]);
        lib.docs.save(&keep).unwrap();
        lib.docs.save(&other).unwrap();

        assert!(resolve_duplicate_leaves(&lib.uow(), keep.id, &[other.id]).is_err());
        assert!(lib.docs.load(other.id).is_ok(), "nothing was composted");
        assert!(resolve_duplicate_leaves(&lib.uow(), keep.id, &[keep.id]).is_err());
    }

    // ── Books ────────────────────────────────────────────────────────────

    /// Each import builds its own column ids: rows are compared by column
    /// name, and the page-link cell (a leaf uuid) is masked.
    fn imported_book(rows: &[&str]) -> Book {
        let link = Property::new("__pinkha_page__", PropertyType::Text);
        let name = Property::new("Name", PropertyType::Title);
        let (link_id, name_id) = (link.id, name.id);
        let mut book = Book::new(text("Lectures"), vec![link, name]);
        for row in rows {
            book.entries.push(Entry::new(HashMap::from([
                (link_id, PropertyValue::Text(Uuid::new_v4().to_string())),
                (name_id, PropertyValue::Title(text(row))),
            ])));
        }
        book
    }

    #[test]
    fn books_with_the_same_rows_are_copies_and_others_are_not() {
        let lib = Library::new();
        let a = imported_book(&["Piranesi", "Earthsea"]);
        let b = imported_book(&["Earthsea", "Piranesi"]);
        let other = imported_book(&["Piranesi", "Dune"]);
        for book in [&a, &b, &other] {
            lib.dbs.save(book).unwrap();
        }
        let groups = find_duplicate_books(&lib.uow()).unwrap();
        assert_eq!(groups.len(), 1);
        let ids: Vec<Uuid> = groups[0].members.iter().map(|m| m.id).collect();
        assert!(ids.contains(&a.id) && ids.contains(&b.id) && !ids.contains(&other.id));

        resolve_duplicate_books(&lib.uow(), a.id, &[b.id]).unwrap();
        assert!(lib.dbs.load(b.id).is_err());
        assert!(lib.dbs.load(a.id).is_ok());
    }
}
