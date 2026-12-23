//! Where a reader is in a leaf, said in a way that outlives a change of
//! width, of text size, or of the text itself.
//!
//! Not a distance in points: a rotation or a bigger text moves everything.
//! The place names what is at the top of the visible area — a block, the
//! character its first visible line begins with — and only the last few
//! points, inside that line, are a proportion.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::domain::leaf::{Block, BlockContent, InlineText};

/// Below this many characters, a quote does not name a block.
const TELLING_QUOTE: usize = 12;

/// What stands at the top of the visible area.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReadingPlace {
    /// `None` above the first block: in the cover, the icon or the title.
    pub block: Option<BlockPlace>,
    /// How far into the line — or into the block or the heading, when there
    /// is no text to count in — as a share of its height.
    pub shift: f64,
}

/// A place inside a block, with what it takes to find it again.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BlockPlace {
    pub id: Uuid,
    /// The block's rank in the leaf read top to bottom, children included.
    pub index: u32,
    /// The character the first visible line begins with, in Unicode scalar
    /// values; `None` for a block without text (an image, a divider).
    pub character: Option<u32>,
    /// The text from that character on, to follow it when text is added or
    /// removed before it.
    #[serde(default)]
    pub quote: String,
    /// The blocks around, nearest first, should this one be deleted.
    #[serde(default)]
    pub nearby: Vec<Uuid>,
}

/// A place found again in the leaf as it is now.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedPlace {
    /// `None` above the first block.
    pub block_id: Option<Uuid>,
    pub character: Option<u32>,
    pub shift: f64,
}

impl ReadingPlace {
    /// Finds the place in `blocks` as they are now: the same block, wherever
    /// it moved; else the text that was at the top, wherever it is; else the
    /// nearest block that survived; else whatever stands at the same rank.
    /// `None` leads to the top of the leaf.
    pub fn resolve(&self, blocks: &[Block]) -> Option<ResolvedPlace> {
        let Some(place) = &self.block else {
            return Some(ResolvedPlace {
                block_id: None,
                character: None,
                shift: self.shift,
            });
        };
        let read = reading_order(blocks);
        let same = read.iter().copied().find(|block| block.id == place.id);
        if let Some(block) = same.or_else(|| place.block_holding_the_quote(&read)) {
            return Some(self.within(block, place));
        }
        let survivor = place
            .nearby
            .iter()
            .find_map(|id| read.iter().copied().find(|block| block.id == *id));
        let at_same_rank = || {
            let last = read.len().checked_sub(1)?;
            read.get((place.index as usize).min(last)).copied()
        };
        let block = survivor.or_else(at_same_rank)?;
        Some(ResolvedPlace {
            block_id: Some(block.id),
            character: countable_text(block).map(|_| 0),
            shift: 0.0,
        })
    }

    fn within(&self, block: &Block, place: &BlockPlace) -> ResolvedPlace {
        // A text shown with a formula or a verse in it is measured by its
        // height, whatever it is made of.
        let character = place
            .character
            .and_then(|at| countable_text(block).map(|text| place.follow_in(&text, at)));
        // A block that lost its text is measured another way.
        let same_measure = character.is_some() == place.character.is_some();
        ResolvedPlace {
            block_id: Some(block.id),
            character,
            shift: if same_measure { self.shift } else { 0.0 },
        }
    }
}

impl BlockPlace {
    /// The quote's own occurrence nearest to where it was, else the same
    /// character, else the end of a text that got shorter.
    fn follow_in(&self, text: &str, character: u32) -> u32 {
        let chars: Vec<char> = text.chars().collect();
        let quote: Vec<char> = self.quote.chars().collect();
        let quoted = |at: usize| chars[at..].starts_with(&quote);
        let nearest = (!quote.is_empty())
            .then(|| {
                (0..chars.len())
                    .filter(|at| quoted(*at))
                    .map(|at| at as u32)
                    .min_by_key(|at| at.abs_diff(character))
            })
            .flatten();
        nearest.unwrap_or_else(|| character.min(chars.len() as u32))
    }

    /// A vault deals new block ids when a file changed elsewhere: the text
    /// is then what names the block.
    fn block_holding_the_quote<'a>(&self, read: &[&'a Block]) -> Option<&'a Block> {
        if self.quote.trim().chars().count() < TELLING_QUOTE {
            return None;
        }
        read.iter()
            .enumerate()
            .filter(|(_, block)| {
                countable_text(block).is_some_and(|text| text.contains(&self.quote))
            })
            .min_by_key(|(at, _)| (*at as u32).abs_diff(self.index))
            .map(|(_, block)| *block)
    }
}

/// The blocks from top to bottom, each parent before its children: the rows
/// of the editor.
pub(crate) fn reading_order(blocks: &[Block]) -> Vec<&Block> {
    fn walk<'a>(blocks: &'a [Block], read: &mut Vec<&'a Block>) {
        for block in blocks {
            read.push(block);
            walk(&block.children, read);
        }
    }
    let mut read = Vec::new();
    walk(blocks, &mut read);
    read
}

/// The text whose characters a place can count, or `None` for a block that
/// is measured by its height.
fn countable_text(block: &Block) -> Option<String> {
    let joined = |spans: &[InlineText]| spans.iter().map(|span| span.content.as_str()).collect();
    match &block.content {
        BlockContent::Text(text)
        | BlockContent::Heading { text, .. }
        | BlockContent::Quote { text, .. }
        | BlockContent::Callout { title: text, .. }
        | BlockContent::Footnote { text, .. }
        | BlockContent::Todo { text, .. }
        | BlockContent::BulletedListItem(text)
        | BlockContent::NumberedListItem(text) => Some(joined(text)),
        BlockContent::Code { text, .. } | BlockContent::Comment { text } => Some(text.clone()),
        // Measured by height: always right, only less fine.
        _ => None,
    }
}
