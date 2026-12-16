//! What a migration says it did. Counts, ids, kinds and field names only —
//! **never** a title or a line of text: the report is shown, logged and
//! pasted into issues (PINKHA-CLOUD § 4).

use std::collections::BTreeMap;

use uuid::Uuid;

/// The kinds of items a library holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ItemKind {
    Leaf,
    Book,
    Shelf,
    Asset,
}

impl ItemKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Leaf => "leaf",
            Self::Book => "book",
            Self::Shelf => "shelf",
            Self::Asset => "asset",
        }
    }
}

/// How many items of each kind, live and in the compost.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LibraryCounts {
    pub live_leaves: u32,
    pub composted_leaves: u32,
    pub live_books: u32,
    pub composted_books: u32,
    pub rows: u32,
    pub live_shelves: u32,
    pub composted_shelves: u32,
}

/// What became of the covers and images.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AssetCounts {
    /// Copied into `_assets/`.
    pub copied: u32,
    /// Already there with the same bytes (a run again).
    pub already_there: u32,
    /// Named by a leaf or a book but absent from the app's folders.
    pub missing: u32,
    /// `_assets/` holds other bytes under that name: kept, not replaced.
    pub different: u32,
    /// HEIC/HEIF pictures copied as they are. Obsidian does not display them
    /// (VAULT-FORMAT O6, § 21): a warning, not a mismatch — the vault still
    /// reads back as the library. New pictures are JPEG since #489.
    pub heic: u32,
    /// Their file names, sorted. Pinkha names pictures `<uuid>.<ext>`, so a
    /// name carries no content; only the last path component is kept, in
    /// case an image block held a path (`M-image-path`).
    pub heic_files: Vec<String>,
}

/// True for the picture formats Obsidian cannot display that an iPhone
/// produces: HEIC and HEIF.
pub(crate) fn is_heic(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".heic") || lower.ends_with(".heif")
}

/// The last path component of an asset name.
pub(crate) fn bare_name(name: &str) -> &str {
    name.rsplit(['/', '\\']).next().unwrap_or(name)
}

/// One item that does not read back as it was written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mismatch {
    pub kind: ItemKind,
    pub id: Uuid,
    /// The first field that differs (`title`, `blocks[3].children[0]:
    /// content (Text read back as Raw)`, `missing`…): a field name and
    /// block kinds, never content.
    pub field: String,
}

impl Mismatch {
    /// The category a mismatch is counted under: the field, without block
    /// positions (`blocks[3].children[0]: content (…)` → `blocks: content (…)`).
    pub fn category(&self) -> String {
        let field = &self.field;
        match field.split_once(':') {
            Some((path, rest)) if path.starts_with("blocks") => {
                format!("blocks:{rest}")
            }
            Some((path, rest)) if path.starts_with("entries") => {
                format!("entries:{rest}")
            }
            _ => field.clone(),
        }
    }
}

/// One item the migration could not write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skipped {
    pub kind: ItemKind,
    pub id: Uuid,
    /// The kind of error (`NotFound`, `InvalidOperation`…), never its text:
    /// an error can carry a path, and a path carries a title.
    pub reason: String,
}

