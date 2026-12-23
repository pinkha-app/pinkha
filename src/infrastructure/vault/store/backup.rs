//! What a vault snapshot holds, and putting back what a vault lost
//! (PHASE-2-VAULT-APP § 6.3, step R7).
//!
//! iCloud carries a deletion to every device, and a folder dropped in the
//! Finder empties the Library everywhere. A snapshot is the vault's
//! **content** copied outside it, file by file; this module gathers it
//! ([`MarkdownVaultStore::capture`]) and writes back what is missing
//! ([`MarkdownVaultStore::restore_missing`]). The snapshot file itself (a
//! SQLite file next to the classic snapshots) is
//! `infrastructure::vault_snapshot`.
//!
//! The rules the restore keeps:
//!
//! - it writes **only** what is missing: an item whose id is still live or
//!   in `.trash/`, or whose exact bytes are somewhere in the vault, is
//!   present; a path some other file occupies is left to that file;
//! - it **never replaces a file**: the bytes go to a staging file first,
//!   then [`VaultFileSystem::rename`] moves it into place — the one call of
//!   the port that refuses to replace anything, and that the host makes
//!   under a single coordination of both paths. A file that appears at the
//!   last moment keeps its place;
//! - each file's bytes are checked against the fingerprint taken with them:
//!   a damaged copy is not written;
//! - everything goes through the port, like any other write of the store.
//!
//! [`VaultFileSystem::rename`]: super::VaultFileSystem::rename

use std::collections::{HashMap, HashSet};
use std::io;

use uuid::Uuid;

use super::index::{Place, millis};
use super::paths::{self, SHELF_FILE};
use super::refresh::{indexed, worth_reading};
use super::{EntryKind, Fingerprint, MarkdownVaultStore, Vault, VaultCondition};
use crate::application::error::PinkhaError;

/// Where a restored file waits before it is moved into place. Inside the
/// vault (a move never leaves it), hidden, and never indexed. A file left
/// here means a file appeared at its place during the restore: a copy of
/// snapshot bytes, named by their fingerprint, that the next restore reuses.
pub const RESTORE_STAGING_DIR: &str = ".pinkha/restore";

/// What an item file is, as the index knew it when the snapshot was taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemKind {
    Leaf,
    Book,
    Shelf,
}

impl ItemKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ItemKind::Leaf => "leaf",
            ItemKind::Book => "book",
            ItemKind::Shelf => "shelf",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "leaf" => Some(ItemKind::Leaf),
            "book" => Some(ItemKind::Book),
            "shelf" => Some(ItemKind::Shelf),
            _ => None,
        }
    }
}

/// Whether a snapshot holds a file's bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureState {
    /// The bytes are in the snapshot (for a folder: the folder is).
    Stored,
    /// An iCloud placeholder: the bytes were not on the device.
    Placeholder,
    /// The file could not be read; listed so the snapshot says so.
    Unreadable,
}

impl CaptureState {
    pub fn as_str(self) -> &'static str {
        match self {
            CaptureState::Stored => "stored",
            CaptureState::Placeholder => "placeholder",
            CaptureState::Unreadable => "unreadable",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "stored" => Some(CaptureState::Stored),
            "placeholder" => Some(CaptureState::Placeholder),
            "unreadable" => Some(CaptureState::Unreadable),
            _ => None,
        }
    }
}

/// One file (or shelf folder) of a snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapturedFile {
    /// Relative to the vault, as the port names it.
    pub path: String,
    /// A folder only for a shelf that has no `.pinkha.yaml`: the folder is
    /// the shelf.
    pub kind: EntryKind,
    pub state: CaptureState,
    pub bytes: Option<Vec<u8>>,
    /// The SHA-256 of `bytes`, or what the index last knew of a placeholder.
    pub fingerprint: Option<String>,
    pub modified_ms: Option<i64>,
    /// The leaf, book or shelf this file is, when the index knew it.
    pub item: Option<(ItemKind, Uuid)>,
}

