use std::fmt;

use uuid::Uuid;

/// Why a vault file (a leaf, a `.base`) could not be read, or a change
/// could not be planned.
#[derive(Debug, Clone, PartialEq)]
pub enum VaultFormatError {
    /// The text is not valid YAML.
    InvalidYaml(String),
    /// The `.base` has no `pinkha:` key: it belongs to Obsidian, and Pinkha
    /// neither reads it as a book nor ever rewrites it (VAULT-FORMAT § 2.7).
    NotPinkhaBase,
    /// A key Pinkha relies on has a value of the wrong shape.
    InvalidValue { path: String, detail: String },
    /// A column name that the vault reserves (VAULT-FORMAT § 9.6).
    ReservedColumnName(String),
    /// Another column of the book already has this name (case-insensitive).
    DuplicateColumnName(String),
    /// An empty column name.
    EmptyColumnName,
    /// The book has no column with this id.
    UnknownColumn(Uuid),
}

impl VaultFormatError {
    pub(crate) fn invalid(path: impl Into<String>, detail: impl Into<String>) -> Self {
        Self::InvalidValue {
            path: path.into(),
            detail: detail.into(),
        }
    }
}

impl fmt::Display for VaultFormatError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidYaml(detail) => write!(f, "invalid YAML: {detail}"),
            Self::NotPinkhaBase => write!(f, "this .base has no `pinkha:` key"),
            Self::InvalidValue { path, detail } => write!(f, "invalid `{path}`: {detail}"),
            Self::ReservedColumnName(name) => write!(f, "`{name}` is a reserved column name"),
            Self::DuplicateColumnName(name) => write!(f, "a column named `{name}` already exists"),
            Self::EmptyColumnName => write!(f, "a column name cannot be empty"),
            Self::UnknownColumn(id) => write!(f, "no column with id {id}"),
        }
    }
}

impl std::error::Error for VaultFormatError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_name_the_problem() {
        let cases = [
            (VaultFormatError::InvalidYaml("x".into()), "invalid YAML: x"),
            (
                VaultFormatError::NotPinkhaBase,
                "this .base has no `pinkha:` key",
            ),
            (
                VaultFormatError::invalid("views", "not a list"),
                "invalid `views`: not a list",
            ),
            (
                VaultFormatError::ReservedColumnName("id".into()),
                "`id` is a reserved column name",
            ),
            (
                VaultFormatError::DuplicateColumnName("A".into()),
                "a column named `A` already exists",
            ),
            (
                VaultFormatError::EmptyColumnName,
                "a column name cannot be empty",
            ),
            (
                VaultFormatError::UnknownColumn(Uuid::nil()),
                "no column with id 00000000-0000-0000-0000-000000000000",
            ),
        ];
        for (error, message) in cases {
            assert_eq!(error.to_string(), message);
        }
    }
}
