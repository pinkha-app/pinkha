//! Property test of the migration to a vault (PINKHA-CLOUD § 4): an
//! arbitrary classic library — shelf trees, sub-pages, the compost, books
//! with bound, tabular and dangling rows, a leaf in two books, reserved and
//! duplicate column names, titles that clash or cannot be file names —
//! migrates with **zero** mismatches and nothing skipped.
//!
//! The library is written through the classic SQLite stores, snapshotted and
//! read back as the app does; the vault is in memory.

mod vault_support;

use std::collections::HashMap;
use std::sync::Arc;

use pinkha::application::book_repository::BookRepository;
use pinkha::application::migration::migrate_library_to_vault;
use pinkha::application::repository::LeafRepository;
use pinkha::application::shelf_repository::ShelfRepository;
use pinkha::domain::book::{Book, Entry, Property, PropertyType, PropertyValue};
use pinkha::domain::leaf::{Block, BlockContent, ImageWidth, InlineStyle, InlineText, Leaf};
use pinkha::infrastructure::migration::{PictureFolders, SqliteClassicLibrary, VaultTarget};
use pinkha::infrastructure::sqlite_book_store::SqliteBookStore;
use pinkha::infrastructure::sqlite_leaf_store::SqliteLeafStore;
use pinkha::infrastructure::sqlite_shelf_store::SqliteShelfStore;
use pinkha::infrastructure::vault::dates::LocalZone;
use pinkha::infrastructure::vault::store::{MemoryFileSystem, StoreZone};
use proptest::prelude::*;
use uuid::Uuid;

// ---------------------------------------------------------------- generators

fn name() -> impl Strategy<Value = String> {
    prop::sample::select(vec![
        "Notes",
        "notes",
        "Été 2024",
        "a/b",
        "Recettes: hiver",
        "Projets",
        "📕 Lectures",
        "עברית",
        "",
        "  spaced  ",
        "Untitled",
        "x.md",
        ".hidden",
        "#tag",
        "[[link]]",
        "Projets 2",
    ])
    .prop_map(str::to_string)
}

fn text() -> impl Strategy<Value = String> {
    prop::collection::vec(
        prop::sample::select(vec![
            "mot",
            "Été",
            "📕",
            "*",
            "_",
            "[",
            "]]",
            "#",
            "|",
            "<u>",
            "---",
            " ",
            "\n",
            "x",
            "https://e.org",
            "==",
            "`",
        ]),
        0..6,
    )
    .prop_map(|parts| parts.concat())
}

fn colour() -> impl Strategy<Value = String> {
    prop::sample::select(vec!["red", "blue", "rouge", "menthe", "gray", "purple"])
        .prop_map(str::to_string)
}

fn runs() -> impl Strategy<Value = Vec<InlineText>> {
    prop::collection::vec(
        (
            text(),
            any::<[bool; 4]>(),
            prop::option::weighted(0.2, colour()),
        )
            .prop_map(|(content, [b, i, u, code], colour)| {
                let mut styles = Vec::new();
                if b {
                    styles.push(InlineStyle::Bold);
                }
                if i {
                    styles.push(InlineStyle::Italic);
                }
                if u {
                    styles.push(InlineStyle::Underline);
                }
                if code {
                    styles.push(InlineStyle::Code);
                }
                styles.extend(colour.map(InlineStyle::Color));
                InlineText { content, styles }
            }),
        0..3,
    )
}

/// A block of any kind; `Leaf` blocks point at leaf `n` of the library.
#[derive(Debug, Clone)]
enum BlockSpec {
    Text(Vec<InlineText>),
    Heading(u8, Vec<InlineText>),
    Quote(Option<String>, Vec<InlineText>),
    Todo(bool, Vec<InlineText>),
    Bullet(Vec<InlineText>, Vec<Vec<InlineText>>),
    Code(String),
    Divider,
    Image,
    LinkTo(usize),
    LeafBlock(usize),
}

