//! A made-up library for the App Store screenshots.
//!
//! The screenshots must never show the author's own notes, and an empty
//! library sells nothing. This seeds a small, invented library — shelves,
//! leaves with covers and icons, a book — through the same use cases the
//! app uses, so what the screenshots show is what the app really renders.
//!
//! Only ever called on an ephemeral database (`--store-screenshots`).

use std::collections::HashMap;

use crate::application::{book_use_cases, use_cases};
use crate::domain::book::{Property, PropertyType, PropertyValue};
use crate::domain::leaf::{BlockContent, InlineStyle, InlineText};

use super::types::DemoLibraryFfi;
use super::validation::parse_uuid;
use super::{PinkhaApi, PinkhaError};

/// One plain run of text.
fn plain(s: &str) -> Vec<InlineText> {
    vec![InlineText {
        content: s.to_string(),
        styles: vec![],
    }]
}

/// Plain text, then a bold run, then plain text again.
fn with_bold(before: &str, bold: &str, after: &str) -> Vec<InlineText> {
    vec![
        InlineText {
            content: before.to_string(),
            styles: vec![],
        },
        InlineText {
            content: bold.to_string(),
            styles: vec![InlineStyle::Bold],
        },
        InlineText {
            content: after.to_string(),
            styles: vec![],
        },
    ]
}

fn heading(level: u8, s: &str) -> BlockContent {
    BlockContent::Heading {
        text: plain(s),
        level,
    }
}

fn todo(s: &str, done: bool) -> BlockContent {
    BlockContent::Todo {
        text: plain(s),
        done,
    }
}

fn callout(icon: &str, s: &str) -> BlockContent {
    BlockContent::Quote {
        icon: Some(icon.to_string()),
        text: plain(s),
    }
}

/// A leaf of the demo library, described as data.
struct DemoLeaf {
    title: &'static str,
    icon: &'static str,
    cover: Option<&'static str>,
    pinned: bool,
    blocks: fn() -> Vec<BlockContent>,
}

fn trip_blocks() -> Vec<BlockContent> {
    vec![
        callout("🧭", "Five days, no car, one rule: walk everywhere we can."),
        heading(2, "Before leaving"),
        todo("Book the flat in Alfama", true),
        todo("Tram 28 tickets", true),
        todo("Ask Inês for her bakery list", false),
        heading(2, "Day one"),
        BlockContent::Text(with_bold(
            "Land around noon, drop the bags, then ",
            "Miradouro da Graça",
            " for the first view of the river.",
        )),
        BlockContent::BulletedListItem(plain("Pastéis at the corner café")),
        BlockContent::BulletedListItem(plain("Sunset from the castle walls")),
        BlockContent::BulletedListItem(plain("Dinner somewhere with fado")),
    ]
}

fn morning_blocks() -> Vec<BlockContent> {
    vec![
        BlockContent::Text(plain(
            "Woke before the alarm. The light on the kitchen wall was the colour of apricots.",
        )),
        heading(3, "Three things I'm grateful for"),
        BlockContent::NumberedListItem(plain("A slow coffee")),
        BlockContent::NumberedListItem(plain("The letter from Marie")),
        BlockContent::NumberedListItem(plain("Finishing the chapter last night")),
    ]
}

fn garden_blocks() -> Vec<BlockContent> {
    vec![
        heading(2, "Spring"),
        todo("Turn the compost", true),
        todo("Sow tomatoes indoors", false),
        todo("Fix the rain barrel", false),
        callout(
            "🌱",
            "Basil goes next to the tomatoes — they like each other.",
        ),
    ]
}

fn ideas_blocks() -> Vec<BlockContent> {
    vec![
        BlockContent::BulletedListItem(plain("A zine about the city's staircases")),
        BlockContent::BulletedListItem(plain("Teach Léa to bind a notebook")),
        BlockContent::BulletedListItem(plain("Map every bench with a view")),
    ]
}

fn tart_blocks() -> Vec<BlockContent> {
    vec![
        heading(3, "Ingredients"),
        BlockContent::BulletedListItem(plain("3 lemons, zest and juice")),
        BlockContent::BulletedListItem(plain("150 g sugar · 3 eggs · 100 g butter")),
        heading(3, "Method"),
        BlockContent::NumberedListItem(plain("Blind-bake the crust, 15 minutes")),
        BlockContent::NumberedListItem(plain("Whisk the curd over low heat until thick")),
        BlockContent::NumberedListItem(plain("Pour, chill for two hours")),
    ]
}

fn walk_blocks() -> Vec<BlockContent> {
    vec![BlockContent::Text(plain(
        "The booksellers were opening their green boxes one by one along the quay.",
    ))]
}

