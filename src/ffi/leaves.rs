//! Leaf, block and search operations on the [`PinkhaApi`] facade.

use crate::application::use_cases;
use crate::domain::leaf::BlockContent;

use super::types::{
    BlockSearchHitFfi, BookMetaFfi, LeafBookContextFfi, LeafMetaFfi, ShelfMetaFfi,
    book_meta_to_ffi, leaf_meta_to_ffi, shelf_meta_to_ffi,
};
use super::validation::{get_block_id, parse_json, parse_uuid, parse_uuids, validate_string};
use super::{PinkhaApi, PinkhaError};

impl PinkhaApi {
    // ── Leaves ─────────────────────────────────────────────

    /// Creates a new leaf with the given plain-text title.
    /// Returns the UUID string of the created leaf.
    pub fn create_leaf(&self, title: String) -> Result<String, PinkhaError> {
        validate_string(&title, "title")?;
        let doc = use_cases::create_leaf(&self.uow(), &title).map_err(PinkhaError::from)?;
        Ok(doc.id.to_string())
    }

    /// Returns the full leaf as a JSON string (decodable as `LeafFfi` in Swift).
    ///
    /// On a vault this is the editor's load (PHASE-2-VAULT-APP § 4.3): the
    /// text served is remembered, and a later edit of this leaf made after
    /// another app changed its file is refused with `Conflict`.
    pub fn get_leaf_json(&self, id: String) -> Result<String, PinkhaError> {
        let uuid = parse_uuid(&id)?;
        let doc = match &self.backend {
            super::Backend::Vault { store } => store.load_for_editing(uuid)?,
            super::Backend::Classic { .. } => {
                use_cases::get_leaf(&self.uow(), uuid).map_err(PinkhaError::from)?
            }
        };
        serde_json::to_string(&doc).map_err(|e| PinkhaError::Storage {
            detail: e.to_string(),
        })
    }

    /// Returns lightweight metadata for all non-deleted leaves.
    pub fn list_leaves(&self) -> Result<Vec<LeafMetaFfi>, PinkhaError> {
        let metas = use_cases::list_leaves(&self.uow()).map_err(PinkhaError::from)?;
        Ok(metas.into_iter().map(leaf_meta_to_ffi).collect())
    }

    /// Soft-deletes the leaf identified by `id`.
    pub fn delete_leaf(&self, id: String) -> Result<(), PinkhaError> {
        let uuid = parse_uuid(&id)?;
        use_cases::delete_leaf(&self.uow(), uuid).map_err(PinkhaError::from)
    }

    /// Soft-deletes every leaf. Returns the number of leaves deleted.
    pub fn delete_all_leaves(&self) -> Result<u32, PinkhaError> {
        let metas = use_cases::list_leaves(&self.uow()).map_err(PinkhaError::from)?;
        let count = metas.len() as u32;
        for meta in metas {
            use_cases::delete_leaf(&self.uow(), meta.id).map_err(PinkhaError::from)?;
        }
        Ok(count)
    }

    /// Replaces the leaf title with a plain-text string parsed into inline
    /// spans. The rows bound to the leaf follow (#542).
    pub fn update_leaf_title(&self, id: String, new_title: String) -> Result<(), PinkhaError> {
        validate_string(&new_title, "new_title")?;
        let uuid = parse_uuid(&id)?;
        self.edit_leaf(uuid, |uow| {
            use_cases::update_leaf_title_with_rows(uow, uuid, &new_title)
        })
    }

    /// Sets or clears the cover of a leaf.
    pub fn update_leaf_cover(&self, id: String, cover: Option<String>) -> Result<(), PinkhaError> {
        if let Some(c) = cover.as_deref() {
            validate_string(c, "cover")?;
        }
        let uuid = parse_uuid(&id)?;
        self.edit_leaf(uuid, |uow| use_cases::update_leaf_cover(uow, uuid, cover))
    }

    /// Sets or clears the page icon. Accepts an emoji, a local cover-dir
    /// filename, or a remote URL — the renderer picks the right strategy.
    pub fn update_leaf_icon(&self, id: String, icon: Option<String>) -> Result<(), PinkhaError> {
        if let Some(i) = icon.as_deref() {
            validate_string(i, "icon")?;
        }
        let uuid = parse_uuid(&id)?;
        self.edit_leaf(uuid, |uow| use_cases::update_leaf_icon(uow, uuid, icon))
    }

