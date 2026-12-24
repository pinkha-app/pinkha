//! Cross-domain library operations on the [`PinkhaApi`] facade.

use crate::application::use_cases;
use crate::domain::tag;

use super::types::{
    BlockSearchHitFfi, LeafMetaFfi, SuperSearchResultsFfi, TagFfi, TagRangeFfi, book_meta_to_ffi,
    leaf_meta_to_ffi, shelf_meta_to_ffi,
};
use super::types::{
    BulkOutcomeFfi, DuplicateReportFfi, LibraryCensusFfi, LibrarySnapshotFfi, RestoreOutcomeFfi,
};
use super::validation::{parse_uuid, parse_uuids, validate_string};
use super::{PinkhaApi, PinkhaError};
use crate::infrastructure::library_file;

/// The tags of a text, for the editor to show them as they are typed.
pub fn tags_in_text(text: String) -> Vec<TagRangeFfi> {
    let units = |from: usize, count: usize| {
        let length: usize = text
            .chars()
            .skip(from)
            .take(count)
            .map(char::len_utf16)
            .sum();
        u32::try_from(length).unwrap_or(u32::MAX)
    };
    tag::tags_in(&text)
        .into_iter()
        .map(|found| TagRangeFfi {
            start: units(0, found.start),
            length: units(found.start, found.length),
            name: found.name,
        })
        .collect()
}

impl PinkhaApi {
    /// Runs every search axis in a single call: leaf titles, block
    /// content (with snippets), book titles and shelf names. The
    /// leaf axis is deduplicated in Rust — a doc matching both title
    /// and content surfaces once in the title hits.
    pub fn super_search(&self, query: String) -> Result<SuperSearchResultsFfi, PinkhaError> {
        validate_string(&query, "query")?;
        let results = use_cases::super_search(&self.uow(), &query).map_err(PinkhaError::from)?;
        Ok(SuperSearchResultsFfi {
            leaves_by_title: results
                .leaves_by_title
                .into_iter()
                .map(leaf_meta_to_ffi)
                .collect(),
            leaves_by_content: results
                .leaves_by_content
                .into_iter()
                .map(|h| BlockSearchHitFfi {
                    doc: leaf_meta_to_ffi(h.doc),
                    block_id: h.block_id.to_string(),
                    snippet: h.snippet,
                    match_start: h.match_start,
                    match_len: h.match_len,
                })
                .collect(),
            books: results.books.into_iter().map(book_meta_to_ffi).collect(),
            shelves: results.shelves.into_iter().map(shelf_meta_to_ffi).collect(),
            tags: results.tags.into_iter().map(TagFfi::from).collect(),
        })
    }

    /// Every tag, parents of nested ones included, by name.
    pub fn list_tags(&self) -> Result<Vec<TagFfi>, PinkhaError> {
        let tags = use_cases::list_tags(&self.uow()).map_err(PinkhaError::from)?;
        Ok(tags.into_iter().map(TagFfi::from).collect())
    }

    /// The leaves that have a tag, or one nested in it.
    pub fn leaves_with_tag(&self, name: String) -> Result<Vec<LeafMetaFfi>, PinkhaError> {
        validate_string(&name, "name")?;
        let leaves = use_cases::leaves_with_tag(&self.uow(), &name).map_err(PinkhaError::from)?;
        Ok(leaves.into_iter().map(leaf_meta_to_ffi).collect())
    }

    /// Writes a self-contained copy of the whole library to `dest_path`,
    /// returning its size in bytes.
    ///
    /// The caller owns the destination — Swift passes a path inside the
    /// app sandbox, then hands the file to the share sheet. Keeping the
    /// copy in Rust means the export is made from the live connection,
    /// with the write-ahead log folded in; a Swift-side file copy of
    /// `pinkha.db` would ship a database missing its most recent writes.
    ///
    /// One snapshot covers leaves, books and shelves: the three stores
    /// share a single database file.
    pub fn export_library(&self, dest_path: String) -> Result<u64, PinkhaError> {
        validate_string(&dest_path, "dest_path")?;
        let (docs, _, _) = self.classic()?;
        docs.snapshot_to(&dest_path).map_err(PinkhaError::from)
    }

