//! Source Markdown stored as raw, once Pinkha has learned to read it.
//!
//! A vault file is read again at each opening, so a construct a new version
//! understands is understood there at once. A library in SQLite keeps what an
//! older version read: this pass reads its raw blocks and runs again. One is
//! replaced only when writing the reading gives back the same Markdown, byte
//! for byte: anything else could be a loss, and stays the source it was.

use rusqlite::Connection;

use crate::application::error::PinkhaError;
use crate::domain::leaf::{Block, BlockContent, InlineStyle, InlineText, Leaf};
use crate::infrastructure::vault::book_format::InlineMarkdown;
use crate::infrastructure::vault::leaf_format::{
    LeafInline, LinkTable, read_fragment, write_fragment,
};

/// The `user_version` of the last release that taught the codec a construct.
/// Raise it, and the libraries are read again once.
pub(super) const READER_VERSION: i32 = 32;

/// The leaf's `updated_at` stays: this is not an edit. A blob that does not
/// parse is left alone rather than failing the opening of the whole library.
pub(super) fn interpret_stored_sources(conn: &Connection) -> Result<(), PinkhaError> {
    let db = |e: rusqlite::Error| PinkhaError::Db(e.to_string());
    let mut stmt = conn
        .prepare("SELECT id, data FROM leaves WHERE data LIKE '%\"Raw\"%'")
        .map_err(db)?;
    let candidates: Vec<(String, String)> = stmt
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .map_err(db)?
        .collect::<Result<_, _>>()
        .map_err(db)?;
    for (id, data) in candidates {
        let Ok(mut leaf) = serde_json::from_str::<Leaf>(&data) else {
            continue;
        };
        let before = leaf.clone();
        interpret_runs(&mut leaf.title);
        interpret_blocks(&mut leaf.blocks);
        if leaf == before {
            continue;
        }
        let title: String = leaf.title.iter().map(|run| run.content.as_str()).collect();
        conn.execute(
            "UPDATE leaves SET data = ?1, title_text = ?2, title_json = ?3 WHERE id = ?4",
            rusqlite::params![
                serde_json::to_string(&leaf)?,
                title,
                serde_json::to_string(&leaf.title)?,
                id
            ],
        )
        .map_err(db)?;
    }
    Ok(())
}

fn interpret_blocks(blocks: &mut [Block]) {
    for block in blocks {
        if let BlockContent::Raw { markdown } = &block.content
            && block.children.is_empty()
            && let Some(understood) = as_one_block(markdown)
        {
            block.content = understood.content;
            block.task_mark = understood.task_mark;
            block.children = understood.children;
        } else {
            for runs in block.content.rich_texts_mut() {
                interpret_runs(runs);
            }
        }
        interpret_blocks(&mut block.children);
    }
}

fn as_one_block(markdown: &str) -> Option<Block> {
    let mut read = read_fragment(markdown);
    let block = read.pop().filter(|_| read.is_empty())?;
    let understood = !matches!(block.content, BlockContent::Raw { .. });
    (understood && write_fragment(std::slice::from_ref(&block)) == markdown).then_some(block)
}

fn interpret_runs(runs: &mut Vec<InlineText>) {
    if !runs.iter().any(is_raw) {
        return;
    }
    *runs = std::mem::take(runs)
        .into_iter()
        .flat_map(|run| understood_run(&run).unwrap_or_else(|| vec![run]))
        .collect();
}

fn is_raw(run: &InlineText) -> bool {
    run.styles.contains(&InlineStyle::Raw)
}

