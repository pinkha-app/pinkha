use std::num::NonZeroU32;

pub use chaqaq::{InlineStyle, InlineText};
use serde::{Deserialize, Deserializer, Serialize};
use uuid::Uuid;

use crate::domain::callout::CalloutFold;
use crate::domain::table::Table;
use crate::domain::verse::VersePassage;

/// Maps a JSON `null` or missing field to `String::default()` (empty),
/// otherwise expects a normal string. Used by `LeafMeta`'s
/// timestamp fields so JSON files written by [`crate::domain::leaf::Leaf`]
/// — whose timestamps are `Option<String>` and serialise to `null` when
/// `None` — can still be re-read into the non-optional `String` typed
/// meta view without serde rejecting the row.
fn deserialize_string_or_null<'de, D>(d: D) -> Result<String, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(Option::<String>::deserialize(d)?.unwrap_or_default())
}

/// Prefix that marks an icon as an Apple SF Symbol rather than an emoji:
/// `"sf:book.closed.fill"`. The contract is shared with the Swift
/// `IconKind` parser; the symbol name is only meaningful inside the app.
pub const SYMBOL_ICON_PREFIX: &str = "sf:";

/// True when `icon` names an SF Symbol (`sf:<name>`) instead of carrying
/// an emoji glyph.
pub fn is_symbol_icon(icon: &str) -> bool {
    icon.starts_with(SYMBOL_ICON_PREFIX)
}

/// Content variant of a block — determines how it is rendered and edited.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum BlockContent {
    /// Rich-text paragraph.
    Text(Vec<InlineText>),
    /// Section heading at the given level (1 = largest).
    Heading {
        /// Rich-text content of the heading.
        text: Vec<InlineText>,
        /// Heading level, 1 to 6.
        level: u8,
    },
    /// Block quote, optionally prefixed by an icon (used for callouts).
    Quote {
        /// Optional icon displayed before the text: an emoji, or an SF
        /// Symbol written `sf:<name>` (see [`SYMBOL_ICON_PREFIX`]).
        icon: Option<String>,
        /// Rich-text content.
        text: Vec<InlineText>,
    },
    /// A box with a type and a title; the blocks it holds are its children.
    Callout {
        /// The name of its type, as written (`domain::callout`).
        kind: String,
        title: Vec<InlineText>,
        #[serde(default)]
        fold: CalloutFold,
    },
    /// Horizontal divider line — carries no text.
    Divider,
    /// Checkbox task item.
    Todo {
        /// Rich-text label.
        text: Vec<InlineText>,
        /// Whether the task has been completed.
        done: bool,
    },
    /// Breadcrumb navigation placeholder — no editable content.
    Breadcrumb,
    /// Embedded book reference.
    Book {
        /// ID of the referenced `Book`.
        id: Uuid,
    },
    /// Bulleted list item (rendered with a bullet point •).
    BulletedListItem(Vec<InlineText>),
    /// Numbered list item (rendered with an auto-incremented index 1., 2., …).
    NumberedListItem(Vec<InlineText>),
    /// Code block with optional syntax-highlighting language identifier.
    Code {
        /// Programming language hint for syntax highlighting (e.g. `"swift"`, `"rust"`).
        /// Empty string means no language specified.
        language: String,
        /// Raw source code — no inline styles, whitespace preserved.
        text: String,
    },
    /// Reference to a child leaf (Notion's `child_page` block in their
    /// vocabulary). Renders as a clickable row pointing to another Leaf.
    /// The child leaf remains autonomous (its own title, blocks, color,
    /// …); this block only places it inline at a chosen position in the
    /// parent.
    Leaf {
        /// ID of the referenced child `Leaf`.
        id: Uuid,
    },
    /// Rich card preview for a single URL (Notion-style "web bookmark").
    /// Renders with the destination's title / description / image fetched
    /// from OpenGraph tags for external URLs; `pinkha://leaf/{uuid}` URLs
    /// resolve instantly against the local store and show the target
    /// leaf's title + icon. The block's content is just the URL —
    /// metadata is recomputed at render time so the card stays fresh.
    Embed {
        /// Destination URL. Can be a `pinkha://leaf/{uuid}` for internal
        /// references or any `http(s)://` URL for external bookmarks.
        url: String,
    },
    /// A picture kept at full resolution next to the database, in the
    /// images folder the app owns. `file` is only its name (`<uuid>.<ext>`):
    /// the bytes never enter the leaf JSON, the same rule as covers.
    Image {
        file: String,
        #[serde(default)]
        caption: Vec<InlineText>,
        /// Stored beside `file` as `width`, plus `pixels` for a free width.
        #[serde(flatten)]
        width: ImageWidth,
    },
    /// A PDF, kept where pictures are. `page` is the one shown first, `height`
    /// the most it may take on screen, in points: Obsidian's settings.
    Pdf {
        file: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        page: Option<NonZeroU32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        height: Option<NonZeroU32>,
    },
    /// A video, kept where pictures are. Its bytes only ever go from file to
    /// file: one can be larger than memory.
    Video {
        file: String,
        /// Stored beside `file`, as for an image.
        #[serde(flatten)]
        width: ImageWidth,
    },
    /// Verses of the ONT Bible. `reference` is the passage in the site's
    /// own form (`bereshit/bereshit-1?v=1-3`, see [`VerseReference`]);
    /// `passage` is the text as last fetched, so the block reads offline.
    /// It is refreshed when the corpus publishes a new version of the book.
    ///
    /// [`VerseReference`]: crate::domain::verse::VerseReference
    Verse {
        reference: String,
        #[serde(default)]
        passage: Option<VersePassage>,
    },
    /// Rich text in rows and columns.
    Table(Table),
    /// The text of a footnote, which its marks in the leaf point to
    /// ([`InlineStyle::Footnote`]). Its other paragraphs are its children.
    Footnote {
        /// What names it (`1`, `source`): no blank, no bracket.
        label: String,
        text: Vec<InlineText>,
    },
    /// A formula on lines of its own, in TeX, without the `$$` around it.
    Math { tex: String },
    /// What only the author reads, without the `%%` around it: on no page, in
    /// nothing that is shared (`domain::aside`).
    Comment { text: String },
    /// Markdown that Pinkha cannot interpret (HTML, a link to a missing
    /// leaf…), read from a vault file. `markdown` is the exact source
    /// text, shown as plain text and written back byte for byte.
    Raw { markdown: String },
}

