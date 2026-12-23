//! A numbered item's number comes from its place in the list, never from the
//! block. The vault file, the published page and the shared Markdown must
//! therefore number a leaf the way the editor does (`NumberedListOrdinal.swift`).
//! The page's `<ol>` is covered by `integration_page_render.rs`, the shared
//! Markdown by `use_cases/share.rs`.

use pinkha::domain::leaf::{Block, BlockContent, InlineText, Leaf};
use pinkha::ffi::PinkhaApi;
use pinkha::infrastructure::vault::leaf_format::{
    LinkTable, ParseContext, ParsedLeaf, WriteContext, parse_leaf, write_leaf,
};

mod vault_support;
use vault_support::zones::PARIS;

const STEM: &str = "Liste";

fn numbered(text: &str) -> Block {
    Block::new(BlockContent::NumberedListItem(vec![InlineText {
        content: text.to_string(),
        styles: vec![],
    }]))
}

fn paragraph(text: &str) -> Block {
    Block::new(BlockContent::Text(vec![InlineText {
        content: text.to_string(),
        styles: vec![],
    }]))
}

fn write(leaf: &Leaf, previous: Option<&ParsedLeaf>) -> String {
    let links = LinkTable::default();
    let refs = Default::default();
    write_leaf(
        leaf,
        &WriteContext {
            file_stem: STEM,
            zone: &PARIS,
            links: &links,
            block_refs: previous.map_or(&refs, |p| &p.block_refs),
            previous: previous.map(|p| &p.source),
            deleted_at: None,
            row: None,
        },
    )
}

fn parse(text: &str) -> ParsedLeaf {
    let links = LinkTable::default();
    parse_leaf(
        text,
        &ParseContext {
            file_stem: STEM,
            relative_path: "Liste.md",
            zone: &PARIS,
            links: &links,
            shelf_id: None,
            parent_leaf_id: None,
        },
    )
    .expect("the note reads")
}

/// The numbered lines of a Markdown text, trimmed: `1. a`.
fn numbered_lines(markdown: &str) -> Vec<String> {
    markdown
        .lines()
        .map(str::trim)
        .filter(|l| l.starts_with(|c: char| c.is_ascii_digit()))
        .map(str::to_string)
        .collect()
}

/// A file written by the app, read back: its blocks now have a source the
/// next write may copy.
fn stored(blocks: Vec<Block>) -> ParsedLeaf {
    let mut leaf = Leaf::new(vec![]);
    leaf.blocks = blocks;
    parse(&write(&leaf, None))
}

#[test]
fn deleting_an_item_renumbers_the_ones_after_it() {
    let mut parsed = stored(vec![numbered("a"), numbered("b"), numbered("c")]);
    parsed.leaf.blocks.remove(0);
    let written = write(&parsed.leaf, Some(&parsed));
    assert_eq!(numbered_lines(&written), ["1. b", "2. c"]);
}

#[test]
fn inserting_and_moving_items_renumbers_the_list() {
    let mut parsed = stored(vec![numbered("a"), numbered("b"), numbered("c")]);
    parsed.leaf.blocks.insert(1, numbered("new"));
    let written = write(&parsed.leaf, Some(&parsed));
    assert_eq!(numbered_lines(&written), ["1. a", "2. new", "3. b", "4. c"]);

    parsed.leaf.blocks.remove(1);
    parsed.leaf.blocks.rotate_right(1);
    let written = write(&parsed.leaf, Some(&parsed));
    assert_eq!(numbered_lines(&written), ["1. c", "2. a", "3. b"]);
}

#[test]
fn a_block_between_two_items_starts_a_second_list() {
    let mut parsed = stored(vec![numbered("a"), numbered("b"), numbered("c")]);
    parsed.leaf.blocks.insert(1, paragraph("between"));
    let written = write(&parsed.leaf, Some(&parsed));
    assert_eq!(numbered_lines(&written), ["1. a", "1. b", "2. c"]);
}

#[test]
fn numbers_typed_by_hand_stay_while_the_items_keep_their_place() {
    let text = "1. a\n1. b\n1. c\n\nend\n";
    let mut parsed = parse(text);
    parsed.leaf.blocks[3].content = paragraph("changed").content;
    let written = write(&parsed.leaf, Some(&parsed));
    assert_eq!(numbered_lines(&written), ["1. a", "1. b", "1. c"]);
}

/// A list that starts at 5 keeps it in the library, in the file of a vault,
/// and in what is shared.
#[test]
fn a_list_starts_where_it_is_told_to() {
    let api = PinkhaApi::new(":memory:".to_string()).expect("library");
    let leaf = api.create_leaf("Steps".into()).expect("leaf");
    let item = |text: &str| {
        serde_json::json!({ "NumberedListItem": [{ "content": text, "styles": [] }] }).to_string()
    };
    let first = api.add_block(leaf.clone(), item("a")).expect("block");
    let second = api.add_block(leaf.clone(), item("b")).expect("block");
    let third = api.add_block(leaf.clone(), item("c")).expect("block");
    api.set_list_start(leaf.clone(), first, Some(5))
        .expect("start");
    api.set_list_start(leaf.clone(), third.clone(), Some(1))
        .expect("another list");
    let markdown = api.export_leaf_markdown(leaf.clone()).expect("markdown");
    assert!(markdown.contains("5. a"), "{markdown}");
    assert!(markdown.contains("6. b"), "{markdown}");
    assert!(markdown.contains("1) c"), "{markdown}");

    api.set_list_start(leaf.clone(), third, None)
        .expect("joined");
    let markdown = api.export_leaf_markdown(leaf.clone()).expect("markdown");
    assert!(markdown.contains("7. c"), "{markdown}");

    api.update_block(leaf.clone(), second.clone(), r#"{"Text": []}"#.to_string())
        .expect("text");
    assert!(
        api.set_list_start(leaf, second, Some(2)).is_err(),
        "a paragraph has no number"
    );
}

/// What is in a task's box goes to the library, and to what is shared.
#[test]
fn a_task_takes_every_state() {
    let api = PinkhaApi::new(":memory:".to_string()).expect("library");
    let leaf = api.create_leaf("Tasks".into()).expect("leaf");
    let task = r#"{"Todo": {"done": false, "text": [{"content": "a", "styles": []}]}}"#;
    let id = api.add_block(leaf.clone(), task.into()).expect("block");
    for (state, written) in [
        ("/", "- [/] a"),
        ("-", "- [-] a"),
        ("x", "- [x] a"),
        (" ", "- [ ] a"),
    ] {
        api.set_task_state(leaf.clone(), id.clone(), state.into())
            .expect("state");
        let markdown = api.export_leaf_markdown(leaf.clone()).expect("markdown");
        assert!(markdown.contains(written), "{markdown}");
    }
    for state in ["", "ab", "]"] {
        assert!(
            api.set_task_state(leaf.clone(), id.clone(), state.into())
                .is_err(),
            "{state:?}"
        );
    }
}
