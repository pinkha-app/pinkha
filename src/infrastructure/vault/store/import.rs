//! What the migration from the classic library needs of a vault
//! (PINKHA-CLOUD § 4, VAULT-FORMAT § 21): items written with the ids and
//! dates they already have, and every item read back — the compost
//! included — for the item-by-item comparison.
//!
//! Every write goes through the same paths as the ports (`save_leaf`,
//! `save_book`, the shelf file): the migration adds no way of writing a
//! file, and none of removing one.

use std::collections::HashMap;
use std::path::Path;

use uuid::Uuid;

use super::EntryKind;
use super::index::{LeafRecord, Place, ShelfRecord};
use super::paths;
use super::write::{Ctx, LeafWrite, RowWrite};
use super::{Fingerprint, MarkdownVaultStore, Vault};
use crate::application::error::PinkhaError;
use crate::domain::book::{Book, PropertyValue};
use crate::domain::leaf::Leaf;
use crate::domain::shelf::Shelf;
use crate::infrastructure::vault::file_name::file_stem_for_title;
use crate::infrastructure::vault::leaf_format::ASSETS_DIR;

/// Where an item read back lives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Whereabouts {
    Live,
    Compost,
}

impl From<Place> for Whereabouts {
    fn from(place: Place) -> Self {
        match place {
            Place::Live => Self::Live,
            Place::Compost => Self::Compost,
        }
    }
}

/// What writing one asset did. An asset is never replaced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssetWrite {
    Written,
    /// The same bytes were already there (a migration run again).
    AlreadyThere,
    /// Other bytes hold that name: they are kept, and the copy is not made.
    Different,
}

/// Every item of a vault, as its index sees it after a full read.
#[derive(Debug, Clone, Default)]
pub struct Inventory {
    pub leaves: Vec<(Uuid, Whereabouts)>,
    pub books: Vec<(Uuid, Whereabouts)>,
    pub shelves: Vec<(Shelf, Whereabouts, Option<String>)>,
    /// The leaves of the rows of books in the compost, which the index does
    /// not hold (they come back with their book).
    pub rows_in_compost: Vec<Leaf>,
}

fn asset_path(name: &str) -> Result<String, PinkhaError> {
    if name.is_empty() || name.contains('/') || name.starts_with('.') {
        return Err(PinkhaError::InvalidOperation(
            "an asset is a bare file name".to_string(),
        ));
    }
    Ok(paths::join(ASSETS_DIR, name))
}

