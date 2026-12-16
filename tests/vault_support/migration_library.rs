//! A classic library made to exercise the migration to a vault: every block
//! kind, every property type, nesting (blocks, sub-pages, shelves), the
//! compost (a leaf, a book, a shelf), covers, images and a verse — written
//! into a SQLite file through the classic stores, as the app writes it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use pinkha::application::book_repository::BookRepository;
use pinkha::application::repository::LeafRepository;
use pinkha::application::shelf_repository::ShelfRepository;
use pinkha::domain::book::{
    Aggregate, Book, Entry, Filter, FilterCondition, Order, Property, PropertyType, PropertyValue,
    Sort, View, ViewType,
};
use pinkha::domain::leaf::{Block, BlockContent, ImageWidth, InlineStyle, InlineText, Leaf};
use pinkha::domain::verse::{PassageRun, PassageVerse, RunTone, VersePassage};
use pinkha::infrastructure::sqlite_book_store::SqliteBookStore;
use pinkha::infrastructure::sqlite_leaf_store::SqliteLeafStore;
use pinkha::infrastructure::sqlite_shelf_store::SqliteShelfStore;
use uuid::Uuid;

pub const COVER: &str = "c0ffee00-0000-4000-8000-000000000001.jpg";
pub const IMAGE: &str = "c0ffee00-0000-4000-8000-000000000002.png";

/// Where a synthetic library lives: its database and its picture folders.
pub struct SyntheticLibrary {
    pub dir: PathBuf,
    pub db: PathBuf,
    pub covers: PathBuf,
    pub images: PathBuf,
    pub leaf_ids: Vec<Uuid>,
    pub book_ids: Vec<Uuid>,
    pub shelf_ids: Vec<Uuid>,
}

