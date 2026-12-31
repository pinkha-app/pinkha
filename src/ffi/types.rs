//! Dictionary types crossing the FFI boundary and their converters.

use crate::application::use_cases::{BookCrossing, BookCrossings, LeafBookContext, PageStop};
use crate::domain::book::BookMeta;
use crate::domain::leaf::LeafMeta;
use crate::domain::shelf::ShelfMeta;

// ── Dictionary types ──────────────────────────────────────────────────────────

/// Lightweight leaf metadata passed across the FFI boundary.
///
/// Carries pre-computed plain-text and JSON representations of the title so
/// that Swift does not need to decode the full leaf to display a list item.
#[derive(Debug, Clone, serde::Serialize)]
pub struct LeafMetaFfi {
    /// UUID string of the leaf.
    pub id: String,
    /// Concatenated plain-text title (all inline spans joined).
    pub title_plain: String,
    /// JSON-encoded `Vec<InlineText>` title (for rich-text rendering).
    pub title_json: String,
    /// Optional cover emoji or image identifier.
    pub cover: Option<String>,
    /// RFC 3339 timestamp of the last update.
    pub updated_at: String,
    /// RFC 3339 timestamp of creation.
    pub created_at: String,
    /// User-editable publish timestamp. Defaults to `created_at` on
    /// fresh docs ; empty string on legacy rows is treated as "follow
    /// `created_at`" by the home view's sort path.
    pub published_at: String,
    /// UUID of the shelf this leaf belongs to, or `None` for root.
    pub shelf_id: Option<String>,
    /// UUID of the parent leaf (Notion-style page-in-page), or `None`
    /// when this is a root page.
    pub parent_leaf_id: Option<String>,
    /// Optional page icon — emoji or filename. Mirrors `Leaf.icon`.
    pub icon: Option<String>,
    /// RFC 3339 timestamp the user pinned this leaf, or `None` when
    /// not pinned. Drives the PINNED section in the home view.
    pub pinned_at: Option<String>,
    /// Manual sort index — `None` falls back to the natural order
    /// (creation date for "All", `pinned_at` desc for "Pinned").
    /// Set via `set_leaves_manual_order` after a drag-and-drop reorder.
    pub manual_order: Option<i32>,
}

/// Lightweight shelf metadata passed across the FFI boundary.
#[derive(Debug, Clone, serde::Serialize)]
pub struct ShelfMetaFfi {
    /// UUID string of the shelf.
    pub id: String,
    /// Display name.
    pub name: String,
    /// UUID of the parent shelf, or `None` for a top-level shelf.
    pub parent_id: Option<String>,
    /// RFC 3339 creation timestamp.
    pub created_at: String,
    /// RFC 3339 last-update timestamp.
    pub updated_at: String,
    /// Optional emoji icon.
    pub icon: Option<String>,
    /// Manual sort index ; `None` means the shelf is rendered in the
    /// section's default order (alphabetical when sorted by name,
    /// chronological when sorted by date).
    pub manual_order: Option<i32>,
}

/// What [`super::PinkhaApi::import_notion_option_colors`] found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotionColorsFfi {
    pub options: u32,
    pub unmatched: Vec<String>,
}

/// Summary of a completed import operation, returned to Swift.
#[derive(Debug, Clone, serde::Serialize)]
pub struct ImportResultFfi {
    /// Human-readable name of the source application (e.g. `"Notion"`, `"Bear"`).
    pub app: String,
    /// UUID string of the Pinkha book created by this import, or empty if
    /// the source had no book structure (plain notes only).
    pub book_id: String,
    /// Number of Pinkha leaves created.
    pub leaves: u32,
    /// Number of book entries created.
    pub entries: u32,
    /// Number of blocks added across all leaves.
    pub blocks: u32,
    /// Number of source items skipped (unsupported block type, etc.).
    pub skipped: u32,
    /// Combined importer only: pages imported via textbundle content (0 otherwise).
    pub matched_textbundle: u32,
    /// Combined importer only: realm pages with no matching textbundle (0 otherwise).
    pub realm_fallback: u32,
    /// Combined importer only: textbundles with no matching realm page (0 otherwise).
    pub textbundle_only: u32,
}

/// Lightweight Notion book summary returned by `list_notion_databases`.
/// Carries just enough for the picker UI to render a row (title + icon) and
/// kick off an import.
#[derive(Debug, Clone)]
pub struct NotionDatabaseSummaryFfi {
    /// 32-char hex ID. Pass to [`import_from_notion`] as `book_id`.
    pub id: String,
    /// Plain-text title concatenated from Notion's rich-text title runs.
    pub title: String,
    /// Optional emoji icon. Image icons aren't surfaced — the picker uses a
    /// generic book icon when this is empty.
    pub icon_emoji: Option<String>,
    /// ISO 8601 last-edited timestamp from Notion. Already sorted recent-
    /// first by the Rust list call.
    pub last_edited: String,
}