impl BlockContent {
    /// Every rich text the block holds: one for most kinds, one per cell for
    /// a table, none for a kind that has no styled text.
    pub fn rich_texts(&self) -> Vec<&Vec<InlineText>> {
        match self {
            Self::Text(runs)
            | Self::Heading { text: runs, .. }
            | Self::Quote { text: runs, .. }
            | Self::Callout { title: runs, .. }
            | Self::Todo { text: runs, .. }
            | Self::BulletedListItem(runs)
            | Self::NumberedListItem(runs)
            | Self::Footnote { text: runs, .. }
            | Self::Image { caption: runs, .. } => vec![runs],
            Self::Table(table) => table.cells().collect(),
            Self::Divider
            | Self::Breadcrumb
            | Self::Book { .. }
            | Self::Code { .. }
            | Self::Math { .. }
            | Self::Comment { .. }
            | Self::Leaf { .. }
            | Self::Embed { .. }
            | Self::Pdf { .. }
            | Self::Video { .. }
            | Self::Verse { .. }
            | Self::Raw { .. } => vec![],
        }
    }

    /// [`Self::rich_texts`], to change them.
    pub fn rich_texts_mut(&mut self) -> Vec<&mut Vec<InlineText>> {
        match self {
            Self::Text(runs)
            | Self::Heading { text: runs, .. }
            | Self::Quote { text: runs, .. }
            | Self::Callout { title: runs, .. }
            | Self::Todo { text: runs, .. }
            | Self::BulletedListItem(runs)
            | Self::NumberedListItem(runs)
            | Self::Footnote { text: runs, .. }
            | Self::Image { caption: runs, .. } => vec![runs],
            Self::Table(table) => table.cells_mut().collect(),
            Self::Divider
            | Self::Breadcrumb
            | Self::Book { .. }
            | Self::Code { .. }
            | Self::Math { .. }
            | Self::Comment { .. }
            | Self::Leaf { .. }
            | Self::Embed { .. }
            | Self::Pdf { .. }
            | Self::Video { .. }
            | Self::Verse { .. }
            | Self::Raw { .. } => vec![],
        }
    }
}

/// How wide an image block renders, relative to the text column: one of
/// three steps, or any width in between.
///
/// Free widths are counted in the pixels Obsidian writes (`![[x|300]]`), on a
/// column of [`ImageWidth::COLUMN_PIXELS`]: a third is 240, two thirds 480.
/// A width in pixels is therefore a share of the column on every screen.
///
/// In JSON a free width is `"width":"Small","pixels":300`: the nearest step
/// stays readable by a Pinkha from before free widths, which ignores `pixels`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "ImageWidthFields", into = "ImageWidthFields")]
pub enum ImageWidth {
    Small,
    Medium,
    #[default]
    Full,
    /// Built by [`ImageWidth::from_pixels`], so that a width which is one of
    /// the steps is always that step.
    Pixels(u32),
}

