//! Leaves: one `.md` file each (§ 2, § 4–8), discarded into `.trash/`.

use uuid::Uuid;

use super::EntryKind;
use super::index::{Index, LeafRecord, Place};
use super::paths::{self, in_compost, out_of_compost};
use super::write::{Ctx, LeafWrite, RowWrite};
use super::{MarkdownVaultStore, Vault, fingerprint, now, plain};
use crate::application::block_text::BlockText;
use crate::application::error::PinkhaError;
use crate::application::repository::LeafRepository;
use crate::application::text_fold::Query;
use crate::domain::leaf::{Leaf, LeafMeta};
use crate::infrastructure::vault::file_name::file_stem_for_title;

/// `title (suffix)`: the name of a copy kept beside its original.
fn suffixed(
    title: &[crate::domain::leaf::InlineText],
    suffix: &str,
) -> Vec<crate::domain::leaf::InlineText> {
    let mut out = title.to_vec();
    out.push(crate::domain::leaf::InlineText {
        content: format!(" ({suffix})"),
        styles: vec![],
    });
    out
}

fn live_leaf(index: &Index, id: Uuid) -> Result<LeafRecord, PinkhaError> {
    index
        .leaf(id)?
        .filter(|r| r.place == Place::Live)
        .ok_or(PinkhaError::NotFound(id))
}

