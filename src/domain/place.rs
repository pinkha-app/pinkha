//! Links to a leaf, and to a place in it: Obsidian's `[[Leaf#Heading]]`,
//! `[[Leaf#Heading#Subheading]]` and `[[Leaf#^block]]`.
//!
//! A link is stored as a URL: `pinkha://leaf/<uuid>#<place>`, or `#<place>`
//! in the leaf it points to. The place is percent-encoded.

use uuid::Uuid;

use super::leaf::{Block, BlockContent, InlineStyle, InlineText, Leaf};

pub const LEAF_LINK_PREFIX: &str = "pinkha://leaf/";
/// The form written before leaves were called leaves.
const OLD_LEAF_LINK_PREFIX: &str = "pinkha://doc/";

/// The id of a block that carries `^reference` (VAULT-FORMAT § 8.2).
pub fn block_id_for_reference(leaf_id: Uuid, reference: &str) -> Uuid {
    Uuid::new_v5(&leaf_id, format!("^{reference}").as_bytes())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeafLink {
    /// `None` for the leaf the link is in.
    pub leaf: Option<Uuid>,
    /// `Heading`, `Heading#Subheading` or `^block`.
    pub place: Option<String>,
}

impl LeafLink {
    pub fn parse(url: &str) -> Option<Self> {
        let (address, place) = match url.split_once('#') {
            Some((address, place)) => (address, Some(percent_decode(place))),
            None => (url, None),
        };
        let place = place.filter(|place| !place.is_empty());
        if address.is_empty() {
            return place.map(|place| Self {
                leaf: None,
                place: Some(place),
            });
        }
        let id = address
            .strip_prefix(LEAF_LINK_PREFIX)
            .or_else(|| address.strip_prefix(OLD_LEAF_LINK_PREFIX))?;
        Some(Self {
            leaf: Some(Uuid::parse_str(id.trim_end_matches('/')).ok()?),
            place,
        })
    }

    pub fn url(&self) -> String {
        let leaf = self
            .leaf
            .map_or_else(String::new, |id| format!("{LEAF_LINK_PREFIX}{id}"));
        match &self.place {
            Some(place) => format!("{leaf}#{}", percent_encode(place)),
            None => leaf,
        }
    }

    /// What Obsidian shows for a link with no words of its own:
    /// `Leaf > Heading`.
    pub fn label(&self, title: &str) -> String {
        let place = self.heading();
        match (self.leaf, place.is_empty()) {
            (Some(_), true) => title.to_string(),
            (Some(_), false) => format!("{title} > {place}"),
            (None, _) => place,
        }
    }

    /// The place in words: `Heading > Subheading`.
    pub fn heading(&self) -> String {
        self.place
            .as_deref()
            .unwrap_or_default()
            .replace('#', " > ")
    }
}

impl LeafLink {
    /// The `^id` of the block it leads to, without its `^`.
    pub fn reference(&self) -> Option<&str> {
        reference_in(self.place.as_deref()?)
    }

    /// [`Self::label`] for a reader: a block's reference means nothing to one.
    pub fn title(&self, title: &str) -> String {
        match self.reference() {
            Some(_) => title.to_string(),
            None => self.label(title),
        }
    }
}

/// A link to the heading that reads `words`. What a wikilink cannot hold is
/// left out, as Obsidian does.
pub fn link_to_heading(leaf: Uuid, words: &str) -> LeafLink {
    let spelt = words.replace(['#', '^', '[', ']', '|', '%', '\n'], " ");
    let place = spelt.split_whitespace().collect::<Vec<_>>().join(" ");
    LeafLink {
        leaf: Some(leaf),
        place: Some(place).filter(|place| !place.is_empty()),
    }
}

/// The leaf a URL points to, whatever the place in it.
pub fn linked_leaf(url: &str) -> Option<Uuid> {
    LeafLink::parse(url)?.leaf
}

/// Everything but letters, digits and `-._~/` as `%XX`.
pub fn percent_encode(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~/".contains(&byte) {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

pub fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && let Some(hex) = text.get(i + 1..i + 3)
            && let Ok(byte) = u8::from_str_radix(hex, 16)
        {
            out.push(byte);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| text.to_string())
}

/// What a place holds: a heading and everything up to the next heading of its
/// level, or one block. Empty when there is no such place.
pub fn section<'a>(blocks: &'a [Block], leaf_id: Uuid, place: &str) -> &'a [Block] {
    if let Some(reference) = reference_in(place) {
        let id = block_id_for_reference(leaf_id, reference);
        return block_with_id(blocks, id).map_or(&[], std::slice::from_ref);
    }
    let mut found = blocks;
    for (depth, heading) in place.split('#').enumerate() {
        let inside = if depth == 0 {
            found
        } else {
            found.get(1..).unwrap_or_default()
        };
        found = heading_section(inside, heading);
    }
    found
}

fn reference_in(place: &str) -> Option<&str> {
    place.rsplit('#').next()?.strip_prefix('^')
}

/// Every link of a leaf to a leaf, its embeds included.
pub fn leaf_links(leaf: &Leaf) -> Vec<LeafLink> {
    fn of_runs(runs: &[InlineText], out: &mut Vec<LeafLink>) {
        for style in runs.iter().flat_map(|run| &run.styles) {
            if let InlineStyle::Link(url) = style {
                out.extend(LeafLink::parse(url));
            }
        }
    }
    fn of_blocks(blocks: &[Block], out: &mut Vec<LeafLink>) {
        for block in blocks {
            for runs in block.content.rich_texts() {
                of_runs(runs, out);
            }
            if let BlockContent::Embed { url } = &block.content {
                out.extend(LeafLink::parse(url));
            }
            of_blocks(&block.children, out);
        }
    }
    let mut out = Vec::new();
    of_runs(&leaf.title, &mut out);
    of_blocks(&leaf.blocks, &mut out);
    out
}