fn block() -> impl Strategy<Value = BlockSpec> {
    prop_oneof![
        3 => runs().prop_map(BlockSpec::Text),
        1 => (1u8..=3, runs()).prop_map(|(l, r)| BlockSpec::Heading(l, r)),
        1 => (prop::option::of(Just("💡".to_string())), runs()).prop_map(|(i, r)| BlockSpec::Quote(i, r)),
        1 => (any::<bool>(), runs()).prop_map(|(d, r)| BlockSpec::Todo(d, r)),
        1 => (runs(), prop::collection::vec(runs(), 0..2)).prop_map(|(r, c)| BlockSpec::Bullet(r, c)),
        1 => text().prop_map(BlockSpec::Code),
        1 => Just(BlockSpec::Divider),
        1 => Just(BlockSpec::Image),
        1 => (0usize..8).prop_map(BlockSpec::LinkTo),
        1 => (0usize..8).prop_map(BlockSpec::LeafBlock),
    ]
}

#[derive(Debug, Clone)]
struct ShelfSpec {
    name: String,
    parent: Option<usize>,
    deleted: bool,
    icon: bool,
}

#[derive(Debug, Clone)]
struct LeafSpec {
    title: String,
    parent: Option<usize>,
    shelf: Option<usize>,
    deleted: bool,
    blocks: Vec<BlockSpec>,
    cover: bool,
    published: u8,
    pinned: bool,
    day: u32,
}

#[derive(Debug, Clone)]
enum RowSpec {
    Bound(usize),
    Tabular,
    Dangling,
}

#[derive(Debug, Clone)]
struct BookSpec {
    title: String,
    columns: Vec<(String, u8)>,
    rows: Vec<(RowSpec, bool, Vec<u8>)>,
    deleted: bool,
}

#[derive(Debug, Clone)]
struct LibrarySpec {
    shelves: Vec<ShelfSpec>,
    leaves: Vec<LeafSpec>,
    books: Vec<BookSpec>,
}

fn library() -> impl Strategy<Value = LibrarySpec> {
    let shelves = prop::collection::vec(
        (
            name(),
            prop::option::of(0usize..4),
            prop::bool::weighted(0.2),
            any::<bool>(),
        )
            .prop_map(|(name, parent, deleted, icon)| ShelfSpec {
                name,
                parent,
                deleted,
                icon,
            }),
        0..4,
    );
    let leaves = prop::collection::vec(
        (
            name(),
            prop::option::weighted(0.4, 0usize..8),
            prop::option::weighted(0.4, 0usize..4),
            prop::bool::weighted(0.2),
            prop::collection::vec(block(), 0..5),
            prop::bool::weighted(0.2),
            0u8..3,
            prop::bool::weighted(0.2),
            1u32..28,
        )
            .prop_map(
                |(title, parent, shelf, deleted, blocks, cover, published, pinned, day)| LeafSpec {
                    title,
                    parent,
                    shelf,
                    deleted,
                    blocks,
                    cover,
                    published,
                    pinned,
                    day,
                },
            ),
        1..8,
    );
    let column = (
        prop::sample::select(vec![
            "Status", "status", "created", "Pages", "Lu le", "Genres", "Lien", "pinkha_x", "Note",
        ])
        .prop_map(str::to_string),
        0u8..7,
    );
    let row = (
        prop_oneof![
            4 => (0usize..8).prop_map(RowSpec::Bound),
            1 => Just(RowSpec::Tabular),
            1 => Just(RowSpec::Dangling),
        ],
        prop::bool::weighted(0.15),
        prop::collection::vec(0u8..4, 6),
    );
    let books = prop::collection::vec(
        (
            name(),
            prop::collection::vec(column, 0..4),
            prop::collection::vec(row, 0..4),
            prop::bool::weighted(0.15),
        )
            .prop_map(|(title, columns, rows, deleted)| BookSpec {
                title,
                columns,
                rows,
                deleted,
            }),
        0..3,
    );
    (shelves, leaves, books).prop_map(|(shelves, leaves, books)| LibrarySpec {
        shelves,
        leaves,
        books,
    })
}

// ------------------------------------------------------------------ building

fn plain(text: &str) -> Vec<InlineText> {
    if text.is_empty() {
        return vec![];
    }
    vec![InlineText {
        content: text.to_string(),
        styles: vec![],
    }]
}

const COVER: &str = "d00dfeed-0000-4000-8000-000000000001.jpg";
const IMAGE: &str = "d00dfeed-0000-4000-8000-000000000002.png";