impl Vault<'_> {
    /// « Keep both » for the version the editor holds: a new leaf beside
    /// the original, which is not touched (PHASE-2-VAULT-APP § 4.4).
    pub(crate) fn keep_both(&self, leaf: &Leaf, suffix: &str) -> Result<Uuid, PinkhaError> {
        let original = self.live_leaf(leaf.id)?;
        let dir = paths::parent(&original.path).to_string();
        let mut copy = leaf.clone();
        copy.id = Uuid::new_v4();
        copy.title = suffixed(&leaf.title, suffix);
        // The copy is not the page Notion knows, nor pinned in its place.
        copy.notion_id = None;
        copy.pinned_at = None;
        copy.manual_order = None;
        Ok(self.save_leaf(&copy, None, Some(&dir))?.id)
    }

    /// « Keep both » for another version of a leaf's file: its text beside
    /// the original, every block byte for byte; only its id (new) and its
    /// title (suffixed) are rewritten.
    pub(crate) fn keep_version_copy(
        &self,
        id: Uuid,
        text: &str,
        suffix: &str,
    ) -> Result<Uuid, PinkhaError> {
        let original = self.live_leaf(id)?;
        let dir = paths::parent(&original.path).to_string();
        let ctx = self.container_of(&dir)?;
        let title = self
            .parse_text(text, &original.path, &original.id_path, &ctx, None)?
            .leaf
            .title;
        let title = suffixed(&title, suffix);
        let path = self.unique_leaf_path(&dir, &file_stem_for_title(&plain(&title)), None)?;
        // First the bytes as they are, then the rewrite that gives the copy
        // its own id: the rewrite starts from the file it replaces.
        self.fs.write_atomic(&path, text)?;
        let mut parsed = self.parse_text(text, &path, &path, &ctx, None)?;
        parsed.source.claim_id();
        let mut leaf = parsed.leaf.clone();
        leaf.id = Uuid::new_v4();
        leaf.title = title;
        leaf.notion_id = None;
        let record = self.write_leaf_file(LeafWrite {
            path,
            leaf,
            previous: Some(parsed),
            place: Place::Live,
            deleted_at: None,
            ctx,
            row: None,
        })?;
        Ok(record.id)
    }

    pub(crate) fn live_leaf(&self, id: Uuid) -> Result<LeafRecord, PinkhaError> {
        live_leaf(self.index, id)
    }

    /// A live leaf's record and the text its file holds now. A file moved
    /// or renamed outside the app is found again by its id (§ 5.1) — its
    /// folder first, then the whole vault (PHASE-2 § 7.1).
    fn read_live_leaf(&self, id: Uuid) -> Result<(LeafRecord, String), PinkhaError> {
        let mut record = self.live_leaf(id)?;
        if self.fs.kind(&record.path)? != Some(EntryKind::File) {
            self.refresh(Some(&[paths::parent(&record.path).to_string()]))?;
            if self.live_leaf(id).is_err() {
                self.refresh(None)?;
            }
            record = self.live_leaf(id)?;
        }
        let text = self.fs.read(&record.path)?;
        Ok((record, text))
    }

    /// The guard of § 4.3, met **before** an edit reads the leaf: when the
    /// file no longer holds the text the editor was served, the edit is a
    /// conflict. Met only at the save, it comes too late for a block edit:
    /// the ids of blocks without `^id` derive from their position, a text
    /// changed elsewhere deals them again, and the edit misses its block
    /// first (PHASE-2-VAULT-APP § 4.5).
    pub(crate) fn ensure_still_served(&self, id: Uuid, served: &str) -> Result<(), PinkhaError> {
        let (_, text) = self.read_live_leaf(id)?;
        if fingerprint(&text) != served {
            return Err(PinkhaError::Conflict { leaf_id: id });
        }
        Ok(())
    }

    pub(crate) fn load_leaf(&self, id: Uuid) -> Result<Leaf, PinkhaError> {
        let (record, text) = self.read_live_leaf(id)?;
        if fingerprint(&text) != record.fingerprint {
            // Changed outside the app: the index catches up on the way.
            let parsed = self.parse_text(
                &text,
                &record.path,
                &record.id_path,
                &Ctx::of(&record),
                Some(id),
            )?;
            let (mut fresh, targets) = self.record_from(
                &parsed,
                &text,
                &record.path,
                Place::Live,
                &Ctx::of(&record),
                None,
                &super::time_text(self.fs.modified(&record.path)?),
                &record.created_at,
            )?;
            fresh.has_stored_id = record.has_stored_id;
            fresh.id_path = record.id_path.clone();
            self.index.put_leaf(&fresh)?;
            self.index_links(id, &targets)?;
            return Ok(parsed.leaf);
        }
        Ok(self.parse_record_text(&record, &text)?.leaf)
    }

    /// The leaf and its fingerprint, when its file is where the index says
    /// and holds the text the index knows: the ordinary case, which has
    /// nothing to write. `None` for [`Vault::load_leaf`] to sort out.
    pub(crate) fn load_known_leaf(&self, id: Uuid) -> Result<Option<(Leaf, String)>, PinkhaError> {
        let record = self.live_leaf(id)?;
        if self.fs.kind(&record.path)? != Some(EntryKind::File) {
            return Ok(None);
        }
        let text = self.fs.read(&record.path)?;
        if fingerprint(&text) != record.fingerprint {
            return Ok(None);
        }
        let leaf = self.parse_record_text(&record, &text)?.leaf;
        Ok(Some((leaf, record.fingerprint)))
    }

    /// Where a saved leaf belongs: under its parent, in its shelf, in the
    /// book it is a row of, or at the root.
    fn target_dir(&self, leaf: &Leaf, record: Option<&LeafRecord>) -> Result<String, PinkhaError> {
        if let Some(parent) = leaf.parent_leaf_id
            && let Some(parent) = self.index.leaf(parent)?.filter(|r| r.place == Place::Live)
        {
            return Ok(paths::subpage_dir(&parent.path).to_string());
        }
        if let Some(shelf) = leaf.shelf_id
            && let Some(shelf) = self.index.shelf(shelf)?.filter(|s| s.place == Place::Live)
        {
            return Ok(shelf.path);
        }
        if let Some(record) = record.filter(|r| r.place == Place::Live) {
            // A row stays in its book; a container that no longer exists
            // moves nothing.
            if record.book_id.is_some() || leaf.shelf_id.is_some() || leaf.parent_leaf_id.is_some()
            {
                return Ok(paths::parent(&record.path).to_string());
            }
        }
        Ok(String::new())
    }

    /// Saves a leaf: moves or renames its file when its place or its title
    /// changed (rewriting the links to it), then writes it from its source.
    pub(crate) fn save_leaf(
        &self,
        leaf: &Leaf,
        row: Option<RowWrite<'_>>,
        dir: Option<&str>,
    ) -> Result<LeafRecord, PinkhaError> {
        let mut record = self.index.leaf(leaf.id)?;
        let guard = self
            .guard
            .borrow_mut()
            .take_if(|(id, _)| *id == leaf.id)
            .map(|(_, served)| served);
        if record.as_ref().is_some_and(|r| r.place == Place::Compost) {
            // As in the SQLite store, saving a discarded leaf brings it back.
            record = Some(self.restore_leaf(leaf.id, dir)?);
        } else if let (Some(served), Some(live)) = (&guard, &record) {
            // The guard of § 4.3: the editor's model was built from the
            // text it was served; a file that holds anything else changed
            // elsewhere, and rewriting it would undo that change silently.
            let text = self.fs.read(&live.path)?;
            if fingerprint(&text) != *served {
                return Err(PinkhaError::Conflict { leaf_id: leaf.id });
            }
        }
        let target = match dir {
            Some(dir) => dir.to_string(),
            None => self.target_dir(leaf, record.as_ref())?,
        };
        let wanted = file_stem_for_title(&plain(&leaf.title));
        let (path, previous) = match record {
            None => (self.unique_leaf_path(&target, &wanted, None)?, None),
            Some(record) => {
                let previous = self.parse_record(&record)?;
                let stem = paths::leaf_stem(paths::file_name(&record.path)).unwrap_or_default();
                if paths::parent(&record.path) == target && Self::stem_suits(stem, &wanted) {
                    (record.path, Some(previous))
                } else {
                    let own =
                        (paths::parent(&record.path) == target).then_some(record.path.as_str());
                    let new_path = self.unique_leaf_path(&target, &wanted, own)?;
                    let mut affected = vec![record.id];
                    affected.extend(
                        self.index
                            .leaves_under(paths::subpage_dir(&record.path))?
                            .iter()
                            .map(|r| r.id),
                    );
                    self.with_backlinks(&affected, &[record.id], || {
                        self.relocate_leaf(&record, &new_path)
                    })?;
                    (new_path, Some(previous))
                }
            }
        };
        let mut leaf = leaf.clone();
        if leaf.created_at.as_deref().is_none_or(str::is_empty) {
            leaf.created_at = previous
                .as_ref()
                .and_then(|p| p.leaf.created_at.clone())
                .or_else(|| Some(now()));
        }
        let ctx = self.container_of(paths::parent(&path))?;
        leaf.shelf_id = ctx.shelf;
        leaf.parent_leaf_id = ctx.parent;
        self.write_leaf_file(LeafWrite {
            path,
            leaf,
            previous,
            place: Place::Live,
            deleted_at: None,
            ctx,
            row,
        })
    }

    /// Moves a leaf's file, and the folder of its sub-pages with it.
    fn relocate_leaf(&self, record: &LeafRecord, to: &str) -> Result<LeafRecord, PinkhaError> {
        let old_sub = paths::subpage_dir(&record.path).to_string();
        self.move_path(&record.path, to)?;
        let has_subpages = self.fs.kind(&old_sub)? == Some(EntryKind::Dir);
        if has_subpages {
            self.move_path(&old_sub, paths::subpage_dir(to))?;
        }
        self.forget_under(&old_sub)?;
        let place = if paths::is_in_compost(to) {
            Place::Compost
        } else {
            Place::Live
        };
        let mut moved = record.clone();
        moved.path = to.to_string();
        moved.place = place;
        if place == Place::Live {
            let ctx = self.container_of(paths::parent(to))?;
            moved.shelf_id = ctx.shelf;
            moved.parent_leaf_id = ctx.parent;
            moved.book_id = ctx.book;
        }
        self.index.put_leaf(&moved)?;
        if place == Place::Live {
            self.index_subpages(&moved)?;
        }
        Ok(moved)
    }

    /// Discards a leaf: its file (and its sub-pages) to `.trash/<its
    /// path>`, then `pinkha_deleted` written there — the move comes first,
    /// so a failed write leaves the leaf in the compost, never half-deleted.
    pub(crate) fn compost_leaf(
        &self,
        id: Uuid,
        deleted_at: Option<String>,
    ) -> Result<(), PinkhaError> {
        let record = self.live_leaf(id)?;
        let previous = self.parse_record(&record)?;
        let stem = paths::leaf_stem(paths::file_name(&record.path)).unwrap_or_default();
        let target = self.unique_leaf_path(&in_compost(paths::parent(&record.path)), stem, None)?;
        self.relocate_leaf(&record, &target)?;
        self.write_leaf_file(LeafWrite {
            path: target,
            leaf: previous.leaf.clone(),
            previous: Some(previous),
            place: Place::Compost,
            deleted_at: Some(deleted_at.unwrap_or_else(now)),
            ctx: Ctx::of(&record),
            row: None,
        })?;
        if let Some(mut discarded) = self.index.leaf(id)? {
            discarded.origin_dir = Some(paths::parent(&record.path).to_string());
            self.index.put_leaf(&discarded)?;
        }
        Ok(())
    }

    /// Brings a discarded leaf back to its folder (or `into`), or to the
    /// nearest folder still there; a taken name gets a suffix (§ 2.5).
    pub(crate) fn restore_leaf(
        &self,
        id: Uuid,
        into: Option<&str>,
    ) -> Result<LeafRecord, PinkhaError> {
        let record = self
            .index
            .leaf(id)?
            .filter(|r| r.place == Place::Compost)
            .ok_or(PinkhaError::NotFound(id))?;
        // Where it came from: the index's memory, else the path Pinkha
        // mirrors in `.trash/` — the root for a file Obsidian put there flat.
        let origin = match into {
            Some(dir) => dir.to_string(),
            None => {
                let remembered = record.origin_dir.clone();
                let mirrored = out_of_compost(paths::parent(&record.path)).to_string();
                self.nearest_live_container(&remembered.unwrap_or(mirrored))?
            }
        };
        let previous = self.parse_record(&record)?;
        let stem = file_stem_for_title(&plain(&previous.leaf.title));
        let target = self.unique_leaf_path(&origin, &stem, None)?;
        self.relocate_leaf(&record, &target)?;
        self.prune_empty_compost_dirs(paths::parent(&record.path))?;
        let ctx = self.container_of(&origin)?;
        let mut leaf = previous.leaf.clone();
        leaf.shelf_id = ctx.shelf;
        leaf.parent_leaf_id = ctx.parent;
        let restored = self.write_leaf_file(LeafWrite {
            path: target,
            leaf,
            previous: Some(previous),
            place: Place::Live,
            deleted_at: None,
            ctx,
            row: None,
        })?;
        self.index_subpages(&restored)?;
        Ok(restored)
    }

    /// Purges a discarded leaf: its sub-pages, then its file, go to the
    /// system trash. Nothing is deleted; when the trash refuses, what has
    /// not moved stays in the compost and the purge fails.
    pub(crate) fn purge_leaf(&self, id: Uuid) -> Result<(), PinkhaError> {
        let Some(record) = self.index.leaf(id)?.filter(|r| r.place == Place::Compost) else {
            return Err(PinkhaError::InvalidOperation(format!(
                "leaf {id} must be soft-deleted before it can be purged"
            )));
        };
        let sub = paths::subpage_dir(&record.path);
        if self.fs.kind(sub)?.is_some() {
            self.send_to_trash(sub)?;
        }
        self.send_to_trash(&record.path)?;
        self.index.remove_leaf(id)?;
        self.prune_empty_compost_dirs(paths::parent(&record.path))
    }

    fn move_leaf_to_shelf(&self, id: Uuid, shelf: Option<Uuid>) -> Result<(), PinkhaError> {
        let record = self.live_leaf(id)?;
        let dir = match shelf {
            Some(shelf_id) => {
                self.index
                    .shelf(shelf_id)?
                    .filter(|s| s.place == Place::Live)
                    .ok_or(PinkhaError::NotFound(shelf_id))?
                    .path
            }
            None => String::new(),
        };
        if record.shelf_id == shelf && record.parent_leaf_id.is_none() {
            return Ok(());
        }
        let mut leaf = self.load_leaf(id)?;
        leaf.shelf_id = shelf;
        leaf.parent_leaf_id = None;
        self.save_leaf(&leaf, None, Some(&dir))?;
        Ok(())
    }

    fn sorted_metas(mut records: Vec<LeafRecord>, by_deletion: bool) -> Vec<LeafMeta> {
        if by_deletion {
            records.sort_by(|a, b| b.deleted_at.cmp(&a.deleted_at));
        } else {
            records.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
        }
        records.iter().map(LeafRecord::meta).collect()
    }
}

