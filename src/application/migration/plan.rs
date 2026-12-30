//! What the migration writes, decided before it writes anything: the
//! classic library made into a library the vault can hold (VAULT-FORMAT
//! § 12, § 21). Pure — no store, no file — so every rule is unit-tested.
//!
//! The vault's model is stricter than the classic one in a few places, and
//! each place is one normalisation, counted in the report:
//!
//! | classic library allows | the vault holds |
//! |---|---|
//! | a row without a leaf | one file per row (`Entry.id` = `Leaf.id`) |
//! | a leaf bound to several books, or bound **and** shelved | one file in one folder |
//! | a row and its leaf in the compost separately | one file, live or not |
//! | a live leaf under a discarded parent or shelf | a live folder |
//! | any column name | a frontmatter key (unique, not reserved) |

use std::collections::{BTreeSet, HashMap, HashSet};

use uuid::Uuid;

use super::report::{Normalisation, NormalisationTally};
use super::{AssetKind, ItemPlace, SourceLibrary};
use crate::domain::book::{
    Book, DateGroupingSource, Entry, PAGE_LINK_PROPERTY, PropertyType, PropertyValue, ViewType,
};
use crate::domain::leaf::{Block, BlockContent, InlineStyle, InlineText, Leaf};
use crate::domain::shelf::Shelf;

/// A leaf as it will be written, and where.
#[derive(Debug, Clone)]
pub struct PlannedLeaf {
    pub leaf: Leaf,
    /// The book whose folder holds it (a row).
    pub book: Option<Uuid>,
    pub place: ItemPlace,
    /// When it was discarded (`place == Compost`).
    pub deleted_at: Option<String>,
}

#[derive(Debug, Clone)]
pub struct PlannedBook {
    pub book: Book,
    pub deleted_at: Option<String>,
}

#[derive(Debug, Clone)]
pub struct PlannedShelf {
    pub shelf: Shelf,
    pub deleted_at: Option<String>,
}

/// Everything to write, in an order that writes every parent before its
/// children, and the normalisations it took.
#[derive(Debug, Clone, Default)]
pub struct Plan {
    pub shelves: Vec<PlannedShelf>,
    pub books: Vec<PlannedBook>,
    pub leaves: Vec<PlannedLeaf>,
    pub assets: BTreeSet<(AssetKind, String)>,
    pub tally: NormalisationTally,
}

impl Plan {
    fn note(&mut self, normalisation: Normalisation) {
        *self.tally.entry(normalisation).or_insert(0) += 1;
    }
}

/// What a column renamed by the migration is called: `<name> (colonne)`
/// (VAULT-FORMAT § 9.6 — the spec's own words, kept as the author wrote them).
const RESERVED_SUFFIX: &str = " (colonne)";
const UNNAMED_COLUMN: &str = "Colonne";
const RESERVED: [&str; 9] = [
    "id",
    "title",
    "icon",
    "cover",
    "created",
    "published",
    "tags",
    "aliases",
    "cssclasses",
];

fn is_reserved(name: &str) -> bool {
    let folded = name.to_lowercase();
    RESERVED.contains(&folded.as_str()) || folded.starts_with("pinkha_")
}

fn keyed(type_: &PropertyType) -> bool {
    !matches!(type_, PropertyType::Title | PropertyType::Rollup { .. })
}

fn plain(runs: &[InlineText]) -> String {
    runs.iter().map(|r| r.content.as_str()).collect()
}

/// Decides what to write. `is_asset_name` says which icons and covers name
/// a picture file (the vault's rule).
pub fn plan(source: &SourceLibrary, is_asset_name: &dyn Fn(&str) -> bool) -> Plan {
    let now = chrono::Utc::now().to_rfc3339();
    let mut out = Plan::default();
    plan_shelves(source, &now, &mut out);
    let live_shelves: HashSet<Uuid> = out
        .shelves
        .iter()
        .filter(|s| s.deleted_at.is_none())
        .map(|s| s.shelf.id)
        .collect();
    let mut leaves = gather_leaves(source, &now, &mut out);
    let books = plan_books(source, &now, &mut leaves, &mut out);
    out.books = books;
    place_leaves(leaves, &live_shelves, &mut out);
    collect_assets(&mut out, is_asset_name);
    out
}

