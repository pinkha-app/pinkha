//! Tables, footnotes, formulas, and what is pasted or copied as Markdown, on the [`PinkhaApi`]
//! facade.

use crate::application::unit_of_work::UnitOfWork;
use crate::application::use_cases;
use crate::domain::leaf::{Block, BlockContent, free_footnote_label};
use crate::domain::math;
use crate::domain::table::{ColumnAlignment, Table, TableEdit};
use crate::infrastructure::vault::leaf_format::{self, read_pasted, write_fragment};

use super::block_selection::{BlockSelectionOutcomeFfi, outcome_to_ffi};
use super::validation::{MAX_JSON_BYTES, parse_json, parse_uuid, to_json};
use super::{PinkhaApi, PinkhaError};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColumnAlignmentFfi {
    Natural,
    Left,
    Center,
    Right,
}

/// A change of a table's shape. Row 0 is the header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TableEditFfi {
    InsertRow {
        at: u32,
    },
    DeleteRow {
        at: u32,
    },
    MoveRow {
        from: u32,
        to: u32,
    },
    InsertColumn {
        at: u32,
    },
    DeleteColumn {
        at: u32,
    },
    MoveColumn {
        from: u32,
        to: u32,
    },
    AlignColumn {
        column: u32,
        alignment: ColumnAlignmentFfi,
    },
}

/// The table after `edit`; `None` when it does not fit it (the last row and
/// the last column stay). Free: the editor holds the table being typed in,
/// which may be ahead of the one saved.
pub fn edit_table(table_json: String, edit: TableEditFfi) -> Result<Option<String>, PinkhaError> {
    let mut table: Table = parse_json(&table_json)?;
    table.edit(edit.into()).then(|| to_json(&table)).transpose()
}

/// The table (JSON) a line typed as `| a | b |` starts, with a blank row
/// below its header; `None` for any other line.
pub fn table_from_header(line: String) -> Result<Option<String>, PinkhaError> {
    leaf_format::table_from_header(&line)
        .map(|table| to_json(&table))
        .transpose()
}

/// A block's content as Markdown, to copy it. Links to leaves keep their
/// `pinkha://` address, so that pasting it back finds them.
pub fn content_markdown(content_json: String) -> Result<String, PinkhaError> {
    let content: BlockContent = parse_json(&content_json)?;
    Ok(write_fragment(&[Block::new(content)]))
}

/// The type a callout is shown as, whatever it is named (`domain::callout`).
pub fn callout_shown_as(kind: String) -> String {
    crate::domain::callout::shown_as(&kind).to_string()
}

/// A formula in words, for VoiceOver: in French, or in English.
pub fn spoken_formula(tex: String, in_french: bool) -> String {
    let language = if in_french {
        math::Speech::French
    } else {
        math::Speech::English
    };
    math::spoken(&tex, language)
}

/// Whether a formula may be given to what draws it.
pub fn formula_is_readable(tex: String) -> bool {
    math::is_readable(&tex)
}

/// A formula written by hand, without the dollars around it.
pub fn formula_from_typed(source: String) -> String {
    math::from_typed(&source)
}

impl PinkhaApi {
    /// The label a new footnote of the leaf takes: the first number no note
    /// and no mark of it uses.
    pub fn free_footnote_label(&self, leaf_id: String) -> Result<String, PinkhaError> {
        let leaf = self.uow().leaves().load(parse_uuid(&leaf_id)?)?;
        Ok(free_footnote_label(&leaf.blocks))
    }

    /// Pastes Markdown, or a spreadsheet's rows, as blocks at `block_id`.
    /// `None` when the text is only prose: the editor pastes it in the line.
    pub fn paste_markdown(
        &self,
        leaf_id: String,
        block_id: String,
        text: String,
    ) -> Result<Option<BlockSelectionOutcomeFfi>, PinkhaError> {
        let leaf = parse_uuid(&leaf_id)?;
        let block = parse_uuid(&block_id)?;
        if text.len() > MAX_JSON_BYTES {
            return Err(PinkhaError::InvalidOperation {
                detail: "the pasted text is too long".to_string(),
            });
        }
        let Some(pasted) = read_pasted(&text) else {
            return Ok(None);
        };
        self.edit_leaf(leaf, |uow| {
            use_cases::paste_blocks(uow, leaf, block, pasted)
        })
        .and_then(outcome_to_ffi)
        .map(Some)
    }
}

impl From<ColumnAlignmentFfi> for ColumnAlignment {
    fn from(alignment: ColumnAlignmentFfi) -> Self {
        match alignment {
            ColumnAlignmentFfi::Natural => Self::Natural,
            ColumnAlignmentFfi::Left => Self::Left,
            ColumnAlignmentFfi::Center => Self::Center,
            ColumnAlignmentFfi::Right => Self::Right,
        }
    }
}

impl From<TableEditFfi> for TableEdit {
    fn from(edit: TableEditFfi) -> Self {
        let index = |i: u32| i as usize;
        match edit {
            TableEditFfi::InsertRow { at } => Self::InsertRow(index(at)),
            TableEditFfi::DeleteRow { at } => Self::DeleteRow(index(at)),
            TableEditFfi::MoveRow { from, to } => Self::MoveRow {
                from: index(from),
                to: index(to),
            },
            TableEditFfi::InsertColumn { at } => Self::InsertColumn(index(at)),
            TableEditFfi::DeleteColumn { at } => Self::DeleteColumn(index(at)),
            TableEditFfi::MoveColumn { from, to } => Self::MoveColumn {
                from: index(from),
                to: index(to),
            },
            TableEditFfi::AlignColumn { column, alignment } => Self::AlignColumn {
                column: index(column),
                alignment: alignment.into(),
            },
        }
    }
}