/// The files a snapshot keeps (§ 6.3): every `.md`, `.base` and
/// `.pinkha.yaml` the index follows, in the vault and in `.trash/` — not
/// `.obsidian/`, `.pinkha/`, the root `_assets/` (images: later, as
/// `CoverBackup` does), nor any other file. A folder only as a shelf.
pub fn keeps(path: &str, kind: EntryKind) -> bool {
    match kind {
        EntryKind::File => indexed(path, kind) && worth_reading(path),
        EntryKind::Dir => indexed(path, kind),
    }
}

/// What a restore did, file by file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RestoreReport {
    /// The vault paths written (or folders made), sorted.
    pub restored: Vec<String>,
    /// Missing items whose place another file holds: left alone.
    pub path_taken: Vec<String>,
    /// Items still in the vault, by id (live or in `.trash/`) or by bytes.
    pub already_present: u32,
    /// Snapshot entries without bytes (placeholders, unreadable files).
    pub without_bytes: u32,
    /// Entries whose bytes no longer match their fingerprint.
    pub damaged: u32,
}

impl MarkdownVaultStore {
    /// Every file a snapshot keeps, with its bytes, read in one `walk` and
    /// one `read_many` (one coordinated batch on iOS). The index is caught
    /// up first, so each file is tagged with the item it is.
    ///
    /// Taken under the store's lock: none of Pinkha's own writes lands in
    /// the middle. Another app's write can, and each file is still whole —
    /// the port writes a file in one step, so a read sees the old bytes or
    /// the new ones.
    ///
    /// A read cancelled by the host (the app suspended during the wait)
    /// abandons the whole capture: a snapshot is complete or not taken.
    pub fn capture(&self) -> Result<Vec<CapturedFile>, PinkhaError> {
        self.with(|vault| vault.capture())
    }

    /// Writes back, from a snapshot, every file that is missing — and only
    /// those. See the module documentation for what counts as missing and
    /// why nothing present is ever replaced. The index catches up after.
    pub fn restore_missing(&self, files: &[CapturedFile]) -> Result<RestoreReport, PinkhaError> {
        self.with(|vault| vault.restore_missing(files))
    }
}