    /// Sets (or clears with `None`) the per-leaf accent color name
    /// (e.g. `"red"`, `"teal"`). Same naming scheme as `set_block_color`.
    /// When set, the editor renders its chrome in this color instead
    /// of the app-wide accent; `None` falls back to the global accent.
    pub fn update_leaf_accent_color(
        &self,
        id: String,
        accent_color: Option<String>,
    ) -> Result<(), PinkhaError> {
        if let Some(c) = accent_color.as_deref() {
            validate_string(c, "accent_color")?;
        }
        let uuid = parse_uuid(&id)?;
        self.edit_leaf(uuid, |uow| {
            use_cases::update_leaf_accent_color(uow, uuid, accent_color)
        })
    }

    /// Sets the read-only lock on a leaf. Used by the editor toggle and
    /// auto-applied by data-extract imports (Notion/Bear/Craft) which lock
    /// new leaves by default — the user reads first, unlocks before
    /// editing imported content.
    pub fn update_leaf_locked(&self, id: String, locked: bool) -> Result<(), PinkhaError> {
        let uuid = parse_uuid(&id)?;
        self.edit_leaf(uuid, |uow| use_cases::update_leaf_locked(uow, uuid, locked))
    }

    /// Overrides the leaf's user-editable `published_at`.
    /// Empty string resets it to the default "follow `created_at`"
    /// behaviour. Mirrors `update_entry_published_at` on Entry.
    pub fn update_leaf_published_at(
        &self,
        id: String,
        new_published_at: String,
    ) -> Result<(), PinkhaError> {
        let uuid = parse_uuid(&id)?;
        if new_published_at.len() > 64 {
            return Err(PinkhaError::InvalidOperation {
                detail: "published_at too long".to_string(),
            });
        }
        self.edit_leaf(uuid, |uow| {
            // The rows bound to the leaf follow (#528).
            use_cases::update_leaf_published_at_with_rows(uow, uuid, new_published_at)
        })
    }

    /// Pins or unpins a leaf. The home view's PINNED section surfaces
    /// pinned leaves at the top, sorted by `pinned_at` desc.
    pub fn set_leaf_pinned(&self, id: String, pinned: bool) -> Result<(), PinkhaError> {
        let uuid = parse_uuid(&id)?;
        use_cases::set_leaf_pinned(&self.uow(), uuid, pinned).map_err(PinkhaError::from)
    }

    /// Bulk-rewrites the manual sort index : first id gets index 0,
    /// second gets 1, etc. Called from the drag-and-drop reorder UI.
    pub fn set_leaves_manual_order(&self, ordered_ids: Vec<String>) -> Result<(), PinkhaError> {
        let uuids = parse_uuids(ordered_ids)?;
        use_cases::set_leaves_manual_order(&self.uow(), &uuids).map_err(PinkhaError::from)
    }

    /// Re-inserts a whole block subtree at `index` under `parent_id`
    /// (`None` = top level), preserving its ids, attributes and children.
    ///
    /// Inverse of `delete_block`, which removes a block *and its subtree*.
    /// `add_block` can't undo that — it appends a bare `BlockContent` at the
    /// root, so nesting, colour, background colour and writing direction are
    /// all lost. Takes a full `Block` JSON rather than a `BlockContent`.
    pub fn insert_block_tree(
        &self,
        leaf_id: String,
        block_json: String,
        parent_id: Option<String>,
        index: u32,
    ) -> Result<(), PinkhaError> {
        let uuid = parse_uuid(&leaf_id)?;
        let parent = parent_id.as_deref().map(parse_uuid).transpose()?;
        let block: crate::domain::leaf::Block = parse_json(&block_json)?;
        self.edit_leaf(uuid, |uow| {
            use_cases::insert_block_tree(uow, uuid, block, parent, index as usize)
        })
    }