impl LeafRepository for MarkdownVaultStore {
    fn find_by_notion_id(&self, notion_id: &str) -> Result<Option<Uuid>, PinkhaError> {
        self.read(|index| index.live_leaf_by_notion_id(notion_id))
    }

    /// Saves a leaf the way the app loaded it: when its file changed
    /// elsewhere since that `load`, nothing is written and the answer is
    /// [`PinkhaError::Conflict`] (PHASE-2-VAULT-APP § 4.3).
    fn save(&self, doc: &Leaf) -> Result<(), PinkhaError> {
        let served = self.served(doc.id);
        self.with(|v| {
            *v.guard.borrow_mut() = served.map(|s| (doc.id, s));
            v.save_leaf(doc, None, None).map(|_| ())
        })
    }

    fn load(&self, id: Uuid) -> Result<Leaf, PinkhaError> {
        match self.peek(|v| v.load_known_leaf(id)) {
            Some((leaf, _)) => Ok(leaf),
            None => self.with(|v| v.load_leaf(id)),
        }
    }

    fn list(&self) -> Result<Vec<LeafMeta>, PinkhaError> {
        self.read(|index| Ok(Vault::sorted_metas(index.leaves(Place::Live)?, false)))
    }

    fn tags_by_leaf(&self) -> Result<Vec<(Uuid, Vec<String>)>, PinkhaError> {
        self.read(|index| {
            let records = index.leaves(Place::Live)?;
            Ok(records.into_iter().map(|r| (r.id, r.tags)).collect())
        })
    }