/// Standalone Notion page summary returned by `list_notion_pages`. Same
/// shape as the database summary — separate type so the UDL can model
/// the two list endpoints with distinct sequences.
#[derive(Debug, Clone)]
pub struct NotionPageSummaryFfi {
    pub id: String,
    pub title: String,
    pub icon_emoji: Option<String>,
    pub last_edited: String,
}

/// One match from a block-content search. Carries the leaf metadata
/// plus a short snippet of the matching block so the UI can preview
/// where the hit occurs, Notion-style.
#[derive(Debug, Clone, serde::Serialize)]
pub struct BlockSearchHitFfi {
    pub doc: LeafMetaFfi,
    /// UUID string of the matching block — lets Swift scroll directly
    /// to it when opening the leaf from a search result.
    pub block_id: String,
    pub snippet: String,
    /// The match inside `snippet`, in Unicode scalars — the exact span to
    /// bold, accents and apostrophes included.
    pub match_start: u32,
    pub match_len: u32,
}

/// Lightweight book metadata passed across the FFI boundary.
#[derive(Debug, Clone, serde::Serialize)]
pub struct BookMetaFfi {
    /// UUID string of the book.
    pub id: String,
    /// Concatenated plain-text title.
    pub title_plain: String,
    /// JSON-encoded `Vec<InlineText>` title.
    pub title_json: String,
    /// Optional cover image identifier (URL or local filename).
    pub cover: Option<String>,
    /// Optional icon (emoji / filename / URL) shown next to the title.
    pub icon: Option<String>,
    /// RFC 3339 timestamp of the last update.
    pub updated_at: String,
    /// RFC 3339 timestamp of creation.
    pub created_at: String,
    /// When the book was last published: the latest publish date among its
    /// rows, its creation date while it has none
    /// (`domain::book::latest_publication`).
    pub published_at: String,
    /// Position in the Books tab's Manual sort; `None` until placed.
    pub manual_order: Option<i32>,
}

/// Converts a [`LeafMeta`] to its FFI representation.
pub(crate) fn leaf_meta_to_ffi(m: LeafMeta) -> LeafMetaFfi {
    let title_plain = m
        .title
        .iter()
        .map(|i| i.content.as_str())
        .collect::<Vec<_>>()
        .join("");
    let title_json = serde_json::to_string(&m.title).unwrap_or_default();
    let published_at = m.published_at;
    LeafMetaFfi {
        id: m.id.to_string(),
        title_plain,
        title_json,
        cover: m.cover,
        updated_at: m.updated_at,
        created_at: m.created_at,
        published_at,
        shelf_id: m.shelf_id.map(|id| id.to_string()),
        parent_leaf_id: m.parent_leaf_id.map(|id| id.to_string()),
        icon: m.icon,
        pinned_at: m.pinned_at,
        manual_order: m.manual_order,
    }
}

/// Converts a [`ShelfMeta`] to its FFI representation.
pub(crate) fn shelf_meta_to_ffi(m: ShelfMeta) -> ShelfMetaFfi {
    ShelfMetaFfi {
        id: m.id.to_string(),
        name: m.name,
        parent_id: m.parent_id.map(|id| id.to_string()),
        created_at: m.created_at,
        updated_at: m.updated_at,
        icon: m.icon,
        manual_order: m.manual_order,
    }
}

/// Converts a [`BookMeta`] to its FFI representation.
pub(crate) fn book_meta_to_ffi(m: BookMeta) -> BookMetaFfi {
    let title_plain = m
        .title
        .iter()
        .map(|i| i.content.as_str())
        .collect::<Vec<_>>()
        .join("");
    let title_json = serde_json::to_string(&m.title).unwrap_or_default();
    BookMetaFfi {
        id: m.id.to_string(),
        title_plain,
        title_json,
        cover: m.cover,
        icon: m.icon,
        updated_at: m.updated_at,
        created_at: m.created_at,
        published_at: m.published_at,
        manual_order: m.manual_order,
    }
}