impl Vault<'_> {
    /// The folder a leaf goes in: the book it is a row of, its parent's
    /// sub-pages, its shelf, or the root — each only when live.
    fn import_dir(&self, leaf: &Leaf, book: Option<Uuid>) -> Result<String, PinkhaError> {
        if let Some(book) = book {
            let record = self
                .index
                .book(book)?
                .filter(|b| b.place == Place::Live)
                .ok_or(PinkhaError::NotFound(book))?;
            return Ok(record.path);
        }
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
        Ok(String::new())
    }

    fn import_shelf(&self, shelf: &Shelf) -> Result<(), PinkhaError> {
        let parent_dir = match shelf.parent_id {
            Some(parent) => {
                self.index
                    .shelf(parent)?
                    .filter(|s| s.place == Place::Live)
                    .ok_or(PinkhaError::NotFound(parent))?
                    .path
            }
            None => String::new(),
        };
        let wanted = file_stem_for_title(&shelf.name);
        let existing = self.index.shelf(shelf.id)?;
        let dir = match existing {
            // Run again: the shelf is brought back where it belongs.
            Some(record) => {
                let mut record = record;
                if record.place == Place::Compost {
                    self.restore_shelf(shelf.id)?;
                    record = self
                        .index
                        .shelf(shelf.id)?
                        .ok_or(PinkhaError::NotFound(shelf.id))?;
                }
                if paths::parent(&record.path) != parent_dir
                    || !Self::stem_suits(paths::file_name(&record.path), &wanted)
                {
                    let own =
                        (paths::parent(&record.path) == parent_dir).then_some(record.path.as_str());
                    let dir = self.unique_dir_path(&parent_dir, &wanted, own)?;
                    if dir != record.path {
                        self.relocate_shelf(&record, &dir)?;
                    }
                    dir
                } else {
                    record.path
                }
            }
            None => {
                let dir = self.unique_dir_path(&parent_dir, &wanted, None)?;
                self.fs.create_dir_all(&dir)?;
                dir
            }
        };
        let stored_name = (paths::file_name(&dir) != shelf.name).then_some(shelf.name.as_str());
        let icon = shelf.icon.as_deref().filter(|i| !i.is_empty());
        self.write_shelf_file(&dir, shelf.id, |f| {
            f.set_name(stored_name);
            f.set_created(&shelf.created_at);
            f.set_icon(icon);
            f.set_order(shelf.manual_order);
            f.set_deleted(None);
        })?;
        self.index.put_shelf(&ShelfRecord {
            id: shelf.id,
            path: dir,
            place: Place::Live,
            has_file: true,
            parent_id: shelf.parent_id,
            name: shelf.name.clone(),
            icon: icon.map(str::to_string),
            manual_order: shelf.manual_order,
            created_at: shelf.created_at.clone(),
            updated_at: shelf.updated_at.clone(),
            deleted_at: None,
            claimed_id: None,
        })
    }

    /// Writes a leaf straight into the compost, where its live place is
    /// mirrored — a row's in its book's folder there — with `pinkha_deleted`
    /// (`deleted_at`; none for a row of a book in the compost, which comes
    /// back with its book). Never live on the way: no link written meanwhile
    /// can resolve to it by name and break once it is discarded.
    fn import_composted_leaf(
        &self,
        leaf: &Leaf,
        row: Option<(Uuid, &HashMap<Uuid, PropertyValue>)>,
        deleted_at: Option<&str>,
    ) -> Result<(), PinkhaError> {
        if let Some(record) = self.index.leaf(leaf.id)?
            && record.place == Place::Live
        {
            // Live from an earlier run: discarded first, like any leaf.
            self.compost_leaf(leaf.id, deleted_at.map(str::to_string))?;
        }
        let (dir, ctx) = match row {
            Some((book, _)) => {
                let record = self.index.book(book)?.ok_or(PinkhaError::NotFound(book))?;
                let dir = match record.place {
                    Place::Live => paths::in_compost(&record.path),
                    Place::Compost => record.path,
                };
                let ctx = Ctx {
                    book: Some(book),
                    ..Ctx::default()
                };
                (dir, ctx)
            }
            None => {
                let dir = paths::in_compost(&self.import_dir(leaf, None)?);
                let ctx = self.compost_read_ctx(&dir)?;
                (dir, ctx)
            }
        };
        let schema = match row {
            Some((book, _)) => self.book_schema(book)?,
            None => None,
        };
        let (path, previous) = match self.index.leaf(leaf.id)? {
            Some(record) if paths::parent(&record.path) == dir => {
                let previous = self.parse_record(&record)?;
                (record.path, Some(previous))
            }
            Some(record) => {
                // In the compost, elsewhere: moved where it belongs.
                let stem = file_stem_for_title(&super::plain(&leaf.title));
                let target = self.unique_leaf_path(&dir, &stem, None)?;
                self.move_path(&record.path, &target)?;
                self.index.remove_leaf(leaf.id)?;
                let mut moved = record;
                moved.path = target.clone();
                let previous = self.parse_record(&moved)?;
                (target, Some(previous))
            }
            None => {
                let stem = file_stem_for_title(&super::plain(&leaf.title));
                (self.unique_leaf_path(&dir, &stem, None)?, None)
            }
        };
        let mut leaf = leaf.clone();
        leaf.shelf_id = ctx.shelf;
        leaf.parent_leaf_id = ctx.parent;
        let row = match (row, &schema) {
            (Some((_, values)), Some(book)) => Some(RowWrite {
                book,
                values,
                stale_keys: vec![],
            }),
            _ => None,
        };
        let record = self.write_leaf_file(LeafWrite {
            path,
            leaf,
            previous,
            place: Place::Compost,
            deleted_at: deleted_at.map(str::to_string),
            ctx,
            row,
        })?;
        let mut record = record;
        record.origin_dir = Some(paths::out_of_compost(&dir).to_string());
        self.index.put_leaf(&record)
    }

    fn import_asset(&self, name: &str, bytes: &[u8]) -> Result<AssetWrite, PinkhaError> {
        let path = asset_path(name)?;
        if self.fs.kind(&path)?.is_some() {
            let there = self.fs.read_bytes(&path)?;
            return Ok(if Fingerprint::of(&there) == Fingerprint::of(bytes) {
                AssetWrite::AlreadyThere
            } else {
                AssetWrite::Different
            });
        }
        self.fs.write_atomic_if(&path, bytes, None)?;
        Ok(AssetWrite::Written)
    }

    /// The file is compared by its size: reading back a whole video that
    /// iCloud may have to download would cost more than it proves.
    fn copy_asset(&self, name: &str, source: &Path) -> Result<AssetWrite, PinkhaError> {
        let path = asset_path(name)?;
        if let Some(there) = self.fs.stat(&path)? {
            let size = std::fs::metadata(source)?.len();
            return Ok(if there.size == Some(size) {
                AssetWrite::AlreadyThere
            } else {
                AssetWrite::Different
            });
        }
        self.fs.copy_in(source, &path)?;
        Ok(AssetWrite::Written)
    }

    /// A leaf, live or in the compost, as the app would read it.
    fn load_any_leaf(&self, id: Uuid) -> Result<(Leaf, Place), PinkhaError> {
        let record = self.index.leaf(id)?.ok_or(PinkhaError::NotFound(id))?;
        let leaf = self.parse_record(&record)?.leaf;
        Ok((leaf, record.place))
    }

    /// A book, live or in the compost, with its rows.
    fn load_any_book(&self, id: Uuid) -> Result<(Book, Place), PinkhaError> {
        let record = self.index.book(id)?.ok_or(PinkhaError::NotFound(id))?;
        self.forget_schema(id);
        let mut book = self.book_schema(id)?.ok_or(PinkhaError::NotFound(id))?;
        if book.created_at.is_none() {
            book.created_at = Some(record.created_at.clone());
        }
        book.entries = match record.place {
            Place::Live => self.entries_of(&book)?,
            // The index does not hold what a discarded book holds (it comes
            // back with it): its rows are read from its folder.
            Place::Compost => {
                let rows = self
                    .composted_rows(&record.path, id)?
                    .into_iter()
                    .map(|(record, _)| record)
                    .collect();
                Self::entries_from(&book, rows, &[])
            }
        };
        Ok((book, record.place))
    }

    /// The rows of a book in the compost, read from its folder: each one's
    /// record (with its values) and its leaf.
    fn composted_rows(
        &self,
        folder: &str,
        book: Uuid,
    ) -> Result<Vec<(LeafRecord, Leaf)>, PinkhaError> {
        let ctx = Ctx {
            book: Some(book),
            ..Ctx::default()
        };
        let mut out = Vec::new();
        let mut entries = self.fs.list(folder)?;
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        for entry in entries.into_iter().filter(|e| e.kind == EntryKind::File) {
            if paths::leaf_stem(&entry.name).is_none() {
                continue;
            }
            let path = paths::join(folder, &entry.name);
            let text = self.fs.read(&path)?;
            let parsed = self.parse_text(&text, &path, &path, &ctx, None)?;
            let modified = super::time_text(self.fs.modified(&path)?);
            let (record, _) = self.record_from(
                &parsed,
                &text,
                &path,
                Place::Compost,
                &ctx,
                None,
                &modified,
                &modified,
            )?;
            // In the compost with its book, not discarded on its own: it
            // comes back live when the book does.
            let record = LeafRecord {
                deleted_at: parsed.deleted_at.clone(),
                ..record
            };
            out.push((record, parsed.leaf));
        }
        Ok(out)
    }
}

