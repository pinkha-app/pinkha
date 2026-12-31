//! What only a vault does (PHASE-2-VAULT-APP § 3, § 4, § 6.4, § 7): its
//! index catching up with its files, its placeholders and conflicts, its
//! census, and « keep both ». On the classic library each refuses with
//! `InvalidOperation`, as the classic-only methods do on a vault.

use crate::application::book_repository::BookRepository;
use crate::application::repository::LeafRepository;
use crate::application::shelf_repository::ShelfRepository;
use crate::domain::leaf::Leaf;
use crate::infrastructure::vault::store::paths::composed;

use super::types::LibraryCensusFfi;
use super::validation::{parse_json, parse_uuid, validate_string};
use super::{Backend, PinkhaApi, PinkhaError};

fn ids(ids: Vec<uuid::Uuid>) -> Vec<String> {
    ids.into_iter().map(|id| id.to_string()).collect()
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

impl PinkhaApi {
    pub fn is_vault(&self) -> bool {
        matches!(self.backend, Backend::Vault { .. })
    }

    /// Catches the index up with the files: the whole vault for `None`.
    /// Gives the leaves whose record changed, for the app to reload them.
    pub fn refresh_vault(&self, paths: Option<Vec<String>>) -> Result<Vec<String>, PinkhaError> {
        let store = self.vault()?;
        if let Some(paths) = &paths {
            for path in paths {
                validate_string(path, "path")?;
            }
        }
        // The host's paths, spelt as the index holds them.
        let paths = paths.map(|p| p.iter().map(|p| composed(p)).collect::<Vec<_>>());
        Ok(ids(store.refresh(paths.as_deref())?))
    }

    /// Forgets the index and reads the whole vault again.
    pub fn rebuild_vault_index(&self) -> Result<(), PinkhaError> {
        Ok(self.vault()?.rebuild_index()?)
    }

    /// The vault's counts, for the launch census (§ 6.4). A placeholder is
    /// a leaf that is there: a vault all in iCloud is not an empty vault.
    pub fn vault_census(&self) -> Result<LibraryCensusFfi, PinkhaError> {
        let store = self.vault()?;
        Ok(LibraryCensusFfi {
            live_leaves: count(LeafRepository::list(store)?.len()),
            composted_leaves: count(LeafRepository::list_deleted(store)?.len()),
            live_books: count(BookRepository::list_meta(store)?.len()),
            live_shelves: count(ShelfRepository::list(store)?.len()),
        })
    }

    /// The leaves whose file is an iCloud placeholder.
    pub fn vault_unavailable_leaves(&self) -> Result<Vec<String>, PinkhaError> {
        Ok(ids(self.vault()?.unavailable_leaves()?))
    }

    /// The leaves whose file has unresolved iCloud conflict versions.
    pub fn vault_conflicted_leaves(&self) -> Result<Vec<String>, PinkhaError> {
        Ok(ids(self.vault()?.conflicted_leaves()?))
    }

    /// Where a leaf's file is, relative to the vault: what the host
    /// needs to reach its iCloud conflict versions (`NSFileVersion`, S4).
    /// None for an unknown id.
    pub fn vault_leaf_path(&self, id: String) -> Result<Option<String>, PinkhaError> {
        let store = self.vault()?;
        Ok(store.leaf_path(parse_uuid(&id)?)?)
    }

    /// « Keep both »: the editor's version saved beside the original.
    pub fn keep_both_leaf(&self, leaf_json: String, suffix: String) -> Result<String, PinkhaError> {
        let store = self.vault()?;
        validate_string(&suffix, "suffix")?;
        let leaf: Leaf = parse_json(&leaf_json)?;
        Ok(store.keep_both(&leaf, &suffix)?.to_string())
    }

    /// « Keep both » for another version's text of a leaf.
    pub fn keep_version_copy(
        &self,
        id: String,
        text: String,
        suffix: String,
    ) -> Result<String, PinkhaError> {
        let store = self.vault()?;
        validate_string(&suffix, "suffix")?;
        if text.len() > super::validation::MAX_JSON_BYTES {
            return Err(PinkhaError::InvalidOperation {
                detail: format!("text too large: {} bytes", text.len()),
            });
        }
        let id = parse_uuid(&id)?;
        Ok(store.keep_version_copy(id, &text, &suffix)?.to_string())
    }
}