// ---------------------------------------------------------------------------
// Shelves
// ---------------------------------------------------------------------------

fn plan_shelves(source: &SourceLibrary, now: &str, out: &mut Plan) {
    let by_id: HashMap<Uuid, &super::SourceShelf> =
        source.shelves.iter().map(|s| (s.shelf.id, s)).collect();
    let in_cycle = |start: Uuid| {
        let mut seen = HashSet::new();
        let mut current = by_id.get(&start).and_then(|s| s.shelf.parent_id);
        while let Some(id) = current {
            if id == start {
                return true;
            }
            if !seen.insert(id) {
                return false;
            }
            current = by_id.get(&id).and_then(|s| s.shelf.parent_id);
        }
        false
    };
    let mut planned: Vec<PlannedShelf> = Vec::new();
    for source_shelf in &source.shelves {
        let mut shelf = source_shelf.shelf.clone();
        if let Some(parent) = shelf.parent_id {
            // A shelf is a folder: under a live folder, or at the root. A
            // discarded shelf is read back under its parent only when that
            // parent is live (its mirrored path names it).
            let parent_live = by_id.get(&parent).is_some_and(|p| p.deleted_at.is_none());
            if !parent_live || in_cycle(shelf.id) {
                shelf.parent_id = None;
                out.note(Normalisation::ShelfParentCleared);
            }
        }
        if shelf.created_at.is_empty() {
            shelf.created_at = if shelf.updated_at.is_empty() {
                now.to_string()
            } else {
                shelf.updated_at.clone()
            };
            out.note(Normalisation::CreatedAtFromIndex);
        }
        planned.push(PlannedShelf {
            shelf,
            deleted_at: source_shelf.deleted_at.clone(),
        });
    }
    // Parents first: by depth once the parents are settled.
    let parents: HashMap<Uuid, Option<Uuid>> = planned
        .iter()
        .map(|s| (s.shelf.id, s.shelf.parent_id))
        .collect();
    let depth = |id: Uuid| {
        let mut depth = 0usize;
        let mut current = parents.get(&id).copied().flatten();
        while let Some(parent) = current {
            depth += 1;
            if depth > parents.len() {
                break;
            }
            current = parents.get(&parent).copied().flatten();
        }
        depth
    };
    planned.sort_by_key(|s| (depth(s.shelf.id), s.deleted_at.is_some()));
    out.shelves = planned;
}

// ---------------------------------------------------------------------------
// Leaves, gathered with the states their rows give them
// ---------------------------------------------------------------------------

/// A leaf under construction: where it will go is settled last.
#[derive(Debug, Clone)]
struct Draft {
    leaf: Leaf,
    deleted_at: Option<String>,
    book: Option<Uuid>,
    inside_composted: bool,
}

fn gather_leaves(source: &SourceLibrary, now: &str, out: &mut Plan) -> HashMap<Uuid, Draft> {
    let mut drafts = HashMap::new();
    for source_leaf in &source.leaves {
        let mut leaf = source_leaf.leaf.clone();
        if leaf.created_at.as_deref().is_none_or(str::is_empty) {
            leaf.created_at = Some(if source_leaf.listed_created_at.is_empty() {
                now.to_string()
            } else {
                source_leaf.listed_created_at.clone()
            });
            out.note(Normalisation::CreatedAtFromIndex);
        }
        drafts.insert(
            leaf.id,
            Draft {
                leaf,
                deleted_at: source_leaf.deleted_at.clone(),
                book: None,
                inside_composted: false,
            },
        );
    }
    drafts
}

// ---------------------------------------------------------------------------
// Books: columns, rows, and the leaves rows become
// ---------------------------------------------------------------------------

