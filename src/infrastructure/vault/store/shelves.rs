//! Shelves: folders with a `.pinkha.yaml` (§ 2.1). Discarding one moves the
//! whole folder, leaves included, to the compost (decision O13).

use uuid::Uuid;

use super::index::{Place, ShelfRecord};
use super::paths::{self, SHELF_FILE, out_of_compost};
use super::shelf_file::ShelfFile;
use super::{MarkdownVaultStore, Vault, now};
use crate::application::error::PinkhaError;
use crate::application::shelf_repository::ShelfRepository;
use crate::domain::shelf::{Shelf, ShelfMeta};
use crate::infrastructure::vault::file_name::file_stem_for_title;

impl Vault<'_> {
    fn live_shelf(&self, id: Uuid) -> Result<ShelfRecord, PinkhaError> {
        self.index
            .shelf(id)?
            .filter(|s| s.place == Place::Live)
            .ok_or(PinkhaError::NotFound(id))
    }

    /// Edits a shelf's `.pinkha.yaml`, creating it when the folder has none;
    /// the id is always written, so a provisional one becomes the shelf's.
    pub(super) fn write_shelf_file(
        &self,
        dir: &str,
        id: Uuid,
        edit: impl FnOnce(&mut ShelfFile),
    ) -> Result<(), PinkhaError> {
        let path = paths::join(dir, SHELF_FILE);
        let mut file = self
            .fs
            .read(&path)
            .ok()
            .and_then(|text| ShelfFile::parse(&text).ok())
            .unwrap_or_default();
        let before = file.clone();
        file.set_id(id);
        edit(&mut file);
        if file != before || self.fs.kind(&path)?.is_none() {
            self.fs.write_atomic(&path, &file.text())?;
        }
        Ok(())
    }

    /// The `name` key is written only when the folder cannot carry the name.
    fn stored_name<'n>(dir: &str, name: &'n str) -> Option<&'n str> {
        (paths::file_name(dir) != name).then_some(name)
    }

    fn create_shelf(&self, name: &str, parent: Option<Uuid>) -> Result<Shelf, PinkhaError> {
        let parent_dir = match parent {
            Some(id) => self.live_shelf(id)?.path,
            None => String::new(),
        };
        let dir = self.unique_dir_path(&parent_dir, &file_stem_for_title(name), None)?;
        let shelf = Shelf::new(name, parent);
        self.fs.create_dir_all(&dir)?;
        self.write_shelf_file(&dir, shelf.id, |f| {
            f.set_name(Self::stored_name(&dir, name));
            f.set_created(&shelf.created_at);
        })?;
        self.index.put_shelf(&ShelfRecord {
            id: shelf.id,
            path: dir,
            place: Place::Live,
            has_file: true,
            parent_id: parent,
            name: shelf.name.clone(),
            icon: None,
            manual_order: None,
            created_at: shelf.created_at.clone(),
            updated_at: shelf.updated_at.clone(),
            deleted_at: None,
            claimed_id: None,
        })?;
        Ok(shelf)
    }

    /// Moves a live shelf's folder; its leaves move with it, and the links
    /// that named them by path are rewritten.
    pub(super) fn relocate_shelf(&self, record: &ShelfRecord, to: &str) -> Result<(), PinkhaError> {
        // Its id must be in its file before the path it derives from changes.
        self.write_shelf_file(&record.path, record.id, |_| {})?;
        let affected: Vec<Uuid> = self
            .index
            .leaves_under(&record.path)?
            .iter()
            .map(|r| r.id)
            .collect();
        self.with_backlinks(&affected, &[], || {
            self.move_path(&record.path, to)?;
            self.forget_under(&record.path)?;
            self.index.remove_shelf(record.id)?;
            self.index_folder(to)
        })
    }

    fn rename_shelf(&self, id: Uuid, name: &str) -> Result<(), PinkhaError> {
        let record = self.live_shelf(id)?;
        let wanted = file_stem_for_title(name);
        let dir = if Self::stem_suits(paths::file_name(&record.path), &wanted) {
            record.path.clone()
        } else {
            let dir =
                self.unique_dir_path(paths::parent(&record.path), &wanted, Some(&record.path))?;
            self.relocate_shelf(&record, &dir)?;
            dir
        };
        self.write_shelf_file(&dir, id, |f| f.set_name(Self::stored_name(&dir, name)))?;
        let mut updated = self.index.shelf(id)?.unwrap_or(record);
        updated.path = dir;
        updated.name = name.to_string();
        updated.has_file = true;
        updated.updated_at = now();
        self.index.put_shelf(&updated)
    }

    /// Discards a shelf, on `deleted_at` (now when `None`).
    pub(super) fn compost_shelf(
        &self,
        id: Uuid,
        deleted_at: Option<String>,
    ) -> Result<(), PinkhaError> {
        let record = self.live_shelf(id)?;
        self.write_shelf_file(&record.path, id, |_| {})?;
        let target = self.compost_dir_for(&record.path)?;
        self.move_path(&record.path, &target)?;
        self.forget_under(&record.path)?;
        let deleted_at = deleted_at.unwrap_or_else(now);
        // A name the compost already holds gives the folder a suffix: the
        // shelf's own name is then kept in its file, or it would read back
        // as `Name 2`.
        self.write_shelf_file(&target, id, |f| {
            f.set_deleted(Some(&deleted_at));
            f.set_name(Self::stored_name(&target, &record.name));
        })?;
        self.index.put_shelf(&ShelfRecord {
            path: target,
            place: Place::Compost,
            has_file: true,
            deleted_at: Some(deleted_at),
            ..record
        })
    }

    pub(super) fn restore_shelf(&self, id: Uuid) -> Result<(), PinkhaError> {
        let record = self
            .index
            .shelf(id)?
            .filter(|s| s.place == Place::Compost)
            .ok_or(PinkhaError::NotFound(id))?;
        let origin = self.nearest_live_container(out_of_compost(paths::parent(&record.path)))?;
        let dir = self.unique_dir_path(&origin, &file_stem_for_title(&record.name), None)?;
        self.move_path(&record.path, &dir)?;
        self.prune_empty_compost_dirs(paths::parent(&record.path))?;
        self.write_shelf_file(&dir, id, |f| {
            f.set_deleted(None);
            f.set_name(Self::stored_name(&dir, &record.name));
        })?;
        self.index.remove_shelf(id)?;
        self.index_folder(&dir)
    }

    /// Purges a discarded shelf: its folder, and everything that went to the
    /// compost with it (O13), goes to the system trash.
    fn purge_shelf(&self, id: Uuid) -> Result<(), PinkhaError> {
        let Some(record) = self.index.shelf(id)?.filter(|s| s.place == Place::Compost) else {
            return Err(PinkhaError::InvalidOperation(format!(
                "shelf {id} must be soft-deleted before it can be purged"
            )));
        };
        self.send_to_trash(&record.path)?;
        self.index.remove_shelf(id)?;
        self.prune_empty_compost_dirs(paths::parent(&record.path))
    }

    fn move_shelf_to(&self, id: Uuid, parent: Option<Uuid>) -> Result<(), PinkhaError> {
        let record = self.live_shelf(id)?;
        let parent_dir = match parent {
            Some(parent) => self.live_shelf(parent)?.path,
            None => String::new(),
        };
        if !parent_dir.is_empty() && paths::is_within(&parent_dir, &record.path) {
            return Err(PinkhaError::InvalidOperation(
                "a shelf cannot move into itself".into(),
            ));
        }
        if paths::parent(&record.path) == parent_dir {
            return Ok(());
        }
        let stem = paths::file_name(&record.path).to_string();
        let dir = self.unique_dir_path(&parent_dir, &stem, None)?;
        self.relocate_shelf(&record, &dir)?;
        if let Some(mut moved) = self.index.shelf(id)? {
            moved.updated_at = now();
            self.index.put_shelf(&moved)?;
        }
        Ok(())
    }

    fn update_shelf(
        &self,
        id: Uuid,
        edit: impl FnOnce(&mut ShelfFile, &mut ShelfRecord),
    ) -> Result<(), PinkhaError> {
        let mut record = self.live_shelf(id)?;
        let path = record.path.clone();
        self.write_shelf_file(&path, id, |file| edit(file, &mut record))?;
        record.has_file = true;
        record.updated_at = now();
        self.index.put_shelf(&record)
    }

    fn shelf_metas(mut records: Vec<ShelfRecord>, by_deletion: bool) -> Vec<ShelfMeta> {
        if by_deletion {
            records.sort_by(|a, b| b.deleted_at.cmp(&a.deleted_at));
        } else {
            records.sort_by(|a, b| a.name.cmp(&b.name));
        }
        records.iter().map(ShelfRecord::meta).collect()
    }
}