impl ImageWidth {
    /// The text column, in the pixels a free width is counted in.
    pub const COLUMN_PIXELS: u32 = 720;
    const SMALL_PIXELS: u32 = Self::COLUMN_PIXELS / 3;
    const MEDIUM_PIXELS: u32 = Self::COLUMN_PIXELS * 2 / 3;

    /// The width for a number of pixels: a step when it is exactly one,
    /// `Full` from the whole column up.
    pub fn from_pixels(pixels: u32) -> Self {
        match pixels {
            Self::SMALL_PIXELS => Self::Small,
            Self::MEDIUM_PIXELS => Self::Medium,
            // No picture has no width: read as "as small as offered".
            0 => Self::Small,
            Self::COLUMN_PIXELS.. => Self::Full,
            _ => Self::Pixels(pixels),
        }
    }

    pub fn pixels(self) -> u32 {
        match self {
            Self::Small => Self::SMALL_PIXELS,
            Self::Medium => Self::MEDIUM_PIXELS,
            Self::Full => Self::COLUMN_PIXELS,
            Self::Pixels(pixels) => pixels,
        }
    }

    fn nearest_step(self) -> ImageStep {
        match self.pixels() {
            ..=360 => ImageStep::Small,
            361..=600 => ImageStep::Medium,
            _ => ImageStep::Full,
        }
    }
}

/// True for a picture that is on the web, not in the library: `Image::file`
/// and [`InlineStyle::Image`] hold either.
pub fn is_web_address(address: &str) -> bool {
    let lower = address.trim_start().to_ascii_lowercase();
    lower.starts_with("https://") || lower.starts_with("http://")
}

/// The three widths every version of Pinkha knows.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
enum ImageStep {
    Small,
    Medium,
    #[default]
    Full,
}

/// How [`ImageWidth`] is stored in an image block.
#[derive(Serialize, Deserialize)]
struct ImageWidthFields {
    #[serde(default)]
    width: ImageStep,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pixels: Option<u32>,
}

impl From<ImageWidthFields> for ImageWidth {
    fn from(fields: ImageWidthFields) -> Self {
        match (fields.pixels, fields.width) {
            (Some(pixels), _) => Self::from_pixels(pixels),
            (None, ImageStep::Small) => Self::Small,
            (None, ImageStep::Medium) => Self::Medium,
            (None, ImageStep::Full) => Self::Full,
        }
    }
}

impl From<ImageWidth> for ImageWidthFields {
    fn from(width: ImageWidth) -> Self {
        Self {
            width: width.nearest_step(),
            pixels: match width {
                ImageWidth::Pixels(pixels) => Some(pixels),
                _ => None,
            },
        }
    }
}

/// A node in a leaf's block tree — may contain nested child blocks.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Block {
    /// Unique block identifier.
    pub id: Uuid,
    /// Content variant and its data.
    pub content: BlockContent,
    /// Nested child blocks (recursive structure).
    pub children: Vec<Block>,
    /// Block-level text color name (e.g. `"red"`, `"blue"`). When set, applies
    /// to every span that does NOT carry its own [`InlineStyle::Color`] —
    /// inline color overrides block color at render time. `None` means the
    /// block inherits the default theme color.
    ///
    /// `#[serde(default)]` keeps the field backward-compatible with leaves
    /// serialised before this field existed (they decode as `None`).
    #[serde(default)]
    pub color: Option<String>,
    /// Block-level *background* color name (e.g. `"red"`, `"blue"`).
    /// When set, the editor paints a soft tinted band behind the
    /// whole block (Craft / Notion highlight style). Independent
    /// from [`Block::color`] — the foreground color can be `None`
    /// while the background is set and vice versa. `None` means no
    /// background. `#[serde(default)]` keeps backward compatibility.
    #[serde(default)]
    pub background_color: Option<String>,
    /// Per-block writing direction override. Values: `"ltr"`,
    /// `"rtl"`, or `None` to inherit the leaf-level setting
    /// (which itself defaults to the system locale). Lets a single
    /// Arabic paragraph live inside an otherwise LTR leaf, or
    /// vice versa. `#[serde(default)]` for backward compatibility.
    #[serde(default)]
    pub text_direction: Option<String>,
    /// For a numbered item, the number its list starts at when that is not
    /// "the next one": `Some(n)` opens a new list at `n`, even right after
    /// another numbered item. Written only when set, so that a leaf without
    /// one is stored as it always was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub list_start: Option<u32>,
    /// For a task, the character in its box when it is neither ` ` nor `x`
    /// (`domain::task`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_mark: Option<char>,
}