impl Vault<'_> {
    fn capture(&self) -> Result<Vec<CapturedFile>, PinkhaError> {
        self.refresh(None)?;
        let items = self.items_by_path()?;
        let known = self.index.files_within("")?;
        let walk = self.fs.walk("")?;

        let mut out = Vec::new();
        let mut wanted = Vec::new();
        let mut dates: HashMap<String, Option<i64>> = HashMap::new();
        for entry in &walk {
            if !keeps(&entry.path, entry.stat.kind) {
                continue;
            }
            let modified_ms = millis(entry.stat.modified);
            match entry.stat.kind {
                EntryKind::Dir => {
                    if let Some(item @ (ItemKind::Shelf, _)) = items.get(&entry.path) {
                        out.push(CapturedFile {
                            path: entry.path.clone(),
                            kind: EntryKind::Dir,
                            state: CaptureState::Stored,
                            bytes: None,
                            fingerprint: None,
                            modified_ms,
                            item: Some(*item),
                        });
                    }
                }
                EntryKind::File if entry.stat.download.is_readable() => {
                    dates.insert(entry.path.clone(), modified_ms);
                    wanted.push(entry.path.clone());
                }
                EntryKind::File => out.push(CapturedFile {
                    path: entry.path.clone(),
                    kind: EntryKind::File,
                    state: CaptureState::Placeholder,
                    bytes: None,
                    fingerprint: known.get(&entry.path).and_then(|r| r.fingerprint.clone()),
                    modified_ms,
                    item: items.get(&entry.path).copied(),
                }),
            }
        }

        if !wanted.is_empty() {
            for outcome in self.fs.read_many(&wanted)? {
                let item = items.get(&outcome.path).copied();
                let modified_ms = dates.get(&outcome.path).copied().flatten();
                let (state, bytes, fingerprint) = match outcome.contents {
                    Ok(bytes) => {
                        let fingerprint = Fingerprint::of(&bytes).into_string();
                        (CaptureState::Stored, Some(bytes), Some(fingerprint))
                    }
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => {
                        return Err(PinkhaError::Io(e));
                    }
                    // Gone between the walk and the read: not in the vault.
                    Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                    Err(e) => {
                        let state = match VaultCondition::of(&e) {
                            Some(VaultCondition::NotDownloaded { .. }) => CaptureState::Placeholder,
                            _ => CaptureState::Unreadable,
                        };
                        let known = known.get(&outcome.path).and_then(|r| r.fingerprint.clone());
                        (state, None, known)
                    }
                };
                out.push(CapturedFile {
                    path: outcome.path,
                    kind: EntryKind::File,
                    state,
                    bytes,
                    fingerprint,
                    modified_ms,
                    item,
                });
            }
        }
        out.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(out)
    }

    /// The file (or folder) that is each leaf, book and shelf, live or in
    /// the compost.
    fn items_by_path(&self) -> Result<HashMap<String, (ItemKind, Uuid)>, PinkhaError> {
        let mut items = HashMap::new();
        for place in [Place::Live, Place::Compost] {
            for record in self.index.leaves(place)? {
                items.insert(record.path, (ItemKind::Leaf, record.id));
            }
            for record in self.index.books(place)? {
                items.insert(record.base_path, (ItemKind::Book, record.id));
            }
            for record in self.index.shelves(place)? {
                let path = if record.has_file {
                    paths::join(&record.path, SHELF_FILE)
                } else {
                    record.path
                };
                items.insert(path, (ItemKind::Shelf, record.id));
            }
        }
        Ok(items)
    }

    fn item_exists(&self, (kind, id): (ItemKind, Uuid)) -> Result<bool, PinkhaError> {
        Ok(match kind {
            ItemKind::Leaf => self.index.leaf(id)?.is_some(),
            ItemKind::Book => self.index.book(id)?.is_some(),
            ItemKind::Shelf => self.index.shelf(id)?.is_some(),
        })
    }

    fn restore_missing(&self, files: &[CapturedFile]) -> Result<RestoreReport, PinkhaError> {
        // What is there now: live, in the compost, or a placeholder.
        self.refresh(None)?;
        let present_bytes: HashSet<String> = self
            .index
            .files_within("")?
            .into_values()
            .filter_map(|row| row.fingerprint)
            .collect();
        // Every question below goes to the disk, not to a cached walk.
        self.lens.forget();
        let mut report = RestoreReport::default();
        let written = self.write_missing(files, &present_bytes, &mut report);
        // The restored files must be found as new by the refresh — a folder
        // noted as Pinkha's own would hide that its contents appeared.
        let _ = self.lens.take_touches();
        let refreshed = self.refresh(None);
        written?;
        refreshed?;
        report.restored.sort();
        report.path_taken.sort();
        Ok(report)
    }

    fn write_missing(
        &self,
        files: &[CapturedFile],
        present_bytes: &HashSet<String>,
        report: &mut RestoreReport,
    ) -> Result<(), PinkhaError> {
        for file in files {
            if !keeps(&file.path, file.kind) {
                continue;
            }
            if let Some(item) = file.item
                && self.item_exists(item)?
            {
                report.already_present += 1;
                continue;
            }
            if file.kind == EntryKind::Dir {
                if self.fs.stat(&file.path)?.is_some() {
                    report.already_present += 1;
                } else {
                    self.fs.create_dir_all(&file.path)?;
                    report.restored.push(file.path.clone());
                }
                continue;
            }
            let Some(bytes) = &file.bytes else {
                report.without_bytes += 1;
                continue;
            };
            let fingerprint = Fingerprint::of(bytes);
            if file.fingerprint.as_deref() != Some(fingerprint.as_str()) {
                report.damaged += 1;
                continue;
            }
            if present_bytes.contains(fingerprint.as_str()) {
                report.already_present += 1;
                continue;
            }
            if self.fs.stat(&file.path)?.is_some() {
                report.path_taken.push(file.path.clone());
                continue;
            }
            let staging = paths::join(RESTORE_STAGING_DIR, fingerprint.as_str());
            self.fs.write_atomic_if(&staging, bytes, None)?;
            match self.fs.rename(&staging, &file.path) {
                Ok(()) => report.restored.push(file.path.clone()),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                    report.path_taken.push(file.path.clone());
                }
                Err(e) => return Err(e.into()),
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::repository::LeafRepository;
    use crate::application::shelf_repository::ShelfRepository;
    use crate::domain::leaf::{InlineText, Leaf};
    use crate::infrastructure::vault::store::{Download, VaultFileSystem};

    fn runs(text: &str) -> Vec<InlineText> {
        vec![InlineText {
            content: text.to_string(),
            styles: vec![],
        }]
    }

    fn leaf(store: &MarkdownVaultStore, title: &str) -> Leaf {
        let leaf = Leaf::new(runs(title));
        LeafRepository::save(store, &leaf).expect("save");
        leaf
    }

    #[test]
    fn a_capture_keeps_the_items_and_nothing_else() {
        let (store, fs) = MarkdownVaultStore::in_memory().expect("vault");
        let kept = leaf(&store, "Kept");
        let thrown = leaf(&store, "Thrown");
        LeafRepository::delete(&store, thrown.id).expect("discard");
        fs.write_atomic(".obsidian/app.json", "{}")
            .expect("obsidian");
        fs.write_atomic("_assets/a.png", "png").expect("asset");
        fs.write_atomic("notes.txt", "text").expect("other file");
        fs.write_atomic(".pinkha/passages/x.json", "{}")
            .expect("cache");

        let captured = store.capture().expect("capture");
        let paths: Vec<&str> = captured.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(paths, vec![".trash/Thrown.md", "Kept.md"]);
        let kept_file = &captured[1];
        assert_eq!(kept_file.item, Some((ItemKind::Leaf, kept.id)));
        assert_eq!(kept_file.state, CaptureState::Stored);
        let bytes = kept_file.bytes.as_deref().expect("bytes");
        assert_eq!(bytes, fs.read("Kept.md").expect("file").as_bytes());
        assert_eq!(
            kept_file.fingerprint.as_deref(),
            Some(Fingerprint::of(bytes).as_str())
        );
        assert_eq!(captured[0].item, Some((ItemKind::Leaf, thrown.id)));
    }

    #[test]
    fn a_placeholder_is_listed_without_bytes() {
        let (store, fs) = MarkdownVaultStore::in_memory().expect("vault");
        let cloud = leaf(&store, "Cloud");
        fs.set_download("Cloud.md", Download::NotDownloaded);
        let captured = store.capture().expect("capture");
        assert_eq!(captured.len(), 1);
        assert_eq!(captured[0].state, CaptureState::Placeholder);
        assert_eq!(captured[0].bytes, None);
        assert_eq!(captured[0].item, Some((ItemKind::Leaf, cloud.id)));
    }

    #[test]
    fn a_shelf_without_its_file_is_kept_as_a_folder() {
        let (store, fs) = MarkdownVaultStore::in_memory().expect("vault");
        fs.create_dir_all("Empty").expect("folder");
        store.refresh(None).expect("refresh");
        let captured = store.capture().expect("capture");
        assert_eq!(captured.len(), 1);
        assert_eq!(captured[0].kind, EntryKind::Dir);
        assert!(matches!(captured[0].item, Some((ItemKind::Shelf, _))));
    }

    #[test]
    fn restore_writes_back_only_what_is_missing() {
        let (store, fs) = MarkdownVaultStore::in_memory().expect("vault");
        let shelf = ShelfRepository::create(&store, "Cuisine", None).expect("shelf");
        let gone = leaf(&store, "Gone");
        LeafRepository::move_to_shelf(&store, gone.id, Some(shelf.id)).expect("shelve");
        let moved = leaf(&store, "Moved");
        let edited = leaf(&store, "Edited");
        let snapshot = store.capture().expect("capture");
        let gone_text = fs.read("Cuisine/Gone.md").expect("gone");

        // The loss: a shelf taken out of the vault by another app. Then the
        // user moves a leaf and edits another.
        fs.take_externally("Cuisine").expect("wipe");
        fs.rename_externally("Moved.md", "Elsewhere.md")
            .expect("move");
        let edited_text = fs.read("Edited.md").expect("edited");
        fs.write_externally("Edited.md", &format!("{edited_text}\nNew line.\n"))
            .expect("edit");
        let before = fs.files();

        let report = store.restore_missing(&snapshot).expect("restore");
        assert_eq!(
            report.restored,
            vec![
                "Cuisine/.pinkha.yaml".to_string(),
                "Cuisine/Gone.md".to_string()
            ]
        );
        assert!(report.path_taken.is_empty());
        assert_eq!(report.already_present, 2, "Moved by id, Edited by id");
        assert_eq!(fs.read("Cuisine/Gone.md").expect("back"), gone_text);
        // Nothing present was touched.
        let after = fs.files();
        for (path, text) in &before {
            assert_eq!(after.get(path), Some(text), "{path} untouched");
        }
        assert!(
            !after.contains_key("Moved.md"),
            "no duplicate of a moved leaf"
        );
        // The index knows them again, under their own ids.
        assert!(LeafRepository::load(&store, gone.id).is_ok());
        assert_eq!(
            LeafRepository::load(&store, gone.id)
                .expect("load")
                .shelf_id,
            Some(shelf.id)
        );
        let _ = (moved, edited);
    }

    #[test]
    fn restore_never_replaces_a_file_at_the_place() {
        let (store, fs) = MarkdownVaultStore::in_memory().expect("vault");
        let gone = leaf(&store, "Note");
        let snapshot = store.capture().expect("capture");
        fs.take_externally("Note.md").expect("wipe");
        // Another note now lives at that path, without the old id.
        fs.write_externally("Note.md", "# Someone else\n")
            .expect("other");

        let report = store.restore_missing(&snapshot).expect("restore");
        assert_eq!(report.path_taken, vec!["Note.md".to_string()]);
        assert!(report.restored.is_empty());
        assert_eq!(fs.read("Note.md").expect("kept"), "# Someone else\n");
        assert!(LeafRepository::load(&store, gone.id).is_err());
    }

    #[test]
    fn restore_skips_damaged_entries_and_entries_without_bytes() {
        let (store, fs) = MarkdownVaultStore::in_memory().expect("vault");
        leaf(&store, "A");
        leaf(&store, "B");
        let mut snapshot = store.capture().expect("capture");
        fs.take_externally("A.md").expect("wipe");
        fs.take_externally("B.md").expect("wipe");
        snapshot[0].bytes = Some(b"tampered".to_vec());
        snapshot[1].bytes = None;
        snapshot[1].state = CaptureState::Placeholder;

        let report = store.restore_missing(&snapshot).expect("restore");
        assert_eq!(report.damaged, 1);
        assert_eq!(report.without_bytes, 1);
        assert!(report.restored.is_empty());
        assert!(fs.files().is_empty(), "nothing written");
    }

    #[test]
    fn restore_ignores_paths_a_snapshot_never_keeps() {
        let (store, fs) = MarkdownVaultStore::in_memory().expect("vault");
        let bytes = b"alert(1)".to_vec();
        let foreign = CapturedFile {
            path: ".obsidian/plugins/x/main.js".to_string(),
            kind: EntryKind::File,
            state: CaptureState::Stored,
            fingerprint: Some(Fingerprint::of(&bytes).into_string()),
            bytes: Some(bytes),
            modified_ms: None,
            item: None,
        };
        let report = store.restore_missing(&[foreign]).expect("restore");
        assert_eq!(report, RestoreReport::default());
        assert!(fs.files().is_empty());
    }

    #[test]
    fn identical_bytes_elsewhere_count_as_present() {
        let (store, fs) = MarkdownVaultStore::in_memory().expect("vault");
        // An Obsidian note without id: its id is provisional, from its path.
        fs.write_externally("Plain.md", "Just text.\n")
            .expect("note");
        store.refresh(None).expect("refresh");
        let snapshot = store.capture().expect("capture");
        fs.rename_externally("Plain.md", "Folder/Plain.md")
            .expect("moved by the user");
        let report = store.restore_missing(&snapshot).expect("restore");
        assert_eq!(report.already_present, 1);
        assert!(!fs.files().contains_key("Plain.md"));
    }

    #[test]
    fn item_kinds_and_states_round_trip_their_names() {
        for kind in [ItemKind::Leaf, ItemKind::Book, ItemKind::Shelf] {
            assert_eq!(ItemKind::parse(kind.as_str()), Some(kind));
        }
        for state in [
            CaptureState::Stored,
            CaptureState::Placeholder,
            CaptureState::Unreadable,
        ] {
            assert_eq!(CaptureState::parse(state.as_str()), Some(state));
        }
        assert_eq!(ItemKind::parse("x"), None);
        assert_eq!(CaptureState::parse("x"), None);
    }
}
