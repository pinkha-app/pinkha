use std::collections::BTreeMap;

use crate::domain::leaf::InlineText;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Name of the hidden Text property that links a book row to the
/// pinkha leaf backing it (Notion-style "row = page" convention).
/// Created by imports and by `create_leaf_in_book`; the UI
/// hides it from the visible columns.
pub const PAGE_LINK_PROPERTY: &str = "__pinkha_page__";

/// Aggregation function applied to a Rollup column.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Aggregate {
    /// Number of linked entries.
    Count,
    /// Sum of numeric values.
    Sum,
    /// Arithmetic mean of numeric values.
    Average,
    /// Minimum numeric value.
    Min,
    /// Maximum numeric value.
    Max,
}

/// Determines the data type and behaviour of a book column.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum PropertyType {
    /// Primary title column — stores rich text.
    Title,
    /// Plain text.
    Text,
    /// Floating-point number.
    Number,
    /// Single-choice dropdown; carries the list of allowed options.
    Selection(Vec<String>),
    /// Multi-choice dropdown; carries the list of allowed options.
    SelectionMultiple(Vec<String>),
    /// Date stored as an ISO 8601 string.
    Date,
    /// Boolean checkbox.
    Checkbox,
    /// URL string.
    Url,
    /// Foreign key pointing at another book.
    Relation {
        /// ID of the target book.
        book_id: Uuid,
    },
    /// Computed column that aggregates values from a related book.
    Rollup {
        /// Property that holds the relation (foreign key).
        relation_prop_id: Uuid,
        /// Property in the related book to aggregate.
        target_prop_id: Uuid,
        /// Aggregation function to apply.
        aggregate: Aggregate,
    },
}

/// When a leaf shows this column under its title (#673). A column that does
/// not show stays one tap away, behind « N more ».
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShownInLeaf {
    /// Even without a value.
    Always,
    /// Only when the row has a value there.
    #[default]
    WhenFilled,
    /// Never.
    Never,
}

impl ShownInLeaf {
    /// Whether the column shows, given whether the row fills it.
    pub fn shows(self, is_filled: bool) -> bool {
        match self {
            Self::Always => true,
            Self::WhenFilled => is_filled,
            Self::Never => false,
        }
    }
}

/// A column definition in a book.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Property {
    /// Unique identifier for this property.
    pub id: Uuid,
    /// Display name shown in the UI.
    pub name: String,
    /// Data type and configuration.
    pub type_: PropertyType,
    /// When the leaves of the book show this column. Missing in books
    /// written before #673.
    #[serde(default)]
    pub in_leaf: ShownInLeaf,
    /// The colour of a selection's options, by option; one of
    /// [`OPTION_COLORS`]. An option without a colour is not in it.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub option_colors: BTreeMap<String, String>,
}

/// What an option can be coloured with: Notion's own list, whose default and
/// grey are both « no colour » here.
pub const OPTION_COLORS: [&str; 8] = [
    "brown", "orange", "yellow", "green", "blue", "purple", "pink", "red",
];

impl PropertyType {
    /// The options of a selection, `None` for any other kind.
    pub fn options_mut(&mut self) -> Option<&mut Vec<String>> {
        match self {
            Self::Selection(options) | Self::SelectionMultiple(options) => Some(options),
            _ => None,
        }
    }
}

impl Property {
    /// Whether a leaf has anything to say of this column: the Title is the
    /// leaf's own, the page link is internal.
    pub fn belongs_in_leaf(&self) -> bool {
        self.name != PAGE_LINK_PROPERTY && self.type_ != PropertyType::Title
    }

    /// Creates a new property with a freshly generated UUID.
    pub fn new(name: impl Into<String>, type_: PropertyType) -> Self {
        Self {
            id: Uuid::new_v4(),
            name: name.into(),
            type_,
            in_leaf: ShownInLeaf::default(),
            option_colors: BTreeMap::new(),
        }
    }
}

/// The value stored in a cell for a given property.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum PropertyValue {
    /// Rich text value for a `Title` property.
    Title(Vec<InlineText>),
    /// Plain text value.
    Text(String),
    /// Numeric value.
    Number(f64),
    /// Selected option for a single-choice property (`None` = nothing selected).
    Selection(Option<String>),
    /// Selected options for a multi-choice property.
    SelectionMultiple(Vec<String>),
    /// ISO 8601 date string.
    Date(String),
    /// Boolean checkbox state.
    Checkbox(bool),
    /// URL string.
    Url(String),
    /// Entry IDs in the linked book (foreign keys).
    Relation(Vec<Uuid>),
    /// No value — cell is blank.
    Empty,
}

impl PropertyValue {
    /// An unticked box reads the same as no cell at all.
    pub fn holds_something(&self) -> bool {
        match self {
            Self::Empty | Self::Selection(None) | Self::Checkbox(false) => false,
            Self::Title(runs) => runs.iter().any(|run| !run.content.is_empty()),
            Self::Text(text) | Self::Date(text) | Self::Url(text) | Self::Selection(Some(text)) => {
                !text.is_empty()
            }
            Self::SelectionMultiple(options) => !options.is_empty(),
            Self::Relation(rows) => !rows.is_empty(),
            Self::Number(_) | Self::Checkbox(true) => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_propriete_new_genere_id_unique() {
        let p1 = Property::new("Nom", PropertyType::Title);
        let p2 = Property::new("Nom", PropertyType::Title);
        assert_ne!(p1.id, p2.id);
    }

    #[test]
    fn test_relation_prop_type() {
        let book_id = Uuid::new_v4();
        let prop = Property::new("Tâches", PropertyType::Relation { book_id });
        assert_eq!(prop.type_, PropertyType::Relation { book_id });
    }

    #[test]
    fn test_rollup_prop_type() {
        let rel_id = Uuid::new_v4();
        let cible_id = Uuid::new_v4();
        let prop = Property::new(
            "Nb tâches",
            PropertyType::Rollup {
                relation_prop_id: rel_id,
                target_prop_id: cible_id,
                aggregate: Aggregate::Count,
            },
        );
        assert!(matches!(prop.type_, PropertyType::Rollup { .. }));
    }

    #[test]
    fn test_valeur_relation_stocke_ids() {
        let ids = vec![Uuid::new_v4(), Uuid::new_v4()];
        let v = PropertyValue::Relation(ids.clone());
        assert_eq!(v, PropertyValue::Relation(ids));
    }
}