    /// Écrit un instantané horodaté dans `dir` et n'y conserve que les
    /// `keep` plus récents. Renvoie le chemin écrit.
    ///
    /// Pensé pour être appelé sans intervention de l'utilisateur — au
    /// passage en arrière-plan, par exemple. La perte du 2026-09-02 n'a pas
    /// été causée par une fausse manœuvre : la base a disparu pendant la
    /// nuit. Une protection qui exige une action volontaire n'aurait rien
    /// changé ce jour-là.
    ///
    /// Le nom porte la date en UTC au format trié (`pinkha-20260902-081900.db`)
    /// pour que l'ordre alphabétique soit l'ordre chronologique : la purge
    /// n'a pas à interroger le système de fichiers pour savoir qui est vieux.
    ///
    /// La purge ne touche QUE les fichiers qui portent ce préfixe et cette
    /// extension. Un dossier d'instantanés partagé avec autre chose ne doit
    /// jamais voir disparaître ce qui ne nous appartient pas.
    pub fn snapshot_library(&self, dir: String, keep: u32) -> Result<String, PinkhaError> {
        let (docs, _, _) = self.classic()?;
        validate_string(&dir, "dir")?;
        if keep == 0 {
            return Err(PinkhaError::InvalidOperation {
                detail: "keep must be at least 1 — a rotation that keeps nothing is not a backup"
                    .to_string(),
            });
        }
        let horodatage = chrono::Utc::now().format("%Y%m%d-%H%M%S").to_string();
        let base = std::path::Path::new(&dir);
        std::fs::create_dir_all(base).map_err(|e| PinkhaError::Storage {
            detail: e.to_string(),
        })?;
        let cible = base.join(format!("{SNAPSHOT_PREFIX}{horodatage}.db"));
        let chemin = cible.to_string_lossy().into_owned();

        docs.snapshot_to(&chemin).map_err(PinkhaError::from)?;
        prune_snapshots(base, keep as usize, SNAPSHOT_PREFIX, |path| {
            library_file::inspect(&path.to_string_lossy())
                .map(|c| !c.is_empty())
                .unwrap_or(false)
        })?;
        Ok(chemin)
    }

    /// Liste les instantanés présents dans `dir`, du plus récent au plus
    /// ancien. L'interface s'en sert pour montrer « dernière sauvegarde :
    /// … » — une protection silencieuse dont on ne voit rien inquiète plus
    /// qu'elle ne rassure.
    pub fn list_snapshots(&self, dir: String) -> Result<Vec<String>, PinkhaError> {
        validate_string(&dir, "dir")?;
        let mut noms = snapshot_names(std::path::Path::new(&dir), SNAPSHOT_PREFIX)?;
        noms.reverse();
        Ok(noms)
    }

    /// What the live library holds, as counts.
    ///
    /// Swift reads it at every launch and compares it with the previous
    /// launch: a library that drops to nothing between two launches is the
    /// symptom of the 2026 data losses, and it has to be noticed the same
    /// day rather than weeks later.
    pub fn library_census(&self) -> Result<LibraryCensusFfi, PinkhaError> {
        let (docs, _, _) = self.classic()?;
        docs.census().map(Into::into).map_err(PinkhaError::from)
    }

    /// What the snapshot at `path` holds, read without modifying it.
    ///
    /// The restore screen shows these numbers next to each snapshot. Dates
    /// alone are misleading: after a wipe, the automatic snapshots go on,
    /// and the newest ones are valid, recent — and empty.
    pub fn inspect_snapshot(&self, path: String) -> Result<LibraryCensusFfi, PinkhaError> {
        validate_string(&path, "path")?;
        library_file::inspect(&path)
            .map(Into::into)
            .map_err(PinkhaError::from)
    }

