//! The incremental index (PHASE-2-VAULT-APP § 7.1).
//!
//! The index keeps, per path, what the filesystem said of it at the last
//! refresh (the `files` table). A refresh walks the vault once, compares,
//! and reads only what changed — in one `read_many`. Most changes touch one
//! leaf; a change of **structure** (a folder or a `.md` that appears or
//! disappears, a `.base`, a `.pinkha.yaml`) reads that folder again, as
//! after a move. Then the leaves whose links may now resolve differently are
//! parsed again: those that linked to a leaf that changed, and those whose
//! `unresolved_links` name it.
//!
//! The rule it keeps: **a refresh gives the index a full rebuild would**
//! (the property test `tests/integration_vault_refresh.rs`). What it cannot
//! decide from the changes alone — two files claiming one id, a file whose
//! id changed, a very large change — it hands to a full rebuild, which also
//! runs at the first opening and for an index of another schema version.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use uuid::Uuid;

use super::fs::{FileStat, Fingerprint};
use super::index::{BookRecord, FileRow, INDEX_VERSION, LeafRecord, Place};
use super::lens::Touch;
use super::paths::{self, BASE_EXTENSION, LEAF_EXTENSION, SHELF_FILE};
use super::scan::Found;
use super::write::Ctx;
use super::{EntryKind, Vault};
use crate::application::error::PinkhaError;

/// A refresh that changes more than this share of the vault is a rebuild.
const REBUILD_SHARE: usize = 4;
/// …unless it changes fewer paths than this.
const REBUILD_FLOOR: usize = 64;

/// The paths the index follows: live folders, leaves, `.base` files and
/// shelf files; everything under `.trash/`. Not `.obsidian/`, `.pinkha/`,
/// the root `_assets/`, other hidden items, nor other files (images…).
pub(crate) fn indexed(path: &str, kind: EntryKind) -> bool {
    if path.is_empty() {
        return false;
    }
    if paths::is_in_compost(path) {
        return true;
    }
    let mut dir = String::new();
    let parts: Vec<&str> = path.split('/').collect();
    for (i, part) in parts.iter().enumerate() {
        let last = i + 1 == parts.len();
        if last && kind == EntryKind::File {
            return (*part == SHELF_FILE && i > 0)
                || (!part.starts_with('.')
                    && (part.ends_with(LEAF_EXTENSION) || part.ends_with(BASE_EXTENSION)));
        }
        if paths::is_ignored(&dir, part) {
            return false;
        }
        dir = paths::join(&dir, part);
    }
    true
}

/// A file whose bytes the index reads.
pub(crate) fn worth_reading(path: &str) -> bool {
    let name = paths::file_name(path);
    name.ends_with(LEAF_EXTENSION) || name.ends_with(BASE_EXTENSION) || name == SHELF_FILE
}

/// What a leaf record says to the links of other leaves: a change of any of
/// these may make a link resolve (or render) differently.
#[derive(PartialEq, Eq)]
struct LinkFace {
    path: String,
    title: String,
    place: Place,
    available: bool,
    parent: Option<Uuid>,
}

impl LinkFace {
    fn of(record: &LeafRecord) -> Self {
        Self {
            path: record.path.clone(),
            title: record.title_text(),
            place: record.place,
            available: record.available,
            parent: record.parent_leaf_id,
        }
    }
}

fn stem_key(path: &str) -> String {
    paths::name_key(paths::leaf_stem(paths::file_name(path)).unwrap_or_default())
}

fn base_key(book: &BookRecord) -> String {
    paths::name_key(paths::file_name(&book.base_path))
}

/// What one refresh found to do.
#[derive(Default)]
struct Plan {
    /// Leaf files that went away (live).
    gone_leaves: Vec<String>,
    /// Folders that went away (live).
    gone_dirs: Vec<String>,
    /// Leaf files to read again (live).
    leaves: BTreeSet<String>,
    /// Folders to read again, as after a move (live).
    regions: BTreeSet<String>,
    /// Folders whose shelf or book record is to read again, contents aside.
    records: BTreeSet<String>,
    /// Something under `.trash/` changed: read the compost again.
    compost: bool,
}