fn column_type(kind: u8) -> PropertyType {
    match kind {
        0 => PropertyType::Text,
        1 => PropertyType::Number,
        2 => PropertyType::Selection(vec!["A".into(), "B".into()]),
        3 => PropertyType::SelectionMultiple(vec!["A".into(), "B".into()]),
        4 => PropertyType::Date,
        5 => PropertyType::Checkbox,
        _ => PropertyType::Url,
    }
}

fn value(type_: &PropertyType, pick: u8) -> Option<PropertyValue> {
    if pick == 0 {
        return None;
    }
    Some(match type_ {
        PropertyType::Text => {
            PropertyValue::Text(["", "un", "12", "a: b"][pick as usize % 4].into())
        }
        PropertyType::Number => PropertyValue::Number(f64::from(pick) * 1.5),
        PropertyType::Selection(_) => {
            PropertyValue::Selection(Some(["A", "B", "C"][pick as usize % 3].into()))
        }
        PropertyType::SelectionMultiple(_) => PropertyValue::SelectionMultiple(vec!["A".into()]),
        PropertyType::Date => PropertyValue::Date(
            ["2024-11-02", "2024-11-02T10:00:00Z", ""][pick as usize % 3].into(),
        ),
        PropertyType::Checkbox => PropertyValue::Checkbox(pick.is_multiple_of(2)),
        _ => PropertyValue::Url("https://example.org/x".into()),
    })
}

fn blocks(specs: &[BlockSpec], leaf_ids: &[Uuid]) -> Vec<Block> {
    let id_of = |n: usize| leaf_ids[n % leaf_ids.len()];
    specs
        .iter()
        .map(|spec| match spec {
            BlockSpec::Text(r) => Block::new(BlockContent::Text(r.clone())),
            BlockSpec::Heading(level, r) => Block::new(BlockContent::Heading {
                level: *level,
                text: r.clone(),
            }),
            BlockSpec::Quote(icon, r) => Block::new(BlockContent::Quote {
                icon: icon.clone(),
                text: r.clone(),
            }),
            BlockSpec::Todo(done, r) => Block::new(BlockContent::Todo {
                text: r.clone(),
                done: *done,
            }),
            BlockSpec::Bullet(r, children) => {
                let mut block = Block::new(BlockContent::BulletedListItem(r.clone()));
                block.children = children
                    .iter()
                    .map(|c| Block::new(BlockContent::BulletedListItem(c.clone())))
                    .collect();
                block
            }
            BlockSpec::Code(text) => Block::new(BlockContent::Code {
                language: "txt".into(),
                text: text.clone(),
            }),
            BlockSpec::Divider => Block::new(BlockContent::Divider),
            BlockSpec::Image => Block::new(BlockContent::Image {
                file: IMAGE.into(),
                caption: plain("caption"),
                width: ImageWidth::Pixels(550),
            }),
            BlockSpec::LinkTo(n) => Block::new(BlockContent::Text(vec![InlineText {
                content: "see".into(),
                styles: vec![InlineStyle::Link(format!("pinkha://leaf/{}", id_of(*n)))],
            }])),
            BlockSpec::LeafBlock(n) => Block::new(BlockContent::Leaf { id: id_of(*n) }),
        })
        .collect()
}