fn plan_books(
    source: &SourceLibrary,
    now: &str,
    drafts: &mut HashMap<Uuid, Draft>,
    out: &mut Plan,
) -> Vec<PlannedBook> {
    // Live books first, then the oldest: a leaf bound to several books
    // stays in the first (§ 12).
    let mut order: Vec<&super::SourceBook> = source.books.iter().collect();
    let created = |b: &super::SourceBook| {
        b.book
            .created_at
            .clone()
            .filter(|c| !c.is_empty())
            .unwrap_or_else(|| b.listed_created_at.clone())
    };
    order.sort_by(|a, b| {
        (a.deleted_at.is_some(), created(a)).cmp(&(b.deleted_at.is_some(), created(b)))
    });

    let source_ids: HashSet<Uuid> = drafts.keys().copied().collect();
    let mut owner: HashMap<Uuid, Uuid> = HashMap::new();
    let mut taken_ids: HashSet<Uuid> = source_ids.clone();
    let mut remap: HashMap<Uuid, Uuid> = HashMap::new();
    let mut planned = Vec::new();

    for source_book in order {
        let mut book = source_book.book.clone();
        if book.created_at.as_deref().is_none_or(str::is_empty) {
            book.created_at = Some(if source_book.listed_created_at.is_empty() {
                now.to_string()
            } else {
                source_book.listed_created_at.clone()
            });
            out.note(Normalisation::CreatedAtFromIndex);
        }
        drop_page_link_column(&mut book, out);
        name_columns(&mut book, out);
        let book_composted = source_book.deleted_at.is_some();
        let title_column = book
            .properties
            .iter()
            .find(|p| p.type_ == PropertyType::Title)
            .map(|p| p.id);

        let mut entries = Vec::new();
        for mut entry in std::mem::take(&mut book.entries) {
            let bound = entry.leaf_id.filter(|id| source_ids.contains(id));
            if entry.leaf_id.is_some() && bound.is_none() {
                out.note(Normalisation::DanglingRowLeaf);
            }
            let entry_title =
                title_column
                    .and_then(|c| entry.values.get(&c))
                    .and_then(|v| match v {
                        PropertyValue::Title(runs) if !runs.is_empty() => Some(runs.clone()),
                        _ => None,
                    });
            // A live leaf stays live: a discarded book does not take it to
            // the compost; its row there becomes a leaf that links to it.
            let stays_out = |leaf_id: &Uuid| {
                book_composted && drafts.get(leaf_id).is_some_and(|d| d.deleted_at.is_none())
            };
            let leaf_id = match bound {
                Some(leaf_id) if !owner.contains_key(&leaf_id) && !stays_out(&leaf_id) => {
                    owner.insert(leaf_id, book.id);
                    leaf_id
                }
                Some(leaf_id) => {
                    // Bound to another book already, or live while its book
                    // is discarded: this row becomes a leaf of its own that
                    // links to it.
                    out.note(if owner.contains_key(&leaf_id) {
                        Normalisation::LeafInSeveralBooks
                    } else {
                        Normalisation::RowsOfCompostedBook
                    });
                    let id = fresh_id(entry.id, &mut taken_ids);
                    let target = drafts.get(&leaf_id).map(|d| d.leaf.title.clone());
                    let title = entry_title
                        .clone()
                        .or_else(|| target.clone().filter(|t| !t.is_empty()));
                    let mut leaf = row_leaf(id, &entry, title, now);
                    leaf.blocks
                        .push(Block::new(BlockContent::Text(vec![InlineText {
                            content: target
                                .map(|t| plain(&t))
                                .filter(|t| !t.is_empty())
                                .unwrap_or_else(|| leaf_id.to_string()),
                            styles: vec![InlineStyle::Link(format!("pinkha://leaf/{leaf_id}"))],
                        }])));
                    drafts.insert(id, new_draft(leaf, &entry));
                    id
                }
                None => {
                    if entry.leaf_id.is_none() {
                        out.note(Normalisation::TabularRowBecameLeaf);
                    }
                    let id = fresh_id(entry.id, &mut taken_ids);
                    let leaf = row_leaf(id, &entry, entry_title.clone(), now);
                    drafts.insert(id, new_draft(leaf, &entry));
                    id
                }
            };
            if entry.id != leaf_id {
                remap.insert(entry.id, leaf_id);
                if bound == Some(leaf_id) {
                    out.note(Normalisation::EntryIdBecameLeafId);
                }
                entry.id = leaf_id;
            }
            entry.leaf_id = Some(leaf_id);

            let Some(draft) = drafts.get_mut(&leaf_id) else {
                continue;
            };
            draft.book = Some(book.id);
            // The row's title is the leaf's title (§ 9.2).
            if let Some(title) = &entry_title
                && plain(title) != plain(&draft.leaf.title)
            {
                draft.leaf.title = title.clone();
                out.note(Normalisation::RowTitleWins);
            }
            if let Some(column) = title_column {
                if draft.leaf.title.is_empty() {
                    entry.values.remove(&column);
                } else {
                    entry
                        .values
                        .insert(column, PropertyValue::Title(draft.leaf.title.clone()));
                }
            }
            // One file: one creation date, one publication date (§ 9.1).
            let leaf_created = draft.leaf.created_at.clone().unwrap_or_default();
            if !same_instant(&entry.created_at, &leaf_created) {
                entry.created_at = leaf_created.clone();
                out.note(Normalisation::RowCreatedFollowsLeaf);
            }
            let row_published = effective(&entry.published_at, &leaf_created);
            let leaf_published = effective(&draft.leaf.published_at, &leaf_created);
            if !same_instant(row_published, leaf_published) {
                draft.leaf.published_at = entry.published_at.clone();
                out.note(Normalisation::RowPublishDateWins);
            }
            if draft.leaf.shelf_id.is_some() || draft.leaf.parent_leaf_id.is_some() {
                draft.leaf.shelf_id = None;
                draft.leaf.parent_leaf_id = None;
                out.note(Normalisation::BoundLeafLeftShelf);
            }
            // One file: live or in the compost, never both.
            if book_composted {
                if entry.deleted_at.is_some() || draft.deleted_at.is_some() {
                    out.note(Normalisation::RowsOfCompostedBook);
                }
                entry.deleted_at = None;
                draft.deleted_at = None;
                draft.inside_composted = true;
            } else {
                match (&entry.deleted_at, &draft.deleted_at) {
                    (Some(_), Some(_)) => draft.deleted_at = entry.deleted_at.clone(),
                    (None, None) => {}
                    _ => {
                        entry.deleted_at = None;
                        draft.deleted_at = None;
                        out.note(Normalisation::RowAndLeafStateJoined);
                    }
                }
            }
            entries.push(entry);
        }
        book.entries = entries;
        planned.push(PlannedBook {
            book,
            deleted_at: source_book.deleted_at.clone(),
        });
    }

    // Relations name entries: they follow the ids rows took.
    if !remap.is_empty() {
        for planned_book in &mut planned {
            for entry in &mut planned_book.book.entries {
                for value in entry.values.values_mut() {
                    if let PropertyValue::Relation(ids) = value {
                        for id in ids.iter_mut() {
                            if let Some(new) = remap.get(id) {
                                *id = *new;
                            }
                        }
                    }
                }
            }
        }
    }
    planned
}