impl MarkdownVaultStore {
    /// Writes a shelf with the id, name, icon, order and creation date it
    /// has, under its parent — which must be live in the vault already.
    /// Run again, it brings the shelf back to that state (restored from the
    /// compost, moved, renamed).
    pub fn import_shelf(&self, shelf: &Shelf) -> Result<(), PinkhaError> {
        self.with(|v| v.import_shelf(shelf))
    }

    /// Writes a leaf with its id and dates: in `book`'s folder for a row,
    /// else under its parent, in its shelf, or at the root. Saving a leaf
    /// already in the compost brings it back, as `save` does.
    pub fn import_leaf(&self, leaf: &Leaf, book: Option<Uuid>) -> Result<(), PinkhaError> {
        self.with(|v| {
            let dir = v.import_dir(leaf, book)?;
            v.save_leaf(leaf, None, Some(&dir)).map(|_| ())
        })
    }

    /// Writes a book's folder and `.base` with its id and dates, leaving
    /// any row already there alone (a book in the compost comes back).
    pub fn import_book_schema(&self, book: &Book) -> Result<(), PinkhaError> {
        self.with(|v| v.save_book_with(book, false))
    }

    /// Writes a leaf straight into the compost (see the method of the same
    /// name on the vault): `row` is the book it is a row of and its values.
    pub fn import_composted_leaf(
        &self,
        leaf: &Leaf,
        row: Option<(Uuid, &HashMap<Uuid, PropertyValue>)>,
        deleted_at: Option<&str>,
    ) -> Result<(), PinkhaError> {
        self.with(|v| v.import_composted_leaf(leaf, row, deleted_at))
    }

    /// Discards a live leaf with the date it was discarded on. A leaf
    /// already in the compost stays as it is.
    pub fn compost_leaf_at(&self, id: Uuid, deleted_at: &str) -> Result<(), PinkhaError> {
        self.with(|v| match v.index.leaf(id)? {
            Some(record) if record.place == Place::Live => {
                v.compost_leaf(id, Some(deleted_at.to_string()))
            }
            Some(_) => Ok(()),
            None => Err(PinkhaError::NotFound(id)),
        })
    }