    /// Replaces the whole library with the snapshot at `source_path`.
    ///
    /// Before touching anything, the current library is written to
    /// `safety_dir` as an ordinary snapshot, so the restore itself shows up
    /// in the list and can be undone the same way it was done. If that copy
    /// cannot be written, nothing is restored.
    ///
    /// The source is vetted first (readable, a Pinkha library, not from a
    /// newer schema); a refusal leaves the library exactly as it was.
    pub fn restore_library(
        &self,
        source_path: String,
        safety_dir: String,
    ) -> Result<RestoreOutcomeFfi, PinkhaError> {
        let (docs, _, _) = self.classic()?;
        validate_string(&source_path, "source_path")?;
        validate_string(&safety_dir, "safety_dir")?;
        // Vet before writing the safety copy: a refusal should cost nothing.
        library_file::inspect(&source_path).map_err(PinkhaError::from)?;

        let base = std::path::Path::new(&safety_dir);
        std::fs::create_dir_all(base).map_err(|e| PinkhaError::Storage {
            detail: e.to_string(),
        })?;
        let horodatage = chrono::Utc::now().format("%Y%m%d-%H%M%S").to_string();
        let safety_copy_path = free_safety_path(base, SNAPSHOT_PREFIX, &horodatage)
            .to_string_lossy()
            .into_owned();
        docs.snapshot_to(&safety_copy_path)
            .map_err(PinkhaError::from)?;

        let census = docs.restore_from(&source_path).map_err(PinkhaError::from)?;
        Ok(RestoreOutcomeFfi {
            census: census.into(),
            safety_copy_path,
        })
    }

    /// Everything the library screen renders, in a single call.
    ///
    /// `PinkhaStore.load()` used to issue four separate FFI calls, and it
    /// runs after every mutation from roughly twenty call sites. Fetching
    /// the four lists together also keeps them consistent with each other:
    /// as four calls, a write landing between them could yield a shelf list
    /// that disagrees with the leaves said to live in it.
    ///
    /// Root-ness comes from `list_root_leaves`, deliberately — it is the one
    /// definition of "at the root", and adding a second spelling here is
    /// exactly the bug that once made leaves vanish when their shelf was
    /// discarded.
    pub fn library_snapshot(&self) -> Result<LibrarySnapshotFfi, PinkhaError> {
        let uow = self.uow();
        Ok(LibrarySnapshotFfi {
            root_leaves: use_cases::list_root_leaves(&uow)
                .map_err(PinkhaError::from)?
                .into_iter()
                .map(leaf_meta_to_ffi)
                .collect(),
            all_leaves: use_cases::list_leaves(&uow)
                .map_err(PinkhaError::from)?
                .into_iter()
                .map(leaf_meta_to_ffi)
                .collect(),
            books: crate::application::book_use_cases::list_books(&uow)
                .map_err(PinkhaError::from)?
                .into_iter()
                .map(book_meta_to_ffi)
                .collect(),
            shelves: crate::application::shelf_use_cases::list_shelves(&uow)
                .map_err(PinkhaError::from)?
                .into_iter()
                .map(shelf_meta_to_ffi)
                .collect(),
        })
    }

    /// Permanently purges every soft-deleted leaf, book and shelf
    /// in one bulk operation. Returns the total number of items removed.
    pub fn empty_trash(&self) -> Result<u32, PinkhaError> {
        let purged = use_cases::empty_trash(&self.uow()).map_err(PinkhaError::from)?;
        self.forget_purged_recents();
        Ok(purged)
    }

    /// Soft-deletes a mixed selection in a single call.
    ///
    /// Swift used to loop over the selection, paying one FFI crossing and
    /// one full library reload per item for what the user performed as a
    /// single tap. Ids that no longer exist are counted as `skipped`
    /// rather than failing the batch — a selection is a snapshot taken
    /// before the confirmation dialog, so it can go stale legitimately.
    pub fn delete_items(
        &self,
        leaf_ids: Vec<String>,
        book_ids: Vec<String>,
        shelf_ids: Vec<String>,
    ) -> Result<BulkOutcomeFfi, PinkhaError> {
        let (l, b, s) = (
            parse_uuids(leaf_ids)?,
            parse_uuids(book_ids)?,
            parse_uuids(shelf_ids)?,
        );
        let out = use_cases::delete_items(&self.uow(), &l, &b, &s).map_err(PinkhaError::from)?;
        Ok(BulkOutcomeFfi {
            affected: out.affected,
            skipped: out.skipped,
        })
    }