    fn block_texts_for(&self, query: &Query) -> Result<Vec<(Uuid, Vec<BlockText>)>, PinkhaError> {
        self.read(|index| index.block_texts_holding(query.folded()))
    }

    fn delete(&self, id: Uuid) -> Result<(), PinkhaError> {
        self.with(|v| v.compost_leaf(id, None))
    }

    fn move_to_shelf(&self, leaf_id: Uuid, shelf_id: Option<Uuid>) -> Result<(), PinkhaError> {
        self.with(|v| v.move_leaf_to_shelf(leaf_id, shelf_id))
    }

    /// `None` is the root: leaves in no shelf. A leaf's shelf is the folder
    /// it is in, and a discarded shelf takes its leaves with it (O13), so a
    /// live leaf never points at a shelf in the compost — the one predicate
    /// `list_root_leaves` relies on.
    fn list_by_shelf(&self, shelf_id: Option<Uuid>) -> Result<Vec<LeafMeta>, PinkhaError> {
        self.read(|index| {
            Ok(Vault::sorted_metas(
                index.live_leaves_in_shelf(shelf_id)?,
                false,
            ))
        })
    }

    fn list_deleted(&self) -> Result<Vec<LeafMeta>, PinkhaError> {
        self.read(|index| Ok(Vault::sorted_metas(index.leaves(Place::Compost)?, true)))
    }