impl Drop for SyntheticLibrary {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

pub fn runs(text: &str) -> Vec<InlineText> {
    vec![InlineText {
        content: text.to_string(),
        styles: vec![],
    }]
}

fn styled(text: &str, styles: Vec<InlineStyle>) -> InlineText {
    InlineText {
        content: text.to_string(),
        styles,
    }
}

fn leaf(title: &str, created: &str) -> Leaf {
    let mut leaf = Leaf::new(runs(title));
    leaf.created_at = Some(created.to_string());
    leaf
}

pub fn passage() -> VersePassage {
    VersePassage {
        book_title: "Bereshit".into(),
        book_french: Some("Genèse".into()),
        unit_number: 1,
        verses: vec![PassageVerse {
            n: 1,
            runs: vec![
                PassageRun::Text {
                    text: "Au commencement, ".into(),
                    italic: false,
                    strong: false,
                    tone: RunTone::Plain,
                },
                PassageRun::Hebrew {
                    transliteration: Some("bereshit".into()),
                    hebrew: "בְּרֵאשִׁית".into(),
                },
                PassageRun::LineBreak,
                PassageRun::Text {
                    text: "ʾElohim".into(),
                    italic: true,
                    strong: false,
                    tone: RunTone::Term,
                },
            ],
        }],
        fingerprint: "sha256:abc".into(),
    }
}

/// Every block kind, with children, styles and colours (French names among
/// them, as old leaves have).
fn every_block(sub: Uuid, linked: Uuid, book: Uuid) -> Vec<Block> {
    let mut quote = Block::new(BlockContent::Quote {
        icon: Some("💡".into()),
        text: vec![
            styled("Bold ", vec![InlineStyle::Bold]),
            styled("italic", vec![InlineStyle::Italic]),
            styled(" under", vec![InlineStyle::Underline]),
            styled(" struck", vec![InlineStyle::Strikethrough]),
            styled(" rouge", vec![InlineStyle::Color("rouge".into())]),
        ],
    });
    quote
        .children
        .push(Block::new(BlockContent::Text(runs("Inside the callout"))));
    let mut bullet = Block::new(BlockContent::BulletedListItem(runs("Parent item")));
    let mut child = Block::new(BlockContent::BulletedListItem(runs("Child item")));
    child
        .children
        .push(Block::new(BlockContent::NumberedListItem(runs(
            "Grandchild",
        ))));
    bullet.children.push(child);
    let mut coloured = Block::new(BlockContent::Text(vec![
        styled("See ", vec![]),
        styled(
            "the linked leaf",
            vec![InlineStyle::Link(format!("pinkha://leaf/{linked}"))],
        ),
        styled(" and ", vec![]),
        styled(
            "a site",
            vec![InlineStyle::Link("https://example.org/a?b=1".into())],
        ),
    ]));
    coloured.color = Some("bleu".into());
    coloured.background_color = Some("yellow".into());
    let mut rtl = Block::new(BlockContent::Text(runs("שלום עולם")));
    rtl.text_direction = Some("rtl".into());
    vec![
        Block::new(BlockContent::Heading {
            level: 1,
            text: runs("Heading one"),
        }),
        Block::new(BlockContent::Heading {
            level: 2,
            text: runs("Heading two"),
        }),
        Block::new(BlockContent::Heading {
            level: 3,
            text: runs("Heading three"),
        }),
        Block::new(BlockContent::Text(runs("A plain paragraph # not a title."))),
        coloured,
        rtl,
        quote,
        Block::new(BlockContent::Quote {
            icon: None,
            text: runs("A plain quote"),
        }),
        Block::new(BlockContent::Divider),
        Block::new(BlockContent::Todo {
            text: runs("Done"),
            done: true,
        }),
        Block::new(BlockContent::Todo {
            text: runs("To do"),
            done: false,
        }),
        Block::new(BlockContent::Breadcrumb),
        bullet,
        Block::new(BlockContent::NumberedListItem(runs("First"))),
        Block::new(BlockContent::NumberedListItem(runs("Second"))),
        Block::new(BlockContent::Code {
            language: "rust".into(),
            text: "fn main() {\n    println!(\"```\");\n}".into(),
        }),
        Block::new(BlockContent::Leaf { id: sub }),
        Block::new(BlockContent::Book { id: book }),
        Block::new(BlockContent::Embed {
            url: "https://example.org/article".into(),
        }),
        Block::new(BlockContent::Embed {
            url: format!("pinkha://leaf/{linked}"),
        }),
        Block::new(BlockContent::Image {
            file: IMAGE.into(),
            caption: runs("A caption"),
            width: ImageWidth::Small,
        }),
        Block::new(BlockContent::Verse {
            reference: "bereshit/bereshit-1?v=1".into(),
            passage: Some(passage()),
        }),
        Block::new(BlockContent::Raw {
            markdown: "| a | b |\n|---|---|\n| 1 | 2 |".into(),
        }),
    ]
}

/// Writes the library into a fresh SQLite file under the temp folder.
pub fn build() -> SyntheticLibrary {
    let dir = std::env::temp_dir().join(format!("pinkha-migration-{}", Uuid::new_v4()));
    let covers = dir.join("Covers");
    let images = dir.join("Images");
    std::fs::create_dir_all(&covers).expect("covers");
    std::fs::create_dir_all(&images).expect("images");
    std::fs::write(covers.join(COVER), [0xFF, 0xD8, 0xFF, 0xE0]).expect("cover");
    std::fs::write(images.join(IMAGE), [0x89, b'P', b'N', b'G']).expect("image");
    let db = dir.join("pinkha.db");
    write(&db);
    let (leaf_ids, book_ids, shelf_ids) = ids(&db);
    SyntheticLibrary {
        dir,
        db,
        covers,
        images,
        leaf_ids,
        book_ids,
        shelf_ids,
    }
}

fn ids(db: &Path) -> (Vec<Uuid>, Vec<Uuid>, Vec<Uuid>) {
    let path = db.to_string_lossy();
    let leaves = SqliteLeafStore::new(&path).expect("leaves");
    let books = SqliteBookStore::new(&path).expect("books");
    let shelves = SqliteShelfStore::new(&path).expect("shelves");
    let mut leaf_ids: Vec<Uuid> = leaves.list().expect("list").iter().map(|m| m.id).collect();
    leaf_ids.extend(leaves.list_deleted().expect("deleted").iter().map(|m| m.id));
    let mut book_ids: Vec<Uuid> = books
        .list_meta()
        .expect("books")
        .iter()
        .map(|m| m.id)
        .collect();
    book_ids.extend(books.list_deleted().expect("deleted").iter().map(|m| m.id));
    let mut shelf_ids: Vec<Uuid> = shelves
        .list()
        .expect("shelves")
        .iter()
        .map(|m| m.id)
        .collect();
    shelf_ids.extend(
        shelves
            .list_deleted()
            .expect("deleted")
            .iter()
            .map(|m| m.id),
    );
    (leaf_ids, book_ids, shelf_ids)
}

fn write(db: &Path) {
    let path = db.to_string_lossy();
    let leaves = SqliteLeafStore::new(&path).expect("leaves");
    let books = SqliteBookStore::new(&path).expect("books");
    let shelves = SqliteShelfStore::new(&path).expect("shelves");

    // Shelves: a tree, an icon, an order, one discarded.
    let kitchen = shelves.create("Kitchen", None).expect("shelf");
    let breads = shelves
        .create("Breads: hiver", Some(kitchen.id))
        .expect("shelf");
    shelves.update_icon(kitchen.id, Some("🍞")).expect("icon");
    shelves
        .set_manual_order(&[breads.id, kitchen.id])
        .expect("order");
    let old = shelves.create("Old shelf", None).expect("shelf");

    // The book first (leaves link to it).
    let authors_title = Property::new("Name", PropertyType::Title);
    let born = Property::new("Born", PropertyType::Date);
    let mut authors = Book::new(runs("Authors"), vec![authors_title.clone(), born.clone()]);
    authors.created_at = Some("2023-01-01T09:00:00Z".into());
    let herbert = leaf("Frank Herbert", "2023-01-02T09:00:00Z");
    let mut herbert_values = HashMap::new();
    herbert_values.insert(
        authors_title.id,
        PropertyValue::Title(runs("Frank Herbert")),
    );
    herbert_values.insert(born.id, PropertyValue::Date("1920-10-08".into()));
    let mut herbert_row = Entry::with_leaf(herbert_values, herbert.id);
    herbert_row.created_at = "2023-01-02T09:00:00Z".into();
    herbert_row.published_at = herbert_row.created_at.clone();
    authors.entries = vec![herbert_row];

    let title = Property::new("Title", PropertyType::Title);
    let summary = Property::new("Summary", PropertyType::Text);
    let pages = Property::new("Pages", PropertyType::Number);
    let status = Property::new(
        "Status",
        PropertyType::Selection(vec!["To read".into(), "Read".into()]),
    );
    let genres = Property::new(
        "Genres",
        PropertyType::SelectionMultiple(vec!["SF".into(), "Essai".into()]),
    );
    let read_on = Property::new("Read on", PropertyType::Date);
    let lent = Property::new("Lent", PropertyType::Checkbox);
    let link = Property::new("Link", PropertyType::Url);
    let author = Property::new(
        "Author",
        PropertyType::Relation {
            book_id: authors.id,
        },
    );
    let count = Property::new(
        "Author count",
        PropertyType::Rollup {
            relation_prop_id: author.id,
            target_prop_id: authors_title.id,
            aggregate: Aggregate::Count,
        },
    );
    let reserved = Property::new("created", PropertyType::Text);
    let page_link = Property::new("__pinkha_page__", PropertyType::Text);
    let mut reading = Book::new(
        runs("Reading"),
        vec![
            title.clone(),
            summary.clone(),
            pages.clone(),
            status.clone(),
            genres.clone(),
            read_on.clone(),
            lent.clone(),
            link.clone(),
            author.clone(),
            count.clone(),
            reserved.clone(),
            page_link.clone(),
        ],
    );
    reading.created_at = Some("2023-02-01T10:00:00Z".into());
    reading.icon = Some("📚".into());
    reading.cover = Some("cover.aurora".into());
    reading.description = runs("Books I read");
    reading.published_at_source = Some(read_on.id);
    let mut kanban = View::new(
        "By status",
        ViewType::Kanban {
            group_by: status.id,
        },
    );
    kanban.filters = vec![Filter {
        property_id: lent.id,
        condition: FilterCondition::Equal(PropertyValue::Checkbox(false)),
    }];
    kanban.sorts = vec![Sort::by_property(pages.id, Order::Descending)];
    reading.views.push(kanban);
    reading.views.push(View::new(
        "Calendar",
        ViewType::Calendar {
            property_id: read_on.id,
        },
    ));

    let dune = leaf("Dune", "2023-03-01T08:00:00Z");
    let mut values = HashMap::new();
    values.insert(title.id, PropertyValue::Title(runs("Dune")));
    values.insert(summary.id, PropertyValue::Text("Sand, and \"12\"".into()));
    values.insert(pages.id, PropertyValue::Number(412.0));
    values.insert(status.id, PropertyValue::Selection(Some("Read".into())));
    values.insert(
        genres.id,
        PropertyValue::SelectionMultiple(vec!["SF".into(), "Essai".into()]),
    );
    values.insert(read_on.id, PropertyValue::Date("2024-11-02".into()));
    values.insert(lent.id, PropertyValue::Checkbox(false));
    values.insert(
        link.id,
        PropertyValue::Url("https://example.org/dune".into()),
    );
    values.insert(author.id, PropertyValue::Relation(vec![herbert.id]));
    values.insert(reserved.id, PropertyValue::Text("a value".into()));
    values.insert(page_link.id, PropertyValue::Text(dune.id.to_string()));
    let mut dune_row = Entry::with_leaf(values, dune.id);
    dune_row.created_at = "2023-03-01T08:00:00Z".into();
    dune_row.published_at = "2024-11-02".into();
    let mut tabular_values = HashMap::new();
    tabular_values.insert(title.id, PropertyValue::Title(runs("A row without a page")));
    tabular_values.insert(pages.id, PropertyValue::Number(10.0));
    tabular_values.insert(lent.id, PropertyValue::Checkbox(true));
    let mut tabular = Entry::new(tabular_values);
    tabular.created_at = "2023-04-01T08:00:00Z".into();
    tabular.published_at = tabular.created_at.clone();
    reading.entries = vec![dune_row, tabular];

    // Leaves: a page with every block, sub-pages two deep, a shelved leaf,
    // a leaf with a cover, pinned and ordered.
    let mut page = leaf("Every block: a/b", "2024-01-15T12:30:45.123456+00:00");
    let mut sub = leaf("Sub page", "2024-01-16T08:00:00Z");
    let mut subsub = leaf("Sub sub page", "2024-01-17T08:00:00Z");
    let mut shelved = leaf("Sourdough", "2024-02-01T07:00:00Z");
    page.blocks = every_block(sub.id, shelved.id, reading.id);
    page.cover = Some(COVER.into());
    page.icon = Some("📕".into());
    page.theme = Some("tranquille".into());
    page.accent_color = Some("purple".into());
    page.text_direction = Some(String::new());
    page.published_at = "2024-01-01T00:00:00Z".into();
    page.pinned_at = Some("2024-06-01T18:00:00Z".into());
    page.manual_order = Some(3);
    page.locked = true;
    page.notion_id = Some("1a2b3c".into());
    sub.parent_leaf_id = Some(page.id);
    sub.blocks = vec![
        Block::new(BlockContent::Text(runs("Inside the sub page"))),
        Block::new(BlockContent::Leaf { id: subsub.id }),
    ];
    subsub.parent_leaf_id = Some(sub.id);
    subsub.blocks = vec![Block::new(BlockContent::Text(runs("Deepest")))];
    shelved.shelf_id = Some(breads.id);
    shelved.blocks = vec![Block::new(BlockContent::Text(runs("Flour and water")))];
    let same_title = {
        let mut l = leaf("Sourdough", "2024-02-02T07:00:00Z");
        l.shelf_id = Some(breads.id);
        l
    };
    let in_old_shelf = {
        let mut l = leaf("Left in an old shelf", "2024-02-03T07:00:00Z");
        l.shelf_id = Some(old.id);
        l
    };
    let discarded = leaf("Discarded", "2024-03-01T07:00:00Z");

    for l in [
        &page,
        &sub,
        &subsub,
        &shelved,
        &same_title,
        &in_old_shelf,
        &discarded,
        &dune,
        &herbert,
    ] {
        leaves.save(l).expect("save leaf");
    }
    books.save(&authors).expect("authors");
    books.save(&reading).expect("reading");

    // A discarded book with a row.
    let mut gone_book = Book::new(
        runs("Gone book"),
        vec![Property::new("Name", PropertyType::Title)],
    );
    gone_book.created_at = Some("2022-01-01T00:00:00Z".into());
    let gone_row = leaf("Row of a gone book", "2022-01-02T00:00:00Z");
    leaves.save(&gone_row).expect("gone row");
    let mut entry = Entry::with_leaf(HashMap::new(), gone_row.id);
    entry.created_at = "2022-01-02T00:00:00Z".into();
    entry.published_at = entry.created_at.clone();
    gone_book.entries = vec![entry];
    books.save(&gone_book).expect("gone book");
    books.delete(gone_book.id).expect("discard book");

    leaves.delete(discarded.id).expect("discard leaf");
    shelves.delete(old.id).expect("discard shelf");
}