    /// Appends a block to a leaf. `block_content_json` must be a JSON-encoded
    /// [`BlockContent`]. Returns the UUID string of the newly created block.
    pub fn add_block(
        &self,
        leaf_id: String,
        block_content_json: String,
    ) -> Result<String, PinkhaError> {
        let uuid = parse_uuid(&leaf_id)?;
        let content: BlockContent = parse_json(&block_content_json)?;
        let doc = self.edit_leaf(uuid, |uow| use_cases::add_block(uow, uuid, content))?;
        doc.blocks
            .last()
            .map(|b| b.id.to_string())
            .ok_or_else(|| PinkhaError::InvalidOperation {
                detail: "block not found after insertion".to_string(),
            })
    }

    /// Replaces the content of an existing block. `content_json` must be a
    /// JSON-encoded [`BlockContent`].
    pub fn update_block(
        &self,
        leaf_id: String,
        block_id: String,
        content_json: String,
    ) -> Result<(), PinkhaError> {
        let leaf_uuid = parse_uuid(&leaf_id)?;
        let block_uuid = parse_uuid(&block_id)?;
        let content: BlockContent = parse_json(&content_json)?;
        self.edit_leaf(leaf_uuid, |uow| {
            use_cases::update_block(uow, leaf_uuid, block_uuid, content)
        })
    }

    /// Sets the block-level *background* color, or clears it when `color`
    /// is `None`. Independent from [`set_block_color`] — colors a soft
    /// tinted band behind the whole block (highlight style).
    pub fn set_block_background_color(
        &self,
        leaf_id: String,
        block_id: String,
        background_color: Option<String>,
    ) -> Result<(), PinkhaError> {
        if let Some(c) = background_color.as_deref() {
            validate_string(c, "background_color")?;
        }
        let leaf_uuid = parse_uuid(&leaf_id)?;
        let block_uuid = parse_uuid(&block_id)?;
        self.edit_leaf(leaf_uuid, |uow| {
            use_cases::set_block_background_color(uow, leaf_uuid, block_uuid, background_color)
        })
    }

    /// Sets the per-block writing direction (`"ltr"` / `"rtl"`), or
    /// clears with `None` to inherit the leaf-level setting.
    pub fn set_block_text_direction(
        &self,
        leaf_id: String,
        block_id: String,
        text_direction: Option<String>,
    ) -> Result<(), PinkhaError> {
        if let Some(d) = text_direction.as_deref() {
            validate_string(d, "text_direction")?;
        }
        let leaf_uuid = parse_uuid(&leaf_id)?;
        let block_uuid = parse_uuid(&block_id)?;
        self.edit_leaf(leaf_uuid, |uow| {
            use_cases::set_block_text_direction(uow, leaf_uuid, block_uuid, text_direction)
        })
    }

    /// What is in a task's box, as in Markdown: ` `, `x`, `/`, `-`…
    pub fn set_task_state(
        &self,
        leaf_id: String,
        block_id: String,
        state: String,
    ) -> Result<(), PinkhaError> {
        let leaf = parse_uuid(&leaf_id)?;
        let block = parse_uuid(&block_id)?;
        let mut characters = state.chars();
        let (Some(state), None) = (characters.next(), characters.next()) else {
            return Err(PinkhaError::InvalidOperation {
                detail: "a task's box holds one character".to_string(),
            });
        };
        self.edit_leaf(leaf, |uow| {
            use_cases::set_task_state(uow, leaf, block, state)
        })
    }

    /// The number a numbered item's list starts at; `None` goes on with the
    /// list before it.
    pub fn set_list_start(
        &self,
        leaf_id: String,
        block_id: String,
        start: Option<u32>,
    ) -> Result<(), PinkhaError> {
        let leaf = parse_uuid(&leaf_id)?;
        let block = parse_uuid(&block_id)?;
        self.edit_leaf(leaf, |uow| {
            use_cases::set_list_start(uow, leaf, block, start)
        })
    }

    /// Sets the per-leaf writing direction (`"ltr"` / `"rtl"`), or
    /// clears with `None` to let the system locale decide. The chosen
    /// direction is the default for every block in the doc.
    pub fn update_leaf_text_direction(
        &self,
        id: String,
        text_direction: Option<String>,
    ) -> Result<(), PinkhaError> {
        if let Some(d) = text_direction.as_deref() {
            validate_string(d, "text_direction")?;
        }
        let uuid = parse_uuid(&id)?;
        self.edit_leaf(uuid, |uow| {
            use_cases::update_leaf_text_direction(uow, uuid, text_direction)
        })
    }

