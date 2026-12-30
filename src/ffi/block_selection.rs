//! Edits of several blocks at once on the [`PinkhaApi`] facade. One crossing,
//! one load, one save, and the vault's edit guard, whatever the selection.

use crate::application::use_cases::{self, BlockKind, BlockSelectionAction, BlockSelectionOutcome};

use super::validation::{parse_json, parse_uuid, parse_uuids, to_json, validate_string};
use super::{PinkhaApi, PinkhaError};

/// A block type a selection can be turned into.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockKindFfi {
    Text,
    Heading1,
    Heading2,
    Heading3,
    Heading4,
    Heading5,
    Heading6,
    Quote,
    Callout,
    Todo,
    Bulleted,
    Numbered,
    Code,
}

/// What to do with the selected blocks. Colours are palette names; `None`
/// returns to the default.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BlockSelectionActionFfi {
    ChangeKind { kind: BlockKindFfi },
    SetTextColor { color: Option<String> },
    SetBackgroundColor { color: Option<String> },
    Indent,
    Outdent,
    Duplicate,
    Delete,
}

/// What an edit did, with the leaf's blocks after and before it (JSON arrays
/// of `Block`). `previous_blocks_json` is what `restore_blocks` undoes with.
#[derive(Debug, Clone, PartialEq)]
pub struct BlockSelectionOutcomeFfi {
    pub changed: u32,
    pub skipped: u32,
    pub created_ids: Vec<String>,
    pub blocks_json: String,
    pub previous_blocks_json: String,
}

/// Blocks for the pasteboard. `blocks_json` is an array of `Block`, for
/// `paste_copied_blocks`; `text` is for the other apps, and `file` names the
/// picture or the PDF when that is all there is.
#[derive(Debug, Clone, PartialEq)]
pub struct CopiedBlocksFfi {
    pub blocks_json: String,
    pub text: String,
    pub file: Option<String>,
}

impl PinkhaApi {
    /// Copies the selected blocks of a leaf, which does not change.
    pub fn copy_blocks(
        &self,
        leaf_id: String,
        block_ids: Vec<String>,
    ) -> Result<CopiedBlocksFfi, PinkhaError> {
        let leaf = parse_uuid(&leaf_id)?;
        let blocks = parse_uuids(block_ids)?;
        let copied = use_cases::copy_blocks(&self.uow(), leaf, &blocks)?;
        Ok(CopiedBlocksFfi {
            blocks_json: to_json(&copied.blocks)?,
            text: copied.text,
            file: copied.file,
        })
    }

    /// Pastes what `copy_blocks` gave at `block_id`: in its place when it is
    /// an empty line, below it otherwise.
    pub fn paste_copied_blocks(
        &self,
        leaf_id: String,
        block_id: String,
        blocks_json: String,
    ) -> Result<BlockSelectionOutcomeFfi, PinkhaError> {
        let leaf = parse_uuid(&leaf_id)?;
        let at = parse_uuid(&block_id)?;
        let copied = parse_json(&blocks_json)?;
        self.edit_leaf(leaf, |uow| {
            use_cases::paste_copied_blocks(uow, leaf, at, copied)
        })
        .and_then(outcome_to_ffi)
    }

    /// Applies one action to the selected blocks of a leaf. Blocks it cannot
    /// apply to keep their content and are counted in `skipped`.
    pub fn edit_blocks(
        &self,
        leaf_id: String,
        block_ids: Vec<String>,
        action: BlockSelectionActionFfi,
    ) -> Result<BlockSelectionOutcomeFfi, PinkhaError> {
        let leaf = parse_uuid(&leaf_id)?;
        let blocks = parse_uuids(block_ids)?;
        let action = selection_action(action)?;
        self.edit_leaf(leaf, |uow| {
            use_cases::edit_blocks(uow, leaf, &blocks, action)
        })
        .and_then(outcome_to_ffi)
    }