/// Whether two labels name the same footnote: Markdown ignores their case.
pub fn same_footnote(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// The labels of a leaf's footnotes, once each: those its marks name in the
/// order they are read, then those only a note has.
pub fn footnote_labels(blocks: &[Block]) -> Vec<String> {
    let mut marks = Vec::new();
    let mut notes = Vec::new();
    collect_footnote_labels(blocks, &mut marks, &mut notes);
    let mut labels: Vec<String> = Vec::new();
    for label in marks.into_iter().chain(notes) {
        if !labels.iter().any(|known| same_footnote(known, &label)) {
            labels.push(label);
        }
    }
    labels
}

/// A label for a new footnote: the first number no note and no mark uses.
pub fn free_footnote_label(blocks: &[Block]) -> String {
    let used = footnote_labels(blocks);
    (1..)
        .map(|n: u32| n.to_string())
        .find(|label| !used.contains(label))
        .unwrap_or_default()
}

fn collect_footnote_labels(blocks: &[Block], marks: &mut Vec<String>, notes: &mut Vec<String>) {
    for block in blocks {
        if let BlockContent::Footnote { label, .. } = &block.content {
            notes.push(label.clone());
        }
        for style in block
            .content
            .rich_texts()
            .into_iter()
            .flatten()
            .flat_map(|run| &run.styles)
        {
            if let InlineStyle::Footnote(label) = style {
                marks.push(label.clone());
            }
        }
        collect_footnote_labels(&block.children, marks, notes);
    }
}

/// The largest number Markdown reads as a list marker (nine digits).
pub const MAX_LIST_START: u32 = 999_999_999;

/// The number each of these siblings shows, for the numbered items; 0 for
/// any other block (a list may start at 0 too: ask the block). A list is a run of numbered siblings: it starts at 1
/// unless an item says otherwise.
pub fn list_numbers(siblings: &[Block]) -> Vec<u32> {
    let mut previous: Option<u32> = None;
    siblings
        .iter()
        .map(|block| {
            previous = matches!(block.content, BlockContent::NumberedListItem(_)).then(|| {
                match (block.list_start, previous) {
                    (Some(start), _) => start.min(MAX_LIST_START),
                    (None, Some(before)) => before.saturating_add(1).min(MAX_LIST_START),
                    (None, None) => 1,
                }
            });
            previous.unwrap_or(0)
        })
        .collect()
}

impl Block {
    /// Creates a new leaf block with no children, no color, and a freshly
    /// generated UUID.
    pub fn new(content: BlockContent) -> Self {
        Block {
            id: Uuid::new_v4(),
            content,
            children: vec![],
            color: None,
            background_color: None,
            text_direction: None,
            list_start: None,
            task_mark: None,
        }
    }
}

/// Lightweight leaf descriptor returned by list operations (no blocks loaded).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LeafMeta {
    /// Leaf identifier.
    pub id: Uuid,
    /// Optional cover image URL or emoji.
    pub cover: Option<String>,
    /// Optional page icon (emoji or filename). Mirrors `Leaf.icon`.
    #[serde(default)]
    pub icon: Option<String>,
    /// Rich-text title.
    pub title: Vec<InlineText>,
    /// ISO 8601 timestamp of the last modification, managed by the infrastructure layer.
    /// Empty when the backend does not provide it (JsonStore, mock).
    /// `deserialize_with` tolerates an explicit `null` from a JSON
    /// leaf whose Leaf-side timestamp is `None` — without it,
    /// `JsonStore.list()` silently drops every doc that was natively
    /// created in-app (those serialise `created_at: null`).
    #[serde(default, deserialize_with = "deserialize_string_or_null")]
    pub updated_at: String,
    /// ISO 8601 creation timestamp, set at INSERT and never modified.
    /// Empty when the backend does not provide it (JsonStore, mock).
    /// Same `null → ""` tolerance as `updated_at` above.
    #[serde(default, deserialize_with = "deserialize_string_or_null")]
    pub created_at: String,
    /// User-editable publish timestamp. Defaults to `created_at` at
    /// insert (so untouched docs behave like before), but the user
    /// can override it from the doc toolbar. Empty string on legacy
    /// metas (pre-field) is treated as "fall back to `created_at`"
    /// by the sort path.
    #[serde(default, deserialize_with = "deserialize_string_or_null")]
    pub published_at: String,
    /// Shelf this leaf belongs to. None = root level.
    #[serde(default)]
    pub shelf_id: Option<Uuid>,
    /// Parent leaf for Notion-style leaf-in-leaf hierarchy. `None` means
    /// the leaf is a root leaf; otherwise it is a child leaf reachable
    /// either by tapping its [`BlockContent::Leaf`] block inside the parent,
    /// or by navigating through the breadcrumbs from any descendant.
    #[serde(default)]
    pub parent_leaf_id: Option<Uuid>,
    /// RFC 3339 timestamp the user pinned this leaf, or `None` when not
    /// pinned. Drives the PINNED section at the top of the library
    /// home — leaves with `Some(_)` surface there, sorted by the
    /// pinned timestamp descending. Stored as `Option<String>` rather
    /// than `Option<DateTime>` to avoid pulling chrono into the domain
    /// layer ; the SQLite store writes and reads the column as TEXT.
    #[serde(default)]
    pub pinned_at: Option<String>,
    /// Manual sort index ; `None` falls back to the natural order
    /// (Pinned : `pinned_at` descending ; All section : sort key from
    /// `@AppStorage`). When `Some`, the home view sorts by this value
    /// ascending — drag-and-drop reorder writes consecutive integers
    /// so the array order stays stable across loads.
    #[serde(default)]
    pub manual_order: Option<i32>,
}

