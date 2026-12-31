//! The devices' files, in [`SYNC_DIR`]: one per device, each written by its
//! own device only, so iCloud never has two versions of one to choose from.

use std::io;

use super::MarkdownVaultStore;
use super::fs::{EntryKind, VaultCondition};
use super::paths::{SYNC_DIR, join};
use crate::application::error::PinkhaError;
use crate::application::mirror_use_cases::MirrorFiles;

const EXTENSION: &str = ".json";

impl MirrorFiles for MarkdownVaultStore {
    fn read_all(&self) -> Result<Vec<(String, String)>, PinkhaError> {
        if self.fs.kind(SYNC_DIR)? != Some(EntryKind::Dir) {
            return Ok(Vec::new());
        }
        let mut files = Vec::new();
        for entry in self.fs.list(SYNC_DIR)? {
            let Some(name) = entry.name.strip_suffix(EXTENSION) else {
                continue;
            };
            match self.fs.read(&join(SYNC_DIR, &entry.name)) {
                Ok(text) => files.push((name.to_string(), text)),
                // Still on its way, or gone meanwhile: the next exchange.
                Err(error) if is_away(&error) => {}
                Err(error) => return Err(error.into()),
            }
        }
        Ok(files)
    }

    fn write(&self, name: &str, contents: &str) -> Result<(), PinkhaError> {
        self.fs.create_dir_all(SYNC_DIR)?;
        self.fs
            .write_atomic(&join(SYNC_DIR, &format!("{name}{EXTENSION}")), contents)?;
        Ok(())
    }
}

fn is_away(error: &io::Error) -> bool {
    error.kind() == io::ErrorKind::NotFound
        || matches!(
            VaultCondition::of(error),
            Some(VaultCondition::NotDownloaded { .. })
        )
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::infrastructure::vault::store::fs::{MemoryFileSystem, VaultFileSystem};
    use crate::infrastructure::vault::store::paths::is_ignored;

    #[test]
    fn a_device_file_is_written_read_back_and_never_taken_for_a_shelf() {
        let (store, fs): (_, Arc<MemoryFileSystem>) =
            MarkdownVaultStore::in_memory().expect("store");

        assert!(store.read_all().expect("empty").is_empty());
        store.write("phone", "{}").expect("write");
        fs.write_atomic("_sync/notes.txt", "not ours")
            .expect("other");

        assert_eq!(
            store.read_all().expect("read"),
            vec![("phone".to_string(), "{}".to_string())]
        );
        assert!(is_ignored("", SYNC_DIR));
        assert!(!is_ignored("Shelf", SYNC_DIR));
    }
}