    /// Copies left by Notion re-imports before PRO-235, found by title
    /// **and** content (PRO-236). Read-only: nothing moves until the user
    /// picks what to keep.
    pub fn find_duplicates(&self) -> Result<DuplicateReportFfi, PinkhaError> {
        let uow = self.uow();
        Ok(DuplicateReportFfi {
            leaves: use_cases::find_duplicate_leaves(&uow)
                .map_err(PinkhaError::from)?
                .into_iter()
                .map(Into::into)
                .collect(),
            books: use_cases::find_duplicate_books(&uow)
                .map_err(PinkhaError::from)?
                .into_iter()
                .map(Into::into)
                .collect(),
            near_leaves: use_cases::find_near_duplicate_leaves(&uow)
                .map_err(PinkhaError::from)?
                .into_iter()
                .map(Into::into)
                .collect(),
        })
    }

    /// Keeps one leaf of a duplicate group and sends the others to the
    /// Compost. Refuses if any of them is not a copy of the kept one.
    pub fn resolve_duplicate_leaves(
        &self,
        keep_id: String,
        discard_ids: Vec<String>,
    ) -> Result<BulkOutcomeFfi, PinkhaError> {
        let keep = parse_uuid(&keep_id)?;
        let discard = parse_uuids(discard_ids)?;
        let out = use_cases::resolve_duplicate_leaves(&self.uow(), keep, &discard)
            .map_err(PinkhaError::from)?;
        Ok(BulkOutcomeFfi {
            affected: out.affected,
            skipped: out.skipped,
        })
    }

    /// Keeps one leaf of a near group and composts the others. Refuses any
    /// leaf whose title changed or whose content drifted below the near
    /// threshold since the screen was drawn.
    pub fn resolve_near_duplicate_leaves(
        &self,
        keep_id: String,
        discard_ids: Vec<String>,
    ) -> Result<BulkOutcomeFfi, PinkhaError> {
        let keep = parse_uuid(&keep_id)?;
        let discard = parse_uuids(discard_ids)?;
        let out = use_cases::resolve_near_duplicate_leaves(&self.uow(), keep, &discard)
            .map_err(PinkhaError::from)?;
        Ok(BulkOutcomeFfi {
            affected: out.affected,
            skipped: out.skipped,
        })
    }

    /// Same as [`Self::resolve_duplicate_leaves`], for books.
    pub fn resolve_duplicate_books(
        &self,
        keep_id: String,
        discard_ids: Vec<String>,
    ) -> Result<BulkOutcomeFfi, PinkhaError> {
        let keep = parse_uuid(&keep_id)?;
        let discard = parse_uuids(discard_ids)?;
        let out = use_cases::resolve_duplicate_books(&self.uow(), keep, &discard)
            .map_err(PinkhaError::from)?;
        Ok(BulkOutcomeFfi {
            affected: out.affected,
            skipped: out.skipped,
        })
    }

    /// Restores a mixed selection out of Compost. See [`Self::delete_items`].
    pub fn restore_items(
        &self,
        leaf_ids: Vec<String>,
        book_ids: Vec<String>,
        shelf_ids: Vec<String>,
    ) -> Result<BulkOutcomeFfi, PinkhaError> {
        let (l, b, s) = (
            parse_uuids(leaf_ids)?,
            parse_uuids(book_ids)?,
            parse_uuids(shelf_ids)?,
        );
        let out = use_cases::restore_items(&self.uow(), &l, &b, &s).map_err(PinkhaError::from)?;
        Ok(BulkOutcomeFfi {
            affected: out.affected,
            skipped: out.skipped,
        })
    }