impl From<&Leaf> for LeafMeta {
    fn from(doc: &Leaf) -> Self {
        Self {
            id: doc.id,
            cover: doc.cover.clone(),
            icon: doc.icon.clone(),
            title: doc.title.clone(),
            updated_at: String::new(),
            created_at: String::new(),
            published_at: doc.published_at.clone(),
            shelf_id: doc.shelf_id,
            parent_leaf_id: doc.parent_leaf_id,
            pinned_at: doc.pinned_at.clone(),
            manual_order: doc.manual_order,
        }
    }
}

/// A leaf: a title, an optional cover, and an ordered list of top-level blocks.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Leaf {
    /// Leaf identifier.
    pub id: Uuid,
    /// Optional cover image URL or emoji.
    pub cover: Option<String>,
    /// Page icon. Small visual identifier shown next to the title — an emoji
    /// (`"📕"`), an SF Symbol written `sf:<name>` (see
    /// [`SYMBOL_ICON_PREFIX`]), a local filename inside the covers
    /// directory, or a remote URL. Distinct from `cover` which is the big banner image at the top.
    /// `#[serde(default)]` keeps backward compatibility with leaves
    /// serialised before this field existed.
    #[serde(default)]
    pub icon: Option<String>,
    /// Rich-text title.
    pub title: Vec<InlineText>,
    /// Top-level blocks (each may have nested children).
    pub blocks: Vec<Block>,
    /// Shelf this leaf belongs to. None = root level.
    #[serde(default)]
    pub shelf_id: Option<Uuid>,
    /// Parent leaf for Notion-style leaf-in-leaf hierarchy. `None` means
    /// the leaf is a root leaf; otherwise it is a child leaf placed
    /// inside its parent via a [`BlockContent::Leaf`] block.
    #[serde(default)]
    pub parent_leaf_id: Option<Uuid>,
    /// Read-only flag. When `true`, the editor disables every interactive
    /// element (blocks become non-editable, the keyboard accessory hides,
    /// the FAB and "+New block" footer go away). Used by data-extract
    /// imports (Notion/Bear/Craft) to default new leaves to a safe view
    /// mode so the user reads first and unlocks before editing imported
    /// content. `#[serde(default)]` keeps backward compat with leaves
    /// saved before this field existed.
    #[serde(default)]
    pub locked: bool,
    /// Optional override for the leaf's `created_at` timestamp at
    /// **first save**. When `Some`, the store uses this value (RFC 3339
    /// string) for the initial INSERT instead of `now()`. Used by
    /// importers (Notion / Bear / Craft) so the imported doc keeps the
    /// original platform's creation date, not the import-time wall
    /// clock. `None` for natively-created docs — they get `now()` as
    /// usual. After the first save this field is irrelevant (the SQLite
    /// row's `created_at` is immutable).
    #[serde(default)]
    pub created_at: Option<String>,
    /// Per-leaf accent color name (e.g. `"red"`, `"teal"`). When
    /// `Some`, the editor renders its chrome (toolbar, FAB, cursor,
    /// selection lozenge, etc.) in this color instead of the
    /// app-wide accent from settings. `None` means the leaf
    /// inherits the global accent. Same naming scheme as
    /// [`Block::color`] — the rendering layer maps the name to a
    /// concrete `UIColor` / `Color`. `#[serde(default)]` keeps
    /// backward compatibility with pre-feature leaves.
    #[serde(default)]
    pub accent_color: Option<String>,
    /// Leaf-level writing direction. Values: `"ltr"`, `"rtl"`,
    /// or `None` to let the system locale decide. Acts as the
    /// default for every block; individual blocks can still override
    /// via [`Block::text_direction`]. `#[serde(default)]` for
    /// backward compatibility.
    #[serde(default)]
    pub text_direction: Option<String>,
    /// Per-leaf theme name (`"original"`, `"tranquille"`,
    /// `"papier"`, `"gras"`, `"calme"`, `"attention"`). When
    /// `Some`, the editor paints the doc background + text in the
    /// matching palette regardless of the app-wide setting. `None`
    /// inherits from `AppSettings.theme`. Same naming scheme as
    /// `accent_color`. `#[serde(default)]` for backward compatibility.
    #[serde(default)]
    pub theme: Option<String>,
    /// User-editable publish timestamp. Defaults to `created_at`
    /// at the SQLite insert path (see `SqliteLeafStore`), but
    /// the user can override it from the doc toolbar to make the
    /// doc surface as if it had been published on a different
    /// date — useful for backdated articles. Empty string on
    /// legacy rows is treated as "follow `created_at`" by the sort
    /// path. `#[serde(default)]` keeps backward compat.
    #[serde(default)]
    pub published_at: String,
    /// RFC 3339 timestamp the user pinned this leaf, or `None` when
    /// not pinned. Mirror of [`LeafMeta::pinned_at`] — kept on the
    /// full leaf so editors and toolbars can read it without a
    /// separate metadata fetch. `#[serde(default)]` keeps backward
    /// compat with pre-feature leaves.
    #[serde(default)]
    pub pinned_at: Option<String>,
    /// Manual sort index. Mirror of [`LeafMeta::manual_order`] — kept
    /// on the full leaf so a save() doesn't drop it. `#[serde(default)]`
    /// keeps backward compat.
    #[serde(default)]
    pub manual_order: Option<i32>,
    /// Per-leaf reader-settings bundle (PRO-62) : font scale, font
    /// family, bold flag, line/letter/word spacing, margin scale,
    /// justify flag, dark-variant toggle, master "custom layout"
    /// switch. Mirrors Apple Books' `BookTheme` Core Data entity
    /// shape (cf. `utilities/docs/BOOKS-READER-SETTINGS-RE.md`).
    /// `None` = leaf inherits the theme's factory defaults.
    /// Single JSON blob so we don't have to migrate every time the
    /// shape grows ; `#[serde(default)]` for backward compat.
    #[serde(default)]
    pub reader_settings: Option<ReaderSettings>,
    /// Normalised id of the Notion page this leaf was imported from
    /// (`mentions::normalize_notion_id`: lowercase, no dashes). `None` for
    /// everything not imported from Notion. A re-import looks leaves up by
    /// it instead of creating them again (PRO-235). Mirrored in the indexed
    /// `notion_id` column, like the other denormalised fields.
    #[serde(default)]
    pub notion_id: Option<String>,
}