/// The publication date a reader sees: empty follows the creation date (N6).
fn effective<'a>(published: &'a str, created: &'a str) -> &'a str {
    if published.is_empty() {
        created
    } else {
        published
    }
}

/// Two dates that name the same second (N11); text that is not a date is
/// compared as it is.
fn same_instant(a: &str, b: &str) -> bool {
    let parse = |s: &str| {
        chrono::DateTime::parse_from_rfc3339(s)
            .ok()
            .map(|d| d.timestamp())
    };
    match (parse(a), parse(b)) {
        (Some(x), Some(y)) => x == y,
        _ => a == b,
    }
}

/// An id no leaf has: the entry's own, else one derived from it.
fn fresh_id(wanted: Uuid, taken: &mut HashSet<Uuid>) -> Uuid {
    let mut id = wanted;
    let mut n = 0u32;
    while taken.contains(&id) {
        n += 1;
        id = Uuid::new_v5(&wanted, format!("row-{n}").as_bytes());
    }
    taken.insert(id);
    id
}

/// The leaf a row becomes: its title, its dates, an empty body.
fn row_leaf(id: Uuid, entry: &Entry, title: Option<Vec<InlineText>>, now: &str) -> Leaf {
    let mut leaf = Leaf::new(title.unwrap_or_default());
    leaf.id = id;
    leaf.created_at = Some(if entry.created_at.is_empty() {
        now.to_string()
    } else {
        entry.created_at.clone()
    });
    leaf.published_at = entry.published_at.clone();
    leaf
}

fn new_draft(leaf: Leaf, entry: &Entry) -> Draft {
    Draft {
        leaf,
        deleted_at: entry.deleted_at.clone(),
        book: None,
        inside_composted: false,
    }
}