    /// Sets the per-leaf theme name, or clears with `None` to
    /// inherit from `AppSettings.theme`.
    pub fn update_leaf_theme(&self, id: String, theme: Option<String>) -> Result<(), PinkhaError> {
        if let Some(t) = theme.as_deref() {
            validate_string(t, "theme")?;
        }
        let uuid = parse_uuid(&id)?;
        self.edit_leaf(uuid, |uow| use_cases::update_leaf_theme(uow, uuid, theme))
    }

    /// Persists the leaf's reader-settings bundle: font scale, family,
    /// bold, line/letter/word spacing, margin, justify, dark variant and
    /// the custom-layout flag. Pass an empty / `None` JSON to reset to the
    /// theme's factory defaults. The blob is serialised as JSON and stored
    /// on the leaf's row.
    ///
    /// (Rewrapped so no line starts with `+` — clippy reads that as an
    /// unindented markdown list item and fails the `-D warnings` gate.)
    pub fn update_leaf_reader_settings(
        &self,
        id: String,
        settings_json: Option<String>,
    ) -> Result<(), PinkhaError> {
        use crate::domain::leaf::ReaderSettings;
        let uuid = parse_uuid(&id)?;
        let settings: Option<ReaderSettings> = match settings_json {
            None => None,
            Some(raw) => Some(parse_json::<ReaderSettings>(&raw)?),
        };
        self.edit_leaf(uuid, |uow| {
            use_cases::update_leaf_reader_settings(uow, uuid, settings)
        })
    }

    /// Puts every leaf back on the app-wide default rendering and returns
    /// how many leaves had their own settings. One statement, not one
    /// crossing per leaf.
    pub fn reset_all_reader_settings(&self) -> Result<u32, PinkhaError> {
        use_cases::reset_all_reader_settings(&self.uow()).map_err(PinkhaError::from)
    }

    /// « Apply to all leaves »: every leaf drops its own theme and reader
    /// settings and follows the app-wide default. Returns how many leaves
    /// had either. One statement on SQLite; leaf by leaf, through the
    /// store and its guard, on a vault.
    pub fn reset_all_leaf_rendering(&self) -> Result<u32, PinkhaError> {
        use_cases::reset_all_leaf_rendering(&self.uow()).map_err(PinkhaError::from)
    }

    /// Sets the block-level text color, or clears it when `color` is `None`.
    ///
    /// Color is a color name like `"red"` / `"blue"` / `"green"` etc. — the
    /// rendering layer maps the name to a concrete value. Inline color styles
    /// on individual spans always override the block color.
    pub fn set_block_color(
        &self,
        leaf_id: String,
        block_id: String,
        color: Option<String>,
    ) -> Result<(), PinkhaError> {
        if let Some(c) = color.as_deref() {
            validate_string(c, "color")?;
        }
        let leaf_uuid = parse_uuid(&leaf_id)?;
        let block_uuid = parse_uuid(&block_id)?;
        self.edit_leaf(leaf_uuid, |uow| {
            use_cases::set_block_color(uow, leaf_uuid, block_uuid, color)
        })
    }

    /// Removes a block (and all its children) from a leaf.
    pub fn delete_block(&self, leaf_id: String, block_id: String) -> Result<(), PinkhaError> {
        let leaf_uuid = parse_uuid(&leaf_id)?;
        let block_uuid = parse_uuid(&block_id)?;
        self.edit_leaf(leaf_uuid, |uow| {
            use_cases::delete_block(uow, leaf_uuid, block_uuid)
        })
    }

    /// Duplicates a block (and all its children, with fresh UUIDs) and
    /// inserts the clone right after the original at the same level.
    /// Returns the new top-level block id so the UI can focus / scroll
    /// to it.
    pub fn duplicate_block(
        &self,
        leaf_id: String,
        block_id: String,
    ) -> Result<String, PinkhaError> {
        let leaf_uuid = parse_uuid(&leaf_id)?;
        let block_uuid = parse_uuid(&block_id)?;
        self.edit_leaf(leaf_uuid, |uow| {
            use_cases::duplicate_block(uow, leaf_uuid, block_uuid).map(|id| id.to_string())
        })
    }

