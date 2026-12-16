//! Renaming a column rewrites every row (VAULT-FORMAT § 9.6, § 9.7).
//!
//! In the vault a value's key **is** the column's name, so renaming
//! `Statut` to `État` in a book of N rows is up to N frontmatter edits plus
//! the `.base`. The edits are not atomic, hence the protocol of § 9.7:
//!
//! 1. write the `.base` first, the column carrying `renamed_from: Statut`;
//! 2. apply each row's edits;
//! 3. once no row carries `Statut`, clear `renamed_from` and write the
//!    `.base` again.
//!
//! After an interruption, reindexing finds `renamed_from` and finishes the
//! job with [`resume_rename_edits`].

use uuid::Uuid;
use yaml_rust2::Yaml;
use yaml_rust2::yaml::Hash;

use super::base::BaseExtras;
use super::error::VaultFormatError;
use super::row::{FrontmatterLookup, instant_key};
use crate::domain::book::{Book, PropertyType};

/// Names a column cannot take: the leaf's own keys and Obsidian's.
/// Compared case-insensitively; `pinkha_…` is reserved too.
pub const RESERVED_COLUMN_NAMES: [&str; 9] = [
    "id",
    "title",
    "icon",
    "cover",
    "created",
    "published",
    "tags",
    "aliases",
    "cssclasses",
];

/// Checks a name for a column of `book` (`column`: the column being
/// renamed, which may keep its own name).
pub fn validate_column_name(
    book: &Book,
    name: &str,
    column: Option<Uuid>,
) -> Result<(), VaultFormatError> {
    if name.trim().is_empty() {
        return Err(VaultFormatError::EmptyColumnName);
    }
    let folded = name.to_lowercase();
    if RESERVED_COLUMN_NAMES.contains(&folded.as_str()) || folded.starts_with("pinkha_") {
        return Err(VaultFormatError::ReservedColumnName(name.to_string()));
    }
    let taken = book
        .properties
        .iter()
        .any(|p| Some(p.id) != column && p.name.to_lowercase() == folded);
    if taken {
        return Err(VaultFormatError::DuplicateColumnName(name.to_string()));
    }
    Ok(())
}

/// One change to a row's frontmatter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RowKeyEdit {
    /// Move the value to a new key, in place: the leaf codec keeps its
    /// source text untouched (§ 1.2).
    Rename { from: String, to: String },
    /// The row already has a value under the new name (renamed in Obsidian,
    /// or a rename that was interrupted): the new key wins.
    Remove { key: String },
}

/// The edits one row needs when the column `old` becomes `new`. A Date
/// column moves its instant key too (§ 16). Empty when the row has no value.
pub fn column_rename_edits(
    old: &str,
    new: &str,
    is_date: bool,
    frontmatter: &dyn FrontmatterLookup,
) -> Vec<RowKeyEdit> {
    let mut pairs = vec![(old.to_string(), new.to_string())];
    if is_date {
        pairs.push((instant_key(old), instant_key(new)));
    }
    pairs
        .into_iter()
        .filter(|(from, to)| from != to && frontmatter.value(from).is_some())
        .map(|(from, to)| {
            if frontmatter.value(&to).is_some() {
                RowKeyEdit::Remove { key: from }
            } else {
                RowKeyEdit::Rename { from, to }
            }
        })
        .collect()
}

/// Everything a column rename writes.
#[derive(Debug, Clone, PartialEq)]
pub struct ColumnRenamePlan {
    /// The book with the column renamed.
    pub book: Book,
    /// The `.base` data, with `renamed_from` set when rows must change:
    /// write the `.base` from it first.
    pub extras: BaseExtras,
    /// The rows to rewrite, by row (leaf) id, with their edits.
    pub rows: Vec<(Uuid, Vec<RowKeyEdit>)>,
}

/// Plans renaming `column` to `new_name`. `rows` are the book's rows with
/// their current frontmatter.
pub fn plan_column_rename(
    book: &Book,
    extras: Option<&BaseExtras>,
    column: Uuid,
    new_name: &str,
    rows: &[(Uuid, &dyn FrontmatterLookup)],
) -> Result<ColumnRenamePlan, VaultFormatError> {
    let property = book
        .properties
        .iter()
        .find(|p| p.id == column)
        .ok_or(VaultFormatError::UnknownColumn(column))?;
    validate_column_name(book, new_name, Some(column))?;
    let old_name = property.name.clone();
    let mut renamed = book.clone();
    for p in renamed.properties.iter_mut().filter(|p| p.id == column) {
        p.name = new_name.to_string();
    }
    let mut extras = extras.cloned().unwrap_or_default();
    // The Title is the file name, a rollup is computed: neither is a key.
    let keyed = !matches!(
        property.type_,
        PropertyType::Title | PropertyType::Rollup { .. }
    );
    let is_date = property.type_ == PropertyType::Date;
    let edits: Vec<(Uuid, Vec<RowKeyEdit>)> = if keyed && old_name != new_name {
        rows.iter()
            .map(|(id, fm)| (*id, column_rename_edits(&old_name, new_name, is_date, *fm)))
            .filter(|(_, e)| !e.is_empty())
            .collect()
    } else {
        vec![]
    };
    if !edits.is_empty() {
        extras.set_renamed_from(column, &old_name);
    }
    Ok(ColumnRenamePlan {
        book: renamed,
        extras,
        rows: edits,
    })
}