    /// Permanently removes a mixed selection. See [`Self::delete_items`].
    pub fn purge_items(
        &self,
        leaf_ids: Vec<String>,
        book_ids: Vec<String>,
        shelf_ids: Vec<String>,
    ) -> Result<BulkOutcomeFfi, PinkhaError> {
        let (l, b, s) = (
            parse_uuids(leaf_ids)?,
            parse_uuids(book_ids)?,
            parse_uuids(shelf_ids)?,
        );
        let out = use_cases::purge_items(&self.uow(), &l, &b, &s).map_err(PinkhaError::from)?;
        self.forget_purged_recents();
        Ok(BulkOutcomeFfi {
            affected: out.affected,
            skipped: out.skipped,
        })
    }
}

/// Préfixe commun à tous les instantanés produits par `snapshot_library`.
/// La purge s'en sert pour ne jamais toucher un fichier étranger.
const SNAPSHOT_PREFIX: &str = "pinkha-";

/// A safety-copy path in `dir` that no file occupies yet.
///
/// `snapshot_to` overwrites its destination, and the name only carries the
/// second. Undoing a restore within the same second as the restore itself
/// would therefore name the new safety copy exactly like the file being
/// restored — and overwrite it with the current library before reading it.
/// The undo would silently restore the present instead of the past. A
/// safety copy never takes a name that is already taken.
pub(super) fn free_safety_path(
    dir: &std::path::Path,
    prefix: &str,
    horodatage: &str,
) -> std::path::PathBuf {
    let base = format!("{prefix}{horodatage}-before-restore");
    let first = dir.join(format!("{base}.db"));
    if !first.exists() {
        return first;
    }
    (2u32..)
        .map(|n| dir.join(format!("{base}-{n}.db")))
        .find(|candidate| !candidate.exists())
        .unwrap_or(first)
}

/// Noms des instantanés de `dir` qui portent `prefix`, triés par ordre
/// croissant — donc du plus ancien au plus récent, l'horodatage étant en
/// tête du nom.
pub(super) fn snapshot_names(
    dir: &std::path::Path,
    prefix: &str,
) -> Result<Vec<String>, PinkhaError> {
    if !dir.exists() {
        return Ok(Vec::new());
    }
    let mut noms: Vec<String> = std::fs::read_dir(dir)
        .map_err(|e| PinkhaError::Storage {
            detail: e.to_string(),
        })?
        .filter_map(|entree| entree.ok())
        .filter_map(|entree| entree.file_name().into_string().ok())
        .filter(|nom| nom.starts_with(prefix) && nom.ends_with(".db"))
        .collect();
    noms.sort();
    Ok(noms)
}

/// Ne conserve que les `keep` instantanés les plus récents de `dir` — sauf
/// le dernier instantané qui contient quelque chose, gardé quoi qu'il arrive.
///
/// Sans cette exception, la rotation détruit précisément la copie qui
/// compte. Après l'effacement d'une bibliothèque, les instantanés
/// automatiques continuent : valides, récents, et vides. Au rythme d'un
/// toutes les six heures, sept d'entre eux suffisent à pousser hors de la
/// rotation la dernière copie saine en 42 heures. C'est par chance que
/// celle du 2026-09-02 a survécu jusqu'au 2026-12-01.
///
/// La même règle sert aux instantanés de la bibliothèque classique
/// (`pinkha-`) et à ceux d'un vault (`vault-`) : seul `has_content` change.
pub(super) fn prune_snapshots(
    dir: &std::path::Path,
    keep: usize,
    prefix: &str,
    has_content: impl Fn(&std::path::Path) -> bool,
) -> Result<(), PinkhaError> {
    let noms = snapshot_names(dir, prefix)?;
    if noms.len() <= keep {
        return Ok(());
    }
    // Du plus récent au plus ancien : dans le cas courant, l'instantané qui
    // vient d'être écrit est plein et la recherche s'arrête au premier.
    let dernier_plein = noms.iter().rev().find(|nom| has_content(&dir.join(nom)));
    for nom in &noms[..noms.len() - keep] {
        if Some(nom) == dernier_plein {
            continue;
        }
        // Un échec de suppression ne doit pas invalider un instantané qui
        // vient d'être écrit avec succès : le fichier neuf est ce qui
        // protège l'utilisateur, le ménage peut attendre le prochain tour.
        let _ = std::fs::remove_file(dir.join(nom));
    }
    Ok(())
}