    fn restore(&self, id: Uuid) -> Result<(), PinkhaError> {
        self.with(|v| v.restore_leaf(id, None).map(|_| ()))
    }

    fn purge(&self, id: Uuid) -> Result<(), PinkhaError> {
        self.with(|v| v.purge_leaf(id))
    }

    fn load_meta(&self, id: Uuid) -> Result<LeafMeta, PinkhaError> {
        self.read(|index| Ok(live_leaf(index, id)?.meta()))
    }

    fn set_pinned(&self, leaf_id: Uuid, pinned: bool) -> Result<(), PinkhaError> {
        self.with(|v| {
            let mut leaf = v.load_leaf(leaf_id)?;
            leaf.pinned_at = pinned.then(now);
            v.save_leaf(&leaf, None, None).map(|_| ())
        })
    }

    fn set_manual_order(&self, ordered_ids: &[Uuid]) -> Result<(), PinkhaError> {
        self.with(|v| {
            for (index, id) in ordered_ids.iter().enumerate() {
                if v.live_leaf(*id).is_err() {
                    continue;
                }
                let mut leaf = v.load_leaf(*id)?;
                leaf.manual_order = i32::try_from(index).ok();
                v.save_leaf(&leaf, None, None)?;
            }
            Ok(())
        })
    }
}
