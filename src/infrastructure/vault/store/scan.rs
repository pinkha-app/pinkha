//! Reading the vault into the index (§ 2, § 5.1–5.2): the whole of it at a
//! rebuild, one folder after a move. Nothing here writes a file.

use std::collections::{HashMap, HashSet};

use uuid::Uuid;

use super::index::{BookRecord, LeafRecord, Place, ShelfRecord};
use super::paths::{
    self, BASE_EXTENSION, COMPOST_DIR, SHELF_FILE, in_compost, is_ignored, out_of_compost,
};
use super::shelf_file::ShelfFile;
use super::write::{Ctx, LeafWrite, RowWrite};
use super::{EntryKind, Vault, fingerprint, time_text};
use crate::application::error::PinkhaError;
use crate::domain::leaf::InlineText;
use crate::infrastructure::vault::book_format::RowKeyEdit;
use crate::infrastructure::vault::book_format::{
    BaseContext, BaseExtras, apply_row_edits, parse_base, read_row, resume_rename_edits, write_base,
};
use crate::infrastructure::vault::file_name::{file_stem_for_title, without_duplicate_suffix};
use crate::infrastructure::vault::leaf_format::{
    LeafInline, LinkTable, ParseContext, parse_leaf, provisional_leaf_id,
};
use crate::infrastructure::vault::yaml;

/// What a walk found, before it goes into the index.
#[derive(Default)]
pub(crate) struct Found {
    leaves: Vec<FoundLeaf>,
    shelves: Vec<ShelfRecord>,
    books: Vec<BookRecord>,
}

struct FoundLeaf {
    path: String,
    text: String,
    ctx: Ctx,
    place: Place,
    id: Uuid,
    has_stored_id: bool,
    title: Vec<InlineText>,
    created: Option<String>,
    deleted_at: Option<String>,
    modified: String,
}

/// A shelf's name: its `.pinkha.yaml` name while the folder still agrees
/// with it, else the folder's name — renamed in Finder or Obsidian, the
/// folder wins (as the file name does for a leaf, O7).
pub(crate) fn shelf_name(dir: &str, stored: Option<String>) -> String {
    let folder = paths::file_name(dir);
    match stored {
        Some(name) => {
            let derived = file_stem_for_title(&name);
            if derived == folder || without_duplicate_suffix(folder) == Some(derived.as_str()) {
                name
            } else {
                folder.to_string()
            }
        }
        None => folder.to_string(),
    }
}