/// Per-leaf typography overrides bundled together. Stored as a single
/// JSON blob inside `Leaf.reader_settings` (column `reader_settings`
/// on the SQLite row, populated via Leaf's outer JSON payload). Apple
/// Books uses a Core Data NSManagedObject with the same shape — see
/// the verbatim list in `BOOKS-READER-SETTINGS-RE.md` §2.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct ReaderSettings {
    /// Font-scale multiplier applied to the leaf's body text size.
    /// Defaults to 1.0 (no scaling) ; clamped to [0.7, 1.6] at the
    /// FFI boundary.
    #[serde(default = "ReaderSettings::default_font_scale")]
    pub font_scale: f32,
    /// PostScript font family used by the body text. `None` falls
    /// back to the theme's font (`AppSettings.Theme.fontFamily`),
    /// which in turn falls back to system if the theme doesn't
    /// pin one. Bundled families : Athelas, Avenir Next, Charter,
    /// Georgia, Iowan Old Style, Palatino, plus "System".
    #[serde(default)]
    pub font_family: Option<String>,
    /// Apply heavy weight to all text in the leaf (theme's "Gras"
    /// flavour as a per-leaf override).
    #[serde(default)]
    pub bold: bool,
    /// Multiplier on `lineHeight` (1.0 = single-spaced, 1.4 = Apple
    /// Books default, 2.4 = max).
    #[serde(default = "ReaderSettings::default_line_spacing")]
    pub line_spacing: f64,
    /// Gap between two blocks, as a fraction of the body font size.
    /// Separate from `line_spacing`, which only spaces the lines of one
    /// paragraph. Range 0.0 (paragraphs touch) … 1.5; the default 0.6 is
    /// the gap blocks had before the setting existed (~10 pt).
    #[serde(default = "ReaderSettings::default_paragraph_spacing")]
    pub paragraph_spacing: f64,
    /// Fraction of em added to inter-character kerning.
    /// Range : −0.05 … +0.20.
    #[serde(default)]
    pub letter_spacing: f64,
    /// Fraction of em added between words via tracking. Range :
    /// −0.10 … +0.30.
    #[serde(default)]
    pub word_spacing: f64,
    /// Horizontal-margin scale applied to the leaf's content
    /// container. 0.0 = no extra margin (full-width), 0.6 = max
    /// (very narrow column).
    #[serde(default)]
    pub margin_scale: f64,
    /// Justify body text (full justification vs. left-aligned).
    #[serde(default)]
    pub justify: bool,
    /// Legacy per-leaf dark-variant flag (kept for backward compat).
    /// New code reads `theme_appearance` instead — when that field is
    /// the default `"settings"` sentinel, callers fall back to this
    /// bool. Pre-PRO-62-step-N rows had only this field.
    #[serde(default)]
    pub theme_dark_variant: bool,
    /// PRO-62 step N : appearance mode chosen by the user for this
    /// leaf — replaces the binary `theme_dark_variant` with a richer
    /// 5-way choice mirroring Apple Books :
    ///   • `"light"`    — force light variant of the theme
    ///   • `"dark"`     — force dark variant
    ///   • `"system"`   — follow the device's current colorScheme
    ///   • `"ambient"`  — auto-adjust to ambient light (no iOS public
    ///                    API → falls back to system)
    ///   • `"settings"` — follow the app-wide `AppSettings.themeDarkVariant`
    ///                    toggle (the global default).
    /// Default is `"settings"` so new leaves inherit the user's
    /// global preference until they explicitly pick a per-leaf mode.
    #[serde(default = "ReaderSettings::default_theme_appearance")]
    pub theme_appearance: String,
    /// Master switch for the four spacing sliders (line/letter/
    /// word/margin). When false, the sliders' values are ignored
    /// and the theme's defaults apply ; mirrors Apple Books'
    /// `BookTheme.hasCustomLayout` flag.
    #[serde(default)]
    pub custom_layout_enabled: bool,
}