/// The showcase leaf comes first: it is the one the screenshots open.
const LEAVES: &[(&str, DemoLeaf)] = &[
    (
        "Travel",
        DemoLeaf {
            title: "Five days in Lisbon",
            icon: "✈️",
            // Clay, not Ocean: the screenshot sits under the App Store header,
            // and a blue cover broke its cream-and-clay balance (2026-12-09).
            cover: Some("cover.clay"),
            pinned: true,
            blocks: trip_blocks,
        },
    ),
    (
        "Journal",
        DemoLeaf {
            title: "Morning pages",
            icon: "☀️",
            cover: Some("cover.sunset"),
            pinned: true,
            blocks: morning_blocks,
        },
    ),
    (
        "Journal",
        DemoLeaf {
            title: "A walk along the Seine",
            icon: "🌿",
            cover: Some("cover.forest"),
            pinned: false,
            blocks: walk_blocks,
        },
    ),
    (
        "Home",
        DemoLeaf {
            title: "Garden plan",
            icon: "🌱",
            cover: Some("cover.aurora"),
            pinned: false,
            blocks: garden_blocks,
        },
    ),
    (
        "",
        DemoLeaf {
            title: "Lemon tart",
            icon: "🍋",
            cover: None,
            pinned: false,
            blocks: tart_blocks,
        },
    ),
    (
        "",
        DemoLeaf {
            title: "Ideas",
            icon: "💡",
            cover: None,
            pinned: false,
            blocks: ideas_blocks,
        },
    ),
];

const SHELVES: &[(&str, &str)] = &[("Journal", "📓"), ("Travel", "🧳"), ("Home", "🏡")];

/// The reading list: title, author, status.
const READING: &[(&str, &str, &str)] = &[
    ("Piranesi", "Susanna Clarke", "Reading"),
    ("The Overstory", "Richard Powers", "Finished"),
    ("A Wizard of Earthsea", "Ursula K. Le Guin", "Finished"),
    ("The Left Hand of Darkness", "Ursula K. Le Guin", "To read"),
];

const STATUSES: [&str; 3] = ["To read", "Reading", "Finished"];

impl PinkhaApi {
    /// Fills the library with invented content for the App Store
    /// screenshots, and says which leaf and book to show.
    ///
    /// Refuses a library that already holds anything: seeding is for an
    /// ephemeral, empty database, never for the author's own.
    pub fn seed_demo_library(&self) -> Result<DemoLibraryFfi, PinkhaError> {
        let census = self.library_census()?;
        if census.live_leaves + census.live_books + census.live_shelves > 0 {
            return Err(PinkhaError::InvalidOperation {
                detail: "the demo library only seeds an empty library".to_string(),
            });
        }

        let mut shelf_ids = Vec::with_capacity(SHELVES.len());
        for (name, icon) in SHELVES {
            let shelf = self.create_shelf((*name).to_string(), None)?;
            self.update_shelf_icon(shelf.id.clone(), Some((*icon).to_string()))?;
            shelf_ids.push((*name, shelf.id));
        }

        let mut showcase_leaf_id = String::new();
        for (shelf_name, leaf) in LEAVES {
            let id = self.create_leaf(leaf.title.to_string())?;
            self.update_leaf_icon(id.clone(), Some(leaf.icon.to_string()))?;
            if let Some(cover) = leaf.cover {
                self.update_leaf_cover(id.clone(), Some(cover.to_string()))?;
            }
            let uuid = parse_uuid(&id)?;
            for content in (leaf.blocks)() {
                use_cases::add_block(&self.uow(), uuid, content).map_err(PinkhaError::from)?;
            }
            if leaf.pinned {
                self.set_leaf_pinned(id.clone(), true)?;
            }
            if let Some((_, shelf_id)) = shelf_ids.iter().find(|(n, _)| n == shelf_name) {
                self.move_leaf_to_shelf(id.clone(), Some(shelf_id.clone()))?;
            }
            if showcase_leaf_id.is_empty() {
                showcase_leaf_id = id;
            }
        }

        // Real columns, so the rows show a title, an author and a status
        // rather than "Untitled" (the FFI `create_book` makes no columns).
        let title = Property::new("Title", PropertyType::Title);
        let author = Property::new("Author", PropertyType::Text);
        let status = Property::new(
            "Status",
            PropertyType::Selection(STATUSES.iter().map(|s| (*s).to_string()).collect()),
        );
        let (author_id, status_id) = (author.id, status.id);
        let book = book_use_cases::create_book(
            &self.uow(),
            plain("Reading list"),
            vec![title, author, status],
        )
        .map_err(PinkhaError::from)?;
        let book_id = book.id.to_string();
        self.update_book_icon(book_id.clone(), Some("📚".to_string()))?;
        for (name, by, state) in READING {
            let values = HashMap::from([
                (author_id, PropertyValue::Text((*by).to_string())),
                (
                    status_id,
                    PropertyValue::Selection(Some((*state).to_string())),
                ),
            ]);
            use_cases::create_leaf_in_book(&self.uow(), book.id, name, values)
                .map_err(PinkhaError::from)?;
        }

        Ok(DemoLibraryFfi {
            showcase_leaf_id,
            showcase_book_id: book_id,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_demo_leaf_has_content_and_a_known_shelf() {
        for (shelf, leaf) in LEAVES {
            assert!(!(leaf.blocks)().is_empty(), "{} has no blocks", leaf.title);
            assert!(
                shelf.is_empty() || SHELVES.iter().any(|(n, _)| n == shelf),
                "{} names an unknown shelf {shelf}",
                leaf.title
            );
        }
    }

    #[test]
    fn the_showcase_leaf_has_a_cover() {
        let (_, first) = &LEAVES[0];
        assert!(first.cover.is_some());
    }

    /// The showcase leaf is the second App Store screenshot, right under the
    /// cream-and-clay header: its cover must stay in clay.
    #[test]
    fn the_showcase_leaf_wears_the_clay_cover() {
        let (_, first) = &LEAVES[0];
        assert_eq!(first.cover, Some("cover.clay"));
    }
}