impl Vault<'_> {
    /// Forgets the index and reads every file again.
    pub(crate) fn rebuild(&self) -> Result<(), PinkhaError> {
        self.schemas.borrow_mut().clear();
        self.index.transaction(|| {
            // Where each leaf was, before the files are read again: a leaf
            // Obsidian moved to `.trash/` comes back there (§ 20).
            let mut origins: HashMap<Uuid, String> = HashMap::new();
            for leaf in self.index.leaves(Place::Live)? {
                origins.insert(leaf.id, paths::parent(&leaf.path).to_string());
            }
            for leaf in self.index.leaves(Place::Compost)? {
                if let Some(origin) = leaf.origin_dir {
                    origins.insert(leaf.id, origin);
                }
            }
            self.index.clear_items()?;
            let mut found = Found::default();
            self.collect_contents("", &Ctx::default(), &mut found)?;
            self.commit(found)?;
            let mut found = Found::default();
            if self.fs.kind(COMPOST_DIR)? == Some(EntryKind::Dir) {
                self.collect_compost(COMPOST_DIR, &mut found)?;
            }
            self.commit(found)?;
            for mut leaf in self.index.leaves(Place::Compost)? {
                if let Some(origin) = origins.get(&leaf.id) {
                    leaf.origin_dir = Some(origin.clone());
                    let ctx = self.container_of(origin)?;
                    leaf.shelf_id = ctx.shelf;
                    leaf.book_id = ctx.book;
                    leaf.parent_leaf_id = ctx.parent;
                    self.index.put_leaf(&leaf)?;
                }
            }
            Ok(())
        })
    }

    /// Indexes a live folder again after it moved (or came back from the
    /// compost): what it is, and everything in it.
    pub(crate) fn index_folder(&self, dir: &str) -> Result<(), PinkhaError> {
        self.forget_under(dir)?;
        let parent = paths::parent(dir);
        let parent_ctx = self.container_of(parent)?;
        let mut found = Found::default();
        let sibling = self
            .index
            .leaf_at(&format!("{dir}{}", paths::LEAF_EXTENSION))?
            .filter(|l| l.place == Place::Live);
        let ctx = match sibling {
            Some(leaf) => Ctx {
                shelf: if leaf.book_id.is_some() {
                    None
                } else {
                    leaf.shelf_id
                },
                parent: Some(leaf.id),
                book: None,
            },
            None => self.classify_folder(dir, &parent_ctx, &mut found)?,
        };
        self.collect_contents(dir, &ctx, &mut found)?;
        self.commit(found)
    }

    /// Indexes the sub-pages of a leaf, in the folder beside its file.
    pub(crate) fn index_subpages(&self, leaf: &LeafRecord) -> Result<(), PinkhaError> {
        let dir = paths::subpage_dir(&leaf.path).to_string();
        self.forget_under(&dir)?;
        if self.fs.kind(&dir)? != Some(EntryKind::Dir) {
            return Ok(());
        }
        let ctx = Ctx {
            shelf: if leaf.book_id.is_some() {
                None
            } else {
                leaf.shelf_id
            },
            parent: Some(leaf.id),
            book: None,
        };
        let mut found = Found::default();
        self.collect_contents(&dir, &ctx, &mut found)?;
        self.commit(found)
    }

    /// Removes from the index every item inside `dir` (not `dir` itself).
    pub(crate) fn forget_under(&self, dir: &str) -> Result<(), PinkhaError> {
        for leaf in self.index.leaves_under(dir)? {
            self.index.remove_leaf(leaf.id)?;
        }
        for shelf in self.index.shelves_under(dir)? {
            self.index.remove_shelf(shelf.id)?;
        }
        for book in self.index.books_under(dir)? {
            self.forget_schema(book.id);
            self.index.remove_book(book.id)?;
        }
        Ok(())
    }

    fn sorted_entries(&self, dir: &str) -> Result<Vec<super::DirEntry>, PinkhaError> {
        let mut entries = self.fs.list(dir)?;
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(entries)
    }

    /// A first read, without links, for what the walk needs: the id, the
    /// title, the dates. A file that cannot be read is left out of the index
    /// — and left alone on disk.
    fn first_read(
        &self,
        path: &str,
        ctx: &Ctx,
        place: Place,
    ) -> Result<Option<FoundLeaf>, PinkhaError> {
        let Ok(text) = self.fs.read(path) else {
            return Ok(None);
        };
        let stem = paths::leaf_stem(paths::file_name(path)).unwrap_or_default();
        let links = LinkTable::default();
        let parse_ctx = ParseContext {
            file_stem: stem,
            relative_path: path,
            zone: self.zone,
            links: &links,
            shelf_id: ctx.shelf,
            parent_leaf_id: ctx.parent,
        };
        let Ok(parsed) = parse_leaf(&text, &parse_ctx) else {
            return Ok(None);
        };
        let modified = time_text(self.fs.modified(path)?);
        Ok(Some(FoundLeaf {
            path: path.to_string(),
            ctx: ctx.clone(),
            place,
            id: parsed.leaf.id,
            has_stored_id: parsed.has_stored_id,
            title: parsed.leaf.title.clone(),
            created: parsed.leaf.created_at.clone(),
            deleted_at: parsed.deleted_at.clone(),
            modified,
            text,
        }))
    }

    /// The leaves, shelves, books and sub-pages inside a live folder.
    fn collect_contents(&self, dir: &str, ctx: &Ctx, found: &mut Found) -> Result<(), PinkhaError> {
        let entries = self.sorted_entries(dir)?;
        let mut leaf_ids: HashMap<String, Uuid> = HashMap::new();
        for entry in entries.iter().filter(|e| e.kind == EntryKind::File) {
            if is_ignored(dir, &entry.name) {
                continue;
            }
            let Some(stem) = paths::leaf_stem(&entry.name) else {
                continue;
            };
            let path = paths::join(dir, &entry.name);
            if let Some(leaf) = self.first_read(&path, ctx, Place::Live)? {
                leaf_ids.insert(paths::name_key(stem), leaf.id);
                found.leaves.push(leaf);
            }
        }
        for entry in entries.iter().filter(|e| e.kind == EntryKind::Dir) {
            if is_ignored(dir, &entry.name) {
                continue;
            }
            let sub = paths::join(dir, &entry.name);
            let sub_ctx = match leaf_ids.get(&paths::name_key(&entry.name)) {
                // `X/` beside `X.md`: the sub-pages of X (§ 2.2).
                Some(parent) => Ctx {
                    shelf: if ctx.book.is_some() { None } else { ctx.shelf },
                    parent: Some(*parent),
                    book: None,
                },
                None => self.classify_folder(&sub, ctx, found)?,
            };
            self.collect_contents(&sub, &sub_ctx, found)?;
        }
        Ok(())
    }

    /// The `.base` of a book folder: `<folder>.base` first, else the first
    /// one with a `pinkha:` key. A `.base` of Obsidian's own is not a book.
    pub(crate) fn base_in(&self, dir: &str) -> Result<Option<(String, String)>, PinkhaError> {
        let wanted = paths::name_key(&format!("{}{BASE_EXTENSION}", paths::file_name(dir)));
        let mut bases: Vec<String> = self
            .sorted_entries(dir)?
            .into_iter()
            .filter(|e| e.kind == EntryKind::File && e.name.ends_with(BASE_EXTENSION))
            .map(|e| e.name)
            .collect();
        bases.sort_by_key(|name| paths::name_key(name) != wanted);
        for name in bases {
            let path = paths::join(dir, &name);
            if let Ok(text) = self.fs.read(&path)
                && BaseExtras::from_text(&text).is_ok()
            {
                return Ok(Some((path, text)));
            }
        }
        Ok(None)
    }

    /// A folder that is not a leaf's sub-pages: a book when it holds a
    /// Pinkha `.base`, a shelf otherwise (§ 2.1, § 2.3).
    fn classify_folder(
        &self,
        dir: &str,
        parent: &Ctx,
        found: &mut Found,
    ) -> Result<Ctx, PinkhaError> {
        if let Some(book) = self.read_book_folder(dir, Place::Live)? {
            let ctx = Ctx {
                book: Some(book.id),
                ..Ctx::default()
            };
            found.books.push(book);
            return Ok(ctx);
        }
        let shelf = self.read_shelf_folder(dir, Place::Live, parent.shelf)?;
        let ctx = Ctx {
            shelf: Some(shelf.id),
            ..Ctx::default()
        };
        found.shelves.push(shelf);
        Ok(ctx)
    }

    fn read_book_folder(&self, dir: &str, place: Place) -> Result<Option<BookRecord>, PinkhaError> {
        let Some((base_path, text)) = self.base_in(dir)? else {
            return Ok(None);
        };
        let links = LinkTable::default();
        let inline = LeafInline { links: &links };
        let folder = match place {
            Place::Live => dir.to_string(),
            Place::Compost => out_of_compost(dir).to_string(),
        };
        let ctx = BaseContext::new(&folder).with_inline(&inline);
        let Ok(parsed) = parse_base(&text, &ctx) else {
            return Ok(None);
        };
        let book = parsed.book;
        let modified = time_text(self.fs.modified(&base_path)?);
        let deleted_at = match place {
            Place::Live => None,
            Place::Compost => Some(
                yaml::load(&text)
                    .ok()
                    .and_then(|tree| tree.get("pinkha")?.get("deleted")?.scalar_text())
                    .unwrap_or_else(|| modified.clone()),
            ),
        };
        Ok(Some(BookRecord {
            id: book.id,
            path: dir.to_string(),
            base_path,
            place,
            title: book.title,
            cover: book.cover,
            icon: book.icon,
            created_at: book.created_at.unwrap_or_else(|| modified.clone()),
            updated_at: modified,
            deleted_at,
            notion_id: book.notion_id,
        }))
    }

    pub(crate) fn read_shelf_folder(
        &self,
        dir: &str,
        place: Place,
        parent: Option<Uuid>,
    ) -> Result<ShelfRecord, PinkhaError> {
        let file = self
            .fs
            .read(&paths::join(dir, SHELF_FILE))
            .ok()
            .and_then(|text| ShelfFile::parse(&text).ok());
        let modified = time_text(self.fs.modified(dir)?);
        let id = file
            .as_ref()
            .and_then(ShelfFile::id)
            .unwrap_or_else(|| provisional_leaf_id(dir));
        let deleted_at = match place {
            Place::Live => None,
            Place::Compost => Some(
                file.as_ref()
                    .and_then(ShelfFile::deleted)
                    .unwrap_or_else(|| modified.clone()),
            ),
        };
        Ok(ShelfRecord {
            id,
            path: dir.to_string(),
            place,
            has_file: file.as_ref().and_then(ShelfFile::id).is_some(),
            parent_id: parent,
            name: shelf_name(dir, file.as_ref().and_then(ShelfFile::name)),
            icon: file.as_ref().and_then(ShelfFile::icon),
            manual_order: file.as_ref().and_then(ShelfFile::order),
            created_at: file
                .as_ref()
                .and_then(ShelfFile::created)
                .unwrap_or_else(|| modified.clone()),
            updated_at: modified,
            deleted_at,
        })
    }

    /// The compost: a folder with a `.pinkha.yaml` is a discarded shelf, a
    /// folder with a Pinkha `.base` a discarded book, a `.md` a discarded
    /// leaf; what is inside them is not indexed (it comes back with them).
    fn collect_compost(&self, dir: &str, found: &mut Found) -> Result<(), PinkhaError> {
        let origin = out_of_compost(dir);
        if dir != COMPOST_DIR {
            if self.fs.kind(&paths::join(dir, SHELF_FILE))? == Some(EntryKind::File) {
                let parent = self.live_shelf_at(paths::parent(origin))?;
                found
                    .shelves
                    .push(self.read_shelf_folder(dir, Place::Compost, parent)?);
                return Ok(());
            }
            if let Some(book) = self.read_book_folder(dir, Place::Compost)? {
                found.books.push(book);
                return Ok(());
            }
        }
        let ctx = Ctx {
            shelf: self.live_shelf_at(origin)?,
            parent: self
                .index
                .leaf_at(&format!("{origin}{}", paths::LEAF_EXTENSION))?
                .filter(|l| l.place == Place::Live)
                .map(|l| l.id),
            book: self
                .index
                .book_at(origin)?
                .filter(|b| b.place == Place::Live)
                .map(|b| b.id),
        };
        let entries = self.sorted_entries(dir)?;
        let mut stems = HashSet::new();
        for entry in entries.iter().filter(|e| e.kind == EntryKind::File) {
            let Some(stem) = paths::leaf_stem(&entry.name) else {
                continue;
            };
            let path = paths::join(dir, &entry.name);
            if let Some(leaf) = self.first_read(&path, &ctx, Place::Compost)? {
                stems.insert(paths::name_key(stem));
                found.leaves.push(leaf);
            }
        }
        for entry in entries.iter().filter(|e| e.kind == EntryKind::Dir) {
            if stems.contains(&paths::name_key(&entry.name)) {
                continue;
            }
            self.collect_compost(&paths::join(dir, &entry.name), found)?;
        }
        Ok(())
    }

    fn live_shelf_at(&self, dir: &str) -> Result<Option<Uuid>, PinkhaError> {
        if dir.is_empty() {
            return Ok(None);
        }
        Ok(self
            .index
            .shelf_at(dir)?
            .filter(|s| s.place == Place::Live)
            .map(|s| s.id))
    }

    /// Puts what a walk found into the index: ids first (so links resolve),
    /// then every leaf read again with links.
    fn commit(&self, found: Found) -> Result<(), PinkhaError> {
        let Found {
            mut leaves,
            shelves,
            books,
        } = found;
        for shelf in &shelves {
            self.index.put_shelf(shelf)?;
        }
        for book in &books {
            self.forget_schema(book.id);
            self.index.put_book(book)?;
        }
        // Two files with one id (a copy made in Files): the older keeps it,
        // the other gets a provisional id (§ 5.1).
        leaves.sort_by(|a, b| {
            let created = |l: &FoundLeaf| l.created.clone().unwrap_or_else(|| l.modified.clone());
            created(a)
                .cmp(&created(b))
                .then_with(|| a.path.cmp(&b.path))
        });
        let mut taken: HashSet<Uuid> = HashSet::new();
        let mut renamed: Vec<(Uuid, Uuid, String)> = Vec::new();
        for leaf in &mut leaves {
            let elsewhere = self
                .index
                .leaf(leaf.id)?
                .is_some_and(|r| r.path != leaf.path);
            if taken.contains(&leaf.id) || elsewhere {
                let fresh = provisional_leaf_id(&leaf.path);
                renamed.push((leaf.id, fresh, paths::subpage_dir(&leaf.path).to_string()));
                leaf.id = fresh;
                leaf.has_stored_id = false;
            }
            taken.insert(leaf.id);
        }
        for (old, fresh, dir) in &renamed {
            for leaf in &mut leaves {
                if leaf.ctx.parent == Some(*old) && paths::is_within(&leaf.path, dir) {
                    leaf.ctx.parent = Some(*fresh);
                }
            }
        }
        // First the names, so that every link can resolve…
        for leaf in &leaves {
            let created = leaf
                .created
                .clone()
                .unwrap_or_else(|| leaf.modified.clone());
            self.index.put_leaf(&LeafRecord {
                id: leaf.id,
                path: leaf.path.clone(),
                place: leaf.place,
                has_stored_id: leaf.has_stored_id,
                id_path: leaf.path.clone(),
                shelf_id: leaf.ctx.shelf,
                parent_leaf_id: leaf.ctx.parent,
                book_id: leaf.ctx.book,
                title: leaf.title.clone(),
                cover: None,
                icon: None,
                created_at: created,
                published_at: String::new(),
                updated_at: leaf.modified.clone(),
                pinned_at: None,
                manual_order: None,
                notion_id: None,
                deleted_at: leaf.deleted_at.clone(),
                body_text: String::new(),
                row_values: HashMap::new(),
                fingerprint: String::new(),
                origin_dir: None,
            })?;
        }
        // …then each leaf read with them.
        for leaf in &leaves {
            let parsed =
                self.parse_text(&leaf.text, &leaf.path, &leaf.path, &leaf.ctx, Some(leaf.id))?;
            let (mut record, targets) = self.record_from(
                &parsed,
                &leaf.text,
                &leaf.path,
                leaf.place,
                &leaf.ctx,
                leaf.deleted_at.clone(),
                &leaf.modified,
                &leaf.modified,
            )?;
            record.has_stored_id = leaf.has_stored_id;
            record.fingerprint = fingerprint(&leaf.text);
            self.index.put_leaf(&record)?;
            self.index.set_links(record.id, &targets)?;
        }
        Ok(())
    }

    /// Finishes the column renames an interruption left in a `.base` (§ 9.7).
    pub(crate) fn finish_pending_renames(&self) -> Result<(), PinkhaError> {
        for book in self.index.books(Place::Live)? {
            let text = self.fs.read(&book.base_path)?;
            let Ok(extras) = BaseExtras::from_text(&text) else {
                continue;
            };
            if extras.pending_renames().is_empty() {
                continue;
            }
            self.finish_renames(book.id, extras)?;
        }
        Ok(())
    }

    /// Moves every row still on an old column name to the new one, then
    /// clears `renamed_from` in the `.base`.
    pub(crate) fn finish_renames(
        &self,
        book_id: Uuid,
        mut extras: BaseExtras,
    ) -> Result<(), PinkhaError> {
        let Some(record) = self.index.book(book_id)? else {
            return Ok(());
        };
        let Some(book) = self.book_schema(book_id)? else {
            return Ok(());
        };
        for row in self.index.rows_of(book_id)? {
            if row.place != Place::Live {
                continue;
            }
            let parsed = self.parse_record(&row)?;
            let edits = resume_rename_edits(&book, &extras, &parsed.frontmatter);
            if edits.is_empty() {
                continue;
            }
            let renamed = apply_row_edits(&parsed.frontmatter, &edits);
            let links = self.links(Some(row.id));
            let values = read_row(&book, &renamed, &parsed.leaf.title, &links, self.zone).values;
            let stale_keys = edits
                .iter()
                .map(|edit| match edit {
                    RowKeyEdit::Rename { from, .. } => from.clone(),
                    RowKeyEdit::Remove { key } => key.clone(),
                })
                .collect();
            self.write_leaf_file(LeafWrite {
                path: row.path.clone(),
                leaf: parsed.leaf.clone(),
                previous: Some(parsed),
                place: Place::Live,
                deleted_at: None,
                ctx: Ctx::of(&row),
                row: Some(RowWrite {
                    book: &book,
                    values: &values,
                    stale_keys,
                }),
            })?;
        }
        for (column, _) in extras.pending_renames() {
            extras.clear_renamed_from(column);
        }
        let links = self.links(None);
        let inline = LeafInline { links: &links };
        let ctx = BaseContext::new(&record.path).with_inline(&inline);
        let text = write_base(&book, &ctx, Some(&extras));
        self.fs.write_atomic(&record.base_path, &text)?;
        self.forget_schema(book_id);
        Ok(())
    }

    /// Where a discarded item goes: the same path under `.trash/`, with a
    /// suffix when the compost already holds that name.
    pub(crate) fn compost_dir_for(&self, folder: &str) -> Result<String, PinkhaError> {
        self.prune_empty_compost_dirs(&in_compost(folder))?;
        let parent = in_compost(paths::parent(folder));
        self.unique_dir_path(&parent, paths::file_name(folder), None)
    }

    /// Removes `dir`, then its parents, while they are folders of the
    /// compost that hold no file at all: the path mirrors an item left
    /// behind when it came back. Only empty folders go
    /// ([`super::VaultFileSystem::remove_empty_dir`]); no file is touched.
    pub(crate) fn prune_empty_compost_dirs(&self, dir: &str) -> Result<(), PinkhaError> {
        let mut dir = dir.to_string();
        while paths::is_in_compost(&dir) && dir != COMPOST_DIR {
            if self.fs.kind(&dir)? == Some(EntryKind::Dir) {
                if self.holds_files(&dir)? {
                    break;
                }
                self.remove_empty_tree(&dir)?;
            }
            dir = paths::parent(&dir).to_string();
        }
        Ok(())
    }

    /// Removes a tree of empty folders, deepest first.
    fn remove_empty_tree(&self, dir: &str) -> Result<(), PinkhaError> {
        for entry in self.fs.list(dir)? {
            if entry.kind == EntryKind::Dir {
                self.remove_empty_tree(&paths::join(dir, &entry.name))?;
            }
        }
        Ok(self.fs.remove_empty_dir(dir)?)
    }

    fn holds_files(&self, dir: &str) -> Result<bool, PinkhaError> {
        for entry in self.fs.list(dir)? {
            let inside = match entry.kind {
                EntryKind::File => true,
                EntryKind::Dir => self.holds_files(&paths::join(dir, &entry.name))?,
            };
            if inside {
                return Ok(true);
            }
        }
        Ok(false)
    }
}