fn block_with_id(blocks: &[Block], id: Uuid) -> Option<&Block> {
    blocks.iter().find_map(|block| {
        (block.id == id)
            .then_some(block)
            .or_else(|| block_with_id(&block.children, id))
    })
}

fn heading_section<'a>(blocks: &'a [Block], wanted: &str) -> &'a [Block] {
    for (index, block) in blocks.iter().enumerate() {
        if let BlockContent::Heading { level, text } = &block.content
            && is_same_heading(&heading_words(text), wanted)
        {
            let length = blocks[index + 1..]
                .iter()
                .position(|next| {
                    matches!(&next.content, BlockContent::Heading { level: other, .. } if other <= level)
                })
                .map_or(blocks.len() - index, |after| after + 1);
            return &blocks[index..index + length];
        }
        let inside = heading_section(&block.children, wanted);
        if !inside.is_empty() {
            return inside;
        }
    }
    &[]
}

/// The words of a heading as others may read them.
fn heading_words(text: &[InlineText]) -> String {
    text.iter()
        .filter(|run| {
            !run.styles
                .iter()
                .any(|style| matches!(style, InlineStyle::Comment | InlineStyle::Note))
        })
        .map(|run| run.content.as_str())
        .collect()
}

/// Obsidian drops the punctuation a link cannot hold and ignores case; other
/// apps write `my-heading`. Letters and digits are what they all keep.
fn is_same_heading(heading: &str, wanted: &str) -> bool {
    let letters = |text: &str| -> String {
        text.chars()
            .filter(|c| c.is_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect()
    };
    let (heading_letters, wanted_letters) = (letters(heading), letters(wanted));
    if heading_letters.is_empty() && wanted_letters.is_empty() {
        return heading.trim() == wanted.trim();
    }
    heading_letters == wanted_letters
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(text: &str) -> Vec<InlineText> {
        vec![InlineText {
            content: text.into(),
            styles: vec![],
        }]
    }

    fn heading(level: u8, text: &str) -> Block {
        Block::new(BlockContent::Heading {
            level,
            text: words(text),
        })
    }

    fn paragraph(text: &str) -> Block {
        Block::new(BlockContent::Text(words(text)))
    }

    fn leaf() -> Vec<Block> {
        vec![
            paragraph("intro"),
            heading(1, "Pain : la pâte"),
            paragraph("a"),
            heading(2, "Notes"),
            paragraph("b"),
            heading(1, "Four"),
            heading(2, "Notes"),
            paragraph("c"),
        ]
    }

    #[test]
    fn a_link_keeps_its_place_through_its_url() {
        let id = Uuid::new_v4();
        for place in [None, Some("Été & #1%"), Some("A#B"), Some("^p4k9x2")] {
            for leaf in [Some(id), None] {
                let link = LeafLink {
                    leaf,
                    place: place.map(str::to_string),
                };
                if leaf.is_none() && place.is_none() {
                    assert_eq!(LeafLink::parse(&link.url()), None);
                } else {
                    assert_eq!(LeafLink::parse(&link.url()), Some(link));
                }
            }
        }
        assert_eq!(linked_leaf(&format!("pinkha://doc/{id}/")), Some(id));
        assert_eq!(linked_leaf("https://e.org/#a"), None);
        assert_eq!(linked_leaf("pinkha://leaf/nope#a"), None);
    }

    #[test]
    fn a_link_without_words_says_where_it_goes() {
        let link = |leaf, place: &str| LeafLink {
            leaf,
            place: Some(place.into()),
        };
        assert_eq!(
            link(Some(Uuid::new_v4()), "A#B").label("Pain"),
            "Pain > A > B"
        );
        assert_eq!(link(None, "A").label("Pain"), "A");
    }

    #[test]
    fn a_heading_brings_what_is_under_it() {
        let blocks = leaf();
        let id = Uuid::new_v4();
        assert_eq!(section(&blocks, id, "pain la pate"), &[] as &[Block]);
        assert_eq!(section(&blocks, id, "Pain la pâte"), &blocks[1..5]);
        assert_eq!(section(&blocks, id, "pain--la-pâte"), &blocks[1..5]);
        assert_eq!(section(&blocks, id, "Notes"), &blocks[3..5]);
        assert_eq!(section(&blocks, id, "Four#Notes"), &blocks[6..8]);
        assert_eq!(section(&blocks, id, "Four#Pain"), &[] as &[Block]);
        assert_eq!(section(&blocks, id, "Missing"), &[] as &[Block]);
    }

    #[test]
    fn a_link_to_a_heading_finds_it() {
        let id = Uuid::new_v4();
        for words in [
            "Pain : la pâte",
            "C# [draft] | 100%",
            "^top",
            " Two\nlines ",
        ] {
            let link = link_to_heading(id, words);
            let place = link.place.as_deref().unwrap_or_default();
            assert_eq!(section(&[heading(2, words)], id, place).len(), 1, "{words}");
        }
        assert_eq!(link_to_heading(id, " # ").place, None);
    }

    #[test]
    fn a_reference_brings_its_block_alone() {
        let id = Uuid::new_v4();
        let mut blocks = leaf();
        let mut child = paragraph("child");
        child.id = block_id_for_reference(id, "p1");
        blocks[2].children = vec![child.clone()];
        assert_eq!(section(&blocks, id, "^p1"), &[child]);
        assert_eq!(section(&blocks, id, "^p2"), &[] as &[Block]);
    }
}