/// Writes the library through the classic stores, as the app would.
fn write(spec: &LibrarySpec, db: &str) {
    let leaves = SqliteLeafStore::new(db).expect("leaves");
    let books = SqliteBookStore::new(db).expect("books");
    let shelves = SqliteShelfStore::new(db).expect("shelves");

    let mut shelf_ids = Vec::new();
    for shelf in &spec.shelves {
        let parent = shelf.parent.and_then(|p| shelf_ids.get(p).copied());
        let created = shelves.create(&shelf.name, parent).expect("shelf");
        if shelf.icon {
            shelves.update_icon(created.id, Some("🍞")).expect("icon");
        }
        shelf_ids.push(created.id);
    }

    let leaf_ids: Vec<Uuid> = (0..spec.leaves.len())
        .map(|i| Uuid::from_u128(0xA000 + i as u128))
        .collect();
    for (i, s) in spec.leaves.iter().enumerate() {
        let mut leaf = Leaf::new(plain(&s.title));
        leaf.id = leaf_ids[i];
        leaf.created_at = Some(format!("2024-03-{:02}T10:00:00Z", s.day));
        leaf.parent_leaf_id = s
            .parent
            .filter(|p| *p != i)
            .map(|p| leaf_ids[p % leaf_ids.len()]);
        leaf.shelf_id = s.shelf.and_then(|n| shelf_ids.get(n).copied());
        leaf.blocks = blocks(&s.blocks, &leaf_ids);
        leaf.cover = s.cover.then(|| COVER.to_string());
        leaf.published_at = match s.published {
            0 => String::new(),
            1 => "2020-05-05".to_string(),
            _ => "2021-06-06T06:06:06Z".to_string(),
        };
        leaf.pinned_at = s.pinned.then(|| "2024-06-01T18:00:00Z".to_string());
        leaves.save(&leaf).expect("leaf");
    }

    for (b, s) in spec.books.iter().enumerate() {
        let title_column = Property::new("Name", PropertyType::Title);
        let mut properties = vec![title_column.clone()];
        for (name, kind) in &s.columns {
            properties.push(Property::new(name, column_type(*kind)));
        }
        let mut book = Book::new(plain(&s.title), properties.clone());
        book.id = Uuid::from_u128(0xB000 + b as u128);
        book.created_at = Some(format!("2023-0{}-01T00:00:00Z", b + 1));
        for (r, (row, deleted, picks)) in s.rows.iter().enumerate() {
            let mut values = HashMap::new();
            values.insert(
                title_column.id,
                PropertyValue::Title(plain(&format!("Row {r}"))),
            );
            for (property, pick) in properties.iter().skip(1).zip(picks) {
                if let Some(v) = value(&property.type_, *pick) {
                    values.insert(property.id, v);
                }
            }
            let mut entry = match row {
                RowSpec::Bound(n) => Entry::with_leaf(values, leaf_ids[n % leaf_ids.len()]),
                RowSpec::Tabular => Entry::new(values),
                RowSpec::Dangling => Entry::with_leaf(values, Uuid::from_u128(0xDEAD + r as u128)),
            };
            entry.id = Uuid::from_u128(0xC000 + (b * 16 + r) as u128);
            entry.created_at = format!("2023-0{}-0{}T00:00:00Z", b + 1, r + 1);
            entry.published_at = entry.created_at.clone();
            entry.deleted_at = deleted.then(|| "2025-01-01T00:00:00Z".to_string());
            book.entries.push(entry);
        }
        books.save(&book).expect("book");
        if s.deleted {
            books.delete(book.id).expect("discard book");
        }
    }

    for (i, s) in spec.leaves.iter().enumerate() {
        if s.deleted {
            leaves.delete(leaf_ids[i]).expect("discard leaf");
        }
    }
    for (i, s) in spec.shelves.iter().enumerate() {
        if s.deleted {
            // Already gone with a discarded parent is fine.
            let _ = shelves.delete(shelf_ids[i]);
        }
    }
}

proptest! {
    #![proptest_config(vault_support::proptest_ci::config(24))]

    #[test]
    fn arbitrary_libraries_migrate_with_zero_mismatches(spec in library()) {
        let dir = std::env::temp_dir().join(format!("pinkha-migration-prop-{}", Uuid::new_v4()));
        std::fs::create_dir_all(dir.join("Covers")).expect("covers");
        std::fs::create_dir_all(dir.join("Images")).expect("images");
        std::fs::write(dir.join("Covers").join(COVER), [1, 2, 3]).expect("cover");
        std::fs::write(dir.join("Images").join(IMAGE), [4, 5, 6]).expect("image");
        let db = dir.join("pinkha.db").to_string_lossy().into_owned();
        write(&spec, &db);

        let store = SqliteLeafStore::new(&db).expect("store");
        let classic = SqliteClassicLibrary::new(&store, dir.join("Snapshots"));
        let pictures = PictureFolders {
            covers: dir.join("Covers"),
            images: dir.join("Images"),
        };
        let fs = Arc::new(MemoryFileSystem::new());
        let target = VaultTarget::new(
            fs.clone(),
            ":memory:",
            None,
            Box::new(|| Box::new(LocalZone) as Box<dyn StoreZone>),
        );
        let outcome = migrate_library_to_vault(&classic, &pictures, &target, &|_| {});
        let _ = std::fs::remove_dir_all(&dir);
        let report = outcome.expect("migration runs");
        if !report.is_clean() { for (p, t) in fs.files() { eprintln!("=== {p}\n{t}"); } }
        prop_assert!(report.is_clean(), "{}", report.render_text(true));
    }
}