/// Bundle of search results across every library surface, returned by
/// `super_search`. Empty arrays mean "no match in that category".
#[derive(Debug, Clone)]
pub struct SuperSearchResultsFfi {
    pub leaves_by_title: Vec<LeafMetaFfi>,
    /// Block-level hits for leaves that did not already match by title.
    pub leaves_by_content: Vec<BlockSearchHitFfi>,
    pub books: Vec<BookMetaFfi>,
    pub shelves: Vec<ShelfMetaFfi>,
    pub tags: Vec<TagFfi>,
}

/// A tag of the library and how many leaves have it.
#[derive(Debug, Clone)]
pub struct TagFfi {
    pub name: String,
    pub leaves: u32,
}

impl From<crate::domain::tag::TagCount> for TagFfi {
    fn from(tag: crate::domain::tag::TagCount) -> Self {
        Self {
            name: tag.name,
            leaves: u32::try_from(tag.leaves).unwrap_or(u32::MAX),
        }
    }
}

/// Where a link to a leaf leads.
#[derive(Debug, Clone)]
pub struct LeafLinkFfi {
    /// `None` for the leaf the link is in.
    pub leaf_id: Option<String>,
    pub place: Option<String>,
    /// The place in words; `None` for a block, which has no name.
    pub heading: Option<String>,
}

/// Where a tag is in a text, in UTF-16 units, as UIKit counts.
#[derive(Debug, Clone)]
pub struct TagRangeFfi {
    pub start: u32,
    pub length: u32,
    pub name: String,
}

/// How many items a bulk lifecycle call actually touched, and how many ids
/// it skipped because they were already gone.
#[derive(Debug, Clone)]
pub struct BulkOutcomeFfi {
    pub affected: u32,
    pub skipped: u32,
}

/// What one column of a book holds (`column_summary`). The fields that do
/// not apply to the column's kind are `None`, and `options` is empty.
#[derive(Debug, Clone)]
pub struct ColumnSummaryFfi {
    pub rows: u32,
    /// `None` for a rollup: its values are computed, never stored.
    pub filled: Option<u32>,
    pub sum: Option<f64>,
    pub average: Option<f64>,
    pub minimum: Option<f64>,
    pub maximum: Option<f64>,
    pub earliest: Option<String>,
    pub latest: Option<String>,
    pub checked: Option<u32>,
    pub options: Vec<OptionCountFfi>,
}

/// How many rows chose one option of a selection column.
#[derive(Debug, Clone)]
pub struct OptionCountFfi {
    pub name: String,
    pub count: u32,
}

impl From<crate::application::book_use_cases::ColumnSummary> for ColumnSummaryFfi {
    fn from(summary: crate::application::book_use_cases::ColumnSummary) -> Self {
        use crate::application::book_use_cases::ColumnDetails;
        let count = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
        let mut ffi = Self {
            rows: count(summary.rows),
            filled: summary.filled.map(count),
            sum: None,
            average: None,
            minimum: None,
            maximum: None,
            earliest: None,
            latest: None,
            checked: None,
            options: vec![],
        };
        match summary.details {
            ColumnDetails::Counts => {}
            ColumnDetails::Numbers(stats) => {
                if let Some(stats) = stats {
                    ffi.sum = Some(stats.sum);
                    ffi.average = Some(stats.average);
                    ffi.minimum = Some(stats.minimum);
                    ffi.maximum = Some(stats.maximum);
                }
            }
            ColumnDetails::Dates(span) => {
                if let Some((earliest, latest)) = span {
                    ffi.earliest = Some(earliest);
                    ffi.latest = Some(latest);
                }
            }
            ColumnDetails::Options(options) => {
                ffi.options = options
                    .into_iter()
                    .map(|o| OptionCountFfi {
                        name: o.name,
                        count: count(o.count),
                    })
                    .collect();
            }
            ColumnDetails::Checkbox { checked } => ffi.checked = Some(count(checked)),
        }
        ffi
    }
}

/// One leaf of a book, as the page turn announces it.
#[derive(Debug, Clone)]
pub struct LeafPageStopFfi {
    pub leaf_id: String,
    pub title: String,
}

/// The leaf a page turn lands on when it leaves one book for another.
#[derive(Debug, Clone)]
pub struct BookCrossingFfi {
    pub book_id: String,
    pub book_title: String,
    pub stop: LeafPageStopFfi,
}

/// Where a page turn goes past either end of a book.
#[derive(Debug, Clone)]
pub struct BookCrossingsFfi {
    pub previous: Option<BookCrossingFfi>,
    pub next: Option<BookCrossingFfi>,
}

/// The book a leaf pages through, and where the leaf sits in it.
#[derive(Debug, Clone)]
pub struct LeafBookContextFfi {
    pub book_id: String,
    pub stops: Vec<LeafPageStopFfi>,
    pub index: u32,
    pub crossings: BookCrossingsFfi,
}