impl Vault<'_> {
    /// A full rebuild, read in one `walk` and one `read_many`; the `files`
    /// table follows. Gives every leaf id before and after.
    pub(crate) fn full_rebuild(&self) -> Result<Vec<Uuid>, PinkhaError> {
        let mut touched: BTreeSet<Uuid> = self.all_leaf_ids()?;
        let walk = self.fs.walk("")?;
        let wanted: Vec<String> = walk
            .iter()
            .filter(|e| {
                e.stat.kind == EntryKind::File
                    && e.stat.download.is_readable()
                    && indexed(&e.path, EntryKind::File)
                    && worth_reading(&e.path)
            })
            .map(|e| e.path.clone())
            .collect();
        let texts = self.read_batch(&wanted)?;
        self.lens
            .prefetch(Some(("", walk.as_slice())), texts.clone());
        self.index.transaction(|| {
            self.rebuild()?;
            self.index.forget_files_within("")?;
            for entry in walk.iter().filter(|e| indexed(&e.path, e.stat.kind)) {
                let fingerprint = texts
                    .get(&entry.path)
                    .map(|b| Fingerprint::of(b).into_string());
                self.index
                    .put_file(&entry.path, &FileRow::of(&entry.stat, fingerprint))?;
            }
            self.index.set_version(INDEX_VERSION)
        })?;
        self.lens.drop_prefetch();
        self.finish_pending_renames()?;
        touched.extend(self.all_leaf_ids()?);
        Ok(touched.into_iter().collect())
    }

    /// Catches the index up with the files: the whole vault for `None`,
    /// else the given paths. See the module documentation.
    pub(crate) fn refresh(&self, scopes: Option<&[String]>) -> Result<Vec<Uuid>, PinkhaError> {
        if self.index.version()? != INDEX_VERSION {
            return self.full_rebuild();
        }
        let scopes: Vec<String> = match scopes {
            Some(scopes) => scopes.to_vec(),
            None => vec![String::new()],
        };
        let whole = scopes.iter().any(String::is_empty);
        let scopes = if whole { vec![String::new()] } else { scopes };

        // What is there now.
        let mut walk = Vec::new();
        let mut forced: HashSet<String> = HashSet::new();
        let mut now: BTreeMap<String, FileStat> = BTreeMap::new();
        for scope in &scopes {
            if scope.is_empty() {
                walk = self.fs.walk("")?;
                now.extend(walk.iter().map(|e| (e.path.clone(), e.stat.clone())));
                continue;
            }
            let Some(stat) = self.fs.stat(scope)? else {
                continue;
            };
            if stat.kind == EntryKind::Dir {
                now.extend(self.fs.walk(scope)?.into_iter().map(|e| (e.path, e.stat)));
            } else {
                // Named by the host: read whatever its date says.
                forced.insert(scope.clone());
            }
            now.insert(scope.clone(), stat);
        }
        now.retain(|path, stat| indexed(path, stat.kind));

        // What the index knew.
        let mut known: BTreeMap<String, FileRow> = BTreeMap::new();
        for scope in &scopes {
            known.extend(self.index.files_within(scope)?);
        }

        let mut vanished: Vec<String> = Vec::new();
        let mut appeared: Vec<String> = Vec::new();
        let mut changed: Vec<String> = Vec::new();
        for (path, row) in &known {
            match now.get(path) {
                None => vanished.push(path.clone()),
                Some(stat) if stat.kind != row.kind => {
                    vanished.push(path.clone());
                    appeared.push(path.clone());
                }
                Some(stat) if !row.matches(stat) || forced.contains(path) => {
                    changed.push(path.clone())
                }
                Some(_) => {}
            }
        }
        appeared.extend(now.keys().filter(|p| !known.contains_key(*p)).cloned());
        if vanished.is_empty() && appeared.is_empty() && changed.is_empty() {
            return Ok(vec![]);
        }
        let size = vanished.len() + appeared.len() + changed.len();
        if whole && size > REBUILD_FLOOR && size > now.len() / REBUILD_SHARE {
            return self.full_rebuild();
        }

        // The bytes of what changed, in one batch.
        let first: Vec<String> = appeared
            .iter()
            .chain(&changed)
            .filter(|p| {
                now.get(*p).is_some_and(|s| {
                    s.kind == EntryKind::File && s.download.is_readable() && worth_reading(p)
                })
            })
            .cloned()
            .collect();
        let mut texts = self.read_batch(&first)?;
        let plan = self.plan(&now, &known, &vanished, &appeared, &changed, &texts);

        // Then everything the folders to read again hold.
        let mut second: Vec<String> = Vec::new();
        for (path, stat) in &now {
            let inside = plan.regions.iter().any(|r| paths::is_within(path, r))
                || (plan.compost && paths::is_in_compost(path));
            if inside
                && stat.kind == EntryKind::File
                && stat.download.is_readable()
                && worth_reading(path)
                && !texts.contains_key(path)
            {
                second.push(path.clone());
            }
        }
        texts.extend(self.read_batch(&second)?);
        let listing = whole.then_some(("", walk.as_slice()));
        self.lens.prefetch(listing, texts.clone());

        self.strict.set(true);
        self.escalate.set(false);
        let applied = self
            .index
            .attempt(|| self.apply(&plan, &scopes, &now, &known, &mut texts));
        self.strict.set(false);
        self.lens.drop_prefetch();
        match applied? {
            Some(touched) => {
                self.finish_pending_renames()?;
                Ok(touched)
            }
            None => self.full_rebuild(),
        }
    }

    fn read_batch(&self, paths: &[String]) -> Result<HashMap<String, Vec<u8>>, PinkhaError> {
        if paths.is_empty() {
            return Ok(HashMap::new());
        }
        Ok(self
            .fs
            .read_many(paths)?
            .into_iter()
            .filter_map(|outcome| outcome.contents.ok().map(|b| (outcome.path, b)))
            .collect())
    }

    fn all_leaf_ids(&self) -> Result<BTreeSet<Uuid>, PinkhaError> {
        let mut ids = BTreeSet::new();
        for place in [Place::Live, Place::Compost] {
            ids.extend(self.index.leaves(place)?.into_iter().map(|r| r.id));
        }
        Ok(ids)
    }

    /// Sorts the changes into what to read again.
    fn plan(
        &self,
        now: &BTreeMap<String, FileStat>,
        known: &BTreeMap<String, FileRow>,
        vanished: &[String],
        appeared: &[String],
        changed: &[String],
        texts: &HashMap<String, Vec<u8>>,
    ) -> Plan {
        let is_dir = |path: &str| now.get(path).is_some_and(|s| s.kind == EntryKind::Dir);
        let mut plan = Plan::default();
        for path in vanished {
            if paths::is_in_compost(path) {
                plan.compost = true;
                continue;
            }
            let Some(row) = known.get(path) else {
                continue;
            };
            let name = paths::file_name(path);
            if row.kind == EntryKind::Dir {
                plan.gone_dirs.push(path.clone());
            } else if name.ends_with(LEAF_EXTENSION) {
                plan.gone_leaves.push(path.clone());
                let sub = paths::subpage_dir(path);
                if is_dir(sub) {
                    // `X/` without `X.md` is a shelf or a book now (§ 2.2).
                    plan.regions.insert(sub.to_string());
                }
            } else {
                let dir = paths::parent(path);
                if !dir.is_empty() && is_dir(dir) {
                    plan.regions.insert(dir.to_string());
                }
            }
        }
        let fresh: HashSet<&String> = appeared.iter().collect();
        for path in appeared.iter().chain(changed) {
            if paths::is_in_compost(path) {
                plan.compost = true;
                continue;
            }
            let Some(stat) = now.get(path) else {
                continue;
            };
            let name = paths::file_name(path);
            if stat.kind == EntryKind::Dir {
                if fresh.contains(path) {
                    plan.regions.insert(path.clone());
                } else {
                    plan.records.insert(path.clone());
                }
            } else if name.ends_with(LEAF_EXTENSION) {
                plan.leaves.insert(path.clone());
                let sub = paths::subpage_dir(path);
                if fresh.contains(path) && is_dir(sub) {
                    plan.regions.insert(sub.to_string());
                }
            } else {
                let dir = paths::parent(path);
                if dir.is_empty() {
                    continue;
                }
                // Pinkha's own write, or the same bytes again: the folder
                // keeps its meaning, only its record's dates move.
                let same = match (texts.get(path), known.get(path)) {
                    (Some(bytes), Some(row)) => {
                        row.fingerprint.as_deref() == Some(Fingerprint::of(bytes).as_str())
                    }
                    _ => false,
                };
                if same {
                    plan.records.insert(dir.to_string());
                } else {
                    plan.regions.insert(dir.to_string());
                }
            }
        }
        // A discarded item belongs to the live folder its origin names: when
        // the structure of the live library changes, the compost is read again.
        if !plan.regions.is_empty() || !plan.gone_dirs.is_empty() {
            plan.compost = true;
        }
        // The outermost folders only; what they hold is read with them.
        let all: Vec<String> = plan.regions.iter().cloned().collect();
        plan.regions.retain(|r| {
            !all.iter().any(|o| o != r && paths::is_within(r, o))
                && !plan.gone_dirs.iter().any(|g| paths::is_within(r, g))
        });
        let regions = plan.regions.clone();
        let inside = |path: &str| regions.iter().any(|r| paths::is_within(path, r));
        plan.leaves.retain(|p| !inside(p));
        plan.records.retain(|p| !inside(p));
        plan
    }

    /// Applies a plan to the index, in its transaction. `None` when a full
    /// rebuild must take over (and everything here is rolled back).
    fn apply(
        &self,
        plan: &Plan,
        scopes: &[String],
        now: &BTreeMap<String, FileStat>,
        known: &BTreeMap<String, FileRow>,
        texts: &mut HashMap<String, Vec<u8>>,
    ) -> Result<Option<Vec<Uuid>>, PinkhaError> {
        let origins = self.origins()?;
        let books_before: Vec<BookRecord> = self.books_in(plan)?;

        // 1. What went away.
        for path in &plan.gone_leaves {
            if let Some(record) = self.index.leaf_at(path)?.filter(|r| r.place == Place::Live) {
                let id = record.id;
                self.remember_leaf(record)?;
                self.index.remove_leaf(id)?;
            }
        }
        for dir in &plan.gone_dirs {
            self.forget_under(dir)?;
            self.forget_records_at(dir)?;
        }

        // 2. Leaves read again, together.
        // Each leaf's folder is read before any of them is forgotten: `X.md`
        // read again in the same batch as `X/y.md` is still `y`'s parent.
        let mut contexts: HashMap<String, Ctx> = HashMap::new();
        for path in &plan.leaves {
            contexts.insert(path.clone(), self.container_of(paths::parent(path))?);
        }
        let mut old_ids: HashMap<String, Uuid> = HashMap::new();
        for path in &plan.leaves {
            if let Some(record) = self.index.leaf_at(path)? {
                old_ids.insert(path.clone(), record.id);
                let id = record.id;
                self.remember_leaf(record)?;
                self.index.remove_leaf(id)?;
            }
        }
        let mut found = Found::default();
        for path in &plan.leaves {
            let ctx = contexts.remove(path).unwrap_or_default();
            let id = self.find_leaf(path, &ctx, Place::Live, &mut found)?;
            if let (Some(old), Some(id)) = (old_ids.get(path), id)
                && *old != id
            {
                // Its id changed: what pointed at the old one, its
                // sub-pages included, is a rebuild's work.
                return Ok(None);
            }
        }
        self.commit(found)?;

        // 3. Folders read again, as after a move.
        for dir in &plan.regions {
            self.forget_records_at(dir)?;
            self.index_folder(dir)?;
        }

        // 4. Records whose dates moved.
        for dir in &plan.records {
            self.refresh_records_at(dir)?;
        }

        // 5. The compost.
        if plan.compost || self.compost_is_stale()? {
            self.reindex_compost(&origins)?;
        }
        self.check_released_ids()?;
        if self.escalate.get() {
            return Ok(None);
        }

        // 6. Links that may resolve differently now.
        let touched = self.relink(plan, &books_before, texts)?;
        if self.escalate.get() {
            return Ok(None);
        }

        // 7. What the files are now.
        for scope in scopes {
            self.index.forget_files_within(scope)?;
        }
        for (path, stat) in now {
            let fingerprint = match texts.get(path) {
                Some(bytes) => Some(Fingerprint::of(bytes).into_string()),
                None => known
                    .get(path)
                    .filter(|row| row.matches(stat))
                    .and_then(|row| row.fingerprint.clone()),
            };
            self.index.put_file(path, &FileRow::of(stat, fingerprint))?;
        }
        Ok(Some(touched))
    }

    /// Where each leaf lived before, for a leaf another app moved to the
    /// compost (as `rebuild` does, § 20.6).
    fn origins(&self) -> Result<HashMap<Uuid, String>, PinkhaError> {
        let mut origins = HashMap::new();
        for leaf in self.index.leaves(Place::Live)? {
            origins.insert(leaf.id, paths::parent(&leaf.path).to_string());
        }
        for leaf in self.index.leaves(Place::Compost)? {
            if let Some(origin) = leaf.origin_dir {
                origins.insert(leaf.id, origin);
            }
        }
        Ok(origins)
    }

    /// True when a discarded leaf no longer sits under the live containers
    /// its origin (or its mirrored path) names: a leaf appeared or left there.
    fn compost_is_stale(&self) -> Result<bool, PinkhaError> {
        for leaf in self.index.leaves(Place::Compost)? {
            let expected = match &leaf.origin_dir {
                Some(origin) => self.container_of(origin)?,
                None => self.compost_read_ctx(paths::parent(&leaf.path))?,
            };
            if expected != Ctx::of(&leaf) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// The books a plan may change, before it runs.
    fn books_in(&self, plan: &Plan) -> Result<Vec<BookRecord>, PinkhaError> {
        let mut out = Vec::new();
        for dir in plan.regions.iter().chain(&plan.gone_dirs) {
            out.extend(self.index.book_at(dir)?);
            out.extend(self.index.books_under(dir)?);
        }
        if plan.compost {
            out.extend(self.index.books(Place::Compost)?);
        }
        Ok(out)
    }

    /// A shelf or book the refresh forgot held an id another folder also
    /// claims: which folder holds it now is a rebuild's choice.
    fn check_released_ids(&self) -> Result<(), PinkhaError> {
        let remembered = self.remembered.borrow();
        let released: HashSet<Uuid> = remembered
            .shelves
            .values()
            .map(|s| s.id)
            .chain(remembered.books.values().map(|b| b.id))
            .chain(remembered.leaves.values().map(|l| l.record.id))
            .collect();
        if released.is_empty() {
            return Ok(());
        }
        let claimed = |id: &Option<Uuid>| id.is_some_and(|id| released.contains(&id));
        for place in [Place::Live, Place::Compost] {
            let shelves = self.index.shelves(place)?;
            let books = self.index.books(place)?;
            let leaves = self.index.leaves(place)?;
            if shelves.iter().any(|s| claimed(&s.claimed_id))
                || books.iter().any(|b| claimed(&b.claimed_id))
                || leaves.iter().any(|l| claimed(&l.claimed_id))
            {
                self.escalate.set(true);
            }
        }
        Ok(())
    }

    /// Forgets the shelf or book a folder was (it is read again, or gone).
    fn forget_records_at(&self, dir: &str) -> Result<(), PinkhaError> {
        if let Some(shelf) = self.index.shelf_at(dir)? {
            self.index.remove_shelf(shelf.id)?;
            self.remembered
                .borrow_mut()
                .shelves
                .insert(shelf.path.clone(), shelf);
        }
        if let Some(book) = self.index.book_at(dir)? {
            self.forget_schema(book.id);
            self.index.remove_book(book.id)?;
            self.remembered
                .borrow_mut()
                .books
                .insert(book.path.clone(), book);
        }
        Ok(())
    }

    /// A folder whose date (or shelf file's date) moved: its shelf or book
    /// record is read again, its contents are not.
    fn refresh_records_at(&self, dir: &str) -> Result<(), PinkhaError> {
        if let Some(shelf) = self.index.shelf_at(dir)? {
            let fresh = self.read_shelf_folder(dir, shelf.place, shelf.parent_id)?;
            if fresh.id != shelf.id {
                self.escalate.set(true);
                return Ok(());
            }
            self.index.put_shelf(&fresh)?;
        }
        if let Some(book) = self.index.book_at(dir)? {
            match self.read_book_folder(dir, book.place)? {
                Some(fresh) if fresh.id == book.id => {
                    self.forget_schema(book.id);
                    self.index.put_book(&fresh)?;
                }
                _ => self.escalate.set(true),
            }
        }
        Ok(())
    }

    /// Reads the compost again, whole (it is small, and its layout is
    /// whatever Obsidian left).
    fn reindex_compost(&self, origins: &HashMap<Uuid, String>) -> Result<(), PinkhaError> {
        for leaf in self.index.leaves(Place::Compost)? {
            let id = leaf.id;
            self.remember_leaf(leaf)?;
            self.index.remove_leaf(id)?;
        }
        for shelf in self.index.shelves(Place::Compost)? {
            self.index.remove_shelf(shelf.id)?;
            self.remembered
                .borrow_mut()
                .shelves
                .insert(shelf.path.clone(), shelf);
        }
        for book in self.index.books(Place::Compost)? {
            self.forget_schema(book.id);
            self.index.remove_book(book.id)?;
            self.remembered
                .borrow_mut()
                .books
                .insert(book.path.clone(), book);
        }
        self.collect_compost_into_index(origins)
    }

    /// Parses again the leaves whose links may resolve differently: those
    /// linking to a leaf or book whose path, title, place or availability
    /// changed, those missing a name that changed, and the parents of the
    /// folders read again (their sub-pages). Gives every leaf touched.
    fn relink(
        &self,
        plan: &Plan,
        books_before: &[BookRecord],
        texts: &mut HashMap<String, Vec<u8>>,
    ) -> Result<Vec<Uuid>, PinkhaError> {
        // Before and after, for every leaf the refresh forgot or wrote.
        let before: HashMap<Uuid, LeafRecord> = self
            .remembered
            .borrow()
            .leaves
            .values()
            .map(|r| (r.record.id, r.record.clone()))
            .collect();
        let mut after: HashMap<Uuid, LeafRecord> = HashMap::new();
        for path in &plan.leaves {
            if let Some(record) = self.index.leaf_at(path)? {
                after.insert(record.id, record);
            }
        }
        for dir in &plan.regions {
            for record in self.index.leaves_under(dir)? {
                after.insert(record.id, record);
            }
        }
        if plan.compost {
            for record in self.index.leaves(Place::Compost)? {
                after.insert(record.id, record);
            }
        }
        // Every leaf whose record is not what it was — a new date alone (a
        // file Pinkha wrote, now seen on disk) is not news to the app.
        let undated = |record: Option<&LeafRecord>| {
            record.map(|r| LeafRecord {
                updated_at: String::new(),
                ..r.clone()
            })
        };
        let mut touched: BTreeSet<Uuid> = BTreeSet::new();
        for id in before.keys().chain(after.keys()) {
            if undated(before.get(id)) != undated(after.get(id)) {
                touched.insert(*id);
            }
        }
        let mut moved: BTreeSet<Uuid> = BTreeSet::new();
        let mut names: BTreeSet<String> = BTreeSet::new();
        for (id, old) in &before {
            if after.get(id).map(LinkFace::of) != Some(LinkFace::of(old)) {
                moved.insert(*id);
                names.insert(stem_key(&old.path));
            }
        }
        for (id, new) in &after {
            if before.get(id).map(LinkFace::of) != Some(LinkFace::of(new)) {
                moved.insert(*id);
                names.insert(stem_key(&new.path));
            }
        }
        let books_after = self.books_in(plan)?;
        let mut book_ids: BTreeSet<Uuid> = BTreeSet::new();
        for book in books_before.iter().chain(&books_after) {
            let same =
                books_before.iter().any(|b| b == book) && books_after.iter().any(|b| b == book);
            if !same {
                book_ids.insert(book.id);
                names.insert(base_key(book));
            }
        }

        let names: Vec<String> = names.into_iter().filter(|n| !n.is_empty()).collect();
        let mut targets: Vec<Uuid> = moved.iter().copied().chain(book_ids).collect();
        for name in &names {
            targets.extend(self.index.live_leaves_with_stem(name)?.iter().map(|r| r.id));
        }
        let mut sources: BTreeSet<Uuid> = self
            .index
            .sources_linking_to(&targets)?
            .into_iter()
            .collect();
        sources.extend(self.index.sources_missing(&names)?);
        for dir in &plan.regions {
            if let Some(parent) = self.index.leaf_at(&format!("{dir}{LEAF_EXTENSION}"))? {
                sources.insert(parent.id);
            }
        }

        let mut records = Vec::new();
        for id in &sources {
            if let Some(record) = self.index.leaf(*id)?.filter(|r| r.available) {
                records.push(record);
            }
        }
        let missing: Vec<String> = records
            .iter()
            .map(|r| r.path.clone())
            .filter(|p| !texts.contains_key(p))
            .collect();
        texts.extend(self.read_batch(&missing)?);
        for record in &records {
            let Some(bytes) = texts.get(&record.path) else {
                continue;
            };
            let Ok(text) = String::from_utf8(bytes.clone()) else {
                continue;
            };
            self.relink_one(record, &text)?;
            if self.index.leaf(record.id)?.as_ref() != Some(record) {
                touched.insert(record.id);
            }
        }
        Ok(touched.into_iter().collect())
    }

    /// One leaf parsed again from its unchanged text, with today's links.
    fn relink_one(&self, record: &LeafRecord, text: &str) -> Result<(), PinkhaError> {
        // A discarded leaf is read as the compost reads it, then keeps the
        // containers its origin gave it (`collect_compost_into_index`).
        let ctx = match record.place {
            Place::Live => Ctx::of(record),
            Place::Compost => self.compost_read_ctx(paths::parent(&record.path))?,
        };
        let Ok(parsed) =
            self.parse_text(text, &record.path, &record.id_path, &ctx, Some(record.id))
        else {
            return Ok(());
        };
        let (mut fresh, targets) = self.record_from(
            &parsed,
            text,
            &record.path,
            record.place,
            &ctx,
            parsed.deleted_at.clone(),
            &record.updated_at,
            &record.updated_at,
        )?;
        fresh.has_stored_id = record.has_stored_id;
        fresh.id_path = record.id_path.clone();
        fresh.origin_dir = record.origin_dir.clone();
        fresh.claimed_id = record.claimed_id;
        fresh.shelf_id = record.shelf_id;
        fresh.parent_leaf_id = record.parent_leaf_id;
        fresh.book_id = record.book_id;
        self.index.put_leaf(&fresh)?;
        self.index_links(fresh.id, &targets)
    }

    /// Notes in the `files` table what Pinkha just changed: the bytes it
    /// wrote are known, their date is not — the next refresh reads them
    /// once, finds the same bytes, and changes nothing else.
    pub(crate) fn note_touches(&self, touches: Vec<Touch>) -> Result<(), PinkhaError> {
        if touches.is_empty() {
            return Ok(());
        }
        let stale = |kind: EntryKind, size: Option<u64>, fingerprint: Option<String>| FileRow {
            kind,
            modified_ms: None,
            size,
            download: super::Download::NotUbiquitous,
            has_conflicts: false,
            fingerprint,
        };
        self.index.transaction(|| {
            for touch in touches {
                match touch {
                    Touch::Wrote {
                        path,
                        fingerprint,
                        size,
                    } => {
                        if indexed(&path, EntryKind::File) {
                            self.index.put_file(
                                &path,
                                &stale(
                                    EntryKind::File,
                                    Some(size),
                                    Some(fingerprint.into_string()),
                                ),
                            )?;
                        }
                    }
                    Touch::Dir { path } => {
                        if indexed(&path, EntryKind::Dir) && self.index.file(&path)?.is_none() {
                            self.index
                                .put_file(&path, &stale(EntryKind::Dir, None, None))?;
                        }
                    }
                    Touch::Moved { from, to } => self.index.move_files(&from, &to)?,
                    Touch::Gone { path } => self.index.forget_files_within(&path)?,
                }
            }
            Ok(())
        })
    }
}