    /// Discards a live book, rows included, with its date.
    pub fn compost_book_at(&self, id: Uuid, deleted_at: &str) -> Result<(), PinkhaError> {
        self.with(|v| match v.index.book(id)? {
            Some(record) if record.place == Place::Live => {
                v.compost_book(id, Some(deleted_at.to_string()))
            }
            Some(_) => Ok(()),
            None => Err(PinkhaError::NotFound(id)),
        })
    }

    /// Discards a live shelf, and what it holds (O13), with its date.
    pub fn compost_shelf_at(&self, id: Uuid, deleted_at: &str) -> Result<(), PinkhaError> {
        self.with(|v| match v.index.shelf(id)? {
            Some(record) if record.place == Place::Live => {
                v.compost_shelf(id, Some(deleted_at.to_string()))
            }
            Some(_) => Ok(()),
            None => Err(PinkhaError::NotFound(id)),
        })
    }

    /// Copies a cover or an image into `_assets/<name>`. A file already
    /// there is never replaced: the same bytes are `AlreadyThere`, others
    /// are `Different` and stay.
    pub fn import_asset(&self, name: &str, bytes: &[u8]) -> Result<AssetWrite, PinkhaError> {
        self.with(|v| v.import_asset(name, bytes))
    }

    /// [`Self::import_asset`] for a file too big to be held in memory.
    pub fn copy_asset(&self, name: &str, source: &Path) -> Result<AssetWrite, PinkhaError> {
        self.with(|v| v.copy_asset(name, source))
    }

    /// The bytes of a picture a leaf names, as the vault stores it: a bare
    /// name (`<uuid>.png`) lives in `_assets/`, a path is relative to the
    /// vault. `None` when there is nothing there — or the name tries to
    /// leave the vault (`..`, an absolute path).
    pub fn picture_bytes(&self, file: &str) -> Result<Option<Vec<u8>>, PinkhaError> {
        let escapes = file.starts_with('/')
            || file.contains('\\')
            || file.split('/').any(|part| part.is_empty() || part == "..");
        if file.is_empty() || escapes {
            return Ok(None);
        }
        let path = if file.contains('/') {
            file.to_string()
        } else {
            paths::join(ASSETS_DIR, file)
        };
        self.with(|v| match v.fs.read_bytes(&path) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error.into()),
        })
    }

    /// True when `_assets/<name>` exists.
    pub fn has_asset(&self, name: &str) -> Result<bool, PinkhaError> {
        self.with(|v| Ok(v.fs.kind(&paths::join(ASSETS_DIR, name))?.is_some()))
    }

    /// Every item the index holds, live or in the compost.
    pub fn inventory(&self) -> Result<Inventory, PinkhaError> {
        self.with(|v| {
            let mut out = Inventory::default();
            for place in [Place::Live, Place::Compost] {
                for record in v.index.leaves(place)? {
                    out.leaves.push((record.id, place.into()));
                }
                for record in v.index.books(place)? {
                    out.books.push((record.id, place.into()));
                    if place == Place::Compost {
                        for (_, leaf) in v.composted_rows(&record.path, record.id)? {
                            out.rows_in_compost.push(leaf);
                        }
                    }
                }
                for record in v.index.shelves(place)? {
                    let deleted_at = record.deleted_at.clone();
                    out.shelves.push((record.shelf(), place.into(), deleted_at));
                }
            }
            Ok(out)
        })
    }

    /// A leaf, live or in the compost, and where it is.
    pub fn load_any_leaf(&self, id: Uuid) -> Result<(Leaf, Whereabouts), PinkhaError> {
        self.with(|v| v.load_any_leaf(id).map(|(l, p)| (l, p.into())))
    }

    /// When a leaf in the compost was discarded.
    pub fn leaf_deleted_at(&self, id: Uuid) -> Result<Option<String>, PinkhaError> {
        self.with(|v| Ok(v.index.leaf(id)?.and_then(|r| r.deleted_at)))
    }

    /// When a book in the compost was discarded.
    pub fn book_deleted_at(&self, id: Uuid) -> Result<Option<String>, PinkhaError> {
        self.with(|v| Ok(v.index.book(id)?.and_then(|r| r.deleted_at)))
    }

    /// A book, live or in the compost, with its rows, and where it is.
    pub fn load_any_book(&self, id: Uuid) -> Result<(Book, Whereabouts), PinkhaError> {
        self.with(|v| v.load_any_book(id).map(|(b, p)| (b, p.into())))
    }
}
