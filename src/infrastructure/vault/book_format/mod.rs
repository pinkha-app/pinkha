//! The book codec of the vault (phase 1B of `PINKHA-CLOUD.md`): pure
//! conversions between a [`Book`](crate::domain::book::Book) and its files,
//! with no file I/O. Spec: `utilities/docs/VAULT-FORMAT.md` § 9, § 15–17.
//!
//! ```text
//! Lectures/
//! ├── Lectures.base      parse_base / write_base / should_write
//! ├── Dune.md            frontmatter keys: read_row / row_frontmatter
//! └── …
//! ```
//!
//! - [`base`]: the `.base` file — schema, views, filters, sorts, formulas,
//!   with every key Pinkha does not own kept on rewrite;
//! - [`meaning`]: write a `.base` only when its meaning changes (§ 17);
//! - [`row`]: a row's values in its leaf's frontmatter, keyed by column name;
//! - [`dates`]: wall clock + instant for dates with a time (§ 16);
//! - [`rename`]: the row edits of a column rename (§ 9.7);
//! - [`obsidian`] and [`yaml`]: Obsidian's normalisation and its exact
//!   YAML output, so that Obsidian's rewrite on open is a no-op.

pub mod base;
pub use super::dates;
pub use super::error;
mod expr;
pub mod meaning;
pub mod obsidian;
pub mod rename;
pub mod row;
pub use super::yaml;

pub use base::{
    BaseContext, BaseExtras, ForeignColumns, InlineMarkdown, NoForeignColumns, ParsedBase,
    PlainInline, parse_base, write_base,
};
pub use dates::{LocalZone, WallClockZone};
pub use error::VaultFormatError;
pub use meaning::{base_meaning_eq, should_write};
pub use rename::{
    ColumnRenamePlan, RESERVED_COLUMN_NAMES, RowKeyEdit, apply_row_edits, column_rename_edits,
    plan_column_rename, resume_rename_edits, validate_column_name,
};
pub use row::{
    FrontmatterLookup, FrontmatterValue, NoRelationLinks, RelationLinks, RowRead,
    frontmatter_entry, instant_key, is_row_key, read_row, row_frontmatter, row_keys,
    values_equivalent,
};
