//! The Markdown vault: Pinkha's library as plain files, readable by Obsidian
//! (`utilities/docs/VAULT-FORMAT.md`, plan in `PINKHA-CLOUD.md`).
//!
//! An **adapter**: it knows the file format, the domain does not. It sits in
//! `infrastructure` for the same reason the SQLite stores do — the
//! dependency rule is `infrastructure → application → domain`, and a storage
//! format is a detail the use cases never see. Phase 1 holds only pure
//! conversions, with no file I/O:
//!
//! - [`leaf_format`]: one leaf ⇄ one Markdown file;
//! - [`book_format`]: a book ⇄ its `.base` and its rows' frontmatter;
//! - shared by both: [`yaml`] (Obsidian's exact YAML output), [`dates`]
//!   (every date-time rule, in one place for the move to jiff, #416),
//!   [`error`] and [`file_name`] (titles to file names, § 3).

pub mod book_format;
pub mod dates;
pub mod error;
pub mod file_name;
pub mod leaf_format;
pub mod store;
pub mod yaml;

pub use error::VaultFormatError;
