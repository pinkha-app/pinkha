//! The text of a leaf's blocks, as the search reads it.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::text_fold::{Folded, Query};
use crate::domain::leaf::{Block, BlockContent};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlockText {
    pub block_id: Uuid,
    pub text: String,
    /// Verses are transliterated Hebrew as much as prose, and folded so.
    pub is_verse: bool,
}

impl BlockText {
    /// Every block of a tree that has words, depth first.
    pub fn of_blocks(blocks: &[Block]) -> Vec<BlockText> {
        let mut out = Vec::new();
        collect(blocks, &mut out);
        out
    }

    /// The first match, as a range of the text's chars.
    pub fn find(&self, query: &Query) -> Option<(usize, usize)> {
        if self.is_verse {
            query.find_in_verse(&self.text)
        } else {
            query.find_in_note(&self.text)
        }
    }

    /// The text under the rules `find` folds it with.
    pub fn folded(&self) -> String {
        let folded = if self.is_verse {
            Folded::transliteration(&self.text)
        } else {
            Folded::new(&self.text)
        };
        folded.as_str().to_string()
    }
}

fn collect(blocks: &[Block], out: &mut Vec<BlockText>) {
    for block in blocks {
        if let Some(text) = plain_text(&block.content) {
            out.push(BlockText {
                block_id: block.id,
                text,
                is_verse: matches!(block.content, BlockContent::Verse { .. }),
            });
        }
        collect(&block.children, out);
    }
}

pub(crate) fn plain_text(content: &BlockContent) -> Option<String> {
    match content {
        BlockContent::Table(table) => Some(table.plain_text()),
        BlockContent::Code { text, .. }
        | BlockContent::Math { tex: text }
        | BlockContent::Comment { text }
        | BlockContent::Raw { markdown: text } => Some(text.clone()),
        BlockContent::Verse {
            passage: Some(passage),
            ..
        } => {
            // Findable by the book's name too, in Hebrew or in French.
            let french = passage.book_french.as_ref();
            let french = french.map_or(String::new(), |name| format!(" ({name})"));
            Some(format!(
                "{}{french} {}",
                passage.label(),
                passage.plain_text()
            ))
        }
        other => other
            .rich_texts()
            .first()
            .map(|runs| runs.iter().map(|run| run.content.as_str()).collect()),
    }
}
