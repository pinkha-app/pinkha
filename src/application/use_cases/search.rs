use super::tags::{leaves_with_tag, list_tags};
use crate::application::error::PinkhaError;
use crate::application::text_fold::{Folded, Query, fold_query};
use crate::application::unit_of_work::UnitOfWork;
use crate::domain::leaf::{Block, BlockContent, LeafMeta};
use crate::domain::tag::{self, TagCount};

/// Plain text of a rich title, all its runs joined: a word that spans a
/// bold run and a plain one is still one word.
fn title_text(title: &[crate::domain::leaf::InlineText]) -> String {
    title.iter().map(|t| t.content.as_str()).collect()
}

/// Forgiving search across leaf titles (accents, apostrophes, case — see
/// `text_fold`).
pub fn search_leaves(uow: &dyn UnitOfWork, query: &str) -> Result<Vec<LeafMeta>, PinkhaError> {
    let q = fold_query(query);
    Ok(uow
        .leaves()
        .list()?
        .into_iter()
        .filter(|m| Folded::new(&title_text(&m.title)).contains(&q))
        .collect())
}

/// Case-insensitive full-text search across the block content of all leaves.
///
/// Returns the metadata of leaves that contain at least one matching block.
pub fn search_in_blocks(uow: &dyn UnitOfWork, query: &str) -> Result<Vec<LeafMeta>, PinkhaError> {
    let repo = uow.leaves();
    let q = Query::new(query);
    let metas = repo.list()?;
    let mut results = Vec::new();
    for meta in metas {
        let doc = repo.load(meta.id)?;
        if blocks_contain(&doc.blocks, &q) {
            results.push(meta);
        }
    }
    Ok(results)
}

/// Case-insensitive search across book titles.
pub fn search_books(
    uow: &dyn UnitOfWork,
    query: &str,
) -> Result<Vec<crate::domain::book::BookMeta>, PinkhaError> {
    let q = fold_query(query);
    Ok(uow
        .books()
        .list_meta()?
        .into_iter()
        .filter(|m| Folded::new(&title_text(&m.title)).contains(&q))
        .collect())
}

/// A single hit from a block-content search — the leaf metadata
/// plus a short snippet of the matching block, ready to surface in the
/// UI alongside a Notion-style highlight.
#[derive(Debug, Clone)]
pub struct BlockSearchHit {
    pub doc: LeafMeta,
    /// UUID of the block where the snippet was extracted. Lets the UI
    /// scroll directly to the match when opening the leaf.
    pub block_id: uuid::Uuid,
    pub snippet: String,
    /// Where the match sits in `snippet`, in Unicode scalars (`char`s):
    /// the UI bolds exactly that, even when the reader typed `davoir`
    /// for `d’avoir` — something a client-side substring search cannot see.
    pub match_start: u32,
    pub match_len: u32,
}

/// A snippet and the place of the match inside it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Snippet {
    text: String,
    match_start: u32,
    match_len: u32,
}

/// Same scope as [`search_in_blocks`] but additionally extracts a small
/// preview window (~40 chars before the match, ~80 after) so the UI can
/// show context like Notion does.
pub fn search_in_blocks_with_snippets(
    uow: &dyn UnitOfWork,
    query: &str,
) -> Result<Vec<BlockSearchHit>, PinkhaError> {
    let repo = uow.leaves();
    let q = Query::new(query);
    let metas = repo.list()?;
    let mut hits = Vec::new();
    for meta in metas {
        let doc = repo.load(meta.id)?;
        let mut matches = Vec::new();
        collect_block_snippets(&doc.blocks, &q, &mut matches);
        for (block_id, snippet) in matches {
            hits.push(BlockSearchHit {
                doc: meta.clone(),
                block_id,
                snippet: snippet.text,
                match_start: snippet.match_start,
                match_len: snippet.match_len,
            });
        }
    }
    Ok(hits)
}

/// Walks the block tree depth-first and appends `(block_id, snippet)` for
/// every block whose plain text contains `query`. Used to surface one
/// preview row per match so the user can pick the specific occurrence
/// they meant in a doc that contains the term more than once.
fn collect_block_snippets(blocks: &[Block], query: &Query, out: &mut Vec<(uuid::Uuid, Snippet)>) {
    for block in blocks {
        if let Some(text) = block_plain_text(&block.content)
            && let Some(found) = find_in_block(&block.content, &text, query)
        {
            out.push((block.id, extract_snippet(&text, found)));
        }
        collect_block_snippets(&block.children, query, out);
    }
}

