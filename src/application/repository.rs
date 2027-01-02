use crate::application::block_text::BlockText;
use crate::application::error::PinkhaError;
use crate::application::text_fold::Query;
use crate::domain::leaf::{Leaf, LeafMeta};
use crate::domain::tag;
use uuid::Uuid;

/// Persistence contract for leaves.
///
/// Any storage backend (SQLite, JSON, in-memory mock) must implement this trait.
/// Use cases depend exclusively on this abstraction — never on a concrete store.
pub trait LeafRepository: Send + Sync {
    /// The live leaf imported from this Notion id, if any (PRO-235).
    ///
    /// `notion_id` is normalised (`normalize_notion_id`). Composted copies
    /// are ignored: the user threw them away, a re-import brings a fresh one.
    /// The default answers "never imported", which is what the in-memory
    /// test doubles mean; the SQLite store overrides it.
    fn find_by_notion_id(&self, _notion_id: &str) -> Result<Option<Uuid>, PinkhaError> {
        Ok(None)
    }

    /// Persists a leaf, creating or replacing it as needed.
    fn save(&self, doc: &Leaf) -> Result<(), PinkhaError>;

    /// Loads the full leaf including all blocks.
    fn load(&self, id: Uuid) -> Result<Leaf, PinkhaError>;

    /// Returns lightweight metadata for all leaves (no blocks loaded).
    fn list(&self) -> Result<Vec<LeafMeta>, PinkhaError>;

    /// Soft-deletes (or permanently removes) a leaf by ID.
    fn delete(&self, id: Uuid) -> Result<(), PinkhaError>;

    /// Moves a leaf into a shelf (or to root if `shelf_id` is None).
    fn move_to_shelf(&self, leaf_id: Uuid, shelf_id: Option<Uuid>) -> Result<(), PinkhaError>;

    /// Lists metadata for leaves in a specific shelf (None = root-level only).
    fn list_by_shelf(&self, shelf_id: Option<Uuid>) -> Result<Vec<LeafMeta>, PinkhaError>;

    /// The tags of each live leaf: those of its text, and those of its `tags`
    /// property where a store has one.
    fn tags_by_leaf(&self) -> Result<Vec<(Uuid, Vec<String>)>, PinkhaError> {
        self.list()?
            .into_iter()
            .map(|meta| Ok((meta.id, tag::tags_of(&self.load(meta.id)?.blocks))))
            .collect()
    }

    /// The blocks of each live leaf that may hold `query`, to search in. A
    /// store that keeps them apart answers without reading any leaf.
    fn block_texts_for(&self, _query: &Query) -> Result<Vec<(Uuid, Vec<BlockText>)>, PinkhaError> {
        self.list()?
            .into_iter()
            .map(|meta| Ok((meta.id, BlockText::of_blocks(&self.load(meta.id)?.blocks))))
            .collect()
    }

    /// Returns metadata for leaves that have been soft-deleted (in the trash).
    /// Sorted newest-deleted first. Empty default impl so existing in-memory
    /// mocks compile without change; production stores override.
    fn list_deleted(&self) -> Result<Vec<LeafMeta>, PinkhaError> {
        Ok(vec![])
    }

    /// Restores a soft-deleted leaf by clearing its `deleted_at`. Returns
    /// `NotFound` when the id doesn't match a soft-deleted leaf.
    fn restore(&self, _id: Uuid) -> Result<(), PinkhaError> {
        Err(PinkhaError::InvalidOperation(
            "restore not supported by this repository".into(),
        ))
    }

    /// Permanently removes a soft-deleted leaf — hard delete after this.
    /// Implementations should refuse when the leaf is still live
    /// (`deleted_at IS NULL`) to prevent accidental data loss.
    fn purge(&self, _id: Uuid) -> Result<(), PinkhaError> {
        Err(PinkhaError::InvalidOperation(
            "purge not supported by this repository".into(),
        ))
    }

    /// Pins or unpins a leaf. Pinning sets `pinned_at` to the current
    /// RFC 3339 timestamp ; unpinning clears it back to `NULL`. The
    /// home view's PINNED section reads these via `list()`. Default
    /// impl errors so in-memory mocks compile until they opt in.
    /// Metadata for a single leaf, sourced from the **indexed columns**.
    ///
    /// The default implementation derives it from a full `load()`, which
    /// cannot see the column-only fields: `LeafMeta::from(&Leaf)` has no
    /// `updated_at` / `created_at` to read off the struct and leaves them
    /// empty. Stores backed by a real table should override this with a
    /// single-row projection so the result matches what `list()` returns
    /// for the same leaf — callers legitimately expect the two to agree.
    fn load_meta(&self, id: Uuid) -> Result<LeafMeta, PinkhaError> {
        Ok(LeafMeta::from(&self.load(id)?))
    }

    fn set_pinned(&self, _leaf_id: Uuid, _pinned: bool) -> Result<(), PinkhaError> {
        Err(PinkhaError::InvalidOperation(
            "set_pinned not supported by this repository".into(),
        ))
    }

    /// Bulk-rewrites the manual sort index. The first id in
    /// `ordered_ids` gets index 0, the second gets 1, and so on. Used
    /// by the drag-and-drop reorder UI in the PINNED section and the
    /// "All" section's manual sort mode.
    fn set_manual_order(&self, _ordered_ids: &[Uuid]) -> Result<(), PinkhaError> {
        Err(PinkhaError::InvalidOperation(
            "set_manual_order not supported by this repository".into(),
        ))
    }

    /// Drops every leaf's own reader settings, so each one renders with
    /// the app-wide default again. Returns how many leaves had some.
    ///
    /// The default goes leaf by leaf through `load` / `save`; a store
    /// backed by a table should override it with one statement.
    fn clear_all_reader_settings(&self) -> Result<u32, PinkhaError> {
        let mut cleared = 0;
        for meta in self.list()? {
            let mut leaf = self.load(meta.id)?;
            if leaf.reader_settings.take().is_some() {
                self.save(&leaf)?;
                cleared += 1;
            }
        }
        Ok(cleared)
    }

    /// Drops every leaf's own rendering — its theme AND its reader
    /// settings — so each one follows the app-wide default again (« Apply
    /// to all leaves » of the Customize Theme sheet). Returns how many
    /// leaves had either.
    ///
    /// Same shape as [`Self::clear_all_reader_settings`]: the default goes
    /// leaf by leaf through `load` / `save`, so a store with a guard (the
    /// vault's, PHASE-2-VAULT-APP § 4.3) applies it to each write; a store
    /// backed by a table should override it with one statement.
    ///
    /// A leaf the guard refuses (its file changed elsewhere while an editor
    /// holds it) is left as it is and not counted: the editor will offer
    /// its own choice for it, and one such leaf must not stop the others.
    fn clear_all_rendering_overrides(&self) -> Result<u32, PinkhaError> {
        let mut cleared = 0;
        for meta in self.list()? {
            let mut leaf = self.load(meta.id)?;
            let had_theme = leaf.theme.take().is_some();
            let had_settings = leaf.reader_settings.take().is_some();
            if !(had_theme || had_settings) {
                continue;
            }
            match self.save(&leaf) {
                Ok(()) => cleared += 1,
                Err(PinkhaError::Conflict { .. }) => {}
                Err(other) => return Err(other),
            }
        }
        Ok(cleared)
    }
}