/// The normalisations of VAULT-FORMAT: N1–N11 (§ 1.1) are classes of
/// equivalence met while comparing; the others are changes the migration
/// makes before writing (§ 12, § 21).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Normalisation {
    /// N1: block ids of blocks nothing references.
    BlockIds,
    /// N2–N3: rich-text runs merged, empty runs dropped, styles off edge blanks.
    RichTextRuns,
    /// N4: colour names compared by their canonical name.
    ColourNames,
    /// N5: absent ≡ empty.
    EmptyIsAbsent,
    /// N6: an empty publication date follows the creation date.
    PublishedFollowsCreated,
    /// N7: empty cells.
    EmptyCells,
    /// N8: rows, leaves and shelves are sets.
    Order,
    /// N9: `updated_at` is not compared.
    UpdatedAt,
    /// N10: line endings.
    LineEndings,
    /// N11: date-times compared as instants to the second.
    InstantsToTheSecond,
    /// § 12: a row without a leaf becomes a leaf with an empty body.
    TabularRowBecameLeaf,
    /// § 12: `Entry.id` := `Leaf.id`, relations remapped.
    EntryIdBecameLeafId,
    /// § 12: the row's publication date wins over the leaf's.
    RowPublishDateWins,
    /// § 12: a leaf bound to several books stays in one; the other rows
    /// become leaves that link to it.
    LeafInSeveralBooks,
    /// § 12: a bound leaf lives in its book's folder, out of its shelf.
    BoundLeafLeftShelf,
    /// § 12: a column with a reserved name is renamed.
    ReservedColumnRenamed,
    /// § 12: the hidden `__pinkha_page__` column is dropped.
    PageLinkColumnDropped,
    /// § 21: two columns of one book with the same name (case aside).
    DuplicateColumnRenamed,
    /// § 21: a column without a name.
    EmptyColumnNamed,
    /// § 21: the row's title wins over its leaf's.
    RowTitleWins,
    /// § 21: a row is created when its leaf was.
    RowCreatedFollowsLeaf,
    /// § 21: a row and its leaf are one file: live when either was.
    RowAndLeafStateJoined,
    /// § 21: a row whose leaf no longer exists is a row without a leaf.
    DanglingRowLeaf,
    /// § 21: the rows of a book in the compost go with it; a live leaf
    /// stays live, and its row there becomes a leaf that links to it.
    RowsOfCompostedBook,
    /// § 21: a leaf whose stored data had no creation date takes the
    /// one the library listed.
    CreatedAtFromIndex,
    /// § 21: a live leaf whose parent is gone or in the compost.
    ParentCleared,
    /// § 21: a sub-page is in its parent's shelf.
    SubpageShelfFollowsParent,
    /// § 21: a live leaf whose shelf is in the compost is at the root
    /// (the app already shows it there).
    ShelfCleared,
    /// § 21: a leaf in the compost whose shelf or parent is not live.
    CompostedLeafDetached,
    /// § 21: a shelf whose parent is gone, in the compost, or in a cycle.
    ShelfParentCleared,
    /// § 21: an image block whose file name is not a bare name.
    ImagePathKept,
}

impl Normalisation {
    /// The spec's name for it: `N1`…`N11`, or `M-<name>` for a change the
    /// migration makes (§ 12, § 21).
    pub fn code(self) -> &'static str {
        match self {
            Self::BlockIds => "N1",
            Self::RichTextRuns => "N2-N3",
            Self::ColourNames => "N4",
            Self::EmptyIsAbsent => "N5",
            Self::PublishedFollowsCreated => "N6",
            Self::EmptyCells => "N7",
            Self::Order => "N8",
            Self::UpdatedAt => "N9",
            Self::LineEndings => "N10",
            Self::InstantsToTheSecond => "N11",
            Self::TabularRowBecameLeaf => "M-tabular-row",
            Self::EntryIdBecameLeafId => "M-entry-id",
            Self::RowPublishDateWins => "M-row-published",
            Self::LeafInSeveralBooks => "M-several-books",
            Self::BoundLeafLeftShelf => "M-bound-leaf-placement",
            Self::ReservedColumnRenamed => "M-reserved-column",
            Self::PageLinkColumnDropped => "M-page-link-column",
            Self::DuplicateColumnRenamed => "M-duplicate-column",
            Self::EmptyColumnNamed => "M-empty-column-name",
            Self::RowTitleWins => "M-row-title",
            Self::RowCreatedFollowsLeaf => "M-row-created",
            Self::RowAndLeafStateJoined => "M-row-leaf-state",
            Self::DanglingRowLeaf => "M-dangling-row-leaf",
            Self::RowsOfCompostedBook => "M-composted-book-rows",
            Self::CreatedAtFromIndex => "M-created-from-index",
            Self::ParentCleared => "M-parent-cleared",
            Self::SubpageShelfFollowsParent => "M-subpage-shelf",
            Self::ShelfCleared => "M-shelf-cleared",
            Self::CompostedLeafDetached => "M-composted-leaf-detached",
            Self::ShelfParentCleared => "M-shelf-parent-cleared",
            Self::ImagePathKept => "M-image-path",
        }
    }

    /// True for the classes of equivalence of § 1.1, which the comparison
    /// meets; false for the changes made before writing.
    pub fn is_equivalence(self) -> bool {
        self.code().starts_with('N')
    }
}