pub(crate) fn block_plain_text(content: &BlockContent) -> Option<String> {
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

/// The first match in a block's text, under the rules its kind calls for:
/// verses are transliterated Hebrew as much as prose.
fn find_in_block(content: &BlockContent, text: &str, query: &Query) -> Option<(usize, usize)> {
    match content {
        BlockContent::Verse { .. } => query.find_in_verse(text),
        _ => query.find_in_note(text),
    }
}

/// A window around a match (`found`, in chars) in `text`, cut from the ORIGINAL text so the snippet keeps the writer's
/// spelling. Adds an ellipsis at each truncated end.
fn extract_snippet(text: &str, (start_match, end_match): (usize, usize)) -> Snippet {
    let chars: Vec<char> = text.chars().collect();
    let start = start_match.saturating_sub(40);
    let end = (end_match + 80).min(chars.len());
    let mut snippet = String::new();
    let lead = usize::from(start > 0);
    if start > 0 {
        snippet.push('…');
    }
    snippet.extend(chars[start..end].iter());
    if end < chars.len() {
        snippet.push('…');
    }
    Snippet {
        text: snippet,
        match_start: (start_match - start + lead) as u32,
        match_len: (end_match - start_match) as u32,
    }
}

/// Forgiving search across shelf names.
pub fn search_shelves(
    uow: &dyn UnitOfWork,
    query: &str,
) -> Result<Vec<crate::domain::shelf::ShelfMeta>, PinkhaError> {
    let q = fold_query(query);
    Ok(uow
        .shelves()
        .list()?
        .into_iter()
        .filter(|m| Folded::new(&m.name).contains(&q))
        .collect())
}

/// Bundle of search results across every library surface: leaf
/// titles, block content (with snippets), book titles and shelf
/// names. Returned by [`super_search`].
#[derive(Debug, Clone)]
pub struct SuperSearchResults {
    pub leaves_by_title: Vec<LeafMeta>,
    /// Block-level hits for leaves that did **not** already match by
    /// title — a doc matching both surfaces once in `leaves_by_title`.
    pub leaves_by_content: Vec<BlockSearchHit>,
    pub books: Vec<crate::domain::book::BookMeta>,
    pub shelves: Vec<crate::domain::shelf::ShelfMeta>,
    /// The tags whose name holds the query.
    pub tags: Vec<TagCount>,
}

/// Runs every search axis in a single call and deduplicates the leaf
/// axis: a leaf matching by title is excluded from the content hits
/// so it surfaces exactly once in the title section.
///
/// `#name` asks for a tag: the leaves that have it, or one nested in it.
pub fn super_search(uow: &dyn UnitOfWork, query: &str) -> Result<SuperSearchResults, PinkhaError> {
    let name = tag::canonical(query);
    let wanted = fold_query(name);
    let mut tags = list_tags(uow)?;
    tags.retain(|tag| Folded::new(&tag.name).contains(&wanted));
    if query.trim_start().starts_with('#') && !name.is_empty() {
        return Ok(SuperSearchResults {
            leaves_by_title: leaves_with_tag(uow, name)?,
            leaves_by_content: Vec::new(),
            books: Vec::new(),
            shelves: Vec::new(),
            tags,
        });
    }
    let leaves_by_title = search_leaves(uow, query)?;
    let block_hits = search_in_blocks_with_snippets(uow, query)?;
    let books = search_books(uow, query)?;
    let shelves = search_shelves(uow, query)?;

    let title_ids: std::collections::HashSet<uuid::Uuid> =
        leaves_by_title.iter().map(|m| m.id).collect();
    let leaves_by_content = block_hits
        .into_iter()
        .filter(|h| !title_ids.contains(&h.doc.id))
        .collect();

    Ok(SuperSearchResults {
        leaves_by_title,
        leaves_by_content,
        books,
        shelves,
        tags,
    })
}

// ── Internal helpers ──────────────────────────────────────────────────────────

fn blocks_contain(blocks: &[Block], query: &Query) -> bool {
    blocks.iter().any(|block| {
        block_plain_text(&block.content)
            .is_some_and(|text| find_in_block(&block.content, &text, query).is_some())
            || blocks_contain(&block.children, query)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::error::PinkhaError;
    use crate::domain::leaf::{Block, BlockContent, InlineText, Leaf, LeafMeta};

    use std::collections::HashMap;
    use uuid::Uuid;

    struct MockRepo {
        docs: std::sync::Mutex<HashMap<Uuid, Leaf>>,
    }

    impl MockRepo {
        fn new() -> Self {
            Self {
                docs: std::sync::Mutex::new(HashMap::new()),
            }
        }
    }

    impl crate::application::repository::LeafRepository for MockRepo {
        fn save(&self, doc: &Leaf) -> Result<(), PinkhaError> {
            self.docs.lock().unwrap().insert(doc.id, doc.clone());
            Ok(())
        }
        fn load(&self, id: Uuid) -> Result<Leaf, PinkhaError> {
            self.docs
                .lock()
                .unwrap()
                .get(&id)
                .cloned()
                .ok_or(PinkhaError::NotFound(id))
        }
        fn list(&self) -> Result<Vec<LeafMeta>, PinkhaError> {
            Ok(self
                .docs
                .lock()
                .unwrap()
                .values()
                .map(LeafMeta::from)
                .collect())
        }
        fn delete(&self, id: Uuid) -> Result<(), PinkhaError> {
            self.docs
                .lock()
                .unwrap()
                .remove(&id)
                .map(|_| ())
                .ok_or(PinkhaError::NotFound(id))
        }
        fn move_to_shelf(
            &self,
            _leaf_id: Uuid,
            _shelf_id: Option<Uuid>,
        ) -> Result<(), PinkhaError> {
            Ok(())
        }
        fn list_by_shelf(&self, _shelf_id: Option<Uuid>) -> Result<Vec<LeafMeta>, PinkhaError> {
            self.list()
        }
    }

    use crate::application::repository::LeafRepository;
    use crate::application::unit_of_work::test_support::MockUnitOfWork;

    fn inline(s: &str) -> Vec<InlineText> {
        vec![InlineText {
            content: s.to_string(),
            styles: vec![],
        }]
    }

    fn snippet_of(text: &str, query: &str) -> Option<Snippet> {
        let found = Query::new(query).find_in_note(text)?;
        Some(extract_snippet(text, found))
    }

    fn verse_block() -> Block {
        use crate::domain::verse::{PassageRun, PassageVerse, RunTone, VersePassage};
        Block::new(BlockContent::Verse {
            reference: "bereshit/bereshit-1?v=2".into(),
            passage: Some(VersePassage {
                book_title: "Bə-řéʾshīth".into(),
                book_french: Some("Genèse".into()),
                unit_number: 1,
                verses: vec![PassageVerse {
                    n: 2,
                    runs: vec![PassageRun::Text {
                        text: "et le řūaḥ planait".into(),
                        italic: false,
                        strong: false,
                        tone: RunTone::Plain,
                    }],
                }],
                fingerprint: "x".into(),
            }),
        })
    }

    #[test]
    fn a_verse_is_found_by_its_book_and_by_its_plain_letters() {
        let repo = MockRepo::new();
        repo.save(&leaf_with_blocks("Étude", vec![verse_block()]))
            .unwrap();
        repo.save(&leaf_with_blocks("Goûter", vec![text_block("du thé")]))
            .unwrap();
        let uow = leaf_uow(&repo);
        for typed in ["bereshit", "Bereshith", "genese", "ruah"] {
            let hits = search_in_blocks_with_snippets(&uow, typed).unwrap();
            assert_eq!(hits.len(), 1, "{typed}");
            assert_eq!(search_in_blocks(&uow, typed).unwrap().len(), 1, "{typed}");
        }
        let hit = &search_in_blocks_with_snippets(&uow, "bereshit").unwrap()[0];
        let marked: String = hit
            .snippet
            .chars()
            .skip(hit.match_start as usize)
            .take(hit.match_len as usize)
            .collect();
        assert_eq!(marked, "Bə-řéʾshīth");
        // `th` reads `t` in verses only.
        assert!(search_in_blocks(&uow, "té").unwrap().is_empty());
    }

    fn text_block(s: &str) -> Block {
        Block::new(BlockContent::Text(inline(s)))
    }

    fn leaf_with_blocks(title: &str, blocks: Vec<Block>) -> Leaf {
        let mut doc = Leaf::new(inline(title));
        doc.blocks = blocks;
        doc
    }

    fn leaf_uow(repo: &MockRepo) -> MockUnitOfWork<'_> {
        MockUnitOfWork::with_leaves(repo)
    }

    #[test]
    fn test_search_in_blocks_trouve() {
        let repo = MockRepo::new();
        let doc = leaf_with_blocks("Doc", vec![text_block("Rust est génial")]);
        repo.save(&doc).unwrap();

        let results = search_in_blocks(&leaf_uow(&repo), "rust").unwrap();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].id, doc.id);
    }

    #[test]
    fn test_search_in_blocks_pas_de_resultat() {
        let repo = MockRepo::new();
        let doc = leaf_with_blocks("Doc", vec![text_block("Bonjour monde")]);
        repo.save(&doc).unwrap();

        let results = search_in_blocks(&leaf_uow(&repo), "flutter").unwrap();
        assert!(results.is_empty());
    }

    #[test]
    fn test_search_in_blocks_enfants() {
        let repo = MockRepo::new();
        let mut parent = text_block("parent");
        parent
            .children
            .push(text_block("texte caché en profondeur"));
        let doc = leaf_with_blocks("Doc", vec![parent]);
        repo.save(&doc).unwrap();

        let results = search_in_blocks(&leaf_uow(&repo), "profondeur").unwrap();
        assert_eq!(results.len(), 1);
    }

    // ── Snippet variant ──────────────────────────────────────────────────

    #[test]
    fn snippets_returns_one_hit_per_matching_block() {
        let repo = MockRepo::new();
        let doc = leaf_with_blocks(
            "Doc",
            vec![
                text_block("Rust is great"),
                text_block("Nothing here"),
                text_block("More Rust love"),
            ],
        );
        repo.save(&doc).unwrap();

        let hits = search_in_blocks_with_snippets(&leaf_uow(&repo), "rust").unwrap();
        // Two block-level hits surface for the same doc, each carrying
        // its own block_id so the UI can jump straight to the line.
        assert_eq!(hits.len(), 2);
        let block_ids: std::collections::HashSet<_> = hits.iter().map(|h| h.block_id).collect();
        assert_eq!(block_ids.len(), 2);
        for hit in &hits {
            assert_eq!(hit.doc.id, doc.id);
            assert!(hit.snippet.to_lowercase().contains("rust"));
        }
    }

    #[test]
    fn snippets_walk_into_children() {
        let repo = MockRepo::new();
        let mut parent = text_block("Parent line that does not match");
        let child = text_block("the keyword lives here");
        let child_id = child.id;
        parent.children.push(child);
        let doc = leaf_with_blocks("Doc", vec![parent]);
        repo.save(&doc).unwrap();

        let hits = search_in_blocks_with_snippets(&leaf_uow(&repo), "keyword").unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].block_id, child_id);
    }

    #[test]
    fn snippets_skip_leaves_without_match() {
        let repo = MockRepo::new();
        let doc = leaf_with_blocks("Doc", vec![text_block("nothing relevant")]);
        repo.save(&doc).unwrap();
        let hits = search_in_blocks_with_snippets(&leaf_uow(&repo), "missing").unwrap();
        assert!(hits.is_empty());
    }

    #[test]
    fn extract_snippet_adds_ellipsis_when_truncated() {
        // 200-char text — match at offset 100 forces both ends to be
        // truncated, so both ellipses should appear.
        let prefix: String = "a".repeat(100);
        let suffix: String = "b".repeat(100);
        let text = format!("{prefix}NEEDLE{suffix}");
        let snippet = snippet_of(&text, "needle").expect("match expected");
        assert!(snippet.text.starts_with('…'));
        assert!(snippet.text.ends_with('…'));
        // The reported span is exactly the match, ellipsis included.
        let span: String = snippet
            .text
            .chars()
            .skip(snippet.match_start as usize)
            .take(snippet.match_len as usize)
            .collect();
        assert_eq!(span, "NEEDLE");
    }

    #[test]
    fn the_span_covers_the_original_spelling() {
        let snippet = snippet_of("Au lieu d’avoir été là", "davoir ete").expect("match");
        let span: String = snippet
            .text
            .chars()
            .skip(snippet.match_start as usize)
            .take(snippet.match_len as usize)
            .collect();
        assert_eq!(span, "d’avoir été");
    }

    #[test]
    fn extract_snippet_returns_none_when_no_match() {
        assert!(snippet_of("hello world", "missing").is_none());
    }

    #[test]
    fn extract_snippet_no_ellipsis_when_short_text() {
        // Short enough to fit entirely in the 40-before / 80-after window.
        let snippet = snippet_of("Rust is great", "rust").unwrap();
        assert!(!snippet.text.starts_with('…'));
        assert!(!snippet.text.ends_with('…'));
        assert_eq!((snippet.match_start, snippet.match_len), (0, 4));
    }

    #[test]
    fn block_plain_text_handles_every_textual_variant() {
        use crate::domain::leaf::BlockContent;
        let text_inline = inline("plain text");
        let cases: Vec<(BlockContent, &str)> = vec![
            (BlockContent::Text(text_inline.clone()), "plain text"),
            (
                BlockContent::Heading {
                    level: 1,
                    text: text_inline.clone(),
                },
                "plain text",
            ),
            (
                BlockContent::Quote {
                    icon: None,
                    text: text_inline.clone(),
                },
                "plain text",
            ),
            (
                BlockContent::Todo {
                    done: false,
                    text: text_inline.clone(),
                },
                "plain text",
            ),
            (
                BlockContent::BulletedListItem(text_inline.clone()),
                "plain text",
            ),
            (
                BlockContent::NumberedListItem(text_inline.clone()),
                "plain text",
            ),
            (
                BlockContent::Code {
                    text: "fn main() {}".to_string(),
                    language: String::new(),
                },
                "fn main() {}",
            ),
        ];
        for (content, expected) in cases {
            assert_eq!(block_plain_text(&content).as_deref(), Some(expected));
        }
        // Non-textual variants return None.
        assert!(block_plain_text(&BlockContent::Divider).is_none());
    }
}