impl From<PageStop> for LeafPageStopFfi {
    fn from(stop: PageStop) -> Self {
        Self {
            leaf_id: stop.leaf_id.to_string(),
            title: stop.title,
        }
    }
}

impl From<BookCrossing> for BookCrossingFfi {
    fn from(crossing: BookCrossing) -> Self {
        Self {
            book_id: crossing.book_id.to_string(),
            book_title: crossing.book_title,
            stop: crossing.stop.into(),
        }
    }
}

impl From<BookCrossings> for BookCrossingsFfi {
    fn from(crossings: BookCrossings) -> Self {
        Self {
            previous: crossings.previous.map(Into::into),
            next: crossings.next.map(Into::into),
        }
    }
}

impl From<LeafBookContext> for LeafBookContextFfi {
    fn from(context: LeafBookContext) -> Self {
        Self {
            book_id: context.book_id.to_string(),
            stops: context.stops.into_iter().map(Into::into).collect(),
            index: u32::try_from(context.index).unwrap_or(u32::MAX),
            crossings: context.crossings.into(),
        }
    }
}

/// One copy in a duplicate group (PRO-236). Dates are RFC 3339.
#[derive(Debug, Clone)]
pub struct DuplicateMemberFfi {
    pub id: String,
    pub created_at: Option<String>,
    pub updated_at: String,
    pub shelf_id: Option<String>,
    /// Nested under another leaf (a Notion sub-page).
    pub is_sub_page: bool,
    pub pinned: bool,
    pub has_notion_origin: bool,
    /// Blocks that differ from the group's first copy; 0 in an exact group.
    pub differing_blocks: u32,
}

/// Copies of one leaf or book, the one to keep by default first.
#[derive(Debug, Clone)]
pub struct DuplicateGroupFfi {
    pub title: String,
    pub members: Vec<DuplicateMemberFfi>,
}

/// Every duplicate group in the library, leaves and books apart.
#[derive(Debug, Clone)]
pub struct DuplicateReportFfi {
    pub leaves: Vec<DuplicateGroupFfi>,
    pub books: Vec<DuplicateGroupFfi>,
    /// Same title, nearly the same content: offered, never pre-selected.
    pub near_leaves: Vec<DuplicateGroupFfi>,
}

impl From<crate::application::use_cases::DuplicateGroup> for DuplicateGroupFfi {
    fn from(g: crate::application::use_cases::DuplicateGroup) -> Self {
        Self {
            title: g.title,
            members: g
                .members
                .into_iter()
                .map(|m| DuplicateMemberFfi {
                    id: m.id.to_string(),
                    created_at: m.created_at,
                    updated_at: m.updated_at,
                    shelf_id: m.shelf_id.map(|u| u.to_string()),
                    is_sub_page: m.parent_leaf_id.is_some(),
                    pinned: m.pinned,
                    has_notion_origin: m.has_notion_origin,
                    differing_blocks: m.differing_blocks,
                })
                .collect(),
        }
    }
}

/// How many items a library holds — counts only, never content, so it can
/// travel in diagnostics without saying anything about the notes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LibraryCensusFfi {
    pub live_leaves: u32,
    pub composted_leaves: u32,
    pub live_books: u32,
    pub live_shelves: u32,
}

impl From<crate::infrastructure::library_file::LibraryCensus> for LibraryCensusFfi {
    fn from(c: crate::infrastructure::library_file::LibraryCensus) -> Self {
        Self {
            live_leaves: c.live_leaves,
            composted_leaves: c.composted_leaves,
            live_books: c.live_books,
            live_shelves: c.live_shelves,
        }
    }
}

/// Outcome of an in-app restore: what the library now holds, and where the
/// library as it was just before was kept — a restore must be undoable.
#[derive(Debug, Clone)]
pub struct RestoreOutcomeFfi {
    pub census: LibraryCensusFfi,
    pub safety_copy_path: String,
}

/// What the demo library created that the App Store screenshots open.
#[derive(Debug, Clone)]
pub struct DemoLibraryFfi {
    pub showcase_leaf_id: String,
    pub showcase_book_id: String,
}

/// Everything the library screen needs, fetched in one FFI crossing.
#[derive(Debug, Clone)]
pub struct LibrarySnapshotFfi {
    pub root_leaves: Vec<LeafMetaFfi>,
    pub all_leaves: Vec<LeafMetaFfi>,
    pub books: Vec<BookMetaFfi>,
    pub shelves: Vec<ShelfMetaFfi>,
}