/// § 12: `__pinkha_page__` disappears — the row *is* the page.
fn drop_page_link_column(book: &mut Book, out: &mut Plan) {
    let dropped: Vec<Uuid> = book
        .properties
        .iter()
        .filter(|p| p.name == PAGE_LINK_PROPERTY)
        .map(|p| p.id)
        .collect();
    if dropped.is_empty() {
        return;
    }
    out.note(Normalisation::PageLinkColumnDropped);
    book.properties.retain(|p| !dropped.contains(&p.id));
    for entry in &mut book.entries {
        for id in &dropped {
            entry.values.remove(id);
        }
    }
    for view in &mut book.views {
        view.filters.retain(|f| !dropped.contains(&f.property_id));
        view.sorts.retain(|s| !dropped.contains(&s.property_id));
        if let Some(grouping) = &view.date_grouping
            && let DateGroupingSource::Property(id) = grouping.source
            && dropped.contains(&id)
        {
            view.date_grouping = None;
        }
        let points_at_dropped = match &view.type_ {
            ViewType::Kanban { group_by } => dropped.contains(group_by),
            ViewType::Calendar { property_id } => dropped.contains(property_id),
            _ => false,
        };
        if points_at_dropped {
            view.type_ = ViewType::Table;
        }
    }
    if book
        .published_at_source
        .is_some_and(|id| dropped.contains(&id))
    {
        book.published_at_source = None;
    }
}

/// § 9.6: a column with a value in the frontmatter needs a key no leaf
/// field uses and no other column of the book has.
fn name_columns(book: &mut Book, out: &mut Plan) {
    let mut taken: HashSet<String> = book
        .properties
        .iter()
        .filter(|p| !keyed(&p.type_))
        .map(|p| p.name.to_lowercase())
        .collect();
    for property in book.properties.iter_mut().filter(|p| keyed(&p.type_)) {
        let mut name = property.name.clone();
        if name.trim().is_empty() {
            name = UNNAMED_COLUMN.to_string();
            out.note(Normalisation::EmptyColumnNamed);
        }
        if is_reserved(&name) {
            name = if name.to_lowercase().starts_with("pinkha_") {
                format!("colonne {name}")
            } else {
                format!("{name}{RESERVED_SUFFIX}")
            };
            out.note(Normalisation::ReservedColumnRenamed);
        }
        if taken.contains(&name.to_lowercase()) {
            let base = name.clone();
            let mut n = 2;
            while taken.contains(&name.to_lowercase()) {
                name = format!("{base} {n}");
                n += 1;
            }
            out.note(Normalisation::DuplicateColumnRenamed);
        }
        taken.insert(name.to_lowercase());
        property.name = name;
    }
}

// ---------------------------------------------------------------------------
// Where each leaf goes
// ---------------------------------------------------------------------------

