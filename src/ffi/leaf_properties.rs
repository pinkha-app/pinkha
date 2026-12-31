//! What a leaf shows under its title, on the [`PinkhaApi`] facade (#673).

use crate::application::use_cases;
use crate::domain::book::{PropertyValue, ShownInLeaf};

use super::validation::{parse_json, parse_uuid, to_json};
use super::{PinkhaApi, PinkhaError};

/// Mirrors [`ShownInLeaf`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShownInLeafFfi {
    Always,
    WhenFilled,
    Never,
}

impl From<ShownInLeafFfi> for ShownInLeaf {
    fn from(shown: ShownInLeafFfi) -> Self {
        match shown {
            ShownInLeafFfi::Always => Self::Always,
            ShownInLeafFfi::WhenFilled => Self::WhenFilled,
            ShownInLeafFfi::Never => Self::Never,
        }
    }
}

/// One column of the leaf's row: a `Property` and a `PropertyValue` as JSON.
#[derive(Debug, Clone)]
pub struct LeafPropertyFfi {
    pub property_json: String,
    pub value_json: String,
    pub is_shown: bool,
    pub related: Vec<String>,
}

/// The row a leaf is in its book.
#[derive(Debug, Clone)]
pub struct LeafRowFfi {
    pub book_id: String,
    pub entry_id: String,
    pub is_locked: bool,
    pub is_hidden: bool,
    pub properties: Vec<LeafPropertyFfi>,
}

#[derive(Debug, Clone)]
pub struct LeafPropertiesFfi {
    pub row: Option<LeafRowFfi>,
    pub published_at: Option<String>,
}

impl PinkhaApi {
    /// Everything a leaf shows under its title, and what it keeps behind
    /// « N more ».
    pub fn leaf_properties(&self, leaf_id: String) -> Result<LeafPropertiesFfi, PinkhaError> {
        let leaf = parse_uuid(&leaf_id)?;
        let found = use_cases::leaf_properties(&self.uow(), leaf).map_err(PinkhaError::from)?;
        let row = found
            .row
            .map(|row| {
                Ok::<_, PinkhaError>(LeafRowFfi {
                    book_id: row.book_id.to_string(),
                    entry_id: row.entry_id.to_string(),
                    is_locked: row.is_locked,
                    is_hidden: row.is_hidden,
                    properties: row
                        .properties
                        .into_iter()
                        .map(|p| {
                            Ok(LeafPropertyFfi {
                                property_json: to_json(&p.property)?,
                                value_json: to_json(&p.value)?,
                                is_shown: p.is_shown,
                                related: p.related,
                            })
                        })
                        .collect::<Result<_, PinkhaError>>()?,
                })
            })
            .transpose()?;
        Ok(LeafPropertiesFfi {
            row,
            published_at: found.published_at,
        })
    }

    /// Writes one cell of a row; the other cells stay as stored.
    pub fn update_entry_value(
        &self,
        book_id: String,
        entry_id: String,
        property_id: String,
        value_json: String,
    ) -> Result<(), PinkhaError> {
        let book = parse_uuid(&book_id)?;
        let entry = parse_uuid(&entry_id)?;
        let property = parse_uuid(&property_id)?;
        let value: PropertyValue = parse_json(&value_json)?;
        use_cases::update_entry_value(&self.uow(), book, entry, property, value)
            .map_err(PinkhaError::from)
    }

    /// Shows or hides the properties of a book in all its leaves.
    pub fn set_properties_hidden_in_leaves(
        &self,
        book_id: String,
        hidden: bool,
    ) -> Result<(), PinkhaError> {
        let book = parse_uuid(&book_id)?;
        use_cases::set_properties_hidden_in_leaves(&self.uow(), book, hidden)
            .map_err(PinkhaError::from)
    }

    /// Says when the leaves of a book show one of its columns.
    pub fn set_property_in_leaf(
        &self,
        book_id: String,
        property_id: String,
        shown: ShownInLeafFfi,
    ) -> Result<(), PinkhaError> {
        let book = parse_uuid(&book_id)?;
        let property = parse_uuid(&property_id)?;
        use_cases::set_property_in_leaf(&self.uow(), book, property, shown.into())
            .map_err(PinkhaError::from)
    }
}
