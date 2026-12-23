//! Covers and images of the classic library: files beside its database
//! (`Application Support/Pinkha/Covers/` and `…/Images/`), named
//! `<uuid>.<ext>`. Only read: the migration copies, never moves.

use std::path::PathBuf;

use crate::application::error::PinkhaError;
use crate::application::migration::{AssetKind, AssetSource};

pub struct PictureFolders {
    pub covers: PathBuf,
    pub images: PathBuf,
}

impl AssetSource for PictureFolders {
    fn read_asset(&self, kind: AssetKind, name: &str) -> Result<Option<Vec<u8>>, PinkhaError> {
        if name.is_empty() || name.contains('/') || name.contains('\\') || name.starts_with('.') {
            return Ok(None);
        }
        let folder = match kind {
            AssetKind::Cover => &self.covers,
            AssetKind::Image => &self.images,
        };
        match std::fs::read(folder.join(name)) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }
}
