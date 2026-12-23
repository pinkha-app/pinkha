//! The adapters of the migration to the vault (`application::migration`,
//! PINKHA-CLOUD § 4): the classic library and its snapshot, the folders of
//! pictures, the vault being written and read back, and `≅` for whole
//! items.

pub mod classic;
pub mod compare;
pub mod pictures;
pub mod vault_target;

pub use classic::{SqliteClassicLibrary, read_library_file};
pub use pictures::PictureFolders;
pub use vault_target::{MARKER_PATH, VaultTarget, ZoneFactory, destination_state};
