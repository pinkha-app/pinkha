//! The Markdown vault: Pinkha's library as a folder of `.md` files that
//! Obsidian, Files and any text editor can open (`utilities/docs/VAULT-FORMAT.md`).
//!
//! This module is an **adapter**: it knows the file format, the domain does
//! not. It sits in `infrastructure` for the same reason the SQLite stores do —
//! the dependency rule is `infrastructure → application → domain`, and a
//! storage format is a detail the use cases must never see.
//!
//! Phase 1A holds only pure conversions, with no file I/O:
//!
//! - [`leaf_format`]: one leaf ⇄ one Markdown file;
//! - [`yaml_emit`]: the deterministic YAML writer, shared with the book codec;
//! - [`dates`]: every date and time rule of the format, in one place (so the
//!   planned move from chrono to jiff, #416, touches one file);
//! - [`file_name`]: titles to file names (§ 3 of the spec).

pub mod dates;
pub mod file_name;
pub mod leaf_format;
pub mod yaml_emit;
