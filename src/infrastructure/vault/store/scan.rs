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
use super::{EntryKind, Vault, VaultCondition, fingerprint, time_text};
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

/// What the index knew of the items it forgot during an operation, by
/// path: an iCloud placeholder found at the same path keeps it (§ 3.2 of
/// PHASE-2-VAULT-APP), since its file cannot be read.
#[derive(Default)]
pub(crate) struct Remembered {
    pub leaves: HashMap<String, RememberedLeaf>,
    pub shelves: HashMap<String, ShelfRecord>,
    pub books: HashMap<String, BookRecord>,
}

/// A forgotten leaf: its record, what it linked to, what it could not resolve.
#[derive(Clone)]
pub(crate) struct RememberedLeaf {
    pub record: LeafRecord,
    pub links: Vec<Uuid>,
    pub unresolved: Vec<String>,
}

/// True when `error` says the file is an iCloud placeholder.
pub(crate) fn is_placeholder(error: &std::io::Error) -> bool {
    matches!(
        VaultCondition::of(error),
        Some(VaultCondition::NotDownloaded { .. })
    )
}

/// True when the store met a placeholder, whatever it was doing.
pub(crate) fn met_placeholder(error: &PinkhaError) -> bool {
    match error {
        PinkhaError::Io(io) => is_placeholder(io),
        PinkhaError::NotDownloaded { .. } => true,
        _ => false,
    }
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
    /// For a placeholder: the record it keeps, and what it linked to.
    placeholder: Option<RememberedLeaf>,
    /// The id the file states, when another file holds it.
    claimed_id: Option<Uuid>,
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
            self.remember_everything()?;
            self.index.clear_items()?;
            let mut found = Found::default();
            self.collect_contents("", &Ctx::default(), &mut found)?;
            self.commit(found)?;
            self.collect_compost_into_index(&origins)
        })
    }

    /// Reads `.trash/` into the index, the live library being indexed
    /// already; a discarded leaf whose origin is known keeps it.
    pub(crate) fn collect_compost_into_index(
        &self,
        origins: &HashMap<Uuid, String>,
    ) -> Result<(), PinkhaError> {
        let mut found = Found::default();
        if self.fs.kind(COMPOST_DIR)? == Some(EntryKind::Dir) {
            self.collect_compost(COMPOST_DIR, &mut found)?;
        }
        self.commit(found)?;
        for mut leaf in self.index.leaves(Place::Compost)? {
            // A placeholder brings the origin it had (its id may have changed).
            let origin = origins.get(&leaf.id).or(leaf.origin_dir.as_ref()).cloned();
            if let Some(origin) = origin {
                leaf.origin_dir = Some(origin.clone());
                let ctx = self.container_of(&origin)?;
                leaf.shelf_id = ctx.shelf;
                leaf.book_id = ctx.book;
                leaf.parent_leaf_id = ctx.parent;
                self.index.put_leaf(&leaf)?;
            }
        }
        Ok(())
    }

    /// Reads one leaf file into `found` (a placeholder included); gives
    /// its id, `None` when the file cannot be read as a leaf.
    pub(crate) fn find_leaf(
        &self,
        path: &str,
        ctx: &Ctx,
        place: Place,
        found: &mut Found,
    ) -> Result<Option<Uuid>, PinkhaError> {
        Ok(self.first_read(path, ctx, place)?.map(|leaf| {
            let id = leaf.id;
            found.leaves.push(leaf);
            id
        }))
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
            let id = leaf.id;
            self.remember_leaf(leaf)?;
            self.index.remove_leaf(id)?;
        }
        for shelf in self.index.shelves_under(dir)? {
            self.index.remove_shelf(shelf.id)?;
            self.remembered
                .borrow_mut()
                .shelves
                .insert(shelf.path.clone(), shelf);
        }
        for book in self.index.books_under(dir)? {
            self.forget_schema(book.id);
            self.index.remove_book(book.id)?;
            self.remembered
                .borrow_mut()
                .books
                .insert(book.path.clone(), book);
        }
        Ok(())
    }

    pub(crate) fn remember_leaf(&self, record: LeafRecord) -> Result<(), PinkhaError> {
        let links = self.index.links_from(record.id)?;
        let unresolved = self.index.unresolved_of(record.id)?;
        self.remembered.borrow_mut().leaves.insert(
            record.path.clone(),
            RememberedLeaf {
                record,
                links,
                unresolved,
            },
        );
        Ok(())
    }

    /// Everything the index holds, before a rebuild forgets it.
    pub(crate) fn remember_everything(&self) -> Result<(), PinkhaError> {
        for place in [Place::Live, Place::Compost] {
            for leaf in self.index.leaves(place)? {
                self.remember_leaf(leaf)?;
            }
            let mut remembered = self.remembered.borrow_mut();
            for shelf in self.index.shelves(place)? {
                remembered.shelves.insert(shelf.path.clone(), shelf);
            }
            for book in self.index.books(place)? {
                remembered.books.insert(book.path.clone(), book);
            }
        }
        Ok(())
    }

    /// A leaf whose file is a placeholder: what the index knew at that
    /// path, else a provisional record named after the file. Never a
    /// deletion (§ 3.2): the leaf stays listed, unavailable.
    fn placeholder_leaf(
        &self,
        path: &str,
        ctx: &Ctx,
        place: Place,
    ) -> Result<FoundLeaf, PinkhaError> {
        let modified = time_text(self.fs.modified(path)?);
        let remembered = self.remembered.borrow().leaves.get(path).cloned();
        let known = match remembered {
            Some(known) => known,
            None => {
                let stem = paths::leaf_stem(paths::file_name(path)).unwrap_or_default();
                let record = LeafRecord {
                    id: provisional_leaf_id(path),
                    path: path.to_string(),
                    place,
                    has_stored_id: false,
                    id_path: path.to_string(),
                    shelf_id: ctx.shelf,
                    parent_leaf_id: ctx.parent,
                    book_id: ctx.book,
                    title: vec![InlineText {
                        content: stem.to_string(),
                        styles: vec![],
                    }],
                    cover: None,
                    icon: None,
                    created_at: modified.clone(),
                    published_at: String::new(),
                    updated_at: modified.clone(),
                    pinned_at: None,
                    manual_order: None,
                    notion_id: None,
                    deleted_at: None,
                    body_text: String::new(),
                    tags: Vec::new(),
                    files: Vec::new(),
                    row_values: HashMap::new(),
                    fingerprint: String::new(),
                    origin_dir: None,
                    available: false,
                    claimed_id: None,
                };
                RememberedLeaf {
                    record,
                    links: vec![],
                    unresolved: vec![],
                }
            }
        };
        let record = &known.record;
        Ok(FoundLeaf {
            path: path.to_string(),
            text: String::new(),
            ctx: ctx.clone(),
            place,
            id: record.id,
            has_stored_id: record.has_stored_id,
            title: record.title.clone(),
            created: Some(record.created_at.clone()),
            deleted_at: record.deleted_at.clone(),
            modified: record.updated_at.clone(),
            placeholder: Some(known.clone()),
            claimed_id: record.claimed_id,
        })
    }

    fn sorted_entries(&self, dir: &str) -> Result<Vec<super::DirEntry>, PinkhaError> {
        let mut entries = self.fs.list(dir)?;
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(entries)
    }

    /// A first read, without links, for what the walk needs: the id, the
    /// title, the dates. A file that cannot be read is left out of the index
    /// — and left alone on disk; a placeholder is kept (§ 3.2).
    fn first_read(
        &self,
        path: &str,
        ctx: &Ctx,
        place: Place,
    ) -> Result<Option<FoundLeaf>, PinkhaError> {
        let text = match self.fs.read(path) {
            Ok(text) => text,
            Err(e) if is_placeholder(&e) => {
                return self.placeholder_leaf(path, ctx, place).map(Some);
            }
            Err(_) => return Ok(None),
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
            placeholder: None,
            claimed_id: None,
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
    /// `Err` with a placeholder when a `.base` could not be read for that
    /// reason and no other one answers.
    pub(crate) fn base_in(&self, dir: &str) -> Result<Option<(String, String)>, PinkhaError> {
        let wanted = paths::name_key(&format!("{}{BASE_EXTENSION}", paths::file_name(dir)));
        let mut bases: Vec<String> = self
            .sorted_entries(dir)?
            .into_iter()
            .filter(|e| e.kind == EntryKind::File && e.name.ends_with(BASE_EXTENSION))
            .map(|e| e.name)
            .collect();
        bases.sort_by_key(|name| paths::name_key(name) != wanted);
        let mut placeholder = None;
        for name in bases {
            let path = paths::join(dir, &name);
            match self.fs.read(&path) {
                Ok(text) if BaseExtras::from_text(&text).is_ok() => return Ok(Some((path, text))),
                Err(e) if is_placeholder(&e) => placeholder = placeholder.or(Some(e)),
                _ => {}
            }
        }
        match placeholder {
            Some(e) => Err(e.into()),
            None => Ok(None),
        }
    }

    /// A folder that is not a leaf's sub-pages: a book when it holds a
    /// Pinkha `.base`, a shelf otherwise (§ 2.1, § 2.3).
    fn classify_folder(
        &self,
        dir: &str,
        parent: &Ctx,
        found: &mut Found,
    ) -> Result<Ctx, PinkhaError> {
        if let Some(mut book) = self.read_book_folder(dir, Place::Live)? {
            // A book folder copied in Finder: the first one read keeps the
            // id, the copy gets a provisional one (as a leaf does, § 5.1).
            if found.books.iter().any(|b| b.id == book.id) {
                book.claimed_id = Some(book.id);
                book.id = provisional_leaf_id(dir);
            }
            let ctx = Ctx {
                book: Some(book.id),
                ..Ctx::default()
            };
            found.books.push(book);
            return Ok(ctx);
        }
        let mut shelf = self.read_shelf_folder(dir, Place::Live, parent.shelf)?;
        if found.shelves.iter().any(|s| s.id == shelf.id) {
            shelf.claimed_id = Some(shelf.id);
            shelf.id = provisional_leaf_id(dir);
            shelf.has_file = false;
        }
        let ctx = Ctx {
            shelf: Some(shelf.id),
            ..Ctx::default()
        };
        found.shelves.push(shelf);
        Ok(ctx)
    }

    pub(crate) fn read_book_folder(
        &self,
        dir: &str,
        place: Place,
    ) -> Result<Option<BookRecord>, PinkhaError> {
        let (base_path, text) = match self.base_in(dir) {
            Ok(Some(found)) => found,
            Ok(None) => return Ok(None),
            // Its `.base` is a placeholder: the book the index knew there
            // stays a book; a folder never seen is read as a shelf until
            // the file downloads (§ 3.2).
            Err(e) if met_placeholder(&e) => {
                let known = self.remembered.borrow().books.get(dir).cloned();
                return Ok(known.map(|mut book| {
                    book.place = place;
                    book
                }));
            }
            Err(e) => return Err(e),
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
            claimed_id: None,
            manual_order: book.manual_order,
            next_book_id: book.next_book_id,
        }))
    }

    pub(crate) fn read_shelf_folder(
        &self,
        dir: &str,
        place: Place,
        parent: Option<Uuid>,
    ) -> Result<ShelfRecord, PinkhaError> {
        let file = match self.fs.read(&paths::join(dir, SHELF_FILE)) {
            Ok(text) => ShelfFile::parse(&text).ok(),
            Err(e) if is_placeholder(&e) => {
                // Its `.pinkha.yaml` is a placeholder: keep what the index
                // knew of the shelf there, id and name included.
                let known = self.remembered.borrow().shelves.get(dir).cloned();
                if let Some(mut shelf) = known {
                    shelf.place = place;
                    shelf.parent_id = parent;
                    return Ok(shelf);
                }
                None
            }
            Err(_) => None,
        };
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
            claimed_id: None,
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
                let mut shelf = self.read_shelf_folder(dir, Place::Compost, parent)?;
                // A discarded copy never takes the id of a live shelf.
                if found.shelves.iter().any(|s| s.id == shelf.id)
                    || self.index.shelf(shelf.id)?.is_some()
                {
                    shelf.claimed_id = Some(shelf.id);
                    shelf.id = provisional_leaf_id(dir);
                    shelf.has_file = false;
                }
                found.shelves.push(shelf);
                return Ok(());
            }
            if let Some(mut book) = self.read_book_folder(dir, Place::Compost)? {
                if found.books.iter().any(|b| b.id == book.id)
                    || self.index.book(book.id)?.is_some()
                {
                    book.claimed_id = Some(book.id);
                    book.id = provisional_leaf_id(dir);
                }
                found.books.push(book);
                return Ok(());
            }
        }
        let ctx = self.compost_read_ctx(dir)?;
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

    /// What a leaf in a folder of the compost is read as: the live
    /// containers its mirrored path names.
    pub(crate) fn compost_read_ctx(&self, dir: &str) -> Result<Ctx, PinkhaError> {
        let origin = out_of_compost(dir);
        Ok(Ctx {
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
        })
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
    pub(crate) fn commit(&self, found: Found) -> Result<(), PinkhaError> {
        let Found {
            mut leaves,
            shelves,
            books,
        } = found;
        for shelf in &shelves {
            if self.strict.get()
                && self
                    .index
                    .shelf(shelf.id)?
                    .is_some_and(|s| s.path != shelf.path)
            {
                // Two folders claim one shelf id: which one a rebuild
                // keeps depends on the order it reads them in.
                self.escalate.set(true);
            }
            self.index.put_shelf(shelf)?;
        }
        for book in &books {
            if self.strict.get()
                && self
                    .index
                    .book(book.id)?
                    .is_some_and(|b| b.path != book.path)
            {
                self.escalate.set(true);
            }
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
                // A refresh cannot tell which of the two a full rebuild
                // would keep (it sees only what changed): it hands over.
                if self.strict.get() {
                    self.escalate.set(true);
                }
                let fresh = provisional_leaf_id(&leaf.path);
                renamed.push((leaf.id, fresh, paths::subpage_dir(&leaf.path).to_string()));
                if leaf.placeholder.is_none() {
                    leaf.claimed_id = Some(leaf.id);
                }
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
                tags: Vec::new(),
                files: Vec::new(),
                row_values: HashMap::new(),
                fingerprint: String::new(),
                origin_dir: None,
                available: leaf.placeholder.is_none(),
                claimed_id: leaf.claimed_id,
            })?;
        }
        // …then each leaf read with them; a placeholder keeps its record.
        for leaf in &leaves {
            if let Some(known) = &leaf.placeholder {
                let mut record = known.record.clone();
                record.id = leaf.id;
                record.path = leaf.path.clone();
                record.place = leaf.place;
                record.has_stored_id = leaf.has_stored_id;
                record.shelf_id = leaf.ctx.shelf;
                record.parent_leaf_id = leaf.ctx.parent;
                record.book_id = leaf.ctx.book;
                record.deleted_at = match leaf.place {
                    Place::Live => None,
                    Place::Compost => record.deleted_at.or_else(|| Some(leaf.modified.clone())),
                };
                record.available = false;
                self.index.put_leaf(&record)?;
                self.index.set_links(record.id, &known.links)?;
                self.index.set_unresolved(record.id, &known.unresolved)?;
                continue;
            }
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
            record.claimed_id = leaf.claimed_id;
            record.fingerprint = fingerprint(&leaf.text);
            self.index.put_leaf(&record)?;
            self.index_links(record.id, &targets)?;
        }
        Ok(())
    }

    /// Finishes the column renames an interruption left in a `.base` (§ 9.7).
    pub(crate) fn finish_pending_renames(&self) -> Result<(), PinkhaError> {
        for book in self.index.books(Place::Live)? {
            let text = match self.fs.read(&book.base_path) {
                Ok(text) => text,
                // Finished once it downloads: the next reindex comes back here.
                Err(e) if is_placeholder(&e) => continue,
                // Gone since the last refresh of its folder: nothing to finish.
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(e) => return Err(e.into()),
            };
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
        let mut unfinished = false;
        for row in self.index.rows_of(book_id)? {
            if row.place != Place::Live {
                continue;
            }
            if !row.available {
                // A placeholder row is renamed once it downloads; until
                // then the `.base` keeps `renamed_from` for it.
                unfinished = true;
                continue;
            }
            let parsed = self.parse_record(&row)?;
            let edits = resume_rename_edits(&book, &extras, &parsed.frontmatter);
            if edits.is_empty() {
                continue;
            }
            let renamed = apply_row_edits(&parsed.frontmatter, &edits);
            let links = self.quiet_links();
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
        if unfinished {
            return Ok(());
        }
        for (column, _) in extras.pending_renames() {
            extras.clear_renamed_from(column);
        }
        let links = self.quiet_links();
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