/// What a raw run reads as, inside the styles it already had.
fn understood_run(run: &InlineText) -> Option<Vec<InlineText>> {
    if !is_raw(run) {
        return None;
    }
    let table = LinkTable::default();
    let inline = LeafInline { links: &table };
    let mut read = inline.runs_of(&run.content);
    if read.iter().any(is_raw) || inline.markdown_of(&read) != run.content {
        return None;
    }
    let around = run.styles.iter().filter(|s| **s != InlineStyle::Raw);
    for part in &mut read {
        part.styles.splice(0..0, around.clone().cloned());
    }
    Some(read)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw(source: &str, styles: &[InlineStyle]) -> InlineText {
        InlineText {
            content: source.into(),
            styles: [styles, &[InlineStyle::Raw]].concat(),
        }
    }

    #[test]
    fn a_raw_code_span_becomes_code_inside_its_styles() {
        let mut runs = vec![raw("`x`", &[InlineStyle::Bold]), raw("#tag", &[])];
        interpret_runs(&mut runs);
        assert_eq!(
            runs,
            [
                InlineText {
                    content: "x".into(),
                    styles: vec![InlineStyle::Bold, InlineStyle::Code],
                },
                InlineText {
                    content: "#tag".into(),
                    styles: vec![],
                },
            ]
        );
    }

    #[test]
    fn a_source_that_would_be_written_otherwise_stays_raw() {
        // Read as code, but written back with one backtick on each side.
        let mut runs = vec![raw("``x``", &[])];
        interpret_runs(&mut runs);
        assert_eq!(runs, [raw("``x``", &[])]);

        let source = "%% a comment\n%%";
        let mut blocks = vec![Block::new(BlockContent::Raw {
            markdown: source.into(),
        })];
        interpret_blocks(&mut blocks);
        assert_eq!(
            blocks[0].content,
            BlockContent::Raw {
                markdown: source.into()
            }
        );
    }

    #[test]
    fn a_formula_kept_as_source_is_read() {
        let mut blocks = vec![Block::new(BlockContent::Raw {
            markdown: "$$\nx^2\n$$".into(),
        })];
        interpret_blocks(&mut blocks);
        assert_eq!(blocks[0].content, BlockContent::Math { tex: "x^2".into() });
        let mut runs = vec![raw("$x$", &[InlineStyle::Bold])];
        interpret_runs(&mut runs);
        assert_eq!(runs[0].content, "x");
        assert_eq!(runs[0].styles, [InlineStyle::Bold, InlineStyle::Math]);
    }

    #[test]
    fn a_library_is_read_again_once() {
        let mut conn = Connection::open_in_memory().expect("database");
        super::super::apply_migrations(&mut conn).expect("migrations");
        let mut leaf = Leaf::new(vec![raw("`t`", &[])]);
        leaf.blocks = vec![Block::new(BlockContent::Text(vec![raw("`x`", &[])]))];
        let insert = |conn: &Connection, leaf: &Leaf| {
            conn.execute(
                "INSERT INTO leaves (id, updated_at, data) VALUES (?1, 'then', ?2)",
                rusqlite::params![
                    leaf.id.to_string(),
                    serde_json::to_string(leaf).expect("json")
                ],
            )
            .expect("insert");
        };
        insert(&conn, &leaf);
        let read = |conn: &Connection| -> (Leaf, String, String) {
            conn.query_row(
                "SELECT data, title_text, updated_at FROM leaves",
                [],
                |row| Ok((row.get::<_, String>(0)?, row.get(1)?, row.get(2)?)),
            )
            .map(|(data, title, at)| (serde_json::from_str(&data).expect("leaf"), title, at))
            .expect("row")
        };

        super::super::apply_migrations(&mut conn).expect("already read");
        assert_eq!(read(&conn).0, leaf, "nothing is read twice");

        conn.pragma_update(None, "user_version", READER_VERSION - 1)
            .expect("an older library");
        super::super::apply_migrations(&mut conn).expect("migrations");
        let (now, title, at) = read(&conn);
        assert_eq!(title, "t");
        assert_eq!(at, "then", "not an edit");
        assert_eq!(
            now.blocks[0].content.rich_texts()[0][0].styles,
            [InlineStyle::Code]
        );
    }
}