    /// Reorders the root-level blocks of a leaf according to `order`.
    /// Blocks not mentioned in `order` are appended at the end.
    pub fn reorder_blocks(&self, leaf_id: String, order: Vec<String>) -> Result<(), PinkhaError> {
        let leaf_uuid = parse_uuid(&leaf_id)?;
        let uuids = parse_uuids(order)?;
        self.edit_leaf(leaf_uuid, |uow| {
            use_cases::reorder_blocks(uow, leaf_uuid, uuids)
        })
    }

    /// Appends a child block under `parent_id`. Returns the new block UUID string.
    pub fn add_child_block(
        &self,
        leaf_id: String,
        parent_id: String,
        block_content_json: String,
    ) -> Result<String, PinkhaError> {
        let leaf_uuid = parse_uuid(&leaf_id)?;
        let parent_uuid = parse_uuid(&parent_id)?;
        let content: BlockContent = parse_json(&block_content_json)?;
        self.edit_leaf(leaf_uuid, |uow| {
            use_cases::add_child_block(uow, leaf_uuid, parent_uuid, content).map(get_block_id)
        })
    }

    /// Reorders the children of `parent_id` according to `order`.
    pub fn reorder_child_blocks(
        &self,
        leaf_id: String,
        parent_id: String,
        order: Vec<String>,
    ) -> Result<(), PinkhaError> {
        let leaf_uuid = parse_uuid(&leaf_id)?;
        let parent_uuid = parse_uuid(&parent_id)?;
        let uuids = parse_uuids(order)?;
        self.edit_leaf(leaf_uuid, |uow| {
            use_cases::reorder_child_blocks(uow, leaf_uuid, parent_uuid, uuids)
        })
    }

    /// Moves a block to a new parent. Pass `None` for `new_parent_id` to move
    /// the block to the leaf root.
    pub fn move_block(
        &self,
        leaf_id: String,
        block_id: String,
        new_parent_id: Option<String>,
    ) -> Result<(), PinkhaError> {
        let leaf_uuid = parse_uuid(&leaf_id)?;
        let block_uuid = parse_uuid(&block_id)?;
        let parent_uuid = new_parent_id.as_deref().map(parse_uuid).transpose()?;
        self.edit_leaf(leaf_uuid, |uow| {
            use_cases::move_block(uow, leaf_uuid, block_uuid, parent_uuid)
        })
    }

    /// Indents a block — moves it under the previous sibling at the same
    /// level. Fails with `InvalidOperation` when the block is the first of
    /// its level (nothing to indent under).
    pub fn indent_block(&self, leaf_id: String, block_id: String) -> Result<(), PinkhaError> {
        let leaf_uuid = parse_uuid(&leaf_id)?;
        let block_uuid = parse_uuid(&block_id)?;
        self.edit_leaf(leaf_uuid, |uow| {
            use_cases::indent_block(uow, leaf_uuid, block_uuid)
        })
    }

    /// Outdents a block — moves it out of its current parent up to the
    /// grandparent level, inserted right after the former parent. Fails with
    /// `InvalidOperation` when the block is already at the leaf root.
    pub fn outdent_block(&self, leaf_id: String, block_id: String) -> Result<(), PinkhaError> {
        let leaf_uuid = parse_uuid(&leaf_id)?;
        let block_uuid = parse_uuid(&block_id)?;
        self.edit_leaf(leaf_uuid, |uow| {
            use_cases::outdent_block(uow, leaf_uuid, block_uuid)
        })
    }

    /// Searches leaf titles for `query` (case-insensitive).
    pub fn search_leaves(&self, query: String) -> Result<Vec<LeafMetaFfi>, PinkhaError> {
        validate_string(&query, "query")?;
        let metas = use_cases::search_leaves(&self.uow(), &query).map_err(PinkhaError::from)?;
        Ok(metas.into_iter().map(leaf_meta_to_ffi).collect())
    }

    /// Full-text search across all block content in all leaves (case-insensitive).
    pub fn search_in_blocks(&self, query: String) -> Result<Vec<LeafMetaFfi>, PinkhaError> {
        validate_string(&query, "query")?;
        let metas = use_cases::search_in_blocks(&self.uow(), &query).map_err(PinkhaError::from)?;
        Ok(metas.into_iter().map(leaf_meta_to_ffi).collect())
    }