/// How many items each normalisation touched.
pub type NormalisationTally = BTreeMap<Normalisation, u32>;

/// Everything a migration did, and whether the vault can be trusted.
#[derive(Debug, Clone, Default)]
pub struct MigrationReport {
    /// The snapshot taken before anything else (a path outside the vault).
    pub snapshot_path: String,
    /// What the snapshot held.
    pub source: LibraryCounts,
    /// What the vault holds once re-read through a fresh index.
    pub vault: LibraryCounts,
    pub assets: AssetCounts,
    pub mismatches: Vec<Mismatch>,
    pub skipped: Vec<Skipped>,
    pub normalisations: NormalisationTally,
    /// True when this run continued a migration a crash had interrupted.
    pub resumed: bool,
}

impl MigrationReport {
    /// The vault reads back as the library, item by item, and nothing was
    /// left out: the only state in which switching is offered.
    pub fn is_clean(&self) -> bool {
        self.mismatches.is_empty()
            && self.skipped.is_empty()
            && self.assets.missing == 0
            && self.assets.different == 0
    }

    /// Mismatches counted by category (`title`, `blocks: content (…)`…).
    pub fn mismatches_by_category(&self) -> BTreeMap<(ItemKind, String), u32> {
        let mut out = BTreeMap::new();
        for mismatch in &self.mismatches {
            *out.entry((mismatch.kind, mismatch.category())).or_insert(0) += 1;
        }
        out
    }

    /// The report as plain text: counts, categories, ids, codes. Safe to
    /// paste anywhere — it holds no content.
    pub fn render_text(&self, list_ids: bool) -> String {
        use std::fmt::Write;
        let mut out = String::new();
        let counts = |c: &LibraryCounts| {
            format!(
                "leaves {} live + {} compost · books {} live + {} compost ({} rows) · shelves {} live + {} compost",
                c.live_leaves,
                c.composted_leaves,
                c.live_books,
                c.composted_books,
                c.rows,
                c.live_shelves,
                c.composted_shelves
            )
        };
        let _ = writeln!(
            out,
            "verdict   {}",
            if self.is_clean() {
                "CLEAN"
            } else {
                "NOT CLEAN"
            }
        );
        if self.resumed {
            let _ = writeln!(out, "          (continued an interrupted migration)");
        }
        let _ = writeln!(out, "source    {}", counts(&self.source));
        let _ = writeln!(out, "vault     {}", counts(&self.vault));
        let a = &self.assets;
        let _ = writeln!(
            out,
            "assets    copied {} · already there {} · missing {} · different {}",
            a.copied, a.already_there, a.missing, a.different
        );
        if a.heic > 0 {
            let _ = writeln!(
                out,
                "warning   {} HEIC picture(s) copied unchanged; Obsidian does not display them: {}",
                a.heic,
                a.heic_files.join(", ")
            );
        }
        let _ = writeln!(out, "mismatches {}", self.mismatches.len());
        for ((kind, category), n) in self.mismatches_by_category() {
            let _ = writeln!(out, "  {n:>6}  {} · {category}", kind.as_str());
        }
        let _ = writeln!(out, "skipped   {}", self.skipped.len());
        let mut reasons: BTreeMap<(ItemKind, &str), u32> = BTreeMap::new();
        for skipped in &self.skipped {
            *reasons
                .entry((skipped.kind, skipped.reason.as_str()))
                .or_insert(0) += 1;
        }
        for ((kind, reason), n) in reasons {
            let _ = writeln!(out, "  {n:>6}  {} · {reason}", kind.as_str());
        }
        let _ = writeln!(out, "normalisations");
        for (normalisation, n) in &self.normalisations {
            let _ = writeln!(out, "  {n:>6}  {}", normalisation.code());
        }
        if list_ids {
            for m in &self.mismatches {
                let _ = writeln!(out, "mismatch {} {} {}", m.kind.as_str(), m.id, m.field);
            }
            for s in &self.skipped {
                let _ = writeln!(out, "skipped  {} {} {}", s.kind.as_str(), s.id, s.reason);
            }
        }
        out
    }

    pub(crate) fn note(&mut self, normalisation: Normalisation) {
        *self.normalisations.entry(normalisation).or_insert(0) += 1;
    }
}