impl ReaderSettings {
    fn default_font_scale() -> f32 {
        1.0
    }
    fn default_line_spacing() -> f64 {
        1.4
    }
    fn default_paragraph_spacing() -> f64 {
        0.6
    }
    /// Default appearance for a fresh leaf : follow the user's
    /// app-wide Settings toggle. Older rows without this field
    /// deserialize to `"settings"` as well, so they inherit the
    /// global preference instead of being silently forced to light.
    fn default_theme_appearance() -> String {
        "settings".to_string()
    }
}

impl Leaf {
    /// Creates a new empty leaf with a freshly generated UUID.
    pub fn new(title: Vec<InlineText>) -> Self {
        Self {
            id: Uuid::new_v4(),
            title,
            cover: None,
            icon: None,
            blocks: vec![],
            shelf_id: None,
            parent_leaf_id: None,
            locked: false,
            created_at: None,
            accent_color: None,
            text_direction: None,
            theme: None,
            published_at: String::new(),
            pinned_at: None,
            manual_order: None,
            reader_settings: None,
            notion_id: None,
        }
    }

    /// Appends a new block at the end of the top-level block list.
    pub fn add_block(&mut self, content: BlockContent) {
        self.blocks.push(Block::new(content));
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_the_sf_prefix_marks_a_symbol_icon() {
        assert!(super::is_symbol_icon("sf:book.closed.fill"));
        assert!(!super::is_symbol_icon("📕"));
        assert!(!super::is_symbol_icon(""));
        assert!(!super::is_symbol_icon("SF:book"));
    }

    #[test]
    fn an_image_block_round_trips_and_defaults_to_full_width() {
        let json = r#"{"Image":{"file":"4f2a.heic"}}"#;
        let content: BlockContent = serde_json::from_str(json).expect("minimal image");
        match &content {
            BlockContent::Image {
                file,
                caption,
                width,
            } => {
                assert_eq!(file, "4f2a.heic");
                assert!(caption.is_empty());
                assert_eq!(*width, ImageWidth::Full);
            }
            other => panic!("not an image: {other:?}"),
        }
        let small = BlockContent::Image {
            file: "a.png".into(),
            caption: vec![InlineText {
                content: "Sunset".into(),
                styles: vec![],
            }],
            width: ImageWidth::Small,
        };
        let back: BlockContent =
            serde_json::from_str(&serde_json::to_string(&small).expect("json")).expect("parse");
        assert!(matches!(
            back,
            BlockContent::Image {
                width: ImageWidth::Small,
                ..
            }
        ));
    }

    #[test]
    fn a_free_image_width_keeps_the_nearest_step_for_older_versions() {
        let image = |width| BlockContent::Image {
            file: "a.png".into(),
            caption: vec![],
            width,
        };
        let json = serde_json::to_string(&image(ImageWidth::from_pixels(300))).expect("json");
        assert_eq!(
            json,
            r#"{"Image":{"file":"a.png","caption":[],"width":"Small","pixels":300}}"#
        );
        assert_eq!(
            serde_json::from_str::<BlockContent>(&json).expect("parse"),
            image(ImageWidth::Pixels(300))
        );
        // A step is written exactly as it was before free widths.
        assert_eq!(
            serde_json::to_string(&image(ImageWidth::Medium)).expect("json"),
            r#"{"Image":{"file":"a.png","caption":[],"width":"Medium"}}"#
        );
    }

    #[test]
    fn a_width_that_is_a_step_is_that_step() {
        assert_eq!(ImageWidth::from_pixels(240), ImageWidth::Small);
        assert_eq!(ImageWidth::from_pixels(480), ImageWidth::Medium);
        assert_eq!(ImageWidth::from_pixels(720), ImageWidth::Full);
        assert_eq!(ImageWidth::from_pixels(4000), ImageWidth::Full);
        assert_eq!(ImageWidth::from_pixels(0), ImageWidth::Small);
        assert_eq!(ImageWidth::from_pixels(719), ImageWidth::Pixels(719));
        let stored = r#"{"Image":{"file":"a.png","width":"Full","pixels":480}}"#;
        assert!(matches!(
            serde_json::from_str::<BlockContent>(stored).expect("parse"),
            BlockContent::Image {
                width: ImageWidth::Medium,
                ..
            }
        ));
    }

    #[test]
    fn paragraph_spacing_defaults_to_the_layout_from_before_it_existed() {
        let old: ReaderSettings =
            serde_json::from_str(r#"{"line_spacing": 1.8}"#).expect("older bundle");
        assert_eq!(old.paragraph_spacing, 0.6);
        assert_eq!(old.line_spacing, 1.8);
    }

    #[test]
    fn paragraph_spacing_round_trips_apart_from_line_spacing() {
        let s = ReaderSettings {
            line_spacing: 1.2,
            paragraph_spacing: 0.8,
            ..ReaderSettings::default()
        };
        let back: ReaderSettings =
            serde_json::from_str(&serde_json::to_string(&s).expect("json")).expect("parse");
        assert_eq!(back.paragraph_spacing, 0.8);
        assert_eq!(back.line_spacing, 1.2);
    }

    use super::*;

    #[test]
    fn block_new_starts_without_color() {
        let block = Block::new(BlockContent::Divider);
        assert!(block.color.is_none());
    }

    #[test]
    fn block_serde_round_trip_preserves_color() {
        let mut block = Block::new(BlockContent::Divider);
        block.color = Some("orange".into());
        let json = serde_json::to_string(&block).unwrap();
        let decoded: Block = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded.color.as_deref(), Some("orange"));
        assert_eq!(decoded.id, block.id);
    }

    /// PRO-62 : the per-leaf `theme_appearance` choice (Light / Dark /
    /// Match Device / Match Surroundings / Match Settings) must round-
    /// trip through serde so the user's pick survives an app restart.
    /// Regression guard against silently dropping the field on save.
    #[test]
    fn reader_settings_round_trip_preserves_theme_appearance() {
        let settings = ReaderSettings {
            font_scale: 1.0,
            font_family: None,
            bold: false,
            line_spacing: 1.4,
            paragraph_spacing: 0.6,
            letter_spacing: 0.0,
            word_spacing: 0.0,
            margin_scale: 0.0,
            justify: false,
            theme_dark_variant: true,
            custom_layout_enabled: false,
            theme_appearance: "dark".into(),
        };
        let json = serde_json::to_string(&settings).unwrap();
        assert!(json.contains("\"theme_appearance\":\"dark\""));
        let back: ReaderSettings = serde_json::from_str(&json).unwrap();
        assert_eq!(back.theme_appearance, "dark");
    }

    /// Leaves saved before `theme_appearance` existed must still decode.
    /// Missing field → defaults to `"settings"` so the leaf inherits
    /// the app-wide preference instead of silently forcing light.
    #[test]
    fn reader_settings_decodes_legacy_json_without_theme_appearance() {
        let legacy_json = r#"{
            "font_scale": 1.0,
            "font_family": null,
            "bold": false,
            "line_spacing": 1.4,
            "letter_spacing": 0.0,
            "word_spacing": 0.0,
            "margin_scale": 0.0,
            "justify": false,
            "theme_dark_variant": false,
            "custom_layout_enabled": false
        }"#;
        let decoded: ReaderSettings = serde_json::from_str(legacy_json).unwrap();
        assert_eq!(decoded.theme_appearance, "settings");
    }

    /// Leaves serialised before the `color` field existed must still decode
    /// — `#[serde(default)]` on the new field makes the absence equivalent to
    /// `None`. Regression guard: removing the attribute would break every
    /// existing user's data file.
    #[test]
    fn block_decodes_legacy_json_without_color_field() {
        let id = Uuid::new_v4();
        let legacy_json = format!(r#"{{"id":"{id}","content":"Divider","children":[]}}"#);
        let decoded: Block = serde_json::from_str(&legacy_json).unwrap();
        assert_eq!(decoded.id, id);
        assert!(decoded.color.is_none());
        assert!(decoded.children.is_empty());
    }
}