    /// Case-insensitive search across book titles.
    pub fn search_books(&self, query: String) -> Result<Vec<BookMetaFfi>, PinkhaError> {
        validate_string(&query, "query")?;
        let metas = use_cases::search_books(&self.uow(), &query).map_err(PinkhaError::from)?;
        Ok(metas.into_iter().map(book_meta_to_ffi).collect())
    }

    /// Block-content search returning each match together with a short
    /// preview snippet (~40 chars before / 80 after the term).
    pub fn search_in_blocks_with_snippets(
        &self,
        query: String,
    ) -> Result<Vec<BlockSearchHitFfi>, PinkhaError> {
        validate_string(&query, "query")?;
        let hits = use_cases::search_in_blocks_with_snippets(&self.uow(), &query)
            .map_err(PinkhaError::from)?;
        Ok(hits
            .into_iter()
            .map(|h| BlockSearchHitFfi {
                doc: leaf_meta_to_ffi(h.doc),
                block_id: h.block_id.to_string(),
                snippet: h.snippet,
                match_start: h.match_start,
                match_len: h.match_len,
            })
            .collect())
    }

    /// Case-insensitive search across shelf names.
    pub fn search_shelves(&self, query: String) -> Result<Vec<ShelfMetaFfi>, PinkhaError> {
        validate_string(&query, "query")?;
        let metas = use_cases::search_shelves(&self.uow(), &query).map_err(PinkhaError::from)?;
        Ok(metas.into_iter().map(shelf_meta_to_ffi).collect())
    }

    // ── Trash (soft-deleted leaves) ────────────────────────────────────────

    /// Lists soft-deleted leaves (the trash). Newest-deleted first.
    pub fn list_deleted_leaves(&self) -> Result<Vec<LeafMetaFfi>, PinkhaError> {
        let metas = use_cases::list_deleted_leaves(&self.uow()).map_err(PinkhaError::from)?;
        Ok(metas.into_iter().map(leaf_meta_to_ffi).collect())
    }

    /// Restores a soft-deleted leaf.
    pub fn restore_leaf(&self, id: String) -> Result<(), PinkhaError> {
        let uuid = parse_uuid(&id)?;
        use_cases::restore_leaf(&self.uow(), uuid).map_err(PinkhaError::from)
    }

    /// Permanently deletes a soft-deleted leaf (purge from trash).
    pub fn purge_leaf(&self, id: String) -> Result<(), PinkhaError> {
        let uuid = parse_uuid(&id)?;
        use_cases::purge_leaf(&self.uow(), uuid).map_err(PinkhaError::from)?;
        self.forget_purged_recents();
        Ok(())
    }

    /// Returns lightweight metadata for a single leaf — title, icon,
    /// cover, timestamps — without the block tree. Prefer this over
    /// `get_leaf_json` when only the chrome is needed (e.g. showing
    /// a linked doc's icon next to a book row).
    pub fn get_leaf_meta(&self, id: String) -> Result<LeafMetaFfi, PinkhaError> {
        let uuid = parse_uuid(&id)?;
        use_cases::get_leaf_meta(&self.uow(), uuid)
            .map(leaf_meta_to_ffi)
            .map_err(PinkhaError::from)
    }

    /// The book `leaf_id` turns the pages of, with that book's leaves in
    /// the order the book shows them now (its last active view) — `None`
    /// for a leaf no book binds. One
    /// crossing, so whatever opens a leaf can decide to page it.
    pub fn leaf_book_context(
        &self,
        leaf_id: String,
    ) -> Result<Option<LeafBookContextFfi>, PinkhaError> {
        let uuid = parse_uuid(&leaf_id)?;
        let context = use_cases::leaf_book_context(&self.uow(), uuid).map_err(PinkhaError::from)?;
        Ok(context.map(Into::into))
    }

    /// [`Self::leaf_book_context`] in the book a page turn just crossed
    /// into. `None` when that book does not bind the leaf.
    pub fn leaf_context_in_book(
        &self,
        leaf_id: String,
        book_id: String,
    ) -> Result<Option<LeafBookContextFfi>, PinkhaError> {
        let leaf = parse_uuid(&leaf_id)?;
        let book = parse_uuid(&book_id)?;
        let context =
            use_cases::leaf_context_in_book(&self.uow(), leaf, book).map_err(PinkhaError::from)?;
        Ok(context.map(Into::into))
    }
}