impl ShelfRepository for MarkdownVaultStore {
    fn create(&self, name: &str, parent_id: Option<Uuid>) -> Result<Shelf, PinkhaError> {
        self.with(|v| v.create_shelf(name, parent_id))
    }

    fn get(&self, id: Uuid) -> Result<Shelf, PinkhaError> {
        self.with(|v| Ok(v.live_shelf(id)?.shelf()))
    }

    fn list(&self) -> Result<Vec<ShelfMeta>, PinkhaError> {
        self.read(|index| Ok(Vault::shelf_metas(index.shelves(Place::Live)?, false)))
    }

    fn rename(&self, id: Uuid, new_name: &str) -> Result<(), PinkhaError> {
        self.with(|v| v.rename_shelf(id, new_name))
    }

    fn delete(&self, id: Uuid) -> Result<(), PinkhaError> {
        self.with(|v| v.compost_shelf(id, None))
    }

    fn move_shelf(&self, id: Uuid, new_parent_id: Option<Uuid>) -> Result<(), PinkhaError> {
        self.with(|v| v.move_shelf_to(id, new_parent_id))
    }

    fn update_icon(&self, id: Uuid, icon: Option<&str>) -> Result<(), PinkhaError> {
        self.with(|v| {
            v.update_shelf(id, |file, record| {
                file.set_icon(icon);
                record.icon = icon.filter(|i| !i.is_empty()).map(str::to_string);
            })
        })
    }

    fn list_deleted(&self) -> Result<Vec<ShelfMeta>, PinkhaError> {
        self.read(|index| Ok(Vault::shelf_metas(index.shelves(Place::Compost)?, true)))
    }

    fn restore(&self, id: Uuid) -> Result<(), PinkhaError> {
        self.with(|v| v.restore_shelf(id))
    }

    fn purge(&self, id: Uuid) -> Result<(), PinkhaError> {
        self.with(|v| v.purge_shelf(id))
    }

    fn set_manual_order(&self, ordered_ids: &[Uuid]) -> Result<(), PinkhaError> {
        self.with(|v| {
            for (index, id) in ordered_ids.iter().enumerate() {
                if v.live_shelf(*id).is_err() {
                    continue;
                }
                let order = i32::try_from(index).ok();
                v.update_shelf(*id, |file, record| {
                    file.set_order(order);
                    record.manual_order = order;
                })?;
            }
            Ok(())
        })
    }
}