fn place_leaves(mut drafts: HashMap<Uuid, Draft>, live_shelves: &HashSet<Uuid>, out: &mut Plan) {
    let alive = |d: &Draft| d.deleted_at.is_none() && !d.inside_composted;
    let alive_ids: HashSet<Uuid> = drafts
        .values()
        .filter(|d| alive(d))
        .map(|d| d.leaf.id)
        .collect();
    let parents: HashMap<Uuid, Option<Uuid>> = drafts
        .values()
        .map(|d| (d.leaf.id, d.leaf.parent_leaf_id))
        .collect();
    let in_cycle = |start: Uuid| {
        let mut seen = HashSet::new();
        let mut current = parents.get(&start).copied().flatten();
        while let Some(id) = current {
            if id == start {
                return true;
            }
            if !seen.insert(id) {
                return false;
            }
            current = parents.get(&id).copied().flatten();
        }
        false
    };

    // A parent must be a live leaf, not in a cycle; for a live leaf,
    // anything else is cleared (it shows at the root of its shelf today).
    let ids: Vec<Uuid> = drafts.keys().copied().collect();
    for id in &ids {
        let cycle = in_cycle(*id);
        let Some(draft) = drafts.get_mut(id) else {
            continue;
        };
        if draft.book.is_some() || draft.inside_composted {
            continue;
        }
        let live = draft.deleted_at.is_none();
        let mut detached = false;
        if let Some(parent) = draft.leaf.parent_leaf_id
            && (!alive_ids.contains(&parent) || cycle)
        {
            draft.leaf.parent_leaf_id = None;
            if live {
                out.note(Normalisation::ParentCleared);
            } else {
                detached = true;
            }
        }
        if draft.leaf.parent_leaf_id.is_none()
            && let Some(shelf) = draft.leaf.shelf_id
            && !live_shelves.contains(&shelf)
        {
            draft.leaf.shelf_id = None;
            if live {
                out.note(Normalisation::ShelfCleared);
            } else {
                detached = true;
            }
        }
        if detached {
            out.note(Normalisation::CompostedLeafDetached);
        }
    }

    // Parents first; a sub-page takes its parent's shelf (the folder says
    // it). In the compost, a sub-page is read under its parent's folder,
    // which names no shelf.
    let order = topological(&drafts);
    let mut shelf_of: HashMap<Uuid, Option<Uuid>> = HashMap::new();
    for id in order {
        let Some(mut draft) = drafts.remove(&id) else {
            continue;
        };
        if let Some(parent) = draft.leaf.parent_leaf_id {
            let parent_shelf = shelf_of.get(&parent).copied().flatten();
            let wanted = if draft.deleted_at.is_none() {
                parent_shelf
            } else {
                None
            };
            if draft.leaf.shelf_id != wanted {
                draft.leaf.shelf_id = wanted;
                if draft.deleted_at.is_none() {
                    out.note(Normalisation::SubpageShelfFollowsParent);
                }
            }
        }
        // A row's sub-pages are in its book's folder: no shelf.
        shelf_of.insert(
            id,
            if draft.book.is_some() {
                None
            } else {
                draft.leaf.shelf_id
            },
        );
        let place = if draft.inside_composted {
            ItemPlace::InsideComposted
        } else if draft.deleted_at.is_some() {
            ItemPlace::Compost
        } else {
            ItemPlace::Live
        };
        out.leaves.push(PlannedLeaf {
            leaf: draft.leaf,
            book: draft.book,
            place,
            deleted_at: draft.deleted_at,
        });
    }
}

/// Every leaf after its parent; live before composted at each depth.
fn topological(drafts: &HashMap<Uuid, Draft>) -> Vec<Uuid> {
    let depth = |id: Uuid| {
        let mut depth = 0usize;
        let mut current = drafts.get(&id).and_then(|d| d.leaf.parent_leaf_id);
        while let Some(parent) = current {
            depth += 1;
            if depth > drafts.len() {
                break;
            }
            current = drafts.get(&parent).and_then(|d| d.leaf.parent_leaf_id);
        }
        depth
    };
    let mut ids: Vec<(usize, bool, Uuid)> = drafts
        .values()
        .map(|d| (depth(d.leaf.id), d.deleted_at.is_some(), d.leaf.id))
        .collect();
    ids.sort();
    ids.into_iter().map(|(_, _, id)| id).collect()
}

// ---------------------------------------------------------------------------
// Pictures
// ---------------------------------------------------------------------------

fn collect_assets(out: &mut Plan, is_asset_name: &dyn Fn(&str) -> bool) {
    let mut assets = BTreeSet::new();
    let mut image_paths = 0u32;
    let picture = |value: &Option<String>, assets: &mut BTreeSet<(AssetKind, String)>| {
        if let Some(value) = value.as_deref()
            && is_asset_name(value)
        {
            assets.insert((AssetKind::Cover, value.to_string()));
        }
    };
    for planned in &out.leaves {
        picture(&planned.leaf.cover, &mut assets);
        picture(&planned.leaf.icon, &mut assets);
        images(&planned.leaf.blocks, &mut assets, &mut image_paths);
    }
    for planned in &out.books {
        picture(&planned.book.cover, &mut assets);
        picture(&planned.book.icon, &mut assets);
    }
    for planned in &out.shelves {
        picture(&planned.shelf.icon, &mut assets);
    }
    for _ in 0..image_paths {
        out.note(Normalisation::ImagePathKept);
    }
    out.assets = assets;
}

fn images(blocks: &[Block], assets: &mut BTreeSet<(AssetKind, String)>, paths: &mut u32) {
    for block in blocks {
        if let BlockContent::Image { file, .. }
        | BlockContent::Pdf { file, .. }
        | BlockContent::Video { file, .. } = &block.content
        {
            if file.contains('/') || file.is_empty() {
                *paths += 1;
            } else {
                assets.insert((AssetKind::Image, file.clone()));
            }
        }
        images(&block.children, assets, paths);
    }
}