    /// Moves blocks, each with its children, before the row `before_id` of
    /// the leaf read top to bottom; `None` is the end.
    pub fn move_blocks(
        &self,
        leaf_id: String,
        block_ids: Vec<String>,
        before_id: Option<String>,
    ) -> Result<BlockSelectionOutcomeFfi, PinkhaError> {
        let leaf = parse_uuid(&leaf_id)?;
        let blocks = parse_uuids(block_ids)?;
        let before = before_id.as_deref().map(parse_uuid).transpose()?;
        self.edit_leaf(leaf, |uow| {
            use_cases::move_blocks(uow, leaf, &blocks, before)
        })
        .and_then(outcome_to_ffi)
    }

    /// Puts back the blocks of an earlier outcome: undo, then redo.
    pub fn restore_blocks(
        &self,
        leaf_id: String,
        blocks_json: String,
    ) -> Result<BlockSelectionOutcomeFfi, PinkhaError> {
        let leaf = parse_uuid(&leaf_id)?;
        let blocks = parse_json(&blocks_json)?;
        self.edit_leaf(leaf, |uow| use_cases::restore_blocks(uow, leaf, blocks))
            .and_then(outcome_to_ffi)
    }
}

fn selection_action(action: BlockSelectionActionFfi) -> Result<BlockSelectionAction, PinkhaError> {
    let checked = |color: Option<String>| -> Result<Option<String>, PinkhaError> {
        if let Some(name) = color.as_deref() {
            validate_string(name, "color")?;
        }
        Ok(color)
    };
    Ok(match action {
        BlockSelectionActionFfi::ChangeKind { kind } => {
            BlockSelectionAction::ChangeKind(kind.into())
        }
        BlockSelectionActionFfi::SetTextColor { color } => {
            BlockSelectionAction::SetTextColor(checked(color)?)
        }
        BlockSelectionActionFfi::SetBackgroundColor { color } => {
            BlockSelectionAction::SetBackgroundColor(checked(color)?)
        }
        BlockSelectionActionFfi::Indent => BlockSelectionAction::Indent,
        BlockSelectionActionFfi::Outdent => BlockSelectionAction::Outdent,
        BlockSelectionActionFfi::Duplicate => BlockSelectionAction::Duplicate,
        BlockSelectionActionFfi::Delete => BlockSelectionAction::Delete,
    })
}

impl From<BlockKindFfi> for BlockKind {
    fn from(kind: BlockKindFfi) -> Self {
        match kind {
            BlockKindFfi::Text => BlockKind::Text,
            BlockKindFfi::Heading1 => BlockKind::Heading1,
            BlockKindFfi::Heading2 => BlockKind::Heading2,
            BlockKindFfi::Heading3 => BlockKind::Heading3,
            BlockKindFfi::Heading4 => BlockKind::Heading4,
            BlockKindFfi::Heading5 => BlockKind::Heading5,
            BlockKindFfi::Heading6 => BlockKind::Heading6,
            BlockKindFfi::Quote => BlockKind::Quote,
            BlockKindFfi::Callout => BlockKind::Callout,
            BlockKindFfi::Todo => BlockKind::Todo,
            BlockKindFfi::Bulleted => BlockKind::Bulleted,
            BlockKindFfi::Numbered => BlockKind::Numbered,
            BlockKindFfi::Code => BlockKind::Code,
        }
    }
}

pub(super) fn outcome_to_ffi(
    outcome: BlockSelectionOutcome,
) -> Result<BlockSelectionOutcomeFfi, PinkhaError> {
    Ok(BlockSelectionOutcomeFfi {
        changed: outcome.changed,
        skipped: outcome.skipped,
        created_ids: outcome.created.iter().map(ToString::to_string).collect(),
        blocks_json: to_json(&outcome.blocks)?,
        previous_blocks_json: to_json(&outcome.previous)?,
    })
}