/// After an interruption: the edits a row still needs for every rename the
/// `.base` records as pending.
pub fn resume_rename_edits(
    book: &Book,
    extras: &BaseExtras,
    frontmatter: &dyn FrontmatterLookup,
) -> Vec<RowKeyEdit> {
    extras
        .pending_renames()
        .into_iter()
        .filter_map(|(id, old)| {
            let p = book.properties.iter().find(|p| p.id == id)?;
            Some(column_rename_edits(
                &old,
                &p.name,
                p.type_ == PropertyType::Date,
                frontmatter,
            ))
        })
        .flatten()
        .collect()
}

/// Applies edits to a parsed frontmatter, keeping key order.
pub fn apply_row_edits(frontmatter: &Hash, edits: &[RowKeyEdit]) -> Hash {
    frontmatter
        .iter()
        .filter_map(|(key, value)| {
            let Yaml::String(name) = key else {
                return Some((key.clone(), value.clone()));
            };
            let mut name = name.clone();
            for edit in edits {
                match edit {
                    RowKeyEdit::Remove { key } if *key == name => return None,
                    RowKeyEdit::Rename { from, to } if *from == name => name = to.clone(),
                    _ => {}
                }
            }
            Some((Yaml::String(name), value.clone()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::book::Property;

    fn book() -> Book {
        Book::new(
            vec![],
            vec![
                Property::new("Titre", PropertyType::Title),
                Property::new("Statut", PropertyType::Text),
                Property::new("Lu le", PropertyType::Date),
            ],
        )
    }

    fn fm(text: &str) -> Hash {
        yaml_rust2::YamlLoader::load_from_str(text)
            .unwrap()
            .remove(0)
            .into_hash()
            .unwrap()
    }

    #[test]
    fn names_are_validated() {
        let b = book();
        assert_eq!(
            validate_column_name(&b, " ", None),
            Err(VaultFormatError::EmptyColumnName)
        );
        for reserved in ["ID", "Created", "tags", "pinkha_order", "Pinkha_x"] {
            assert_eq!(
                validate_column_name(&b, reserved, None),
                Err(VaultFormatError::ReservedColumnName(reserved.into()))
            );
        }
        assert_eq!(
            validate_column_name(&b, "statut", None),
            Err(VaultFormatError::DuplicateColumnName("statut".into()))
        );
        assert_eq!(
            validate_column_name(&b, "statut", Some(b.properties[1].id)),
            Ok(())
        );
        assert_eq!(validate_column_name(&b, "Créé le", None), Ok(()));
    }

    #[test]
    fn edits_move_the_value_and_its_instant() {
        let row =
            fm("id: x\nLu le: 2026-12-16T09:30\npinkha_instant_Lu le: 2026-12-16T09:30:00+01:00\n");
        let edits = column_rename_edits("Lu le", "Lu", true, &row);
        assert_eq!(
            edits,
            vec![
                RowKeyEdit::Rename {
                    from: "Lu le".into(),
                    to: "Lu".into()
                },
                RowKeyEdit::Rename {
                    from: "pinkha_instant_Lu le".into(),
                    to: "pinkha_instant_Lu".into()
                },
            ]
        );
        let applied = apply_row_edits(&row, &edits);
        let keys: Vec<&str> = applied.keys().filter_map(Yaml::as_str).collect();
        assert_eq!(keys, ["id", "Lu", "pinkha_instant_Lu"]);
    }

    #[test]
    fn the_new_key_wins_over_the_old() {
        let row = fm("Statut: a\nÉtat: b\n");
        let edits = column_rename_edits("Statut", "État", false, &row);
        assert_eq!(
            edits,
            vec![RowKeyEdit::Remove {
                key: "Statut".into()
            }]
        );
        let applied = apply_row_edits(&row, &edits);
        assert_eq!(applied.len(), 1);
        assert!(column_rename_edits("Statut", "Statut", false, &row).is_empty());
        let mut with_number_key = Hash::new();
        with_number_key.insert(Yaml::Integer(1), Yaml::Null);
        assert_eq!(apply_row_edits(&with_number_key, &edits).len(), 1);
    }

    #[test]
    fn titles_and_unknown_columns() {
        let b = book();
        let rows: Vec<(Uuid, &dyn FrontmatterLookup)> = vec![];
        assert_eq!(
            plan_column_rename(&b, None, Uuid::nil(), "X", &rows).err(),
            Some(VaultFormatError::UnknownColumn(Uuid::nil()))
        );
        let row = fm("Titre: kept\n");
        let rows: Vec<(Uuid, &dyn FrontmatterLookup)> = vec![(Uuid::nil(), &row)];
        let plan = plan_column_rename(&b, None, b.properties[0].id, "Nom", &rows).unwrap();
        assert!(plan.rows.is_empty());
        assert!(plan.extras.pending_renames().is_empty());
        assert_eq!(plan.book.properties[0].name, "Nom");
    }
}
